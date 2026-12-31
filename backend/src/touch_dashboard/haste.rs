//! WebView2 begins a page that is not on screen yet with the lowest priority
//! there is, and the dashboard comes on screen only once its page has begun.
//! While other programs kept the processor busy, that took up to 8 seconds.
//! So what begins while the window is made gets an ordinary priority. From
//! then on WebView2 sees to it again, as for every page.
use std::collections::HashSet;
use std::sync::mpsc;
use std::time::Duration;
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Threading::{
    GetPriorityClass, IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, OpenProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION,
    ProcessPowerThrottling, SetPriorityClass, SetProcessInformation,
};
use crate::processes;

const EVERY: Duration = Duration::from_millis(10);
const WEB_VIEW: &str = "msedgewebview2.exe";

/// Until this is dropped.
pub(super) struct Haste {
    _here: mpsc::Sender<()>,
}
impl Haste {
    pub(super) fn begin() -> Self {
        let (here, gone) = mpsc::channel();
        let before = ours();
        // Without the thread it opens all the same, only later.
        let _ = std::thread::Builder::new().name("touch-haste".into()).spawn(move || {
            // WebView2 lowers it some time after the process has begun, so once is not enough.
            while gone.recv_timeout(EVERY) == Err(mpsc::RecvTimeoutError::Timeout) {
                ours().difference(&before).copied().for_each(lift);
            }
        });
        Self { _here: here }
    }
}

/// The processes of MYLE's web views: one that MYLE began, and the ones that one began.
fn ours() -> HashSet<u32> {
    let all: Vec<_> = processes::all().unwrap_or_default().into_iter().filter(|process| process.name.eq_ignore_ascii_case(WEB_VIEW)).collect();
    let begun_by = |parents: &HashSet<u32>| all.iter().filter(|process| parents.contains(&process.parent)).map(|process| process.id).collect::<HashSet<_>>();
    let first = begun_by(&HashSet::from([std::process::id()]));
    &begun_by(&first) | &first
}
/// Out of the lowest priority, if that is what it has.
fn lift(process: u32) {
    // SAFETY: the handle is closed below, and the setting is a local that says its own version and size.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_INFORMATION, 0, process);
        if handle.is_null() {
            return;
        }
        if GetPriorityClass(handle) == IDLE_PRIORITY_CLASS {
            // At the lowest one Windows also keeps it on the slow cores.
            let full_speed = PROCESS_POWER_THROTTLING_STATE {
                Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
                ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
                StateMask: 0,
            };
            SetPriorityClass(handle, NORMAL_PRIORITY_CLASS);
            SetProcessInformation(handle, ProcessPowerThrottling, (&raw const full_speed).cast(), size_of_val(&full_speed) as u32);
        }
        CloseHandle(handle);
    }
}

#[cfg(test)]
mod tests {
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::Threading::{ABOVE_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW};
    use super::*;

    #[test]
    fn only_the_lowest_priority_is_lifted() {
        for (begun_with, then) in [(IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS), (ABOVE_NORMAL_PRIORITY_CLASS, ABOVE_NORMAL_PRIORITY_CLASS)] {
            let mut waits = std::process::Command::new("ping");
            let mut waits = waits.args(["-n", "20", "127.0.0.1"]).stdout(std::process::Stdio::null()).creation_flags(CREATE_NO_WINDOW | begun_with).spawn().unwrap();
            lift(waits.id());
            // SAFETY: the child's own handle, which is open.
            let now = unsafe { GetPriorityClass(waits.as_raw_handle().cast()) };
            waits.kill().unwrap();
            waits.wait().unwrap();
            assert_eq!(now, then);
        }
        lift(0);
    }
    #[test]
    fn it_ends_with_the_window_that_was_made() {
        // No web view belongs to this program, whoever else has one open.
        assert!(ours().is_empty());
        drop(Haste::begin());
    }
}
