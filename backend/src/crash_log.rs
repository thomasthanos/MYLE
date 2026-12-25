//! A panic is written down before its thread unwinds: `internal\crash.log`
//! in the local data folder keeps the latest ones (the one before is kept as
//! `crash.old.log` once the log grows past 256 KB), so a feature that failed
//! can be traced afterwards. Rust's own message still goes to stderr. Only
//! processes running as the user write it, never an elevated helper.
//!
//! A crash inside Windows' own files or a driver is no panic, and used to end
//! MYLE without a trace: `native_crash` adds a line for those too.
//!
//! The release build unwinds (`panic = "unwind"`): a panic ends the command
//! or thread it happened in, and the cleanup guards on the way (rollbacks,
//! zeroized keys) still run, instead of the whole app closing at once.
use std::io::Write;
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
const FILE: &str = "crash.log";
const OLD: &str = "crash.old.log";
const LIMIT: u64 = 256 * 1024;
/// How much of a panic's message is kept.
const MESSAGE_CHARS: usize = 2000;
/// Installs the hook, once, before anything else runs. An elevated helper
/// writes nothing: the folder belongs to the user, and an administrator
/// appending to (or renaming) files there would follow any link planted in
/// it.
pub fn install() {
    if crate::elevated_pipe::is_elevated(std::process::id()) {
        return;
    }
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(folder) = folder() {
            let _ = append(&folder, &entry(info, SystemTime::now()));
        }
        default(info);
    }));
    native::install();
}
/// Crashes that never reach Rust: an access violation in `shell32.dll`, say.
/// The process is already broken by then, so this uses no memory of the heap,
/// takes no lock, and leaves everything else to Windows.
mod native {
    use std::fmt::Write;
    use std::sync::atomic::{AtomicPtr, Ordering};
    use windows_sys::Win32::Foundation::{CloseHandle, HMODULE, INVALID_HANDLE_VALUE, SYSTEMTIME};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_APPEND_DATA, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_ALWAYS, WriteFile};
    use windows_sys::Win32::System::Diagnostics::Debug::{EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS, SetUnhandledExceptionFilter};
    use windows_sys::Win32::System::LibraryLoader::{GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW};
    use windows_sys::Win32::System::SystemInformation::GetSystemTime;

    /// The log's path, ready to be opened.
    static FILE: AtomicPtr<u16> = AtomicPtr::new(std::ptr::null_mut());

    pub(super) fn install() {
        log_in(crate::storage::local_dir_for_now());
        // SAFETY: the function stays for the process's whole life.
        unsafe { SetUnhandledExceptionFilter(Some(crashed)) };
    }
    pub(super) fn log_in(data: Result<std::path::PathBuf, String>) {
        use std::os::windows::ffi::OsStrExt;
        let Ok(data) = data else { return };
        let path: Vec<u16> = super::internal(&data).join(super::FILE).as_os_str().encode_wide().chain(Some(0)).collect();
        // Never freed: a crash may be reading the one before. It is set twice at most.
        FILE.store(path.leak().as_mut_ptr(), Ordering::SeqCst);
    }
    /// A line put together on the stack; what does not fit is left out.
    pub(super) struct Line {
        pub(super) bytes: [u8; 512],
        pub(super) length: usize,
    }
    impl Write for Line {
        fn write_str(&mut self, text: &str) -> std::fmt::Result {
            let fits = text.len().min(self.bytes.len() - self.length);
            self.bytes[self.length..self.length + fits].copy_from_slice(&text.as_bytes()[..fits]);
            self.length += fits;
            Ok(())
        }
    }
    pub(super) fn describe(line: &mut Line, at: SYSTEMTIME, code: u32, module: &[u16], offset: usize) {
        let _ = write!(
            line,
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z MYLE {} (native crash) 0x{code:08X} in ",
            at.wYear, at.wMonth, at.wDay, at.wHour, at.wMinute, at.wSecond, at.wMilliseconds, env!("CARGO_PKG_VERSION"),
        );
        // Only the file's name: its folder may be the user's own.
        let name = module.rsplit(|&unit| unit == u16::from(b'\\')).next().unwrap_or(module);
        for letter in char::decode_utf16(name.iter().copied()) {
            let _ = line.write_char(letter.unwrap_or('?'));
        }
        let _ = writeln!(line, "+0x{offset:X}");
    }
    unsafe extern "system" fn crashed(info: *const EXCEPTION_POINTERS) -> i32 {
        // SAFETY: Windows hands over the crash's own record; every pointer is checked, and all buffers are on this stack.
        unsafe {
            let Some(record) = info.as_ref().and_then(|info| info.ExceptionRecord.as_ref()) else { return EXCEPTION_CONTINUE_SEARCH };
            let mut module: HMODULE = std::ptr::null_mut();
            let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
            GetModuleHandleExW(flags, record.ExceptionAddress.cast(), &mut module);
            let mut path = [0u16; 512];
            let length = if module.is_null() { 0 } else { GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32) } as usize;
            let mut at = std::mem::zeroed();
            GetSystemTime(&mut at);
            let mut line = Line { bytes: [0; 512], length: 0 };
            describe(&mut line, at, record.ExceptionCode as u32, &path[..length], (record.ExceptionAddress as usize).wrapping_sub(module as usize));
            let path = FILE.load(Ordering::SeqCst);
            if !path.is_null() {
                let file = CreateFileW(path, FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, std::ptr::null_mut());
                if file != INVALID_HANDLE_VALUE {
                    let mut written = 0;
                    WriteFile(file, line.bytes.as_ptr(), line.length as u32, &mut written, std::ptr::null_mut());
                    CloseHandle(file);
                }
            }
            EXCEPTION_CONTINUE_SEARCH
        }
    }
}
/// The data folder is settled (`storage::prepare`): crashes are written there from now on.
pub(crate) fn settled() {
    native::log_in(crate::storage::local_dir());
}
/// Something other than a panic that kept MYLE from working, in the same log.
pub(crate) fn note(what: &str, text: &str) {
    if let Some(folder) = folder() {
        let at = crate::project_backups::naming::iso_utc(SystemTime::now());
        let text = text.chars().take(MESSAGE_CHARS).collect::<String>().replace(['\r', '\n'], " ");
        let _ = append(&folder, &format!("{at} MYLE {} ({what}) failed: {text}\n", env!("CARGO_PKG_VERSION")));
    }
}
fn folder() -> Option<PathBuf> {
    Some(internal(&crate::storage::local_dir().ok()?))
}
fn internal(data: &Path) -> PathBuf {
    data.join("internal")
}
fn entry(info: &PanicHookInfo<'_>, at: SystemTime) -> String {
    let payload = info.payload();
    let message = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("(no message)");
    let place = info.location().map(|place| format!("{}:{}", place.file(), place.line())).unwrap_or_default();
    let thread = std::thread::current();
    // Which part of MYLE: the app, or a helper started with its flag.
    let role = crate::arguments().nth(1).filter(|flag| flag.starts_with("--")).unwrap_or_else(|| "app".into());
    format!(
        "{} MYLE {} ({role}, thread {}) panicked at {place}: {}\n",
        crate::project_backups::naming::iso_utc(at),
        env!("CARGO_PKG_VERSION"),
        thread.name().unwrap_or("unnamed"),
        message.chars().take(MESSAGE_CHARS).collect::<String>().replace(['\r', '\n'], " ")
    )
}
fn append(folder: &Path, line: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let file = folder.join(FILE);
    if std::fs::metadata(&file).is_ok_and(|meta| meta.len() > LIMIT) {
        let _ = std::fs::rename(&file, folder.join(OLD));
    }
    std::fs::OpenOptions::new().create(true).append(true).open(&file)?.write_all(line.as_bytes())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_native_crash_is_one_line_without_the_users_folders() {
        let mut line = native::Line { bytes: [0; 512], length: 0 };
        let at = windows_sys::Win32::Foundation::SYSTEMTIME { wYear: 2026, wMonth: 12, wDay: 5, wHour: 9, wMinute: 8, wSecond: 7, wMilliseconds: 6, ..Default::default() };
        let module: Vec<u16> = r"C:\Users\Someone\Θεία\shell32.dll".encode_utf16().collect();
        native::describe(&mut line, at, 0xC000_0005, &module, 0x1234);
        let text = std::str::from_utf8(&line.bytes[..line.length]).unwrap();
        assert_eq!(text, format!("2026-12-05T09:08:07.006Z MYLE {} (native crash) 0xC0000005 in shell32.dll+0x1234\n", env!("CARGO_PKG_VERSION")));
    }
    /// The real thing, in a process of its own that ends by writing to address 0.
    #[test]
    fn a_native_crash_reaches_the_log() {
        const CHILD: &str = "MYLE_TEST_NATIVE_CRASH";
        if std::env::var_os(CHILD).is_some() {
            use windows_sys::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode};
            // Not `install`: it leaves an administrator's process alone, and CI runs as one.
            native::install();
            let folder = folder().unwrap();
            std::fs::create_dir_all(&folder).unwrap();
            println!("log: {}", folder.join(FILE).display());
            // SAFETY: none, on purpose: the crash is what is tested. Windows shows no box for it.
            unsafe {
                SetErrorMode(SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS);
                std::ptr::write_volatile(std::hint::black_box(8usize) as *mut u32, 1);
            }
        }
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "crash_log::tests::a_native_crash_reaches_the_log", "--nocapture", "--test-threads=1"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(!output.status.success());
        let said = String::from_utf8_lossy(&output.stdout);
        let log = said.lines().find_map(|line| line.split("log: ").nth(1)).expect("the child says where its log is").trim();
        let text = std::fs::read_to_string(log).unwrap();
        assert!(text.contains("(native crash) 0xC0000005 in "), "{text}");
    }
    #[test]
    fn a_panic_is_written_down_and_a_long_log_is_put_aside() {
        let folder = std::env::temp_dir().join(format!("myle-crash-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        append(&folder, "first\n").unwrap();
        append(&folder, "second\n").unwrap();
        assert_eq!(std::fs::read_to_string(folder.join(FILE)).unwrap(), "first\nsecond\n");
        std::fs::write(folder.join(FILE), vec![b'x'; LIMIT as usize + 1]).unwrap();
        append(&folder, "third\n").unwrap();
        assert_eq!(std::fs::read_to_string(folder.join(FILE)).unwrap(), "third\n");
        assert_eq!(std::fs::metadata(folder.join(OLD)).unwrap().len(), LIMIT + 1);
        let _ = std::fs::remove_dir_all(&folder);
    }
    #[test]
    fn an_entry_names_the_place_the_thread_and_the_message_on_one_line() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let kept = seen.clone();
        let previous = std::panic::take_hook();
        // Other tests run meanwhile: only this test's thread is recorded.
        std::panic::set_hook(Box::new(move |info| {
            if std::thread::current().name() == Some("worker") {
                *kept.lock().unwrap() = entry(info, SystemTime::UNIX_EPOCH);
            }
        }));
        let _ = std::thread::Builder::new()
            .name("worker".into())
            .spawn(|| panic!("bad\nthing {}", 7))
            .unwrap()
            .join();
        std::panic::set_hook(previous);
        let line = seen.lock().unwrap().clone();
        assert!(line.starts_with("1970-01-01"), "{line}");
        assert!(line.contains("thread worker") && line.contains("crash_log.rs:") && line.ends_with("bad thing 7\n"), "{line}");
        assert_eq!(line.lines().count(), 1);
    }
}
