//! What MYLE Sensors tells: how hot the processor is. It is started when
//! somebody looks, by the account that it was approved for, and goes by itself
//! a minute after nobody does any more.
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::ptr::null;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{ERROR_SERVICE_ALREADY_RUNNING, GetLastError};
use windows_sys::Win32::Storage::FileSystem::{SECURITY_ANONYMOUS, SECURITY_SQOS_PRESENT};
use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows_sys::Win32::System::Services::{
    CloseServiceHandle, ControlService, OpenSCManagerW, OpenServiceW, QueryServiceStatusEx, SC_HANDLE, SC_MANAGER_CONNECT, SC_STATUS_PROCESS_INFO, SERVICE_CONTROL_STOP, SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START,
    SERVICE_STATUS, SERVICE_STATUS_PROCESS, SERVICE_STOP, StartServiceW,
};
use crate::board::Report;
use crate::cpu;
use crate::model::{Device, Reason, What};
use crate::protected::line::wide;
use crate::service;
use crate::threads::Source;
use crate::wire::{self, LONGEST_LINE, PIPE, greets};

/// From being started to its first word.
const BEGINS_WITHIN: Duration = Duration::from_secs(4);
/// What it said longer ago than this is not of now.
const OLD: Duration = Duration::from_millis(3500);
const TRY_AGAIN: Duration = Duration::from_secs(5);

static WANTED: AtomicBool = AtomicBool::new(false);
/// The one that is there speaks another version's language.
static OUTDATED: AtomicBool = AtomicBool::new(false);
/// Goes up when something may be different now, so that nobody waits before the next try.
static NEWS: AtomicU64 = AtomicU64::new(0);

/// Whether MYLE Sensors may be asked, where it is there. Without this it never is.
pub fn use_service(on: bool) {
    if WANTED.swap(on, Ordering::SeqCst) != on {
        NEWS.fetch_add(1, Ordering::SeqCst);
        if !on {
            stop();
        }
    }
}
/// It was just approved, or removed.
pub fn look_again() {
    OUTDATED.store(false, Ordering::SeqCst);
    NEWS.fetch_add(1, Ordering::SeqCst);
}
/// How it stands with MYLE Sensors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Standing {
    /// This account has not approved it.
    Missing,
    /// It was approved, and has changed since.
    Outdated,
    /// Approved, and turned off.
    Off,
    On,
}
pub fn standing() -> Standing {
    match Entry::ours(SERVICE_QUERY_STATUS) {
        None => Standing::Missing,
        Some(_) if OUTDATED.load(Ordering::SeqCst) => Standing::Outdated,
        Some(_) if WANTED.load(Ordering::SeqCst) => Standing::On,
        Some(_) => Standing::Off,
    }
}
/// PawnIO, the driver that reads the processor. MYLE does not bring it along, and never touches it.
pub fn has_driver() -> bool {
    Entry::open("PawnIO", SERVICE_QUERY_STATUS).ok().and_then(|entry| entry.status()).is_some_and(|status| status.dwCurrentState == SERVICE_RUNNING)
}

