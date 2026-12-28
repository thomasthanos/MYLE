//! One MYLE at a time. The first copy holds a named mutex and listens on a
//! hidden window; a later launch hands it its arguments and ends, before
//! anything of its own has started.
//!
//! The names and the message are those of Tauri's single-instance plugin,
//! which versions up to 13.2 used, so old and new copies find each other. It
//! lives here because the place has to be given up, and taken back, while
//! MYLE runs: an update lets the new version start first, and stays if that
//! one does not open.
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::AppHandle;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_TIMEOUT, GetLastError, HANDLE, HWND, LPARAM, LRESULT,
    WPARAM,
};
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{CreateMutexW, OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowW,
    GWLP_USERDATA, GetWindowLongPtrW, GetWindowThreadProcessId, MSGFLT_ALLOW, RegisterClassExW, SMTO_NORMAL,
    SendMessageTimeoutW, SetWindowLongPtrW, WM_COPYDATA, WM_NCDESTROY, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_OVERLAPPED,
};

/// The app's identifier (`tauri.conf.json`), which names all of it.
const IDENTIFIER: &str = "com.thomasthanos.makeyourlifeeasier";
/// Marks the message of a launch: `folder|program|argument|argument…`.
const LAUNCH: usize = 1542;
/// The longest launch that is listened to.
const LONGEST: usize = 256 * 1024;
/// How long a launch waits for a copy that is only just starting, or for one
/// that is busy.
const PATIENCE: Duration = Duration::from_secs(8);
/// Given to a copy that takes over from the one that started it (after
/// Windows' administrator prompt, or a start that got stuck): it waits for
/// that one to go.
pub(crate) const TAKES_OVER: &str = "--takes-over";
const TAKE_OVER_WAIT: Duration = Duration::from_secs(20);

/// What this copy holds: its mutex and its window.
#[derive(Default)]
struct Held {
    mutex: usize,
    window: usize,
}
static HELD: Mutex<Held> = Mutex::new(Held { mutex: 0, window: 0 });

/// Debug builds only: `MYLE_COPY=<name>` gives a copy a place of its own, so
/// one with made-up data (`APPDATA`, `LOCALAPPDATA` and `TEMP` set to other
/// folders) can be tried beside the installed MYLE. It leaves the browsers'
/// registration alone as well, and answers only a browser started with the same
/// `MYLE_COPY` (`passwords::browser`).
pub(crate) fn trial() -> Option<String> {
    if !cfg!(debug_assertions) {
        return None;
    }
    std::env::var("MYLE_COPY").ok().filter(|name| !name.is_empty())
}
fn place() -> String {
    trial().map_or(IDENTIFIER.into(), |name| format!("{IDENTIFIER}-{name}"))
}
fn held() -> std::sync::MutexGuard<'static, Held> {
    HELD.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// Whether this launch goes on as the running MYLE. `false`: another copy has
