//! Migration for the retired MYLE cleanup service. Current builds never
//! register or start it. Only explicit removal uses administrator approval.
use std::io;
use std::ptr::null;
use std::time::Duration;
use windows_sys::Win32::Foundation::{ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SERVICE_NOT_ACTIVE};
use windows_sys::Win32::System::Services::{
    CloseServiceHandle, ControlService, DeleteService, OpenSCManagerW, OpenServiceW, SC_HANDLE,
    SC_MANAGER_CONNECT, SERVICE_CONTROL_STOP, SERVICE_QUERY_STATUS, SERVICE_STATUS, SERVICE_STOP,
};

const SERVICE_NAME: &str = "MyleCleanupService";
const REMOVE_FLAG: &str = "--remove-cleanup-service";
const DELETE_ACCESS: u32 = 0x0001_0000;

struct Handle(SC_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: this wrapper owns a non-null SCM handle.
        unsafe { CloseServiceHandle(self.0) };
    }
}

pub fn run_from_args() -> Option<i32> {
    let args: Vec<_> = crate::arguments().skip(1).collect();
    if matches!(args.as_slice(), [flag] if flag == REMOVE_FLAG) {
        return Some(match remove() {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("MYLE cleanup service: {error}");
                1
            }
        });
    }
    // Close old SCM launches without starting MYLE as SYSTEM.
    args.iter()
        .any(|arg| {
            matches!(
                arg.as_str(),
                "--cleanup-service" | "--install-cleanup-service" | REMOVE_FLAG
            )
        })
        .then_some(1)
}

#[tauri::command(async)]
pub fn cleanup_service_installed() -> Result<bool, String> {
    Ok(open_service(SERVICE_QUERY_STATUS)?.is_some())
}

#[tauri::command]
pub async fn cleanup_service_remove() -> Result<(), String> {
    if !cleanup_service_installed()? {
        return Ok(());
    }
    let path = std::env::current_exe().map_err(|error| error.to_string())?;
    let executable = path
        .to_str()
        .ok_or("The MYLE executable path is not valid Unicode.")?;
    match crate::apps::process::start_elevated(executable, &[REMOVE_FLAG.to_string()]).await? {
        0 => {}
        crate::apps::process::ERROR_CANCELLED => return Err(crate::elevated_pipe::DECLINED.into()),
        code => {
            return Err(format!(
                "Windows could not start service removal (exit code {code})."
            ));
        }
    }
    for _ in 0..40 {
        if !cleanup_service_installed()? {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    Err("Windows did not confirm removal of the old MYLE cleanup service.".into())
}

fn open_service(access: u32) -> Result<Option<Handle>, String> {
    // SAFETY: null selects the local machine and its active database.
    let manager = unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT) };
    if manager.is_null() {
        return Err(format!(
            "Windows could not open Services: {}",
            io::Error::last_os_error()
        ));
    }
    let manager = Handle(manager);
    let name: Vec<_> = SERVICE_NAME.encode_utf16().chain(Some(0)).collect();
    // SAFETY: the manager handle is open and the service name is NUL-terminated.
    let service = unsafe { OpenServiceW(manager.0, name.as_ptr(), access) };
    if !service.is_null() {
        return Ok(Some(Handle(service)));
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(ERROR_SERVICE_DOES_NOT_EXIST as i32) {
        Ok(None)
    } else {
        Err(format!(
            "Windows could not open the old MYLE cleanup service: {error}"
        ))
    }
}

fn remove() -> Result<(), String> {
    let Some(service) = open_service(SERVICE_STOP | DELETE_ACCESS)? else {
        return Ok(());
    };
    let mut status = SERVICE_STATUS::default();
    // SAFETY: the service handle and status buffer are valid for these calls.
    if unsafe { ControlService(service.0, SERVICE_CONTROL_STOP, &mut status) } == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_SERVICE_NOT_ACTIVE as i32) {
            return Err(format!(
                "Windows could not stop the old MYLE cleanup service: {error}"
            ));
        }
    }
    if unsafe { DeleteService(service.0) } == 0 {
        return Err(format!(
            "Windows could not remove the old MYLE cleanup service: {}",
            io::Error::last_os_error()
        ));
    }
    Ok(())
}
