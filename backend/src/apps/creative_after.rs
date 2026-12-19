//! The ordered hand-over a Creative Suite package can ask for after its setup:
//! replace some of the installed app's files, start a helper and wait for its
//! console to close, and import the registry keys it leaves behind — each step
//! in the order the catalog lists them.
//!
//! Every step is an entry of a package compiled into the binary, so the page
//! still sends only an id: nothing here comes from the webview.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use super::process::{
    ERROR_CANCELLED, ERROR_ELEVATION_REQUIRED, encode_command, hidden, powershell_str, ps_quote,
    run_elevated, start_elevated,
};

/// A console of the program's own: the user watches what it does.
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

/// `text` as a NUL-terminated UTF-16 string for a Windows call.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// The app whose files `files` replace: its folder is what its own uninstall
/// entry records.
const FILES_APP: &str = "FL Studio 2026";

/// `afterInstall` in the catalog, e.g.:
/// `[{ "files": [...] }, { "run": "Thomas/Thomas.exe", "waitForExit": true },
///  { "reg": ["Thomas/ILRegKey.reg"] }]`.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Step {
    /// A program in the unpacked package, relative to it.
    #[serde(default)]
    run: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    /// A text file in the package whose words each become an argument: the
    /// helper reads the key one word at a time, not as a quoted string.
    #[serde(default)]
    args_from: Option<String>,
    /// Wait for it to finish, as the installer was waited for.
    #[serde(default)]
    wait_for_exit: bool,
    /// Wait for this process to close before the next step: one started above,
    /// ended by the user closing its window.
    #[serde(default)]
    wait_for_process: Option<String>,
    /// Files that replace the installed app's own, after that wait.
    #[serde(default)]
    files: Vec<Replace>,
    /// `.reg` files in the package, imported when the steps are done.
    #[serde(default)]
    reg: Vec<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Replace {
    /// The file in the package.
    from: String,
    /// The installed file it replaces, in `FILES_APP`'s folder.
    to: String,
}

/// Runs the steps in order against the unpacked package in `work`, and says
/// what each one did. `tell` reports progress as each step begins.
///
/// Each step runs in order, and within a step in this order: start a helper,
/// wait for the one a previous step started to close, replace files, import
/// registry keys. A `waitForProcess` step waits on the program a step before it
/// started — given two minutes to appear, then waited on until it closes — so a
/// `.reg` the helper writes on close is in place before the import. The files
/// are read from the unpacked package and written into the installed app's own
/// folder.
pub(super) fn run_after_install(
    steps: &[Step],
    work: &Path,
    tell: impl Fn(&str),
) -> Result<String, String> {
    let mut done = Vec::new();
    let mut started: Option<String> = None;
    for step in steps {
        // Start a helper the later steps wait on.
        if let Some(name) = &step.run {
            let program = std::fs::canonicalize(work.join(name))
                .map_err(|error| format!("{} is not in the package: {error}", work.join(name).display()))?;
            let mut args = step.args.clone();
            if let Some(file) = &step.args_from {
                args.extend(read_args(&work.join(file))?);
            }
            if step.wait_for_exit {
                tell(&format!("Running {name} — close its window when you are done."));
                let code = wait_for_exit(&program, &args)?;
                done.push(format!("{name} finished ({code})"));
            } else {
                tell(&format!("Starting {name}…"));
                start_detached(&program, &args)?;
                done.push(format!("{name} started"));
            }
            started = Some(program.file_name().unwrap_or_default().to_string_lossy().into_owned());
        }
        // Wait for that helper's window to close before going on.
        if let Some(name) = &step.wait_for_process {
            let ours = started.as_deref().is_some_and(|started| started.eq_ignore_ascii_case(name));
            if !ours {
                return Err(format!(
                    "{name} was not started by the package, so this step cannot wait on it: the steps run in order, and a wait follows the step that starts the program."
                ));
            }
            tell(&format!("Waiting for {name} to finish. Close it when you are done."));
            wait_for_process(name, Duration::from_secs(120), true)?;
        }
        // Replace the installed app's files with the package's own. The install
        // folder is under Program Files, so a direct copy only works when MYLE
        // is elevated; the ones Windows refuses are copied together through a
        // single administrator prompt rather than failing.
        if !step.files.is_empty() {
            let folder = install_folder(FILES_APP)?;
            let mut need_admin: Vec<(PathBuf, PathBuf)> = Vec::new();
            for file in &step.files {
                let (source, target) = (work.join(&file.from), folder.join(&file.to));
                tell(&format!("Replacing {}…", file.to));
                match replace(&source, &target) {
                    Ok(()) => {}
                    Err(CopyError::Denied) => need_admin.push((source, target)),
                    Err(CopyError::Other(error)) => return Err(error),
                }
            }
            if !need_admin.is_empty() {
                tell("Replacing files that need administrator rights…");
                replace_elevated(&need_admin)?;
            }
            done.push(format!("{} files replaced", step.files.len()));
        }
        // Import the registry keys — a helper above may have only just written
        // one (on its way out), so give it time to appear before reading it.
        for name in &step.reg {
            let file = work.join(name);
            if !wait_for_file(&file, Duration::from_secs(120)) {
                return Err(format!(
                    "{name} was not created, so it was not imported: the helper did not leave it where it was expected."
                ));
            }
            tell(&format!("Adding {name} to the registry…"));
            import_registry(&file)?;
            done.push(format!("{name} added to the registry"));
        }
    }
    if done.is_empty() {
        return Err("The package lists no steps to run.".into());
    }
    Ok(done.join(" · "))
}

