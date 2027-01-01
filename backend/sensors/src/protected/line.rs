//! The line on which MYLE Sensors speaks. Only one account can listen, from
//! this PC, one at a time, and nobody can say anything into it.
use std::io;
use std::ptr::null_mut;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, GetLastError, HANDLE, INVALID_HANDLE_VALUE, LocalFree, WAIT_OBJECT_0};
use windows_sys::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_OUTBOUND, WriteFile};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT};
use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, WaitForSingleObject};
use crate::device::Open;
use crate::wire::greeting;

/// Whoever listens and does not take what is said for so long has gone to sleep.
const PATIENCE: Duration = Duration::from_secs(5);
const ROOM: u32 = 16 * 1024;

/// An account of a person: `S-1-5-21-…` on this PC or its network, `S-1-12-1-…` of Microsoft's cloud. Not a group,
/// and nothing that could be more than a name where it is put into a rule.
pub(crate) fn is_account(text: &str) -> bool {
    let parts = text.strip_prefix("S-1-5-21-").or_else(|| text.strip_prefix("S-1-12-1-"));
    parts.is_some_and(|rest| rest.len() <= 60 && rest.split('-').count() == 4 && rest.split('-').all(|part| !part.is_empty() && part.parse::<u32>().is_ok()))
}
/// Windows and administrators do as they like; the account reads. Nobody comes in from another PC.
fn rule(account: &str) -> String {
    format!("D:P(D;;GA;;;NU)(A;;GA;;;SY)(A;;GA;;;BA)(A;;FR;;;{account})")
}
/// A name for Windows, with a zero at its end.
pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// Something that is told once, and stays told.
pub(crate) struct Signal(Open);
// SAFETY: an event is there to be told by one thread and waited for by another.
unsafe impl Sync for Signal {}
impl Signal {
    pub(crate) fn new() -> io::Result<Self> {
        // SAFETY: no attributes and no name.
        let event = unsafe { CreateEventW(null_mut(), 1, 0, null_mut()) };
        if event.is_null() { Err(io::Error::last_os_error()) } else { Ok(Self(Open(event))) }
    }
    pub(crate) fn tell(&self) {
        // SAFETY: open as long as this is.
        unsafe { SetEvent(self.0.0) };
    }
    fn handle(&self) -> HANDLE {
        self.0.0
    }
    /// `false`: it was told meanwhile, or before.
    fn pause(&self, time: Duration) -> bool {
        // SAFETY: the event is open.
        unsafe { WaitForSingleObject(self.handle(), time.as_millis() as u32) != WAIT_OBJECT_0 }
    }
}

