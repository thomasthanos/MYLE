//! Long work: the PC does not go to sleep while it lasts, and whoever is not
//! looking hears when it is over.

use std::time::Duration;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Power::{PowerClearRequest, PowerCreateRequest, PowerRequestSystemRequired, PowerSetRequest};
use windows_sys::Win32::System::SystemServices::POWER_REQUEST_CONTEXT_VERSION;
use windows_sys::Win32::System::Threading::{GetCurrentProcessId, POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::game_saves::notice::{self, Notice};

/// Shorter work is over before anybody has gone.
const WORTH_TELLING: Duration = Duration::from_secs(60);

/// While it lives, Windows does not go to sleep by itself. The screen may.
pub(super) struct Awake(usize);

impl Awake {
    pub(super) fn new() -> Option<Self> {
        let mut why: Vec<u16> = "MYLE is working on a video".encode_utf16().chain(Some(0)).collect();
        let context = REASON_CONTEXT { Version: POWER_REQUEST_CONTEXT_VERSION, Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING, Reason: REASON_CONTEXT_0 { SimpleReasonString: why.as_mut_ptr() } };
        // SAFETY: the text lives through the call, and the handle is closed once.
        unsafe {
            let request = PowerCreateRequest(&context);
            if request.is_null() || request == INVALID_HANDLE_VALUE {
                return None;
            }
            PowerSetRequest(request, PowerRequestSystemRequired);
            Some(Self(request as usize))
        }
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        // SAFETY: it is the handle from above.
        unsafe {
            PowerClearRequest(self.0 as HANDLE, PowerRequestSystemRequired);
            CloseHandle(self.0 as HANDLE);
        }
    }
}

/// Whether the user is at one of MYLE's own windows.
fn looking() -> bool {
    let mut process = 0;
    // SAFETY: any window or none may be in front.
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), &mut process);
        process == GetCurrentProcessId()
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// Tells how it went, if it took long and nobody is looking.
pub(super) fn tell(took: Duration, video: &str, result: Result<String, String>) {
    if took >= WORTH_TELLING && !looking() && !cfg!(test) {
        notice::show(&Notice::video(video, result, unix_now()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_is_asked_and_let_go() {
        drop(Awake::new().expect("Windows takes the request"));
    }
}