/// An entry of Windows' list of services, or the list itself.
pub(crate) struct Entry(pub(crate) SC_HANDLE);
impl Drop for Entry {
    fn drop(&mut self) {
        // SAFETY: opened by `Entry::list` or with it, and closed once.
        unsafe { CloseServiceHandle(self.0) };
    }
}
impl Entry {
    pub(crate) fn list(rights: u32) -> Result<Self, u32> {
        // SAFETY: this PC, and the list that is there. Nothing comes between the call and the question why.
        unsafe {
            let list = OpenSCManagerW(null(), null(), rights);
            if list.is_null() { Err(GetLastError()) } else { Ok(Self(list)) }
        }
    }
    /// `Err`: why not, in Windows' numbers. There is none, or it is not for this account to be asked.
    pub(crate) fn open(name: &str, rights: u32) -> Result<Self, u32> {
        let list = Self::list(SC_MANAGER_CONNECT)?;
        // SAFETY: the list is open, the name ends with a zero, and nothing comes between the call and the question why.
        unsafe {
            let entry = OpenServiceW(list.0, wide(name).as_ptr(), rights);
            if entry.is_null() { Err(GetLastError()) } else { Ok(Self(entry)) }
        }
    }
    pub(crate) fn ours(rights: u32) -> Option<Self> {
        Self::open(service::NAME, rights).ok()
    }
    pub(crate) fn status(&self) -> Option<SERVICE_STATUS_PROCESS> {
        let mut status = SERVICE_STATUS_PROCESS::default();
        let mut length = 0;
        // SAFETY: the entry is open, and the room is as large as it is said to be.
        let known = unsafe { QueryServiceStatusEx(self.0, SC_STATUS_PROCESS_INFO, (&raw mut status).cast(), size_of::<SERVICE_STATUS_PROCESS>() as u32, &mut length) };
        (known != 0).then_some(status)
    }
}
/// It would go by itself, a minute later.
fn stop() {
    if let Some(entry) = Entry::ours(SERVICE_STOP) {
        let mut status = SERVICE_STATUS::default();
        // SAFETY: the entry is open, and the answer is a local.
        unsafe { ControlService(entry.0, SERVICE_CONTROL_STOP, &mut status) };
    }
}

