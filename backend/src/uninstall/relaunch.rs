//! Starts MYLE again without administrator rights. Software Health asks for a
//! restart as administrator, and uninstallers are only run from a normal MYLE
//! (a per-user uninstaller must not get those rights): this is the way back.
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use windows_sys::Win32::Foundation::HANDLE;

/// Opens the Uninstall Apps page (lib.rs, `page_asked`).
pub(crate) const OPEN_FLAG: &str = "--open-uninstall-apps";

#[tauri::command]
pub async fn uninstall_relaunch_normally(app: tauri::AppHandle) -> Result<(), String> {
    if !crate::elevated_pipe::is_elevated(std::process::id()) {
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let shell = desktop_token()?;
    // The new copy must not find this one and hand itself over to it.
    let (done, released) = tokio::sync::oneshot::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        tauri_plugin_single_instance::destroy(&handle);
        let _ = done.send(());
    })
    .map_err(|error| error.to_string())?;
    let _ = released.await;
    if let Err(error) = start_as(&shell, &exe, OPEN_FLAG) {
        crate::hold_instance_lock();
        return Err(format!("MYLE could not restart normally: {error}. Close it and open it again."));
    }
    app.exit(0);
    Ok(())
}

/// The rights the desktop runs with: what a program opened from Start gets.
fn desktop_token() -> Result<OwnedHandle, String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Security::{
        DuplicateTokenEx, SecurityImpersonation, TOKEN_ADJUST_DEFAULT, TOKEN_ADJUST_SESSIONID,
        TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_QUERY, TokenPrimary,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};
    const NO_DESKTOP: &str = "Windows Explorer is not running. Close MYLE and open it again.";
    let failed = || std::io::Error::last_os_error().to_string();
    // SAFETY: each handle is checked before use and owned from then on.
    unsafe {
        let mut pid = 0;
        let window = GetShellWindow();
        if window.is_null() || GetWindowThreadProcessId(window, &mut pid) == 0 {
            return Err(NO_DESKTOP.into());
        }
        if crate::elevated_pipe::is_elevated(pid) {
            return Err("Windows runs every program as administrator on this account, so MYLE cannot restart without those rights. Uninstall from Windows Settings instead.".into());
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return Err(failed());
        }
        let mut token: HANDLE = std::ptr::null_mut();
        let opened = OpenProcessToken(process, TOKEN_DUPLICATE | TOKEN_QUERY, &mut token) != 0;
        let error = failed();
        CloseHandle(process);
        if !opened {
            return Err(error);
        }
        let token = OwnedHandle::from_raw_handle(token);
        let mut copy: HANDLE = std::ptr::null_mut();
        let access = TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | TOKEN_DUPLICATE | TOKEN_ADJUST_DEFAULT | TOKEN_ADJUST_SESSIONID;
        if DuplicateTokenEx(token.as_raw_handle(), access, std::ptr::null(), SecurityImpersonation, TokenPrimary, &mut copy) == 0 {
            return Err(failed());
        }
        Ok(OwnedHandle::from_raw_handle(copy))
    }
}

fn command_line(exe: &Path, flag: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    // A path cannot hold a quote, and the flag is one of MYLE's own.
    let quote = u16::from(b'"');
    std::iter::once(quote)
        .chain(exe.as_os_str().encode_wide())
        .chain([quote, u16::from(b' ')])
        .chain(flag.encode_utf16())
        .chain([0])
        .collect()
}

fn start_as(token: &OwnedHandle, exe: &Path, flag: &str) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{CreateProcessWithTokenW, PROCESS_INFORMATION, STARTUPINFOW};
    let program: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
    let folder: Vec<u16> = exe.parent().unwrap_or(exe).as_os_str().encode_wide().chain([0]).collect();
    let mut line = command_line(exe, flag);
    let startup = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut started = PROCESS_INFORMATION::default();
    // SAFETY: every string is NUL-terminated and outlives the call, the command
    // line is writable, and both returned handles are closed at once. No
    // environment is passed: the desktop user's own is used.
    unsafe {
        if CreateProcessWithTokenW(token.as_raw_handle(), 0, program.as_ptr(), line.as_mut_ptr(), 0,
            std::ptr::null(), folder.as_ptr(), &startup, &mut started) == 0
        {
            return Err(std::io::Error::last_os_error().to_string());
        }
        CloseHandle(started.hThread);
        CloseHandle(started.hProcess);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_copy_is_asked_for_the_uninstall_page() {
        let line = command_line(Path::new(r"C:\Program Files\MYLE\MYLE.exe"), OPEN_FLAG);
        assert_eq!(line.last(), Some(&0));
        assert_eq!(
            String::from_utf16_lossy(&line[..line.len() - 1]),
            r#""C:\Program Files\MYLE\MYLE.exe" --open-uninstall-apps"#
        );
    }
}
