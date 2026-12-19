//! Exact recipes for registered uninstallers that use a shared or managed launcher.
use super::inventory::{self, Identity, Record, Scope, View};
use super::{cleanup, removal, revision, vendor_trust};
use crate::apps::process;
use crate::elevated_pipe::{self, Helper, Session};
use crate::storage::known_folder;
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::io::ErrorKind;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use windows_sys::Win32::UI::Shell::{
    FOLDERID_LocalAppData, FOLDERID_Profile, FOLDERID_ProgramData, FOLDERID_ProgramFiles,
    FOLDERID_ProgramFilesX86,
};

const HELPER: Helper = Helper {
    flag: "--uninstall-vendor-helper",
    pipe_prefix: r"\\.\pipe\myle-uninstall-vendor-",
    what: "vendor uninstaller",
};
const NVIDIA_BUNDLE: &str = "{B2FE1952-0186-46C3-BAEC-A80AA35AC5B8}";
const PYTHON_FAMILIES: &[&str] = &[
    "PythonSoftwareFoundation.PythonManager_3847v3x7pw1km",
    "PythonSoftwareFoundation.PythonManager_qbz5n2kfra8p0",
];

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) enum Request {
    Registered {
        leaf: String,
        view: View,
        expected: String,
    },
    ObsFolder {
        id: cleanup::FileIdentity,
        expected: String,
    },
    /// A program Windows does not list, in Program Files.
    Folder {
        id: cleanup::FileIdentity,
        expected: String,
    },
    MachineMsi { leaf: String, view: View, expected: String },
    Adobe { leaf: String, view: View, expected: String },
}

impl Request {
    pub(super) fn matches_queue_app(&self, app: &str) -> bool {
        match self {
            Self::Registered { leaf: name, view, expected }
            | Self::MachineMsi { leaf: name, view, expected }
            | Self::Adobe { leaf: name, view, expected } => {
                let identity = Identity::Desktop {
                    scope: Scope::Machine, view: *view, key: format!("{}\\{name}", inventory::UNINSTALL),
                };
                app == expected && app.rsplit_once(':').is_some_and(|(id, _)| id == identity.id())
            }
            Self::ObsFolder { expected, .. } => app.starts_with("obs-folder:") && app == expected,
            Self::Folder { expected, .. } => app.starts_with("folder:") && app == expected,
        }
    }
}