/// Somebody who listens to it, on a thread that is there as long as this is: the service notices when it goes.
#[derive(Default)]
struct Listener {
    last: Mutex<Option<(Instant, Result<wire::Heat, Reason>)>>,
    gone: AtomicBool,
}
impl Listener {
    fn new() -> Result<Arc<Self>, Reason> {
        let mut line = connect()?;
        let new = Arc::new(Self::default());
        // It has looked for whoever comes before it says anything else, so there is no waiting for the first number.
        new.heard(wire::read(&next_line(&mut line).ok_or(Reason::Failed)?));
        let weak = Arc::downgrade(&new);
        std::thread::Builder::new().name("sensor-approved".into()).stack_size(128 * 1024).spawn(move || listen(line, &weak)).map_err(|_| Reason::Failed)?;
        Ok(new)
    }
    fn heard(&self, said: Result<wire::Heat, Reason>) {
        *self.last.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((Instant::now(), said));
    }
    fn now(&self) -> Result<wire::Heat, Reason> {
        match &*self.last.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) {
            Some((at, said)) if at.elapsed() < OLD => said.clone(),
            Some(_) => Err(Reason::Failed),
            None => Err(Reason::Waiting),
        }
    }
}
/// Until nobody wants it any more, or it is over. It says something every second, so this never waits long.
fn listen(mut line: BufReader<File>, to: &Weak<Listener>) {
    while let Some(text) = next_line(&mut line) {
        let Some(listener) = to.upgrade() else { return };
        listener.heard(wire::read(&text));
    }
    if let Some(listener) = to.upgrade() {
        listener.gone.store(true, Ordering::SeqCst);
    }
}
fn next_line(line: &mut BufReader<File>) -> Option<String> {
    let mut text = String::new();
    let length = line.by_ref().take(LONGEST_LINE as u64).read_line(&mut text).ok()?;
    (length > 0 && text.ends_with('\n')).then(|| text.trim_end().to_owned())
}
/// Starts it if it does not run, and has its greeting.
fn connect() -> Result<BufReader<File>, Reason> {
    let entry = Entry::ours(SERVICE_START | SERVICE_QUERY_STATUS).ok_or(Reason::NeedsApproval)?;
    let until = Instant::now() + BEGINS_WITHIN;
    let mut started = false;
    loop {
        // One that runs may be about to go: it is started once, here, and as soon as that is possible.
        if !started {
            // SAFETY: the entry is open. Nothing is handed over: it would not be looked at.
            started = unsafe { StartServiceW(entry.0, 0, null()) } != 0;
            // SAFETY: asked right after the call it is about.
            if !started && unsafe { GetLastError() } != ERROR_SERVICE_ALREADY_RUNNING {
                return Err(Reason::Failed);
            }
        }
        // Whoever has the name can learn nothing about who asks.
        if let Ok(line) = File::options().read(true).security_qos_flags(SECURITY_SQOS_PRESENT | SECURITY_ANONYMOUS).open(PIPE)
            && let Some(greeted) = greeted(line, &entry)
        {
            return greeted;
        }
        if Instant::now() >= until {
            return Err(Reason::Failed);
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}
/// `None`: that was not the one, or it went without a word, because nobody had listened for a minute.
fn greeted(line: File, entry: &Entry) -> Option<Result<BufReader<File>, Reason>> {
    let mut process = 0;
    // Somebody else could have taken the name, and then nothing is even heard from them.
    // SAFETY: the line is open, and the answer is a local.
    let known = unsafe { GetNamedPipeServerProcessId(line.as_raw_handle(), &mut process) } != 0;
    if !known || process == 0 || entry.status()?.dwProcessId != process {
        return None;
    }
    let mut line = BufReader::new(line);
    Some(match greets(&next_line(&mut line)?) {
        Some(true) => Ok(line),
        // One of another version: the right one has to be approved.
        Some(false) => {
            OUTDATED.store(true, Ordering::SeqCst);
            Err(Reason::NeedsApproval)
        }
        None => Err(Reason::Failed),
    })
}

/// The processor's temperature, or why there is none. It never fails as a source: that would be tried less and less often.
#[derive(Default)]
pub(crate) struct Heat {
    listener: Option<Arc<Listener>>,
    /// When it did not work, what was known then, and why.
    tried: Option<(Instant, u64, Reason)>,
    /// The cores had numbers: whatever comes next is about them as well.
    cores: bool,
}
impl Heat {
    pub(crate) fn open() -> Result<Box<dyn Source>, Reason> {
        Ok(Box::new(Self::default()))
    }
    fn now(&mut self) -> Result<wire::Heat, Reason> {
        let (wanted, news) = (WANTED.load(Ordering::SeqCst), NEWS.load(Ordering::SeqCst));
        match &self.listener {
            Some(listener) if wanted && !listener.gone.load(Ordering::SeqCst) => return listener.now(),
            // One that ends by itself, again and again, is not started again at once each time.
            Some(_) => {
                self.listener = None;
                self.tried = wanted.then(|| (Instant::now(), news, Reason::Failed));
            }
            None => {}
        }
        if let Some((at, before, reason)) = self.tried
            && before == news
            && at.elapsed() < TRY_AGAIN
        {
            return Err(reason);
        }
        let got = match standing() {
            Standing::Missing | Standing::Outdated => Err(Reason::NeedsApproval),
            Standing::Off => Err(Reason::TurnedOff),
            Standing::On => Listener::new(),
        };
        match got {
            Ok(listener) => self.listener.insert(listener).now(),
            Err(reason) => {
                self.tried = Some((Instant::now(), news, reason));
                Err(reason)
            }
        }
    }
}
impl Source for Heat {
    fn look(&mut self, report: &mut Report) -> Result<(), Reason> {
        let heat = self.now();
        self.cores |= heat.as_ref().is_ok_and(|heat| heat.hottest().is_some());
        tell(heat, self.cores, report);
        Ok(())
    }
}
fn tell(heat: Result<wire::Heat, Reason>, cores: bool, report: &mut Report) {
    let limit = heat.as_ref().ok().and_then(|heat| heat.limit);
    let given = |degrees: fn(&wire::Heat) -> Option<f32>| heat.as_ref().map_err(|reason| *reason).and_then(|heat| degrees(heat).map(|degrees| f64::from(degrees).into()).ok_or(Reason::NotSupported));
    let mut readings = report.device(Device { limit, ..cpu::device() });
    // The whole chip is as hot as its hottest place. Where that does not say, the hottest core does.
    readings.given(What::Temperature, given(|heat| heat.package.or(heat.hottest())));
    if cores {
        readings.given(What::Temperature.of(1), given(wire::Heat::hottest));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{Given, Value};
    use crate::model::Metric;

    fn told(heat: Result<wire::Heat, Reason>, cores: bool) -> (Option<f32>, Vec<(Metric, Given)>) {
        let mut report = Report::default();
        tell(heat, cores, &mut report);
        let (device, readings) = report.devices.remove(0);
        (device.limit, readings)
    }
    fn is(value: f64) -> Given {
        Ok(Value { mean: value, peak: value })
    }

    #[test]
    fn the_chip_and_its_hottest_core_have_a_number_each() {
        let heat = wire::Heat { limit: Some(100.0), package: Some(61.0), cores: vec![Some(52.0), None, Some(60.0)] };
        assert_eq!(told(Ok(heat.clone()), true), (Some(100.0), vec![(What::Temperature.into(), is(61.0)), (What::Temperature.of(1), is(60.0))]));
        assert_eq!(told(Ok(wire::Heat { package: None, ..heat }), true).1[0], (What::Temperature.into(), is(60.0)));
        assert_eq!(told(Ok(wire::Heat::default()), false).1, [(What::Temperature.into(), Err(Reason::NotSupported))]);
        assert_eq!(told(Err(Reason::NeedsApproval), false), (None, vec![(What::Temperature.into(), Err(Reason::NeedsApproval))]));
        // Turned off after a while, neither of them goes on with its last number.
        assert_eq!(told(Err(Reason::TurnedOff), true).1, [(What::Temperature.into(), Err(Reason::TurnedOff)), (What::Temperature.of(1), Err(Reason::TurnedOff))]);
    }
    #[test]
    fn without_the_users_word_nobody_is_asked() {
        // The tests never say that they want it, so nothing is started on a PC where it is there.
        let mut heat = Heat::default();
        assert!(matches!(heat.now(), Err(Reason::NeedsApproval | Reason::TurnedOff)));
        assert!(heat.listener.is_none());
    }
    #[test]
    fn what_was_said_long_ago_is_not_of_now() {
        let listener = Listener::default();
        assert_eq!(listener.now(), Err(Reason::Waiting));
        listener.heard(Err(Reason::DriverMissing));
        assert_eq!(listener.now(), Err(Reason::DriverMissing));
        listener.heard(Ok(wire::Heat::default()));
        assert_eq!(listener.now(), Ok(wire::Heat::default()));
        listener.last.lock().unwrap().as_mut().unwrap().0 = Instant::now().checked_sub(OLD).unwrap();
        assert_eq!(listener.now(), Err(Reason::Failed));
    }
    #[test]
    fn it_listens_as_long_as_somebody_wants_to_know() {
        use std::io::{Write, pipe};
        use std::os::windows::io::OwnedHandle;
        let line = || {
            let (hears, says) = pipe().unwrap();
            (BufReader::new(File::from(OwnedHandle::from(hears))), says)
        };
        let listens = |line, listener: &Arc<Listener>| {
            let weak = Arc::downgrade(listener);
            std::thread::spawn(move || listen(line, &weak))
        };
        let until = |what: &dyn Fn() -> bool| (0..500).any(|_| what() || { std::thread::sleep(Duration::from_millis(10)); false });

        let (first, mut says) = line();
        let listener = Arc::new(Listener::default());
        let thread = listens(first, &listener);
        says.write_all(b"100 54 52\n").unwrap();
        assert!(until(&|| listener.now().is_ok_and(|heat| heat.package == Some(54.0))));
        // The service is gone, or was cut off in the middle of a line.
        says.write_all(b"100 5").unwrap();
        drop(says);
        thread.join().unwrap();
        assert!(listener.gone.load(Ordering::SeqCst));

        // Nobody wants to know any more: with the next word that it hears it hangs up.
        let (second, mut says) = line();
        let listener = Arc::new(Listener::default());
        let thread = listens(second, &listener);
        drop(listener);
        says.write_all(b"100 54 52\n").unwrap();
        thread.join().unwrap();
        assert!(says.write_all(b"100 54 52\n").is_err());
    }
}
