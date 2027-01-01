//! MYLE Sensors: a service of Windows that runs only while somebody looks at
//! the dashboard. It takes nothing from anybody. Whom it speaks to stands in
//! the entry that an administrator has made for it (`setup`), and not in what
//! whoever starts it says.
use std::ptr::null_mut;
use std::sync::OnceLock;
use std::time::Duration;
use windows_sys::Win32::Foundation::{ERROR_CALL_NOT_IMPLEMENTED, ERROR_SERVICE_SPECIFIC_ERROR, NO_ERROR};
use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories};
use windows_sys::Win32::System::Services::{
    RegisterServiceCtrlHandlerExW, SERVICE_ACCEPT_SHUTDOWN, SERVICE_ACCEPT_STOP, SERVICE_CONTROL_INTERROGATE, SERVICE_CONTROL_SHUTDOWN, SERVICE_CONTROL_STOP, SERVICE_RUNNING, SERVICE_START_PENDING,
    SERVICE_STATUS, SERVICE_STATUS_HANDLE, SERVICE_STOPPED, SERVICE_TABLE_ENTRYW, SERVICE_WIN32_OWN_PROCESS, SetServiceStatus, StartServiceCtrlDispatcherW,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, ProcessChildProcessPolicy, ProcessDynamicCodePolicy, ProcessImageLoadPolicy, ProcessSignaturePolicy, SetProcessMitigationPolicy, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use crate::protected::Reader;
use crate::protected::line::{Line, Signal, wide};
use crate::wire::PIPE;

pub(crate) const NAME: &str = "MyleSensors";
/// So long it waits for somebody to listen before it goes.
const IDLE: Duration = Duration::from_secs(60);
const EVERY: Duration = Duration::from_secs(1);

static STOP: OnceLock<Signal> = OnceLock::new();

/// The whole program. Started by hand it does nothing at all.
pub fn main() -> i32 {
    give_up();
    let mut name = wide(NAME);
    let table = [SERVICE_TABLE_ENTRYW { lpServiceName: name.as_mut_ptr(), lpServiceProc: Some(begin) }, SERVICE_TABLE_ENTRYW::default()];
    // SAFETY: the table ends with an empty entry and outlives the call, which lasts as long as the service.
    if unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) } == 0 { 1 } else { 0 }
}
/// What it never does, Windows does not let it do from here on either.
fn give_up() {
    // Each of these is a set of flags: it starts no other program, makes no code of its own, takes in nothing that is
    // not Microsoft's, and nothing from the network or from a program with fewer rights, and looks in System32 first.
    let never = [(ProcessChildProcessPolicy, 1_u32), (ProcessDynamicCodePolicy, 1), (ProcessSignaturePolicy, 1), (ProcessImageLoadPolicy, 0b111)];
    // SAFETY: nothing else has begun yet, and each of the policies is 32 bits long.
    unsafe {
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
        for (policy, flags) in &never {
            SetProcessMitigationPolicy(*policy, std::ptr::from_ref(flags).cast(), size_of::<u32>());
        }
    }
}
/// What whoever starts it hands over is not even looked at.
unsafe extern "system" fn begin(_count: u32, _given: *mut windows_sys::core::PWSTR) {
    let name = wide(NAME);
    // SAFETY: the name ends with a zero, and `control` is there as long as the program.
    let status = unsafe { RegisterServiceCtrlHandlerExW(name.as_ptr(), Some(control), null_mut()) };
    if status.is_null() {
        return;
    }
    say(status, SERVICE_START_PENDING, NO_ERROR);
    let ended = std::panic::catch_unwind(|| run(status)).unwrap_or(Err(3));
    say(status, SERVICE_STOPPED, ended.err().unwrap_or(NO_ERROR));
}
unsafe extern "system" fn control(what: u32, _kind: u32, _data: *mut std::ffi::c_void, _context: *mut std::ffi::c_void) -> u32 {
    match what {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            if let Some(stop) = STOP.get() {
                stop.tell();
            }
            NO_ERROR
        }
        SERVICE_CONTROL_INTERROGATE => NO_ERROR,
        _ => ERROR_CALL_NOT_IMPLEMENTED,
    }
}
fn say(to: SERVICE_STATUS_HANDLE, state: u32, wrong: u32) {
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: if state == SERVICE_RUNNING { SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN } else { 0 },
        dwWin32ExitCode: if wrong == NO_ERROR { NO_ERROR } else { ERROR_SERVICE_SPECIFIC_ERROR },
        dwServiceSpecificExitCode: wrong,
        dwCheckPoint: 0,
        dwWaitHint: if state == SERVICE_START_PENDING { 3000 } else { 0 },
    };
    // SAFETY: Windows gave the handle, and the status is a local.
    unsafe { SetServiceStatus(to, &status) };
}
/// `Err`: 1, its entry names nobody; 2, somebody has taken its name.
fn run(status: SERVICE_STATUS_HANDLE) -> Result<(), u32> {
    // How the program was entered, by an administrator.
    let account = std::env::args().nth(1).ok_or(1_u32)?;
    let stop = STOP.get_or_init(|| Signal::new().expect("an event without a name"));
    let line = Line::open(PIPE, &account).map_err(|error| if error.kind() == std::io::ErrorKind::InvalidInput { 1_u32 } else { 2 })?;
    // A core that is busy with a game is asked at once. It takes a few millionths of a second.
    // SAFETY: a thread of its own process.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    say(status, SERVICE_RUNNING, NO_ERROR);
    let mut reader = Reader::default();
    line.speak(stop, IDLE, EVERY, || reader.round().text()).map_err(|_| 4)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Reason;

    /// In a process of its own, because nothing takes it back.
    #[test]
    fn it_reads_and_can_do_nothing_else() {
        let own = std::env::current_exe().unwrap();
        let ran = std::process::Command::new(own).args(["--ignored", "--exact", "service::tests::after_giving_up"]).output().unwrap();
        let said = String::from_utf8_lossy(&ran.stdout);
        assert!(ran.status.success() && said.contains("1 passed"), "{said}{}", String::from_utf8_lossy(&ran.stderr));
    }
    #[test]
    #[ignore = "the test above runs it"]
    fn after_giving_up() {
        let another = || std::process::Command::new(r"C:\Windows\System32\whoami.exe").output();
        assert!(another().is_ok());
        give_up();
        assert!(another().is_err(), "it starts no other program");
        let mut reader = Reader::default();
        assert!(matches!(reader.round().cpu, Some(Err(Reason::DriverMissing | Reason::NotSupported) | Ok(_))));
        let line = Line::open(&format!(r"\\.\pipe\myle-sensors-test-{}-given-up", std::process::id()), "S-1-5-21-1-2-3-1001").unwrap();
        line.speak(&Signal::new().unwrap(), Duration::from_millis(50), EVERY, || reader.round().text()).unwrap();
    }
}