enum Target {
    Signed(&'static str),
    BlanccoMsi(String),
    Nvidia { dll: PathBuf, package: String },
    Database(PathBuf),
    Python(&'static str),
    Rustup,
}

struct Recipe {
    exe: PathBuf,
    args: Vec<OsString>,
    target: Target,
    elevated: bool,
}

fn leaf(key: &str) -> Option<&str> {
    key.strip_prefix(inventory::UNINSTALL)?
        .strip_prefix('\\')
        .filter(|leaf| !leaf.is_empty() && !leaf.contains(['\\', '/', '\0']))
}

fn recipe(record: &Record) -> Option<Recipe> {
    let Identity::Desktop { scope, view, key } = &record.identity else {
        return None;
    };
    if record.protected || record.display.component || record.msi.is_some() {
        return None;
    }
    let leaf = leaf(key)?;
    let (exe, args) = inventory::parse_registered_command(record.command.as_deref()?)?;
    let (target, elevated) = if *scope == Scope::Machine {
        machine_target(record, *view, leaf, &exe, &args)?
    } else if leaf.eq_ignore_ascii_case("Rustup")
        && record.name == "Rustup: the Rust toolchain installer"
        && inventory::same_path(
            &exe,
            &known_folder(&FOLDERID_Profile)?.join(r".cargo\bin\rustup.exe"),
        )
        && args == ["self", "uninstall"]
    {
        (Target::Rustup, false)
    } else {
        (
            Target::Python(python_family(record, leaf, &exe, &args)?),
            false,
        )
    };
    let available = match std::fs::symlink_metadata(&exe) {
        Ok(item) => item.is_file(),
        Err(error) => elevated && error.kind() == ErrorKind::PermissionDenied,
    };
    available.then_some(Recipe {
        exe,
        args,
        target,
        elevated,
    })
}

pub(super) fn rustup_toolchains(record: &Record) -> Option<PathBuf> {
    let Identity::Desktop { key, .. } = &record.identity else {
        return None;
    };
    if !leaf(key)?.eq_ignore_ascii_case("Rustup")
        || !matches!(recipe(record)?.target, Target::Rustup)
    {
        return None;
    }
    let home = match std::env::var_os("RUSTUP_HOME") {
        Some(path) if !path.is_empty() => PathBuf::from(path),
        _ => known_folder(&FOLDERID_Profile)?.join(".rustup"),
    };
    let folder = home.join("toolchains");
    let installed = std::fs::read_dir(inventory::plain_path(&folder).ok()?)
        .ok()?
        .flatten()
        .any(|entry| {
            inventory::plain_path(&folder.join(entry.file_name()).join(r"bin\rustc.exe"))
                .is_ok_and(|path| path.is_file())
        });
    installed.then_some(folder)
}

fn machine_target(
    record: &Record,
    view: View,
    leaf: &str,
    exe: &Path,
    args: &[OsString],
) -> Option<(Target, bool)> {
    if let Some((dll, package)) = nvidia_target(record, leaf, exe, args) {
        return Some((Target::Nvidia { dll, package }, true));
    }
    if let Some(database) = database_target(view, leaf, exe, args) {
        return Some((Target::Database(database), true));
    }
    let program_data = known_folder(&FOLDERID_ProgramData)?;
    if record.publisher.eq_ignore_ascii_case("Intel Corporation") && args == ["-uninstall"] {
        let filename = match record.name.as_str() {
            "Intel(R) Management Engine Components" => "SetupME.exe",
            "Intel(R) Serial IO" => "SetupSerialIO.exe",
            _ => return None,
        };
        let guid = inventory::product_code(leaf)?;
        let expected = program_data
            .join(format!("Intel Package Cache {guid}"))
            .join(filename);
        return inventory::same_path(exe, &expected)
            .then_some((Target::Signed("Intel Corporation"), true));
    }
    if leaf.eq_ignore_ascii_case("Microsoft Edge")
        && record
            .publisher
            .eq_ignore_ascii_case("Microsoft Corporation")
        && (args
            == [
                "--uninstall",
                "--msedge",
                "--channel=stable",
                "--system-level",
            ]
            || args
                == [
                    "--uninstall",
                    "--msedge",
                    "--channel=stable",
                    "--system-level",
                    "--verbose-logging",
                ])
        && !record.version.is_empty()
        && record
            .version
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.')
        && [FOLDERID_ProgramFilesX86, FOLDERID_ProgramFiles]
            .iter()
            .filter_map(known_folder)
            .any(|root| {
                let expected = root
                    .join(r"Microsoft\Edge\Application")
                    .join(&record.version)
                    .join(r"Installer\setup.exe");
                inventory::same_path(exe, &expected)
            })
    {
        return Some((Target::Signed("Microsoft Corporation"), true));
    }
    if leaf.eq_ignore_ascii_case("Blancco File Eraser - Enterprise Edition")
        && record.publisher.eq_ignore_ascii_case("Blancco Oy Ltd.")
        && args == ["REMOVE=TRUE", "MODIFY=FALSE"]
        && record
            .icon
            .as_deref()
            .is_some_and(|icon| inventory::same_path(icon, exe))
        && exe.file_name()?.eq_ignore_ascii_case("Blancco_File.exe")
        && let Some(cache) = exe.parent()
        && cache
            .parent()
            .is_some_and(|parent| inventory::same_path(parent, &program_data))
        && inventory::product_code(cache.file_name()?.to_str()?).is_some()
    {
        return Some((Target::BlanccoMsi(blancco_product(record)?), true));
    }
    None
}

pub(super) fn blancco_product(wrapper: &Record) -> Option<String> {
    if !matches!(wrapper.identity, Identity::Desktop { scope: Scope::Machine, .. })
        || !wrapper.name.eq_ignore_ascii_case("Blancco File Eraser - Enterprise Edition")
        || !wrapper.publisher.eq_ignore_ascii_case("Blancco Oy Ltd.") {
        return None;
    }
    use super::msi_metadata::Product;
    let location = wrapper.location.as_deref()?;
    let records = inventory::desktop().ok()?;
    let mut products = records.iter().filter(|candidate| {
        matches!(
            candidate.identity,
            Identity::Desktop {
                scope: Scope::Machine,
                ..
            }
        ) && candidate.name == "Blancco File Eraser"
            && candidate.publisher.eq_ignore_ascii_case(&wrapper.publisher)
            && candidate.version == wrapper.version
            && candidate
                .location
                .as_deref()
                .is_some_and(|path| inventory::same_path(path, location))
            && Product::find(candidate).is_some_and(|product| {
                product.scope() == Scope::Machine && product.agrees_with(candidate)
            })
    });
    let product = products.next()?.msi.clone()?;
    (products.next().is_none() && inventory::msi_contexts(&product).ok()? == [Scope::Machine])
        .then_some(product)
}

fn nvidia_target(
    record: &Record,
    leaf: &str,
    exe: &Path,
    args: &[OsString],
) -> Option<(PathBuf, String)> {
    let (bundle, package) = leaf.split_once('_')?;
    if !bundle.eq_ignore_ascii_case(NVIDIA_BUNDLE)
        || !record.publisher.eq_ignore_ascii_case("NVIDIA Corporation")
        || package.is_empty()
        || package.len() > 96
        || !package
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        || !inventory::same_path(
            exe,
            &process::system32("")
                .parent()?
                .join(r"SysWOW64\rundll32.exe"),
        )
    {
        return None;
    }
    let [export, registered_package] = args else {
        return None;
    };
    let dll = known_folder(&FOLDERID_ProgramFiles)?
        .join(r"NVIDIA Corporation\Installer2\InstallerCore\NVI2.DLL");
    let registered_dll = export.to_str()?.strip_suffix(",UninstallPackage")?;
    (inventory::same_path(Path::new(registered_dll), &dll)
        && registered_package.eq_ignore_ascii_case(package))
    .then(|| (dll, registered_package.to_string_lossy().into_owned()))
}

fn database_target(view: View, leaf: &str, exe: &Path, args: &[OsString]) -> Option<PathBuf> {
    let guid = inventory::product_code(leaf.strip_suffix(".sdb")?)?;
    let [operation, registered] = args else {
        return None;
    };
    if !operation.eq_ignore_ascii_case("-u")
        || !inventory::same_path(exe, &process::system32("sdbinst.exe"))
    {
        return None;
    }
    let path = process::system32("")
        .parent()?
        .join(r"AppPatch\CustomSDB")
        .join(leaf);
    let installed = Scope::Machine
        .key()
        .open_subkey_with_flags(
            format!(
                r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\InstalledSDB\{guid}"
            ),
            winreg::enums::KEY_READ | view.flag(),
        )
        .ok()?;
    let database = installed.get_value::<String, _>("DatabasePath").ok()?;
    (inventory::same_path(Path::new(registered), &path)
        && inventory::same_path(Path::new(&database), &path))
    .then_some(path)
}

fn python_family(
    record: &Record,
    leaf: &str,
    exe: &Path,
    args: &[OsString],
) -> Option<&'static str> {
    let runtime = leaf.strip_prefix("pymanager-")?;
    let local = known_folder(&FOLDERID_LocalAppData)?;
    if !record
        .publisher
        .eq_ignore_ascii_case("Python Software Foundation")
        || !runtime.starts_with("pythoncore-")
        || runtime.len() > 96
        || !runtime
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'))
        || args != ["uninstall", "--yes", "--by-id", runtime]
        || !record.location.as_ref().is_some_and(|location| {
            inventory::same_path(location, &local.join("Python").join(runtime))
        })
    {
        return None;
    }
    PYTHON_FAMILIES.iter().copied().find(|family| {
        inventory::same_path(
            exe,
            &local
                .join(r"Microsoft\WindowsApps")
                .join(family)
                .join("pymanager.exe"),
        )
    })
}

pub(super) fn supported(record: &Record) -> bool {
    recipe(record).is_some()
}

pub(super) fn compatibility_file(record: &Record) -> Option<PathBuf> {
    if !matches!(&record.identity, Identity::Desktop { key, .. } if key.ends_with(".sdb")) {
        return None;
    }
    let Target::Database(path) = recipe(record)?.target else {
        return None;
    };
    inventory::plain_path(&path).ok()?.is_file().then_some(path)
}

pub(super) async fn run(record: Record, queue: Option<&mut super::queue_approval::Approval>) -> Result<i32, String> {
    let plan =
        recipe(&record).ok_or("The registered uninstaller changed. Refresh Installed Apps.")?;
    if !plan.elevated {
        return super::background(move || plan.run(None)).await;
    }
    let Identity::Desktop {
        scope: Scope::Machine,
        view,
        key,
    } = &record.identity
    else {
        return Err("This uninstaller is not registered for all users.".into());
    };
    dispatch(Request::Registered {
        leaf: leaf(key).ok_or("Invalid uninstall registration.")?.into(),
        view: *view,
        expected: revision(&record),
    }, queue)
    .await
}

pub(super) async fn remove_obs_folder(
    id: cleanup::FileIdentity,
    expected: String,
    queue: Option<&mut super::queue_approval::Approval>,
) -> Result<i32, String> {
    if queue.is_some() {
        let (file, installation) = (id.clone(), expected.clone());
        if super::background(move || super::obs::try_recycle(file, &installation)).await? {
            return Ok(0);
        }
    }
    dispatch(Request::ObsFolder { id, expected }, queue).await
}

pub(super) async fn remove_folder(
    id: cleanup::FileIdentity, expected: String, queue: Option<&mut super::queue_approval::Approval>,
) -> Result<i32, String> {
    if queue.is_some() {
        let (file, installation) = (id.clone(), expected.clone());
        if super::background(move || super::unlisted::try_recycle(&file, &installation)).await? {
            return Ok(0);
        }
    }
    dispatch(Request::Folder { id, expected }, queue).await
}

async fn dispatch(request: Request, queue: Option<&mut super::queue_approval::Approval>) -> Result<i32, String> {
    if let Some(queue) = queue { queue.vendor(request).await } else { ask(request).await }
}

async fn ask(request: Request) -> Result<i32, String> {
    match Session::start(&HELPER).await {
        Ok(mut helper) => helper
            .ask::<_, Result<i32, String>>(&request)
            .await
            .map_err(|error| format!("The vendor uninstaller helper stopped: {error}"))?,
        Err(error) if error == elevated_pipe::DECLINED => Ok(process::ERROR_CANCELLED),
        Err(error) => Err(error),
    }
}

impl Recipe {
    fn run(self, caller: Option<u32>) -> Result<i32, String> {
        let exe = if matches!(self.target, Target::BlanccoMsi(_)) {
            process::system32("msiexec.exe")
        } else {
            self.exe.clone()
        };
        let mut command = Command::new(exe);
        command
            .stdin(Stdio::null())
            .current_dir(process::system32(""));
        if caller.is_some() {
            let system = process::system32("");
            let search_path =
                std::env::join_paths([system.as_path(), system.parent().unwrap_or(&system)])
                    .map_err(|error| error.to_string())?;
            command.env("PATH", search_path);
        }
        let pinned = match &self.target {
            Target::BlanccoMsi(product) => {
                // The public wrapper targets this exact installed MSI. Use
                // Windows Installer directly so its writable cache stays unelevated.
                let pinned = vendor_trust::pin_signed(&self.exe, "Blancco Technology Group IP Oy")?;
                if inventory::msi_contexts(product)? != [Scope::Machine] {
                    return Err("The Blancco Windows Installer registration changed.".into());
                }
                command.args(["/x", product, "/norestart"]);
                Some(pinned)
            }
            Target::Signed(publisher) => {
                let pinned = vendor_trust::pin_signed(&self.exe, publisher)?;
                if let Some(pid) = caller {
                    vendor_trust::verify_protected_folder(&self.exe, pid)?;
                }
                command.args(&self.args);
                Some(pinned)
            }
            Target::Nvidia { dll, package } => {
                let pinned = vendor_trust::pin_signed(dll, "NVIDIA Corporation")?;
                vendor_trust::verify_protected_folder(
                    dll,
                    caller.ok_or("NVIDIA removal needs administrator approval.")?,
                )?;
                // RunDll32's legacy parser requires the quote to end before the comma.
                command.raw_arg(format!(r#""{}",UninstallPackage {package}"#, dll.display()));
                Some(pinned)
            }
            Target::Database(path) => {
                if !inventory::plain_path(path).is_ok_and(|path| path.is_file()) {
                    return Err(
                        "Windows could not verify the registered compatibility database file."
                            .into(),
                    );
                }
                command.args(&self.args);
                None
            }
            Target::Python(family) => {
                let alias = vendor_trust::pin_python_alias(&self.exe, family)?;
                command
                    .args(&self.args)
                    .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
                Some(alias)
            }
            Target::Rustup => {
                let pinned =
                    cleanup::hold_uninstaller(&self.exe, &cleanup::file_identity(&self.exe)?)?;
                // This per-user CLI receives confirmation from MYLE.
                command
                    .args(["self", "uninstall", "--yes"])
                    .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
                Some(pinned)
            }
        };
        let mut child = command.spawn().map_err(|error| {
            if error.raw_os_error() == Some(process::ERROR_ELEVATION_REQUIRED) {
                "The vendor rejected the launch from the current user.".into()
            } else {
                error.to_string()
            }
        })?;
        drop(pinned);
        child
            .wait()
            .map(|status| status.code().unwrap_or(-1))
            .map_err(|error| error.to_string())
    }
}

pub(super) fn queued_desktop(record: &Record) -> Option<Request> {
    let Identity::Desktop { scope: Scope::Machine, key, view } = &record.identity else { return None };
    let leaf = leaf(key)?.to_owned();
    let expected = revision(record);
    if record.msi.is_some() {
        return Some(Request::MachineMsi { leaf, view: *view, expected });
    }
    adobe_recipe(record)?;
    Some(Request::Adobe { leaf, view: *view, expected })
}

fn adobe_recipe(record: &Record) -> Option<Recipe> {
    let (exe, args) = inventory::parse_registered_command(record.command.as_deref()?)?;
    let resolved = inventory::plain_path(&exe).ok()?;
    let desktop = super::launchers::adobe_desktop_command(record, &resolved, &args);
    if !(desktop || super::launchers::adobe_command(record, &resolved, &args)) || record.protected || record.display.component {
        return None;
    }
    // The only elevated Adobe recipe is the registered HDBox product removal.
    // The allowed switches cannot carry a path or another command.
    args.iter().all(|arg| arg.to_str().is_some_and(|arg| {
        let Some((_, value)) = arg.split_once('=') else { return false };
        value.len() <= 256 && value.chars().all(|c| c.is_alphanumeric() || " ._()-{}+".contains(c))
    })).then_some(Recipe { exe: resolved, args, target: Target::Signed("Adobe Inc."), elevated: true })
}

fn registered(name: &str, view: View, expected: &str) -> Result<Record, String> {
    let key = format!("{}\\{}", inventory::UNINSTALL, name);
    if leaf(&key).is_none() {
        return Err("Invalid vendor uninstall registration.".into());
    }
    let mut prefix = String::new();
    for part in key.split('\\') {
        if !prefix.is_empty() {
            prefix.push('\\');
        }
        prefix.push_str(part);
        if removal::is_registry_link(Scope::Machine, view, &prefix)? {
            return Err("The uninstall registration contains a Registry link.".into());
        }
    }
    let identity = Identity::Desktop {
        scope: Scope::Machine,
        view,
        key,
    };
    let record =
        inventory::read_desktop(&identity)?.ok_or("The vendor uninstall registration changed.")?;
    if revision(&record) != expected || record.protected || record.display.component {
        return Err("The vendor uninstall registration changed.".into());
    }
    Ok(record)
}

pub(super) fn handle(request: Request, caller: u32) -> Result<i32, String> {
    match request {
        Request::ObsFolder { id, expected } => super::obs::recycle(id, &expected),
        Request::Folder { id, expected } => super::unlisted::recycle(&id, &expected),
        Request::Registered { leaf, view, expected } =>
            recipe(&registered(&leaf, view, &expected)?).filter(|recipe| recipe.elevated)
                .ok_or("The registration does not match a supported vendor uninstaller.")?.run(Some(caller)),
        Request::Adobe { leaf, view, expected } => {
            let record = registered(&leaf, view, &expected)?;
            super::check_adobe_dependencies(&record)?;
            adobe_recipe(&record).ok_or("The Adobe registration does not match a supported product removal.")?.run(Some(caller))
        }
        Request::MachineMsi { leaf, view, expected } => {
            let record = registered(&leaf, view, &expected)?;
            let product = record.msi.as_deref().and_then(inventory::product_code)
                .ok_or("This is not a verified Windows Installer product.")?;
            if inventory::msi_contexts(&product)? != [Scope::Machine] {
                return Err("The Windows Installer context changed. Refresh Installed Apps.".into());
            }
            let system = process::system32("");
            Command::new(process::system32("msiexec.exe"))
                .current_dir(&system).env("PATH", &system).stdin(Stdio::null())
                .args(["/x", &product, "/norestart"]).status()
                .map(|status| status.code().unwrap_or(-1)).map_err(|error| error.to_string())
        }
    }
}

pub(crate) fn run_helper() -> Option<i32> {
    let args = elevated_pipe::helper_args(&HELPER)?;
    let result = elevated_pipe::parse_serve_args(&HELPER, &args).and_then(|(pipe, caller)| {
        elevated_pipe::serve(
            &HELPER,
            &pipe,
            caller,
            |request| match request {
                Request::MachineMsi { .. } | Request::Adobe { .. } => Err("This uninstaller requires a confirmed queue.".into()),
                _ => handle(request, caller),
            },
            || Err("Invalid vendor uninstall request.".to_owned()),
        )
    });
    Some(if result.is_ok() { 0 } else { 2 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nvidia_uses_only_the_registered_package_and_fixed_export() {
        let record = Record {
            identity: Identity::Desktop {
                scope: Scope::Machine,
                view: View::Registry64,
                key: format!("{}\\{NVIDIA_BUNDLE}_Display.NvApp", inventory::UNINSTALL),
            },
            name: "NVIDIA App".into(),
            publisher: "NVIDIA Corporation".into(),
            version: "1".into(),
            location: None,
            icon: None,
            command: None,
            msi: None,
            winget: None,
            protected: false,
            display: Default::default(),
        };
        let exe = process::system32("")
            .parent()
            .unwrap()
            .join(r"SysWOW64\rundll32.exe");
        let dll = known_folder(&FOLDERID_ProgramFiles)
            .unwrap()
            .join(r"NVIDIA Corporation\Installer2\InstallerCore\NVI2.DLL");
        let leaf = format!("{NVIDIA_BUNDLE}_Display.NvApp");
        let export = format!("{},UninstallPackage", dll.display());
        let args = [OsString::from(&export), OsString::from("Display.NvApp")];
        assert_eq!(
            nvidia_target(&record, &leaf, &exe, &args),
            Some((dll, "Display.NvApp".into()))
        );
        assert!(
            nvidia_target(
                &record,
                &leaf,
                &exe,
                &[export.into(), "Display.Driver".into()]
            )
            .is_none()
        );
        assert!(
            nvidia_target(
                &record,
                &leaf,
                &exe,
                &[
                    r"C:\other.dll,UninstallPackage".into(),
                    "Display.NvApp".into()
                ]
            )
            .is_none()
        );
        assert!(nvidia_target(&record, &leaf, &process::system32("rundll32.exe"), &args).is_none());
    }

    #[tokio::test]
    #[ignore = "verifies native plans, aliases and signatures on this PC without launching uninstallers"]
    async fn local_vendor_uninstallers_resolve_inside_myle() {
        let records = inventory::desktop().unwrap();
        let nvidia: Vec<_> = records
            .iter()
            .filter(|record| {
                matches!(
                    recipe(record),
                    Some(Recipe {
                        target: Target::Nvidia { .. },
                        ..
                    })
                )
            })
            .collect();
        assert!(nvidia.len() >= 6);
        if let Target::Nvidia { dll, .. } = recipe(nvidia[0]).unwrap().target {
            let _pinned = vendor_trust::pin_signed(&dll, "NVIDIA Corporation").unwrap();
            vendor_trust::verify_protected_folder(&dll, std::process::id()).unwrap();
        }
        for record in nvidia {
            assert!(super::super::row(record).can_uninstall);
            assert!(matches!(
                super::super::launch_plan(record).await.unwrap(),
                Some(super::super::Launch::Vendor(_))
            ));
        }
        let mut verified = Vec::new();
        for name in [
            "Python 3.14.7",
            "Rustup: the Rust toolchain installer",
            "Intel(R) Management Engine Components",
            "Intel(R) Serial IO",
            "Blancco File Eraser - Enterprise Edition",
            "Microsoft Edge",
            "Microsoft Windows Application Compatibility Fix Database",
        ] {
            let record = records
                .iter()
                .find(|r| r.name == name && !r.protected && r.msi.is_none())
                .expect(name);
            let plan = recipe(record).unwrap_or_else(|| panic!("No vendor uninstaller for {name}"));
            assert!(super::super::row(record).can_uninstall, "{name}");
            assert!(
                matches!(
                    super::super::launch_plan(record).await.unwrap(),
                    Some(super::super::Launch::Vendor(_))
                ),
                "{name}"
            );
            match plan.target {
                Target::Python(family) => {
                    vendor_trust::pin_python_alias(&plan.exe, family).unwrap();
                }
                Target::Signed(publisher) if plan.exe.is_file() => {
                    vendor_trust::pin_signed(&plan.exe, publisher).unwrap();
                }
                Target::BlanccoMsi(product) => {
                    assert_eq!(product, "{498D5FDC-5B04-4A0B-99BD-444129C9406B}");
                    vendor_trust::pin_signed(&plan.exe, "Blancco Technology Group IP Oy").unwrap();
                }
                _ => {}
            }
            verified.push(name);
        }
        eprintln!(
            "Verified in-app plans for six NVIDIA packages and {}",
            verified.join(", ")
        );
    }
}
