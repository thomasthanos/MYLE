// ! Narrow wrapper around `ShellExecuteExW("runas")` for backend-owned ! executables and arguments. Nothing from the webview is passed here.
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ElevatedProcessOutcome {
    Exited(u32),
    Cancelled,
    NeedsAdmin,
}
pub(crate) enum PromptOutcome {
    Started(OwnedHandle),
    Cancelled,
    NeedsAdmin,
}
pub(crate) async fn run(
    executable: PathBuf,
    arguments: Vec<String>,
) -> Result<ElevatedProcessOutcome, String> {
    tauri::async_runtime::spawn_blocking(move || run_sync(&executable, &arguments))
        .await
        .map_err(|error| format!("The administrator process task failed: {error}"))?
}
pub(crate) fn run_sync(
    executable: &Path,
    arguments: &[String],
) -> Result<ElevatedProcessOutcome, String> {
    run_with_prompt(executable, arguments, false, None, || {})
}

pub(crate) fn run_with_prompt(
    executable: &Path,
    arguments: &[String],
    visible: bool,
    directory: Option<&Path>,
    on_started: impl FnOnce(),
) -> Result<ElevatedProcessOutcome, String> {
    use windows_sys::Win32::Foundation::{GetLastError, WAIT_FAILED, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, INFINITE, WaitForSingleObject,
    };
    let process = match start_with_directory(executable, arguments, visible, directory)? {
        PromptOutcome::Started(process) => process,
        PromptOutcome::Cancelled => return Ok(ElevatedProcessOutcome::Cancelled),
        PromptOutcome::NeedsAdmin => return Ok(ElevatedProcessOutcome::NeedsAdmin),
    };
    on_started();
    // SAFETY: the handle is kept alive during both calls.
    let wait = unsafe { WaitForSingleObject(process.as_raw_handle(), INFINITE) };
    if wait == WAIT_FAILED {
        let error = unsafe { GetLastError() };
        return Err(format!(
            "Could not wait for the administrator process (Windows error {error})."
        ));
    }
    if wait != WAIT_OBJECT_0 {
        return Err(format!(
            "The administrator process returned an unexpected wait result ({wait})."
        ));
    }
    let mut code = 0u32;
    if unsafe { GetExitCodeProcess(process.as_raw_handle(), &mut code) } == 0 {
        let error = unsafe { GetLastError() };
        return Err(format!(
            "Could not read the administrator process result (Windows error {error})."
        ));
    }
    Ok(ElevatedProcessOutcome::Exited(code))
}

pub(crate) fn start_with_prompt(
    executable: &Path,
    arguments: &[String],
    visible: bool,
) -> Result<PromptOutcome, String> {
    start_with_directory(executable, arguments, visible, None)
}

fn start_with_directory(
    executable: &Path,
    arguments: &[String],
    visible: bool,
    directory: Option<&Path>,
) -> Result<PromptOutcome, String> {
    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_CANCELLED, ERROR_ELEVATION_REQUIRED, GetLastError,
    };
    use windows_sys::Win32::UI::Shell::{
        SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
        ShellExecuteExW,
    };
    let directory = directory
        .or_else(|| executable.parent())
        .filter(|_| visible)
        .map(|dir| wide_null(dir.as_os_str()));
    let executable = wide_null(executable.as_os_str());
    let verb = wide_null(std::ffi::OsStr::new("runas"));
    let parameters = wide_null(std::ffi::OsStr::new(
        &arguments
            .iter()
            .map(|argument| quote_windows_argument(argument))
            .collect::<Vec<_>>()
            .join(" "),
    ));
    let mut execute = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: verb.as_ptr(),
        lpFile: executable.as_ptr(),
        lpParameters: parameters.as_ptr(),
        lpDirectory: directory
            .as_ref()
            .map_or(std::ptr::null(), |dir| dir.as_ptr()),
        nShow: if visible { 1 } else { 0 },
        ..Default::default()
    };
    // SAFETY: all pointers reference live NUL-terminated buffers for the call; the returned process handle is closed below on every successful launch.
    if unsafe { ShellExecuteExW(&mut execute) } == 0 {
        let error = unsafe { GetLastError() };
        return match error {
            ERROR_CANCELLED => Ok(PromptOutcome::Cancelled),
            ERROR_ACCESS_DENIED | ERROR_ELEVATION_REQUIRED => Ok(PromptOutcome::NeedsAdmin),
            _ => Err(format!(
                "Could not start the administrator process (Windows error {error})."
            )),
        };
    }
    if execute.hProcess.is_null() {
        return Err("Windows did not return an administrator process handle.".into());
    }
    // SAFETY: ShellExecuteEx transferred ownership of this process handle.
    Ok(PromptOutcome::Started(unsafe {
        OwnedHandle::from_raw_handle(execute.hProcess)
    }))
}
fn quote_windows_argument(argument: &str) -> String {
    if !argument.is_empty()
        && !argument
            .bytes()
            .any(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\x0B' | b'"'))
    {
        return argument.to_string();
    }
    let mut quoted = String::from('"');
    let mut slashes = 0usize;
    for character in argument.chars() {
        if character == '\\' {
            slashes += 1;
        } else if character == '"' {
            quoted.extend(std::iter::repeat_n('\\', slashes * 2 + 1));
            quoted.push('"');
            slashes = 0;
        } else {
            quoted.extend(std::iter::repeat_n('\\', slashes));
            slashes = 0;
            quoted.push(character);
        }
    }
    quoted.extend(std::iter::repeat_n('\\', slashes * 2));
    quoted.push('"');
    quoted
}
fn wide_null(value: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    value.encode_wide().chain(Some(0)).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_arguments_are_quoted_without_command_interpretation() {
        assert_eq!(quote_windows_argument("plain"), "plain");
        assert_eq!(quote_windows_argument("two words"), "\"two words\"");
        assert_eq!(quote_windows_argument("a\"b"), "\"a\\\"b\"");
        assert_eq!(quote_windows_argument("trailing \\"), "\"trailing \\\\\"");
        assert_ne!(
            ElevatedProcessOutcome::Exited(windows_sys::Win32::Foundation::ERROR_CANCELLED),
            ElevatedProcessOutcome::Cancelled
        );
    }
}