/// been given its arguments, or cannot be reached and must not be doubled
/// (two copies would share the same data and web view profile).
pub(crate) fn claim() -> bool {
    let takes_over = std::env::args_os().any(|arg| arg == TAKES_OVER);
    let started = Instant::now();
    loop {
        if let Some(mutex) = take_mutex(&place()) {
            held().mutex = mutex as usize;
            return true;
        }
        let waited = started.elapsed();
        if !(takes_over && waited < TAKE_OVER_WAIT) {
            match hand_over(&place()) {
                Told::Yes => return false,
                Told::Busy => return replace_hung(),
                // Its window comes a moment after its mutex.
                Told::NotListening if waited > PATIENCE => return false,
                Told::NotListening => {}
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
}

/// The named mutex, unless another copy has it.
fn take_mutex(name: &str) -> Option<HANDLE> {
    let name = wide(&format!("{name}-sim"));
    // SAFETY: `name` is NUL-terminated and outlives the calls; what is opened here is closed.
    unsafe {
        // Asked for by looking only: a copy run as administrator refuses every other access.
        let theirs = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr());
        if !theirs.is_null() {
            CloseHandle(theirs);
            return None;
        }
        if GetLastError() == ERROR_ACCESS_DENIED {
            return None;
        }
        let mine = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
        if mine.is_null() {
            return None;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(mine);
            return None;
        }
        Some(mine)
    }
}

fn listener(name: &str) -> HWND {
    let (class, title) = (wide(&format!("{name}-sic")), wide(&format!("{name}-siw")));
    // SAFETY: both strings are NUL-terminated and outlive the call.
    unsafe { FindWindowW(class.as_ptr(), title.as_ptr()) }
}

#[derive(Debug, PartialEq)]
enum Told {
    Yes,
    NotListening,
    /// It is there and does not answer.
    Busy,
}
/// Gives this launch's folder and arguments to the running copy.
fn hand_over(name: &str) -> Told {
    let args: Vec<String> = std::env::args_os().map(|arg| arg.to_string_lossy().into_owned()).collect();
    tell(listener(name), &args)
}
fn tell(window: HWND, args: &[String]) -> Told {
    if window.is_null() {
        return Told::NotListening;
    }
    let folder = std::env::current_dir().map(|dir| dir.to_string_lossy().into_owned()).unwrap_or_default();
    let mut text = format!("{folder}|{}", args.join("|")).into_bytes();
    text.push(0);
    let data = COPYDATASTRUCT { dwData: LAUNCH, cbData: text.len() as u32, lpData: text.as_mut_ptr().cast() };
    let mut answer = 0usize;
    // SAFETY: `data` and the text it points at outlive the call, which returns once the other copy has read them (or the time is up).
    unsafe {
        // Windows lets this launch bring a window to the front, but not the copy that waits in the tray: it is given that right.
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        if pid != 0 {
            AllowSetForegroundWindow(pid);
        }
        let sent = SendMessageTimeoutW(
            window,
            WM_COPYDATA,
            0,
            &raw const data as LPARAM,
            SMTO_NORMAL,
            PATIENCE.as_millis() as u32,
            &mut answer,
        );
        match sent {
            0 if GetLastError() == ERROR_TIMEOUT => Told::Busy,
            // It closed while it was being told.
            0 => Told::NotListening,
            _ => Told::Yes,
        }
    }
}

/// The running copy does not answer. A shortcut that does nothing is the
/// worst of all: the user says whether it is closed for a new start.
fn replace_hung() -> bool {
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject};
    let window = listener(&place());
    let mut pid = 0;
    // SAFETY: a plain query; a window that is gone leaves 0.
    unsafe { GetWindowThreadProcessId(window, &mut pid) };
    if pid == 0 {
        return false;
    }
    let close = crate::message_box::ask(
        "MYLE is open but does not answer",
        "It may only be busy: wait a little and try again.\n\nClose it and start MYLE anew? What it was doing stops.",
    );
    if !close {
        return false;
    }
    // SAFETY: the handle is closed below. Only a program of the same name as this one is stopped.
    unsafe {
        let same = crate::processes::program_of(pid)
            .zip(std::env::current_exe().ok())
            .is_some_and(|(theirs, ours)| theirs.file_name().zip(ours.file_name()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b)));
        let process = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, pid);
        if !same || process.is_null() {
            return false;
        }
        TerminateProcess(process, 1);
        WaitForSingleObject(process, 5_000);
        CloseHandle(process);
    }
    let Some(mutex) = take_mutex(&place()) else { return false };
    held().mutex = mutex as usize;
    true
}

type Heard = Box<dyn Fn(Vec<String>)>;

/// Listens for later launches from now on. On the main thread, whose message
/// loop delivers them; `heard` gets their arguments, the program first.
pub(crate) fn listen(app: &AppHandle) {
    let handle = app.clone();
    let window = open_listener(&place(), Box::new(move |args| crate::launched_again(&handle, &args)));
    held().window = window as usize;
}

fn open_listener(name: &str, heard: Heard) -> HWND {
    let (class, title) = (wide(&format!("{name}-sic")), wide(&format!("{name}-siw")));
    let heard = Box::into_raw(Box::new(heard));
    // SAFETY: the strings and the class outlive the calls; `heard` belongs to the window from here on and is freed with it (WM_NCDESTROY).
    unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        let kind = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(hear),
            hInstance: module,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        // Registered already after an update that did not open: the same class serves.
        RegisterClassExW(&kind);
        let window = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            module,
            std::ptr::null(),
        );
        if window.is_null() {
            drop(Box::from_raw(heard));
            return window;
        }
        SetWindowLongPtrW(window, GWLP_USERDATA, heard as isize);
        // A copy run as administrator (from an elevated setup or terminal) would otherwise not hear an ordinary launch: Windows drops its message, the shortcut ends without a word and the window stays where it was. Only this message, only to this window, which opens MYLE or one of its pages.
        ChangeWindowMessageFilterEx(window, WM_COPYDATA, MSGFLT_ALLOW, std::ptr::null_mut());
        window
    }
}

