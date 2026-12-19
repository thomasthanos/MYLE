// ! Windows plumbing for Software Health: the registry, PowerShell, file ! signatures, the Recycle Bin, and the safety lists.
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};
use crate::apps::process::CREATE_NO_WINDOW;
pub fn root(hive: &str) -> RegKey {
    match hive {
        "HKLM" => RegKey::predef(HKEY_LOCAL_MACHINE),
        _ => RegKey::predef(HKEY_CURRENT_USER),
    }
}
/// Opens `hive\path` for reading, in the 64-bit view.
pub fn open(hive: &str, path: &str) -> Option<RegKey> {
    root(hive)
        .open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY)
        .ok()
}
pub fn subkeys(key: &RegKey) -> Vec<String> {
    crate::registry_read::readable_keys(key).collect()
}
pub fn string(key: &RegKey, name: &str) -> Option<String> {
    key.get_value::<String, _>(name)
        .ok()
        .filter(|s| !s.trim().is_empty())
}
pub fn dword(key: &RegKey, name: &str) -> Option<u32> {
    key.get_value::<u32, _>(name).ok()
}
/// How long one tool or query may take before it is stopped: a hung WMI
/// query otherwise held the scan lock (Software Health "busy") until restart.
const TOOL_TIMEOUT: Duration = Duration::from_secs(120);
/// A command with no window; its stdout as text (empty on failure).
pub fn run(program: &str, args: &[&str]) -> Result<String, String> {
    let mut command = Command::new(program);
    command.args(args);
    run_command(command)
}
fn run_command(mut command: Command) -> Result<String, String> {
    let program = command.get_program().to_string_lossy().into_owned();
    command.creation_flags(CREATE_NO_WINDOW);
    let out = crate::apps::process::output_within(command, TOOL_TIMEOUT).map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let msg = if err.is_empty() {
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        } else {
            err
        };
        Err(if msg.is_empty() {
            format!("{program} failed")
        } else {
            msg
        })
    }
}
/// A PowerShell script's output (UTF-8).
pub fn powershell(script: &str) -> Result<String, String> {
    let full = format!(
        "[Console]::OutputEncoding = [Text.Encoding]::UTF8; $ProgressPreference = 'SilentlyContinue'; {script}"
    );
    let ps = crate::apps::process::powershell();
    let encoded = crate::apps::process::encode_command(&full);
    run(
        &ps.to_string_lossy(),
        &[
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-EncodedCommand",
            &encoded,
        ],
    )
}
/// PowerShell's JSON: an array, or one object, or nothing.
pub fn json_list(text: &str) -> Vec<serde_json::Value> {
    match serde_json::from_str::<serde_json::Value>(text.trim()) {
        Ok(serde_json::Value::Array(list)) => list,
        Ok(serde_json::Value::Null) | Err(_) => Vec::new(),
        Ok(one) => vec![one],
    }
}
#[derive(Clone, Debug, Default)]
pub struct Signature {
    pub signed: bool,
    /// The signer's name (the certificate's CN), if signed.
    pub signer: String,
}
/// Authenticode signatures of `paths` (one PowerShell call for all).
pub fn signatures(paths: &[String]) -> HashMap<String, Signature> {
    let mut out = HashMap::new();
    let existing: Vec<&String> = paths
        .iter()
        .filter(|p| Path::new(p.as_str()).is_file())
        .collect();
    if existing.is_empty() {
        return out;
    }
    let list = std::env::temp_dir().join(format!("myle-sig-{}.txt", std::process::id()));
    if std::fs::write(
        &list,
        existing
            .iter()
            .map(|p| p.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
    )
    .is_err()
    {
        return out;
    }
    let script = format!(
        "Get-Content -LiteralPath {} | ForEach-Object {{ $s = Get-AuthenticodeSignature -LiteralPath $_; [pscustomobject]@{{ p = $_; ok = ($s.Status -eq 'Valid'); who = if ($s.SignerCertificate) {{ $s.SignerCertificate.GetNameInfo('SimpleName', $false) }} else {{ '' }} }} }} | ConvertTo-Json -Compress",
        crate::apps::process::ps_quote(&list.to_string_lossy())
    );
    if let Ok(text) = powershell(&script) {
        for item in json_list(&text) {
            let path = item["p"].as_str().unwrap_or_default().to_string();
            out.insert(
                path.to_lowercase(),
                Signature {
                    signed: item["ok"].as_bool().unwrap_or(false),
                    signer: item["who"].as_str().unwrap_or_default().to_string(),
                },
            );
        }
    }
    let _ = std::fs::remove_file(&list);
    out
}
/// The program a command line starts: `"C:\a b\x.exe" --y` → `C:\a b\x.exe`.
pub fn program_of(command: &str) -> Option<String> {
    let text = expand(command.trim());
    let path = if let Some(rest) = text.strip_prefix('"') {
        rest.split('"').next()?.to_string()
    } else {
        let lower = text.to_lowercase();
        match lower.find(".exe") {
            Some(end) => text[..end + 4].to_string(),
            None => text.split_whitespace().next()?.to_string(),
        }
    };
    Some(path.trim().to_string()).filter(|p| !p.is_empty())
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    Present,
    Missing,
    Unknown,
}
pub fn path_status(path: &Path, directory: bool) -> Presence {
    match std::fs::metadata(path) {
        Ok(meta)
            if if directory {
                meta.is_dir()
            } else {
                meta.is_file()
            } =>
        {
            Presence::Present
        }
        Ok(_) => Presence::Unknown,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Presence::Missing,
        Err(_) => Presence::Unknown,
    }
}
fn program_status_in(command: &str, search: &[PathBuf]) -> Presence {
    let Some(program) = program_of(command) else {
        return Presence::Unknown;
    };
    if program.contains('%') {
        return Presence::Unknown;
    }
    let path = Path::new(&program);
    if path.is_absolute() {
        return path_status(path, false);
    }
    if program.contains(['\\', '/']) {
        return Presence::Unknown;
    }
    let mut unknown = false;
    for dir in search {
        let candidates = if path.extension().is_none() {
            vec![dir.join(&program).with_extension("exe"), dir.join(&program)]
        } else {
            vec![dir.join(&program)]
        };
        for candidate in candidates {
            match path_status(&candidate, false) {
                Presence::Present => return Presence::Present,
                Presence::Unknown => unknown = true,
                Presence::Missing => {}
            }
        }
    }
    if unknown || search.is_empty() {
        Presence::Unknown
    } else {
        Presence::Missing
    }
}
pub fn program_status(command: &str) -> Presence {
    let mut search = Vec::new();
    if let Some(windows) = env_dir("SystemRoot") {
        search.push(windows.join("System32"));
        search.push(windows);
    }
    if let Some(path) = std::env::var_os("PATH") {
        search.extend(std::env::split_paths(&path));
    }
    program_status_in(command, &search)
}
/// `%VAR%` expanded from the environment.
pub fn expand(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                match std::env::var(name) {
                    Ok(value) if !name.is_empty() => out.push_str(&value),
                    _ => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}
/// Lowercase letters and digits only: names compared however written.
pub fn norm(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
/// Windows itself, Microsoft, drivers, hardware vendors and MYLE: never
/// offered for any change.
pub fn protected_name(name: &str) -> bool {
    const NEVER: &[&str] = &[
        "microsoft",
        "windows",
        "msedge",
        "onedrive",
        "xbox",
        "intel",
        "nvidia",
        "amd",
        "realtek",
        "qualcomm",
        "thomasthanos",
        "makeyourlifeeasier",
        "myle",
        "driver",
        "dell",
        "alienware",
        "lenovo",
        "hewlettpackard",
        "asus",
        "synaptics",
        "dolby",
        "waves",
        "conexant",
        "broadcom",
        "mediatek",
        "elan",
        "logitechdrivers",
    ];
    let n = norm(name);
    NEVER.iter().any(|word| n.contains(word))
}
/// A path under the Windows folder (or a driver).
pub fn system_path(path: &str) -> bool {
    let p = path.to_lowercase();
    let windir = std::env::var("SystemRoot")
        .unwrap_or_else(|_| r"C:\Windows".into())
        .to_lowercase();
    p.starts_with(&windir) || p.ends_with(".sys") || p.contains(r"\windowsapps\")
}
pub fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
}
/// Bytes in a folder (stops after `limit` entries; links not followed).
pub fn dir_size(path: &Path, limit: usize) -> u64 {
    let mut total = 0;
    let mut seen = 0;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > limit {
                return total;
            }
            let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push(entry.path());
            } else {
                total += meta.len();
            }
        }
    }
    total
}
/// What a folder holds, for a person deciding about it, in one pass: its
/// bytes, how many files (up to `limit` entries looked at; links not
/// followed) and the names of the first few, shallowest first.
pub fn folder_stats(path: &Path, limit: usize, names: usize) -> (u64, usize, Vec<String>) {
    let mut total = 0;
    let mut files = 0;
    let mut seen = 0;
    let mut found = Vec::new();
    let mut queue = std::collections::VecDeque::from([path.to_path_buf()]);
    while let Some(dir) = queue.pop_front() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > limit {
                return (total, files, found);
            }
            let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                queue.push_back(entry.path());
            } else {
                files += 1;
                total += meta.len();
                if found.len() < names {
                    found.push(entry.file_name().to_string_lossy().into_owned());
                }
            }
        }
    }
    (total, files, found)
}
/// A folder of a known Windows location (`{6D809377-…}` for Program Files)
/// as UserAssist writes it, resolved to its path.
pub fn known_folder(id: &str) -> Option<PathBuf> {
    let hex: String = id.trim_matches(['{', '}']).chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 {
        return None;
    }
    crate::storage::known_folder(&windows_sys::core::GUID::from_u128(u128::from_str_radix(&hex, 16).ok()?))
}
/// The newest modification inside a folder, two levels deep.
pub fn newest_change(path: &Path) -> Option<SystemTime> {
    let mut newest = std::fs::metadata(path).ok()?.modified().ok();
    let mut stack = vec![(path.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten().take(400) {
            if let Ok(meta) = entry.metadata() {
                if let Ok(m) = meta.modified() {
                    newest = Some(newest.map_or(m, |n| n.max(m)));
                }
                if meta.is_dir() && depth < 2 {
                    stack.push((entry.path(), depth + 1));
                }
            }
        }
    }
    newest
}
pub fn days_since(time: SystemTime) -> u64 {
    SystemTime::now()
        .duration_since(time)
        .unwrap_or(Duration::ZERO)
        .as_secs()
        / 86_400
}
/// Whether this user may remove the folder itself (opened for DELETE, as
/// moving it to the Recycle Bin needs). A folder an installer made as
/// administrator usually lets other users only read it.
pub fn can_delete(path: &Path) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    let mut wide = path.as_os_str().encode_wide_compat();
    wide.push(0);
    // SAFETY: NUL-terminated path; the handle is only opened and closed.
    unsafe {
        let handle = CreateFileW(
            wide.as_ptr(),
            DELETE,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        );
        if handle == INVALID_HANDLE_VALUE {
            return false;
        }
        CloseHandle(handle);
    }
    true
}
/// Moves files or folders to the Recycle Bin, one at a time (no prompt, no
/// progress). It goes through the Disk Analyzer's guarded shell operation:
/// an item the bin cannot take (too big for it, a drive without one, a path
/// too long) is refused and stays where it is, never deleted for good.
/// Blocking, and needs its own thread for COM: call it from `spawn_blocking`.
/// Returns the paths that went to the bin, and the first failure.
pub fn recycle(
    paths: &[PathBuf],
    automatic: Option<&'static str>,
) -> (Vec<PathBuf>, Result<(), String>) {
    use crate::disk_analyzer::delete;
    let _com = delete::Com::init();
    let mut moved = Vec::new();
    for path in paths {
        if !path.is_absolute() || path.parent().is_none() {
            return (moved, Err(format!("Refused: {}", path.display())));
        }
        let result = if let Some(module) = automatic {
            let checked = path.clone();
            delete::recycle_checked(
                path,
                std::sync::Arc::new(move || super::scans::safe_to_recycle(module, &checked)),
            )
        } else {
            delete::recycle(path, None)
        };
        if let Err(error) = result {
            return (moved, Err(format!("{}: {error}", path.display())));
        }
        moved.push(path.clone());
    }
    (moved, Ok(()))
}
trait WideCompat {
    fn encode_wide_compat(&self) -> Vec<u16>;
}
impl WideCompat for std::ffi::OsStr {
    fn encode_wide_compat(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().collect()
    }
}
/// `reg export` of a key to `file` (a backup before it is changed).
pub fn export_key(hive: &str, path: &str, file: &Path) -> Result<(), String> {
    let (command, temp) = export_command(hive, path, file)?;
    let exported = run_command(command);
    let _ = std::fs::remove_dir_all(&temp);
    exported.map(|_| ())
}
/// The `reg export` of a key, and the new temporary folder only it uses.
/// reg.exe writes to `%TEMP%\REGxxxx.tmp` first: it asks Windows for an unused
/// name (numbered by the clock), deletes that file and makes it again. Two
/// exports started at the same moment, MYLE's or any other program's, could
/// get the same file there: one failed, or held the other's key.
fn export_command(hive: &str, path: &str, file: &Path) -> Result<(Command, PathBuf), String> {
    let temp = std::env::temp_dir().join(format!("myle-reg-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&temp).map_err(|e| format!("{}: {e}", temp.display()))?;
    let mut command = Command::new(crate::apps::process::system32("reg.exe"));
    command
        .args(["export", &format!("{hive}\\{path}"), &file.to_string_lossy(), "/y", "/reg:64"])
        .env("TEMP", &temp)
        .env("TMP", &temp);
    Ok((command, temp))
}
/// Whether Windows' Service Control Manager has a service or driver of this
/// name: `Some(state)` (`SERVICE_RUNNING` is 4), `None` when it reports none.
/// A key left in `Services` with no service behind it is not one.
pub fn service_state(name: &str) -> std::io::Result<Option<u32>> {
    use windows_sys::Win32::Foundation::ERROR_SERVICE_DOES_NOT_EXIST;
    use windows_sys::Win32::System::Services::{
        CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatus, SC_MANAGER_CONNECT,
        SERVICE_QUERY_STATUS, SERVICE_STATUS,
    };
    let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    // SAFETY: handles are checked and closed here; `wide` outlives the calls.
    unsafe {
        let manager = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT);
        if manager.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let service = OpenServiceW(manager, wide.as_ptr(), SERVICE_QUERY_STATUS);
        let result = if service.is_null() {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() == Some(ERROR_SERVICE_DOES_NOT_EXIST as i32) {
                Ok(None)
            } else {
                Err(error)
            }
        } else {
            let mut status = SERVICE_STATUS::default();
            let state = (QueryServiceStatus(service, &mut status) != 0).then_some(status.dwCurrentState);
            CloseServiceHandle(service);
            Ok(Some(state.unwrap_or(0)))
        };
        CloseServiceHandle(manager);
        result
    }
}
/// Whether a program of this name runs now (`chrome.exe`).
pub fn running(image: &str) -> bool {
    running_status(image).unwrap_or(false)
}
pub fn running_status(image: &str) -> Result<bool, String> {
    run(
        &crate::apps::process::system32_str("tasklist.exe"),
        &["/FI", &format!("IMAGENAME eq {image}"), "/NH", "/FO", "CSV"],
    )
    .map(|text| text.to_lowercase().contains(&image.to_lowercase()))
}
#[cfg(test)]
mod executable_tests {
    use super::*;
    #[test]
    fn uninstaller_on_search_path_is_not_missing() {
        let dir = std::env::temp_dir().join(format!("myle-health-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("uninstall.exe"), b"fixture").unwrap();
        assert_eq!(
            program_status_in("uninstall.exe /quiet", std::slice::from_ref(&dir)),
            Presence::Present
        );
        assert_eq!(
            program_status_in("missing.exe", std::slice::from_ref(&dir)),
            Presence::Missing
        );
        assert_eq!(
            program_status_in(
                "%MYLE_UNDEFINED_TEST_VARIABLE%\\app.exe",
                std::slice::from_ref(&dir)
            ),
            Presence::Unknown
        );
        assert_eq!(path_status(&dir, false), Presence::Unknown);
        std::fs::remove_file(dir.join("uninstall.exe")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
#[cfg(test)]
mod export_tests {
    use super::*;
    #[test]
    fn every_export_has_a_temporary_folder_of_its_own() {
        let exports = [(); 2].map(|()| export_command("HKCU", "Software", Path::new("never-run.reg")).unwrap());
        for (_, temp) in &exports {
            // Only an existing, empty folder can be removed this way.
            std::fs::remove_dir(temp).unwrap();
        }
        assert_ne!(exports[0].1, exports[1].1);
        for (command, temp) in &exports {
            for variable in ["TEMP", "TMP"] {
                let given = command.get_envs().find(|(name, _)| *name == variable).and_then(|(_, value)| value);
                assert_eq!(given, Some(temp.as_os_str()), "{variable}");
            }
        }
    }
}