/// Waits up to `grace` for `path` to appear, returning whether it did: a helper
/// that has just closed may finish writing its generated file (an `.reg`) a
/// moment after it exits.
fn wait_for_file(path: &Path, grace: Duration) -> bool {
    let deadline = Instant::now() + grace;
    loop {
        if path.is_file() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Every word of `file`.
fn read_args(file: &Path) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(file).map_err(|error| format!("{}: {error}", file.display()))?;
    Ok(text.split_whitespace().map(str::to_owned).collect())
}

/// Runs `program` in a console of its own and waits for it. A setup that
/// Windows will not let start without administrator rights is offered its
/// prompt, as Download & Setup does for the installer itself.
fn wait_for_exit(program: &Path, args: &[String]) -> Result<i32, String> {
    use std::os::windows::process::CommandExt;
    let spawn = std::process::Command::new(program)
        .args(args)
        .current_dir(program.parent().unwrap_or(program))
        .creation_flags(CREATE_NEW_CONSOLE)
        .stdin(Stdio::null())
        .spawn();
    let code = match spawn {
        Ok(mut child) => child
            .wait()
            .map_err(|error| format!("Could not run {}: {error}", program.display()))?
            .code()
            .unwrap_or(-1),
        // A manifest that demands admin, from a MYLE that is not elevated: the
        // spawn itself is refused (not a program that starts and exits with 740),
        // so it is run through a prompt below, like the installer.
        Err(error) if error.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED) => ERROR_ELEVATION_REQUIRED,
        Err(error) => return Err(format!("Could not run {}: {error}", program.display())),
    };
    // ERROR_ELEVATION_REQUIRED: a manifest that asks for administrator rights.
    if code == ERROR_ELEVATION_REQUIRED {
        let elevated = tauri::async_runtime::block_on(run_elevated(&program.to_string_lossy(), args, false))?;
        if elevated == ERROR_CANCELLED {
            return Err("Administrator approval was declined, so the helper did not run.".into());
        }
        return Ok(elevated);
    }
    Ok(code)
}