#[derive(Debug, PartialEq)]
enum Waited {
    Done,
    Stopped,
    Late,
}
pub(crate) struct Line {
    pipe: Open,
    done: Signal,
}
impl Line {
    /// Fails if somebody else has taken the name already.
    pub(crate) fn open(name: &str, account: &str) -> io::Result<Self> {
        if !is_account(account) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let (name, rule) = (wide(name), wide(&rule(account)));
        let mut descriptor = null_mut();
        // SAFETY: both texts end with a zero; the descriptor lives until it is freed below.
        unsafe {
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(rule.as_ptr(), SDDL_REVISION_1, &mut descriptor, null_mut()) == 0 {
                return Err(io::Error::last_os_error());
            }
            let attributes = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: descriptor, bInheritHandle: 0 };
            let how = PIPE_ACCESS_OUTBOUND | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE;
            let pipe = CreateNamedPipeW(name.as_ptr(), how, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 1, ROOM, 0, 0, &attributes);
            let error = io::Error::last_os_error();
            LocalFree(descriptor);
            if pipe == INVALID_HANDLE_VALUE { Err(error) } else { Ok(Self { pipe: Open(pipe), done: Signal::new()? }) }
        }
    }
    /// Begins something that Windows goes on with by itself, and waits for the end of it. Nothing of it is left when this returns.
    fn wait(&self, stop: &Signal, patience: Duration, begin: impl FnOnce(HANDLE, *mut OVERLAPPED) -> i32) -> io::Result<Waited> {
        let mut work = OVERLAPPED { hEvent: self.done.handle(), ..Default::default() };
        let mut length = 0;
        // SAFETY: `work` and what `begin` hands over stay where they are until the work has ended or was called off and has ended.
        unsafe {
            if begin(self.pipe.0, &mut work) == 0 {
                match GetLastError() {
                    ERROR_IO_PENDING => {}
                    ERROR_PIPE_CONNECTED => return Ok(Waited::Done),
                    error => return Err(io::Error::from_raw_os_error(error as i32)),
                }
            }
            let ends = [stop.handle(), self.done.handle()];
            let why = match WaitForMultipleObjects(2, ends.as_ptr(), 0, patience.as_millis() as u32) {
                WAIT_OBJECT_0 => Waited::Stopped,
                one if one == WAIT_OBJECT_0 + 1 => Waited::Done,
                _ => Waited::Late,
            };
            if why != Waited::Done {
                CancelIoEx(self.pipe.0, &work);
            }
            let ended = GetOverlappedResult(self.pipe.0, &work, &mut length, 1) != 0;
            match why {
                Waited::Done if !ended => Err(io::Error::last_os_error()),
                // In the last moment, before it was called off: whoever came just then is not sent away.
                Waited::Late if ended => Ok(Waited::Done),
                why => Ok(why),
            }
        }
    }
    fn say(&self, stop: &Signal, text: &str) -> bool {
        let said = self.wait(stop, PATIENCE, |pipe, work| {
            // SAFETY: `text` outlives the wait, and so do the pipe and `work`.
            unsafe { WriteFile(pipe, text.as_ptr(), text.len() as u32, null_mut(), work) }
        });
        matches!(said, Ok(Waited::Done))
    }
    /// Tells whoever comes `what` there is to say, every `every`, until it is told to stop or nobody has listened for `idle`.
    /// For nobody nothing is looked at.
    pub(crate) fn speak(&self, stop: &Signal, idle: Duration, every: Duration, mut what: impl FnMut() -> String) -> io::Result<()> {
        loop {
            let came = self.wait(stop, idle, |pipe, work| {
                // SAFETY: the pipe is open, and `work` outlives the wait.
                unsafe { ConnectNamedPipe(pipe, work) }
            });
            match came {
                Ok(Waited::Done) => {}
                Ok(Waited::Stopped | Waited::Late) => return Ok(()),
                // Came and has gone again.
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {}
                Err(error) => return Err(error),
            }
            if self.say(stop, &greeting()) {
                loop {
                    let began = Instant::now();
                    if !self.say(stop, &what()) || !stop.pause(every.saturating_sub(began.elapsed())) {
                        break;
                    }
                }
            }
            // SAFETY: the pipe is open. Whoever still listens hears no more.
            unsafe { DisconnectNamedPipe(self.pipe.0) };
            if !stop.pause(Duration::ZERO) {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
    use super::*;
    use crate::wire::greets;

    const FAST: Duration = Duration::from_millis(20);
    const NOBODY: &str = "S-1-5-21-1-2-3-1001";

    /// The account the tests run as.
    fn me() -> String {
        let said = std::process::Command::new(r"C:\Windows\System32\whoami.exe").args(["/user", "/fo", "csv", "/nh"]).output().unwrap();
        String::from_utf8_lossy(&said.stdout).trim().rsplit(',').next().unwrap().trim_matches('"').to_owned()
    }
    struct Trial {
        name: String,
        stop: Arc<Signal>,
        looks: Arc<AtomicU32>,
        speaks: Option<std::thread::JoinHandle<io::Result<()>>>,
    }
    impl Trial {
        fn new(account: &str, idle: Duration) -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let name = format!(r"\\.\pipe\myle-sensors-test-{}-{}", std::process::id(), NEXT.fetch_add(1, SeqCst));
            let line = Line::open(&name, account).unwrap();
            let (stop, looks) = (Arc::new(Signal::new().unwrap()), Arc::new(AtomicU32::new(0)));
            let speaks = {
                let (stop, looks) = (stop.clone(), looks.clone());
                std::thread::spawn(move || {
                    line.speak(&stop, idle, FAST, || {
                        looks.fetch_add(1, SeqCst);
                        "100 41\n".into()
                    })
                })
            };
            Self { name, stop, looks, speaks: Some(speaks) }
        }
        fn listen(&self) -> io::Result<std::fs::File> {
            std::fs::File::open(&self.name)
        }
        fn ends(&mut self) -> Duration {
            let began = Instant::now();
            self.speaks.take().unwrap().join().unwrap().unwrap();
            began.elapsed()
        }
    }
    /// Somebody comes a moment after the last one has gone.
    fn soon(trial: &Trial) -> std::fs::File {
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            match trial.listen() {
                Ok(file) => return file,
                Err(error) => assert!(Instant::now() < until, "{error}"),
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn whoever_may_listen_hears_a_line_after_the_other() {
        let mut trial = Trial::new(&me(), Duration::from_secs(20));
        for _ in 0..2 {
            let mut lines = BufReader::new(soon(&trial)).lines().map(Result::unwrap);
            assert_eq!(greets(&lines.next().unwrap()), Some(true));
            for _ in 0..3 {
                assert_eq!(lines.next().unwrap(), "100 41");
            }
            drop(lines);
            std::thread::sleep(FAST * 10);
            let looks = trial.looks.load(SeqCst);
            std::thread::sleep(FAST * 5);
            assert_eq!(trial.looks.load(SeqCst), looks, "in between it looks at nothing");
        }
        trial.stop.tell();
        assert!(trial.ends() < Duration::from_secs(1));
        assert!(trial.listen().is_err());
    }
    #[test]
    fn nobody_can_say_anything_to_it() {
        let trial = Trial::new(&me(), Duration::from_secs(20));
        assert!(std::fs::OpenOptions::new().write(true).open(&trial.name).is_err());
        assert!(std::fs::OpenOptions::new().read(true).write(true).open(&trial.name).is_err());
        let mut listens = soon(&trial);
        assert!(listens.write(b"stop\n").is_err());
        let mut some = [0; 8];
        listens.read_exact(&mut some).unwrap();
        trial.stop.tell();
    }
    #[test]
    fn it_ends_by_itself_when_nobody_listens() {
        let mut trial = Trial::new(&me(), Duration::from_millis(150));
        assert!(trial.ends() < Duration::from_secs(2));
        assert_eq!(trial.looks.load(SeqCst), 0, "nothing was read for nobody");
        // One who has stopped to listen counts as nobody a little later.
        let mut trial = Trial::new(&me(), Duration::from_millis(300));
        drop(soon(&trial));
        assert!(trial.ends() < Duration::from_secs(3));
    }
    #[test]
    fn the_name_can_be_taken_only_once_and_only_for_a_person() {
        let name = format!(r"\\.\pipe\myle-sensors-test-{}-taken", std::process::id());
        let first = Line::open(&name, NOBODY).unwrap();
        assert!(Line::open(&name, NOBODY).is_err(), "somebody who was there first would be noticed");
        drop(first);
        for wrong in ["", "S-1-1-0", "S-1-5-11", "S-1-5-32-544", "S-1-5-21-1-2-3", "S-1-5-21-1-2-3-1001)(A;;GA;;;WD", "S-1-5-21-1-2-3-", "WD", "S-1-5-21-1-2-3-x"] {
            assert!(!is_account(wrong) && Line::open(&name, wrong).is_err(), "{wrong}");
        }
        assert!(is_account("S-1-5-21-2729204491-2569898911-1509982755-1001") && is_account("S-1-12-1-1-2-3-4"));
    }
    #[test]
    fn another_account_cannot_even_listen() {
        let me = me();
        // The rule, and what Windows makes of it.
        assert_eq!(rule(NOBODY), "D:P(D;;GA;;;NU)(A;;GA;;;SY)(A;;GA;;;BA)(A;;FR;;;S-1-5-21-1-2-3-1001)");
        assert!(is_account(&me), "{me}");
        let trial = Trial::new(NOBODY, Duration::from_secs(20));
        // An administrator could change the rule as well, and a runner is one: they can open a drive.
        if Open::as_administrator(r"\\.\PhysicalDrive0").is_none() {
            assert_eq!(trial.listen().unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        }
        trial.stop.tell();
    }
}
