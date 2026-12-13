//! The ordered hand-over a Creative Suite package can ask for: an app that
//! starts a helper when it finishes installing, waits for that helper's
//! console to close, and only then applies the files the helper prepared.
//!
//! Every step is an entry of a package compiled into the binary, so the page
//! still sends only an id: nothing here comes from the webview.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use super::process::{ERROR_CANCELLED, ERROR_ELEVATION_REQUIRED, hidden, run_elevated};

/// A console of the program's own: the user watches what it does.
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

/// `text` as a NUL-terminated UTF-16 string for a Windows call.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// The app whose files `files` replace: its folder is what its own uninstall
/// entry records.
const FILES_APP: &str = "FL Studio 2026";

/// `afterInstall` in the catalog:
/// `[{ "run": "THOMAS.EXE" }, { "waitForProcess": "Thomas.exe", "files": [...] },
///  { "reg": ["ILRegKey.reg"] }]`.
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
/// A `waitForProcess` step describes what the step **before** it starts: that
/// program is given time to appear (two minutes), and the files and the
/// registry are only touched once it has closed. Too often it was replaced
/// before the helper had written anything, or after it had been missed.
pub(super) fn run_after_install(
    steps: &[Step],
    work: &Path,
    tell: impl Fn(&str),
) -> Result<String, String> {
    let mut done = Vec::new();
    let mut started: Option<String> = None;
    for step in steps {
        if let Some(name) = &step.wait_for_process {
            let ours = started.as_deref().is_some_and(|started| started.eq_ignore_ascii_case(name));
            if !ours {
                return Err(format!(
                    "{name} was not started by the package, so its files cannot follow: the steps are done in order, and this one waits on a program the step before it runs."
                ));
            }
            if !step.files.is_empty() {
                let folder = install_folder(FILES_APP)?;
                for file in &step.files {
                    if ours {
                        tell(&format!("Waiting for {name} to finish. Close it when you are done."));
                        wait_for_process(name, Duration::from_secs(120), true)?;
                    }
                    tell(&format!("Replacing {}…", file.to));
                    replace(&work.join(&file.from), &folder.join(&file.to))?;
                }
            }
            done.push(format!("{} files replaced", step.files.len()));
        }
        if let Some(name) = &step.run {
            let program = std::fs::canonicalize(work.join(name))
                .map_err(|error| format!("{} is not in the package: {error}", work.join(name).display()))?;
            let mut args = step.args.clone();
            if let Some(file) = &step.args_from {
                args.extend(read_args(&work.join(file))?);
            }
            if step.wait_for_exit {
                tell(&format!("Running {name}…"));
                let code = wait_for_exit(&program, &args)?;
                done.push(format!("{name} finished ({code})"));
            } else {
                tell(&format!("Starting {name}…"));
                start_detached(&program, &args, work)?;
                done.push(format!("{name} started"));
            }
            started = Some(program.file_name().unwrap_or_default().to_string_lossy().into_owned());
        }
        for name in &step.reg {
            tell(&format!("Adding {name} to the registry…"));
            import_registry(&work.join(name))?;
            done.push(format!("{name} added to the registry"));
        }
    }
    if done.is_empty() {
        return Err("The package lists no steps to run.".into());
    }
    Ok(done.join(" · "))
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
    let mut child = std::process::Command::new(program)
        .args(args)
        .current_dir(program.parent().unwrap_or(program))
        .creation_flags(CREATE_NEW_CONSOLE)
        .stdin(Stdio::null())
        .spawn()
        .map_err(|error| format!("Could not run {}: {error}", program.display()))?;
    let status = child
        .wait()
        .map_err(|error| format!("Could not run {}: {error}", program.display()))?;
    let code = status.code().unwrap_or(-1);
    // ERROR_ELEVATION_REQUIRED: a manifest that asks for administrator rights.
    if code == ERROR_ELEVATION_REQUIRED {
        let elevated = tauri::async_runtime::block_on(run_elevated(&program.to_string_lossy(), args, false))?;
        if elevated == ERROR_CANCELLED {
            return Err("Administrator approval was declined.".into());
        }
        return Ok(elevated);
    }
    Ok(code)
}

/// Starts `program` in a console of its own, without waiting: the user sees
/// it, and closes it when it has done what it has to. One that needs
/// administrator rights is offered its prompt.
fn start_detached(program: &Path, args: &[String], work: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    match std::process::Command::new(program)
        .args(args)
        .current_dir(work)
        .creation_flags(CREATE_NEW_CONSOLE)
        .stdin(Stdio::null())
        .spawn()
    {
        Ok(_) => Ok(()),
        Err(error) if error.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED) => {
            let elevated = tauri::async_runtime::block_on(run_elevated(&program.to_string_lossy(), args, false))?;
            if elevated == ERROR_CANCELLED {
                return Err("Administrator approval was declined.".into());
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
        for name in root.enum_keys().flatten() {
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

/// Copies `source` over `target` after closing what holds it, and checks the
/// copy.
fn replace(source: &Path, target: &Path) -> Result<(), String> {
    if !source.is_file() {
        return Err(format!("{} is not in the package.", source.display()));
    }
    close_holders(target)?;
    for attempt in 0..20 {
        let result = copy_checked(source, target);
        match result {
            Ok(()) => return Ok(()),
            // A program that let the file go a moment ago may still write it.
            Err(error) if attempt < 19 => {
                std::thread::sleep(Duration::from_millis(250));
                if attempt == 18 {
                    return Err(error);
                }
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn copy_checked(source: &Path, target: &Path) -> Result<(), String> {
    let bytes = std::fs::read(source).map_err(|error| format!("{}: {error}", source.display()))?;
    let expected = Sha256::digest(&bytes);
    std::fs::write(target, &bytes).map_err(|error| format!("{}: {error}", target.display()))?;
    let written = std::fs::read(target).map_err(|error| format!("{}: {error}", target.display()))?;
    if Sha256::digest(&written) != expected {
        return Err(format!("{} was not written as copied.", target.display()));
    }
    Ok(())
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
            { "run": "Thomas/THOMAS.EXE", "argsFrom": "Thomas/main.c" },
            { "waitForProcess": "Thomas.exe", "files": [
                { "from": "Thomas/FLEngine_x64.dll", "to": "FLEngine_x64.dll" },
                { "from": "Thomas/FL64 (scaled).exe", "to": "FL64 (scaled).exe" },
                { "from": "Thomas/FL64.exe", "to": "FL64.exe" }
            ] },
            { "reg": ["Thomas/ILRegKey.reg"] }
        ]"#;
        let steps: Vec<Step> = serde_json::from_str(json).unwrap();
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[0].run.as_deref(), Some("Thomas/THOMAS.EXE"));
        assert_eq!(steps[0].args_from.as_deref(), Some("Thomas/main.c"));
        assert!(!steps[0].wait_for_exit);
        assert_eq!(steps[1].wait_for_process.as_deref(), Some("Thomas.exe"));
        assert_eq!(steps[1].files.len(), 3);
        assert_eq!(steps[1].files[1].from, "Thomas/FL64 (scaled).exe");
        assert_eq!(steps[1].files[2].to, "FL64.exe");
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
