//! Closes other programs the way Windows does when it shuts down: through the Restart Manager, which setups use to free
//! the files they replace. A program is asked to end and gets time to save. That also ends one that only hides next to
//! the clock when its window is closed; whatever stays after that is ended.
//!
//! Nothing here asks the user: whoever calls it already did, by the program's name.
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
use windows_sys::Win32::System::RestartManager::{
    CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RM_UNIQUE_PROCESS, RmEndSession, RmGetList, RmRegisterResources, RmShutdown,
    RmStartSession,
};
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, TerminateProcess,
};

use crate::processes::{self, Process};

/// How long a program gets to end by itself.
const PATIENCE: Duration = Duration::from_secs(7);
/// How long Windows may take to clear away one that was ended.
const AFTER_THE_END: Duration = Duration::from_secs(4);
/// A folder can hold thousands of files; the first ones say who uses it.
const FILES_ASKED: usize = 400;

/// Ended when dropped.
struct Session(u32);
impl Session {
    fn start() -> Option<Self> {
        let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
        let mut session = 0;
        // SAFETY: the key has the room Windows asks for.
        (unsafe { RmStartSession(&mut session, 0, key.as_mut_ptr()) } == 0).then_some(Self(session))
    }
    fn with_files(files: &[PathBuf]) -> Option<Self> {
        use std::os::windows::ffi::OsStrExt;
        let session = Self::start()?;
        let names: Vec<Vec<u16>> = files.iter().map(|file| file.as_os_str().encode_wide().chain(Some(0)).collect()).collect();
        let names: Vec<*const u16> = names.iter().map(|name| name.as_ptr()).collect();
        // SAFETY: the names outlive the call, and each ends with a zero.
        let added = unsafe { RmRegisterResources(session.0, names.len() as u32, names.as_ptr(), 0, std::ptr::null(), 0, std::ptr::null()) };
        (added == 0).then_some(session)
    }
    fn with_programs(ids: &[u32]) -> Option<Self> {
        let session = Self::start()?;
        let programs: Vec<RM_UNIQUE_PROCESS> =
            ids.iter().filter_map(|&id| Some(RM_UNIQUE_PROCESS { dwProcessId: id, ProcessStartTime: started(id)? })).collect();
        // SAFETY: the list outlives the call.
        let added = !programs.is_empty()
            && unsafe { RmRegisterResources(session.0, 0, std::ptr::null(), programs.len() as u32, programs.as_ptr(), 0, std::ptr::null()) } == 0;
        added.then_some(session)
    }
    /// The programs that use what the session is about.
    fn users(&self) -> Vec<RM_PROCESS_INFO> {
        let (mut needed, mut reason) = (0u32, 0u32);
        // The first call only says how many there are, and one may start in between.
        for _ in 0..4 {
            let mut count = needed + 2;
            let mut list = vec![RM_PROCESS_INFO::default(); count as usize];
            // SAFETY: `count` is the room `list` has.
            match unsafe { RmGetList(self.0, &mut needed, &mut count, list.as_mut_ptr(), &mut reason) } {
                0 => {
                    list.truncate(count as usize);
                    return list;
                }
                windows_sys::Win32::Foundation::ERROR_MORE_DATA => {}
                _ => break,
            }
        }
        Vec::new()
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: the session is this one's own.
        unsafe { RmEndSession(self.0) };
    }
}
/// When a program started: with its number, that names it for good.
fn started(id: u32) -> Option<FILETIME> {
    // SAFETY: the handle is closed below, and the times are locals.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return None;
        }
        let mut times = [FILETIME::default(); 4];
        let [at, exit, kernel, user] = &mut times;
        let known = GetProcessTimes(process, at, exit, kernel, user) != 0;
        CloseHandle(process);
        known.then_some(times[0])
    }
}
/// Ends a program there and then.
pub fn end(id: u32) {
    // SAFETY: the handle is closed below.
    unsafe {
        let process = OpenProcess(PROCESS_TERMINATE, 0, id);
        if !process.is_null() {
            TerminateProcess(process, 0);
            CloseHandle(process);
        }
    }
}
/// The programs that have one of `files` open, MYLE left out: the number of each, and its name for people.
pub fn holding(files: &[PathBuf]) -> Vec<(u32, String)> {
    if files.is_empty() {
        return Vec::new();
    }
    let users = Session::with_files(files).map(|session| session.users()).unwrap_or_default();
    users
        .iter()
        .filter(|user| user.Process.dwProcessId != std::process::id())
        .map(|user| {
            let length = user.strAppName.iter().position(|&unit| unit == 0).unwrap_or(user.strAppName.len());
            (user.Process.dwProcessId, String::from_utf16_lossy(&user.strAppName[..length]).trim().to_string())
        })
        .collect()
}
/// The names of the programs that have `path`, or something in it, open: each once.
pub fn holders(path: &Path) -> Vec<String> {
    let mut files = Vec::new();
    let mut folders = std::collections::VecDeque::from([path.to_path_buf()]);
    while let Some(at) = folders.pop_front().filter(|_| files.len() < FILES_ASKED) {
        match std::fs::read_dir(&at) {
            Ok(entries) => {
                for entry in entries.flatten() {
                    match entry.file_type() {
                        Ok(kind) if kind.is_dir() => folders.push_back(entry.path()),
                        Ok(kind) if kind.is_file() => files.push(entry.path()),
                        _ => {}
                    }
                }
            }
            Err(_) => files.push(at),
        }
    }
    files.truncate(FILES_ASKED);
    let mut names: Vec<String> = holding(&files).into_iter().map(|(_, name)| name).filter(|name| !name.is_empty()).collect();
    names.sort();
    names.dedup();
    names
}
/// Waits until nobody has `path`, or something in it, open any more; not longer than a few seconds.
pub fn wait_for(path: &Path) {
    let until = Instant::now() + AFTER_THE_END;
    while Instant::now() < until && !holders(path).is_empty() {
        std::thread::sleep(Duration::from_millis(250));
    }
}
/// Whether every copy of `name` is gone before `patience` is over.
fn gone_within(name: &str, patience: Duration) -> bool {
    let until = Instant::now() + patience;
    loop {
        if processes::here(name).is_empty() {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
/// Asks the programs to end, gives them their time, and ends the ones that stay.
fn ask_then_end(name: &str, open: &[Process], patience: Duration) {
    // The first of each family: a browser's helpers go with the one that started them.
    let first: Vec<u32> = open.iter().filter(|one| !open.iter().any(|other| other.id == one.parent)).map(|one| one.id).collect();
    let session = Session::with_programs(&first);
    std::thread::scope(|scope| {
        if let Some(session) = &session {
            // Windows waits half a minute for one that stays, on a thread of its own here: it comes back once they are gone.
            // SAFETY: the session outlives the thread, which the scope waits for.
            scope.spawn(|| unsafe { RmShutdown(session.0, 0, None) });
            gone_within(name, patience);
        }
        for one in processes::here(name) {
            end(one.id);
        }
    });
}
/// Closes every copy of `name` (`Discord.exe`) this user has open, and waits until they are gone: call it from a
/// blocking thread. `label` is what people call it. On `Err` it is still open, with the reason.
pub fn close(name: &str, label: &str) -> Result<(), String> {
    close_within(name, label, PATIENCE)
}
fn close_within(name: &str, label: &str, patience: Duration) -> Result<(), String> {
    let open = processes::here(name);
    if open.is_empty() {
        return Ok(());
    }
    if name.eq_ignore_ascii_case("steam.exe") {
        if crate::game_saves::watch::steam_game() {
            return Err("A game is open in Steam, so it stays. Close the game first.".into());
        }
        // Steam has a way out of its own.
        if let Some(steam) = open.iter().find_map(|one| processes::program_of(one.id))
            && std::process::Command::new(steam).arg("-shutdown").spawn().is_ok()
            && gone_within(name, patience)
        {
            return Ok(());
        }
    }
    ask_then_end(name, &processes::here(name), patience);
    if gone_within(name, AFTER_THE_END) { Ok(()) } else { Err(format!("{label} did not close. Close it from its icon next to the clock, then try again.")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, PostQuitMessage, RegisterClassW, WM_CLOSE, WM_DESTROY,
        WM_ENDSESSION, WM_QUERYENDSESSION, WNDCLASSW, WS_OVERLAPPEDWINDOW,
    };

    const KIND: &str = "MYLE_TEST_PROGRAM";
    const FOLDER: &str = "MYLE_TEST_FOLDER";

    fn note(what: &str) {
        let _ = std::fs::write(PathBuf::from(std::env::var_os(FOLDER).unwrap()).join(what), what);
    }
    /// `hides`: a program that stays next to the clock whatever it is told.
    unsafe extern "system" fn window(at: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        let hides = std::env::var(KIND).is_ok_and(|kind| kind == "hides");
        match message {
            WM_QUERYENDSESSION => {
                note("asked");
                1
            }
            WM_ENDSESSION | WM_CLOSE if hides => 0,
            WM_ENDSESSION | WM_DESTROY => {
                // SAFETY: ends this thread's own loop.
                unsafe { PostQuitMessage(0) };
                0
            }
            // SAFETY: what Windows does with every other message.
            _ => unsafe { DefWindowProcW(at, message, w, l) },
        }
    }
    /// Another program: this test's own file under a name of its own, with a window nobody sees.
    struct Program {
        name: String,
        file: PathBuf,
        folder: PathBuf,
        child: std::process::Child,
    }
    impl Program {
        fn start(kind: &str) -> Self {
            let me = std::env::current_exe().unwrap();
            let name = format!("myle-test-{}.exe", uuid::Uuid::new_v4().simple());
            let file = me.with_file_name(&name);
            std::fs::hard_link(&me, &file).unwrap();
            let folder = crate::test_dirs::temp_dir("closing");
            let child = std::process::Command::new(&file)
                .args(["--exact", "closing::tests::another_program", "--ignored", "--nocapture"])
                .env(KIND, kind)
                .env(FOLDER, &folder)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap();
            let program = Self { name, file, folder, child };
            assert!((0..100).any(|_| program.noted("ready") || { std::thread::sleep(Duration::from_millis(50)); false }), "the other program did not start");
            program
        }
        fn noted(&self, what: &str) -> bool {
            self.folder.join(what).exists()
        }
    }
    impl Drop for Program {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
            let _ = std::fs::remove_file(&self.file);
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }
    #[test]
    #[ignore = "the other program of the tests below, not a test"]
    fn another_program() {
        if std::env::var_os(KIND).is_none() {
            return;
        }
        let folder = PathBuf::from(std::env::var_os(FOLDER).unwrap());
        // Nobody else may touch it while this runs.
        let held = std::os::windows::fs::OpenOptionsExt::share_mode(std::fs::OpenOptions::new().create(true).truncate(true).write(true), 0).open(folder.join("held.log")).unwrap();
        let class: Vec<u16> = "MYLE test\0".encode_utf16().collect();
        // SAFETY: a window of this program's own, hidden, and its message loop.
        unsafe {
            let wanted = WNDCLASSW { lpfnWndProc: Some(window), lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
            RegisterClassW(&wanted);
            let own = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), WS_OVERLAPPEDWINDOW, 0, 0, 10, 10, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null());
            assert!(!own.is_null());
            note("ready");
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                DispatchMessageW(&message);
            }
        }
        drop(held);
        note("ended by itself");
    }
    #[test]
    fn a_program_is_asked_and_ends_by_itself() {
        let program = Program::start("ends");
        assert_eq!(close(&program.name, "The test"), Ok(()));
        assert!(program.noted("asked") && program.noted("ended by itself"));
        assert!(processes::here(&program.name).is_empty());
        assert_eq!(close(&program.name, "The test"), Ok(()), "one that is not open is closed already");
    }
    #[test]
    fn one_that_only_hides_is_ended_once_it_had_its_time() {
        let program = Program::start("hides");
        assert_eq!(close_within(&program.name, "The test", Duration::from_secs(2)), Ok(()));
        assert!(program.noted("asked"), "it was asked first");
        assert!(!program.noted("ended by itself"));
        assert!(processes::here(&program.name).is_empty());
    }
    #[test]
    fn who_holds_a_file_in_a_folder_is_known() {
        let program = Program::start("ends");
        let held = program.folder.join("held.log");
        assert_eq!(holding(std::slice::from_ref(&held)).iter().map(|(id, _)| *id).collect::<Vec<_>>(), [program.child.id()]);
        assert_eq!(holders(&program.folder).len(), 1);
        assert_eq!(holders(&held).len(), 1);
        // It goes while somebody waits for the folder.
        std::thread::scope(|scope| {
            scope.spawn(|| wait_for(&program.folder));
            close(&program.name, "The test").unwrap();
        });
        assert!(holders(&program.folder).is_empty() && holders(&held).is_empty());
    }
}