/// Starts `program` in a console of its own, without waiting: the user sees
/// it, and closes it when it has done what it has to. It runs from its own
/// folder, so a helper that reads a file beside it (its `main.c`) and writes
/// one there (its `.reg`) finds and leaves them where the later steps look. One
/// that needs administrator rights is started through a single prompt — still
/// without waiting, so the step that waits for its window can do its job.
fn start_detached(program: &Path, args: &[String]) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let dir = program.parent().unwrap_or(program);
    match std::process::Command::new(program)
        .args(args)
        .current_dir(dir)
        .creation_flags(CREATE_NEW_CONSOLE)
        .stdin(Stdio::null())
        .spawn()
    {
        Ok(_) => Ok(()),
        Err(error) if error.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED) => {
            let started = tauri::async_runtime::block_on(start_elevated(&program.to_string_lossy(), args))?;
            if started == ERROR_CANCELLED {
                return Err("Administrator approval was declined, so the helper did not run.".into());
            }
            Ok(())
        }
        Err(error) => Err(format!("Could not start {}: {error}", program.display())),
    }
}

/// Waits for a process of that name to start (`grace` at most: a helper that
/// never appears is not waited for), then to end: the helper in its window.
/// With `must`, a helper that never appeared is an error: what it had to write
/// was not written.
fn wait_for_process(name: &str, grace: Duration, must: bool) -> Result<(), String> {
    let deadline = Instant::now() + grace + Duration::from_secs(900);
    let seen = Instant::now();
    let mut started = false;
    loop {
        if process_running(name) {
            started = true;
        } else if started {
            return Ok(());
        } else if seen.elapsed() > grace {
            return if must {
                Err(format!(
                    "{name} did not appear, so it has nothing ready: its registry key is not applied and the files are left as they are."
                ))
            } else {
                Ok(())
            };
        }
        if Instant::now() > deadline {
            return Err(format!("{name} was still running after fifteen minutes."));
        }
        std::thread::sleep(Duration::from_millis(400));
    }
}

fn process_running(name: &str) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    // SAFETY: the snapshot is closed below; `entry` is a live local the API fills.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut found = false;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more {
            let end = entry.szExeFile.iter().position(|&unit| unit == 0).unwrap_or(entry.szExeFile.len());
            if String::from_utf16_lossy(&entry.szExeFile[..end]).eq_ignore_ascii_case(name) {
                found = true;
                break;
            }
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
        found
    }
}

/// The folder `app` was installed in, from its own uninstall entry: Its
/// `InstallLocation` or `Install_Dir`, or else the folder `UninstallString`
/// and `DisplayIcon` point into (Image-Line's records neither path value).
fn install_folder(app: &str) -> Result<PathBuf, String> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
    const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    let hives = [KEY_WOW64_64KEY, KEY_WOW64_32KEY];
    for view in hives {
        let Ok(root) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(UNINSTALL, KEY_READ | view) else {
            continue;
        };
        for name in crate::registry_read::readable_keys(&root) {
            let Ok(entry) = root.open_subkey_with_flags(&name, KEY_READ | view) else {
                continue;
            };
            let shown = entry.get_value::<String, _>("DisplayName").unwrap_or_default();
            if !shown.to_ascii_lowercase().starts_with(&app.to_ascii_lowercase()) {
                continue;
            }
            if let Some(dir) = ["InstallLocation", "Install_Dir"]
                .into_iter()
                .find_map(|value| entry.get_value::<String, _>(value).ok())
                .and_then(|dir| usable_folder(&dir))
            {
                return Ok(dir);
            }
            for value in ["UninstallString", "DisplayIcon"] {
                if let Ok(line) = entry.get_value::<String, _>(value)
                    && let Some(dir) = line.split('"').nth(1).or_else(|| line.split(',').next())
                    && let Some(parent) = Path::new(dir.trim()).parent()
                    && let Some(dir) = usable_folder(&parent.to_string_lossy())
                {
                    return Ok(dir);
                }
            }
            return Err(format!("{shown} does not say where it is installed."));
        }
    }
    Err(format!("{app} is not installed: its uninstall entry is missing."))
}

fn usable_folder(text: &str) -> Option<PathBuf> {
    let dir = PathBuf::from(text.trim().trim_matches('"'));
    dir.is_dir().then_some(dir)
}