unsafe extern "system" fn hear(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: called by Windows with a message for a window of `open_listener`; the pointer kept with it is set right after it is made and cleared when it goes.
    unsafe {
        match message {
            WM_COPYDATA => {
                let heard = GetWindowLongPtrW(window, GWLP_USERDATA) as *const Heard;
                let data = lparam as *const COPYDATASTRUCT;
                if !heard.is_null() && !data.is_null() && (*data).dwData == LAUNCH && !(*data).lpData.is_null() {
                    let length = ((*data).cbData as usize).min(LONGEST);
                    let bytes = std::slice::from_raw_parts((*data).lpData.cast::<u8>(), length);
                    (*heard)(arguments(bytes));
                }
                1
            }
            WM_NCDESTROY => {
                let heard = SetWindowLongPtrW(window, GWLP_USERDATA, 0) as *mut Heard;
                if !heard.is_null() {
                    drop(Box::from_raw(heard));
                }
                DefWindowProcW(window, message, wparam, lparam)
            }
            _ => DefWindowProcW(window, message, wparam, lparam),
        }
    }
}
/// The arguments out of a launch's message, without the folder it came from.
fn arguments(message: &[u8]) -> Vec<String> {
    let text = message.split(|byte| *byte == 0).next().unwrap_or_default();
    String::from_utf8_lossy(text).split('|').skip(1).map(str::to_string).collect()
}

/// Gives the place up: the next copy to start goes on by itself. On the main
/// thread, which owns the window.
pub(crate) fn let_go_here() {
    let Held { mutex, window } = std::mem::take(&mut *held());
    // SAFETY: both are this copy's own, taken out of `HELD` so they are used once.
    unsafe {
        if window != 0 {
            DestroyWindow(window as HWND);
        }
        if mutex != 0 {
            CloseHandle(mutex as HANDLE);
        }
    }
}
/// `let_go_here` from any thread.
pub(crate) async fn let_go(app: &AppHandle) -> Result<(), String> {
    on_main_thread(app, let_go_here).await
}
/// Takes the place back after `let_go`, when the copy it was meant for did
/// not stay.
pub(crate) async fn take_back(app: &AppHandle) -> Result<(), String> {
    let handle = app.clone();
    on_main_thread(app, move || {
        if held().mutex == 0
            && let Some(mutex) = take_mutex(&place())
        {
            held().mutex = mutex as usize;
            listen(&handle);
        }
    })
    .await
}
async fn on_main_thread(app: &AppHandle, work: impl FnOnce() + Send + 'static) -> Result<(), String> {
    let (done, finished) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        work();
        let _ = done.send(());
    })
    .map_err(|error| error.to_string())?;
    finished.await.map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MSG, PM_REMOVE, PeekMessageW};

    /// A name of its own: under MYLE's, a MYLE started during the test would think it runs already.
    fn name() -> String {
        format!("MYLE-test-{}", uuid::Uuid::new_v4().simple())
    }
    #[test]
    fn it_is_named_after_the_apps_identifier() {
        let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(config["identifier"], IDENTIFIER);
    }
    #[test]
    fn only_one_copy_holds_the_place_until_it_lets_go() {
        let name = name();
        let mine = take_mutex(&name).expect("nobody has it");
        assert!(take_mutex(&name).is_none());
        // SAFETY: the handle made above.
        unsafe { CloseHandle(mine) };
        let again = take_mutex(&name).expect("free once more");
        // SAFETY: the handle made above.
        unsafe { CloseHandle(again) };
    }
    #[test]
    fn a_launch_hands_its_arguments_to_the_copy_that_listens() {
        let name = name();
        assert_eq!(tell(listener(&name), &[]), Told::NotListening);
        let (heard, launches) = std::sync::mpsc::channel();
        let (ready, listening) = std::sync::mpsc::channel();
        let (stop, stopped) = std::sync::mpsc::channel::<()>();
        let listens = name.clone();
        let copy = std::thread::spawn(move || {
            let window = open_listener(&listens, Box::new(move |args| heard.send(args).unwrap()));
            ready.send(window as usize).unwrap();
            // SAFETY: an ordinary message loop for this thread's window, which it destroys at the end.
            unsafe {
                let mut message: MSG = std::mem::zeroed();
                while stopped.try_recv() != Err(std::sync::mpsc::TryRecvError::Disconnected) {
                    while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                        DispatchMessageW(&message);
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                DestroyWindow(window);
            }
        });
        let window = listening.recv().unwrap();
        assert_eq!(listener(&name) as usize, window);
        let args = ["MYLE.exe".to_string(), "--open-game-saves".into(), "Θωμάς".into()];
        assert_eq!(tell(window as HWND, &args), Told::Yes);
        assert_eq!(launches.recv_timeout(Duration::from_secs(5)).unwrap(), args);
        drop(stop);
        copy.join().unwrap();
        assert!(listener(&name).is_null());
        assert!(launches.recv().is_err(), "what it kept goes with its window");
    }
    #[test]
    fn a_launchs_message_reads_as_its_arguments() {
        assert_eq!(arguments(b"C:\\Users\\Me|MYLE.exe|--open|x\0rest"), ["MYLE.exe", "--open", "x"]);
        assert_eq!(arguments(b"C:\\|MYLE.exe\0"), ["MYLE.exe"]);
        assert!(arguments(b"").is_empty() && arguments(b"folder only").is_empty());
    }
}
