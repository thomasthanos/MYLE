//! Windows locking or going to sleep, heard the moment it happens, so the
//! vault locks with it.
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, PBT_APMSUSPEND, RegisterClassW, WM_POWERBROADCAST,
    WM_WTSSESSION_CHANGE, WNDCLASSW, WTS_CONSOLE_DISCONNECT, WTS_REMOTE_DISCONNECT, WTS_SESSION_LOCK, WTS_SESSION_LOGOFF,
};
static RUN: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
/// Whether this message says the user is leaving: Win+L, another user or a
/// remote session taking over, signing out, or sleep.
fn leaving(message: u32, what: WPARAM) -> bool {
    let what = what as u32;
    match message {
        WM_WTSSESSION_CHANGE => {
            [WTS_SESSION_LOCK, WTS_CONSOLE_DISCONNECT, WTS_REMOTE_DISCONNECT, WTS_SESSION_LOGOFF].contains(&what)
        }
        WM_POWERBROADCAST => what == PBT_APMSUSPEND,
        _ => false,
    }
}
unsafe extern "system" fn on_message(window: HWND, message: u32, what: WPARAM, more: LPARAM) -> LRESULT {
    if leaving(message, what)
        && let Some(run) = RUN.get()
    {
        run();
    }
    // SAFETY: the arguments Windows called with.
    unsafe { DefWindowProcW(window, message, what, more) }
}
/// Calls `run` each time, on a thread of its own that waits for nothing else. Once per program.
pub fn on_leaving(run: impl Fn() + Send + Sync + 'static) {
    if RUN.set(Box::new(run)).is_err() {
        return;
    }
    std::thread::spawn(|| {
        let class: Vec<u16> = "MYLE.Session".encode_utf16().chain(Some(0)).collect();
        // SAFETY: the class name outlives the calls; the window belongs to this thread, is never shown, and lives as long as the program.
        unsafe {
            let window = WNDCLASSW { lpfnWndProc: Some(on_message), lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
            RegisterClassW(&window);
            // Not a message-only window: those are not told about sleep.
            let window = CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            if window.is_null() {
                return;
            }
            WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION);
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                DispatchMessageW(&message);
            }
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locking_leaving_and_sleeping_count_and_coming_back_does_not() {
        const WTS_SESSION_UNLOCK: WPARAM = 8;
        const PBT_APMRESUMEAUTOMATIC: WPARAM = 18;
        assert!(leaving(WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK as WPARAM));
        assert!(leaving(WM_WTSSESSION_CHANGE, WTS_CONSOLE_DISCONNECT as WPARAM));
        assert!(leaving(WM_POWERBROADCAST, PBT_APMSUSPEND as WPARAM));
        assert!(!leaving(WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK));
        assert!(!leaving(WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC));
        assert!(!leaving(0, WTS_SESSION_LOCK as WPARAM));
    }
    #[test]
    fn the_hidden_window_hears_of_it() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, SendMessageW};
        let (said, heard) = std::sync::mpsc::channel();
        let said = std::sync::Mutex::new(said);
        on_leaving(move || {
            let _ = said.lock().unwrap().send(());
        });
        let class: Vec<u16> = "MYLE.Session".encode_utf16().chain(Some(0)).collect();
        let started = std::time::Instant::now();
        let window = loop {
            // SAFETY: a NUL-terminated class name.
            let window = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
            if !window.is_null() || started.elapsed().as_secs() > 5 {
                break window;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        assert!(!window.is_null());
        let mut owner = 0;
        // SAFETY: a window handle; the message is one this program handles.
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(window, &mut owner) };
        // A MYLE running on this PC has one too: only this test's own is sent anything.
        if owner == std::process::id() {
            // SAFETY: as above.
            unsafe { SendMessageW(window, WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK as WPARAM, 0) };
            heard.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        }
    }
}