/// Why a copy did not happen: Windows refused it for want of rights (so it is
/// worth retrying with an administrator prompt), or something else went wrong.
enum CopyError {
    Denied,
    Other(String),
}

/// Copies `source` over `target` after closing what holds it, and checks the
/// copy. A refusal for want of rights is reported as `Denied` at once — no
/// retry helps — so the caller can copy it with an administrator prompt.
fn replace(source: &Path, target: &Path) -> Result<(), CopyError> {
    if !source.is_file() {
        return Err(CopyError::Other(format!("{} is not in the package.", source.display())));
    }
    let _ = close_holders(target);
    for attempt in 0..20 {
        match copy_checked(source, target) {
            Ok(()) => return Ok(()),
            Err(CopyError::Denied) => return Err(CopyError::Denied),
            // A program that let the file go a moment ago may still write it.
            Err(_) if attempt < 18 => std::thread::sleep(Duration::from_millis(250)),
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn copy_checked(source: &Path, target: &Path) -> Result<(), CopyError> {
    let bytes = std::fs::read(source)
        .map_err(|error| CopyError::Other(format!("{}: {error}", source.display())))?;
    let expected = Sha256::digest(&bytes);
    if let Err(error) = std::fs::write(target, &bytes) {
        return Err(if error.kind() == std::io::ErrorKind::PermissionDenied {
            CopyError::Denied
        } else {
            CopyError::Other(format!("{}: {error}", target.display()))
        });
    }
    let written = std::fs::read(target)
        .map_err(|error| CopyError::Other(format!("{}: {error}", target.display())))?;
    if Sha256::digest(&written) != expected {
        return Err(CopyError::Other(format!("{} was not written as copied.", target.display())));
    }
    Ok(())
}

/// Copies every `(source, target)` pair with administrator rights, through one
/// UAC prompt: used for the files Windows refused to let MYLE copy itself. Both
/// paths of each pair are fixed by the package and the install folder — no text
/// from the webview reaches this script.
fn replace_elevated(pairs: &[(PathBuf, PathBuf)]) -> Result<(), String> {
    let mut script = String::from("$ErrorActionPreference = 'Stop'; try {");
    for (source, target) in pairs {
        script.push_str(&format!(
            " Copy-Item -LiteralPath {} -Destination {} -Force;",
            ps_quote(&source.to_string_lossy()),
            ps_quote(&target.to_string_lossy()),
        ));
    }
    script.push_str(" exit 0 } catch { exit 1 }");
    let args: Vec<String> = ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand"]
        .into_iter()
        .map(String::from)
        .chain([encode_command(&script)])
        .collect();
    let code = tauri::async_runtime::block_on(run_elevated(&powershell_str(), &args, true))?;
    match code {
        0 => Ok(()),
        ERROR_CANCELLED => Err("Administrator approval was declined, so the files were not replaced.".into()),
        other => Err(format!("The files could not be replaced with administrator rights (exit {other}).")),
    }
}

/// Ends every program Windows reports as holding `target` open (Restart
/// Manager), so the file can be written.
fn close_holders(target: &Path) -> Result<(), String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::RestartManager::{
        RmEndSession, RmGetList, RmRegisterResources, RmStartSession, RM_PROCESS_INFO,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
    const SESSION_KEY: usize = 32;
    let wide = wide(&target.to_string_lossy());
    let mut key = [0u16; SESSION_KEY + 1];
    let mut session = 0u32;
    // SAFETY: every buffer is live for the calls; the session is ended below.
    unsafe {
        if RmStartSession(&mut session, 0, key.as_mut_ptr()) != 0 {
            return Ok(());
        }
        let files = [wide.as_ptr()];
        let founded = RmRegisterResources(session, 1, files.as_ptr(), 0, std::ptr::null(), 0, std::ptr::null());
        let mut needed = 0u32;
        let mut count = 0u32;
        let mut reason = 0u32;
        let probe = RmGetList(session, &mut needed, &mut count, std::ptr::null_mut(), &mut reason);
        let mut processes = vec![RM_PROCESS_INFO::default(); usize::try_from(needed).unwrap_or(0).max(1)];
        let mut count = processes.len() as u32;
        let listed = RmGetList(session, &mut needed, &mut count, processes.as_mut_ptr(), &mut reason);
        RmEndSession(session);
        // 234 is ERROR_MORE_DATA: the first call only says how many there are.
        if founded != 0 || (probe != 0 && probe != 234) || listed != 0 {
            return Ok(());
        }
        for process in processes.into_iter().take(count as usize) {
            if process.Process.dwProcessId == std::process::id() {
                continue;
            }
            let handle = OpenProcess(PROCESS_TERMINATE, 0, process.Process.dwProcessId);
            if handle.is_null() {
                continue;
            }
            TerminateProcess(handle, 0);
            CloseHandle(handle);
        }
    }
    std::thread::sleep(Duration::from_millis(800));
    Ok(())
}

/// Imports a `.reg` file: first as this user (which covers HKCU), then, if
/// Windows refuses it, through the administrator approval it needs.
fn import_registry(file: &Path) -> Result<(), String> {
    if !file.is_file() {
        return Err(format!("{} is not in the package.", file.display()));
    }
    let mut child = hidden(super::process::system32("reg.exe"));
    let status = tauri::async_runtime::block_on(async {
        child
            .arg("import")
            .arg(file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await
    })
    .map_err(|error| format!("Could not import {}: {error}", file.display()))?;
    let code = status.code().unwrap_or(-1);
    if code == 0 {
        return Ok(());
    }
    let elevated = tauri::async_runtime::block_on(run_elevated(
        &super::process::system32_str("reg.exe"),
        &["import".into(), file.display().to_string()],
        true,
    ))?;
    if elevated != 0 {
        return Err(format!("{} could not be added to the registry (reg exit code {elevated}).", file.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalog_shape_of_the_steps_parses() {
        let json = r#"[
            { "files": [
                { "from": "FLEngine_x64.dll", "to": "FLEngine_x64.dll" },
                { "from": "FL64 (scaled).exe", "to": "FL64 (scaled).exe" },
                { "from": "FL64.exe", "to": "FL64.exe" }
            ] },
            { "run": "Thomas/Thomas.exe", "waitForExit": true },
            { "reg": ["Thomas/ILRegKey.reg"] }
        ]"#;
        let steps: Vec<Step> = serde_json::from_str(json).unwrap();
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[0].files.len(), 3);
        assert_eq!(steps[0].files[1].from, "FL64 (scaled).exe");
        assert_eq!(steps[0].files[2].to, "FL64.exe");
        assert!(steps[0].run.is_none());
        assert_eq!(steps[1].run.as_deref(), Some("Thomas/Thomas.exe"));
        assert!(steps[1].wait_for_exit);
        assert_eq!(steps[2].reg, vec!["Thomas/ILRegKey.reg".to_string()]);
    }

    #[test]
    fn the_helpers_words_are_read_one_word_at_a_time() {
        let dir = crate::test_dirs::temp_dir("after-install-args");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("main.c");
        std::fs::write(&file, "ABC-123\n  987-654  \n").unwrap();
        assert_eq!(read_args(&file).unwrap(), vec!["ABC-123".to_string(), "987-654".to_string()]);
        assert!(read_args(&dir.join("missing.c")).is_err());
    }

    #[test]
    fn a_wide_string_ends_once_with_a_zero() {
        let wide = wide("Ελληνικά");
        assert_eq!(wide.last(), Some(&0));
        assert_eq!(wide.iter().filter(|&&unit| unit == 0).count(), 1);
        assert_eq!(wide.len(), "Ελληνικά".chars().count() + 1);
    }

    #[test]
    fn this_program_is_found_as_a_running_process() {
        let me = std::env::current_exe().unwrap();
        let name = me.file_name().unwrap().to_string_lossy().into_owned();
        assert!(process_running(&name), "{name}");
        assert!(!process_running("myle-no-such-helper.exe"));
    }
}
