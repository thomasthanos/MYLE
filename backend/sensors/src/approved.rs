//! What MYLE Sensors tells: how hot the processor is, how fast the fans turn,
//! and how warm the board and the memory are. It is started when somebody
//! looks, by the account that it was approved for, and goes by itself a minute
//! after nobody does any more.
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::ptr::null;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{ERROR_SERVICE_ALREADY_RUNNING, GetLastError};
use windows_sys::Win32::Storage::FileSystem::{SECURITY_ANONYMOUS, SECURITY_SQOS_PRESENT};
use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows_sys::Win32::System::Services::{
    CloseServiceHandle, ControlService, OpenSCManagerW, OpenServiceW, QueryServiceStatusEx, SC_HANDLE, SC_MANAGER_CONNECT, SC_STATUS_PROCESS_INFO, SERVICE_CONTROL_STOP, SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START,
    SERVICE_STATUS, SERVICE_STATUS_PROCESS, SERVICE_STOP, StartServiceW,
};
use crate::board::Report;
use crate::model::{Device, Kind, Reason, What};
use crate::{cpu, memory};
use crate::protected::line::wide;
use crate::service;
use crate::threads::Source;
use crate::wire::{LONGEST_LINE, PIPE, Round, greets};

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

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}
/// Somebody who listens to it, on a thread that is there as long as this is: the service notices when it goes.
#[derive(Default)]
struct Listener {
    last: Mutex<Option<(Instant, Round)>>,
    gone: AtomicBool,
}
impl Listener {
    fn new() -> Result<Arc<Self>, Reason> {
        let mut line = connect()?;
        let new = Arc::new(Self::default());
        // It has looked for whoever comes before it says anything else, so there is no waiting for the first number.
        new.heard(next_round(&mut line).ok_or(Reason::Failed)?);
        let weak = Arc::downgrade(&new);
        std::thread::Builder::new().name("sensor-approved".into()).stack_size(128 * 1024).spawn(move || listen(line, &weak)).map_err(|_| Reason::Failed)?;
        Ok(new)
    }
    fn heard(&self, round: Round) {
        if let Some(Ok(board)) = &round.board {
            lock(&FANS).hear(&board.fans);
        }
        *lock(&self.last) = Some((Instant::now(), round));
    }
    fn is_there(&self) -> bool {
        !self.gone.load(Ordering::SeqCst)
    }
    fn now(&self) -> Result<Round, Reason> {
        match &*lock(&self.last) {
            Some((at, round)) if at.elapsed() < OLD => Ok(round.clone()),
            Some(_) => Err(Reason::Failed),
            None => Err(Reason::Waiting),
        }
    }
}
/// Until nobody wants it any more, or it is over. It says something every second, so this never waits long.
fn listen(mut line: BufReader<File>, to: &Weak<Listener>) {
    while let Some(round) = next_round(&mut line) {
        let Some(listener) = to.upgrade() else { return };
        listener.heard(round);
    }
    if let Some(listener) = to.upgrade() {
        listener.gone.store(true, Ordering::SeqCst);
    }
}
/// All of it up to the empty line at its end.
fn next_round(line: &mut BufReader<File>) -> Option<Round> {
    let mut round = Round::default();
    loop {
        let text = next_line(line)?;
        if text.is_empty() {
            return Some(round);
        }
        round.take(&text);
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

/// The one who listens, for everybody who wants to know something: the service speaks to one at a time.
struct Shared {
    listener: Weak<Listener>,
    /// When it did not work, what was known then, and why.
    tried: Option<(Instant, u64, Reason)>,
}
static SHARED: Mutex<Shared> = Mutex::new(Shared { listener: Weak::new(), tried: None });

/// Somebody who wants to know what it says. With the last of them the listener goes, and then the service.
#[derive(Default)]
struct Asks(Option<Arc<Listener>>);
impl Asks {
    fn now(&mut self) -> Result<Round, Reason> {
        let (wanted, news) = (WANTED.load(Ordering::SeqCst), NEWS.load(Ordering::SeqCst));
        if let Some(listener) = &self.0
            && wanted
            && listener.is_there()
        {
            return listener.now();
        }
        let lost = self.0.take().is_some() && wanted;
        // One of them sees to it, and the others wait for that.
        let mut shared = lock(&SHARED);
        if let Some(there) = shared.listener.upgrade().filter(|there| wanted && there.is_there()) {
            return self.0.insert(there).now();
        }
        // One that ends by itself, again and again, is not started again at once each time.
        if lost {
            shared.tried = Some((Instant::now(), news, Reason::Failed));
        }
        if let Some((at, before, reason)) = shared.tried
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
        shared.tried = got.as_ref().err().map(|reason| (Instant::now(), news, *reason));
        let listener = got?;
        shared.listener = Arc::downgrade(&listener);
        self.0.insert(listener).now()
    }
}

/// The sources never fail as such: they would be tried less and less often.
macro_rules! source {
    ($name:ident, $tell:expr) => {
        #[derive(Default)]
        pub(crate) struct $name(Asks);
        impl $name {
            pub(crate) fn open() -> Result<Box<dyn Source>, Reason> {
                Ok(Box::new(Self::default()))
            }
        }
        impl Source for $name {
            fn look(&mut self, report: &mut Report) -> Result<(), Reason> {
                $tell(self.0.now(), report);
                Ok(())
            }
        }
    };
}
source!(Heat, heat);
source!(Board, board);
source!(Modules, modules);

/// What has had numbers goes on to be told about, whatever comes next: the hottest core, and each fan.
static CORES: AtomicBool = AtomicBool::new(false);
static FANS: Mutex<Places> = Mutex::new(Places::NONE);

/// At which places of the board there is a fan. An empty one says 0, and now and then a number for a second or two, when the
/// fans beside it speed up.
struct Places {
    /// These are there, whether they turn or not.
    known: u32,
    /// For how many rounds in a row each has turned.
    turned: [u32; 32],
    rounds: u32,
}
impl Places {
    const NONE: Self = Self { known: 0, turned: [0; 32], rounds: 0 };
    /// So many of them make a fan.
    const SURE: u32 = 5;

    fn hear(&mut self, fans: &[Option<u16>]) {
        self.rounds += 1;
        for (place, (turned, rounds)) in self.turned.iter_mut().zip(fans).enumerate() {
            *turned = if rounds.is_some_and(|rounds| rounds > 0) { *turned + 1 } else { 0 };
            if *turned >= Self::SURE {
                self.known |= 1 << place;
            }
        }
    }
    /// Nobody waits for that at the beginning: what has turned since then is shown at once.
    fn are_there(&self) -> u32 {
        (0..32).filter(|&place| self.rounds > 0 && self.turned[place] == self.rounds).fold(self.known, |all, place| all | 1 << place)
    }
}
/// These are there, by their places from 1, even if they have stood still so far: the user has given them names.
pub fn fans_are_there(places: impl IntoIterator<Item = u8>) {
    let known = places.into_iter().filter(|place| (1..=32).contains(place)).fold(0, |all, place| all | 1 << (place - 1));
    lock(&FANS).known |= known;
}

fn degrees(degrees: Option<f32>) -> Result<crate::board::Value, Reason> {
    degrees.map(|degrees| f64::from(degrees).into()).ok_or(Reason::NotSupported)
}
/// The processor's temperature.
fn heat(round: Result<Round, Reason>, report: &mut Report) {
    let heat = round.and_then(|round| round.cpu.unwrap_or(Err(Reason::Waiting)));
    let heat = heat.as_ref().map_err(|reason| *reason);
    let mut readings = report.device(Device { limit: heat.ok().and_then(|heat| heat.limit), ..cpu::device() });
    // The whole chip is as hot as its hottest place. Where that does not say, the hottest core does.
    readings.given(What::Temperature, heat.and_then(|heat| degrees(heat.package.or(heat.hottest()))));
    if CORES.fetch_or(heat.is_ok_and(|heat| heat.hottest().is_some()), Ordering::SeqCst) || heat.is_ok_and(|heat| heat.hottest().is_some()) {
        readings.given(What::Temperature.of(1), heat.and_then(|heat| degrees(heat.hottest())));
    }
}
/// The board: its fans and temperatures by their places, counted from 1. What they are called is the page's.
fn board(round: Result<Round, Reason>, report: &mut Report) {
    match round.map(|round| round.board) {
        Ok(Some(Ok(board))) => {
            let there = lock(&FANS).are_there();
            let mut readings = report.device(device());
            for (place, rounds) in board.fans.iter().enumerate().filter(|(place, _)| there >> place & 1 == 1) {
                readings.given(What::Fan.of(place + 1), rounds.map(|rounds| f64::from(rounds).into()).ok_or(Reason::Failed));
            }
            for (place, one) in board.degrees.iter().enumerate().filter(|(_, one)| one.is_some()) {
                readings.given(What::Temperature.of(place + 1), degrees(*one));
            }
        }
        // Not a word about a board with another chip. The first fan is the processor's: it says why there is nothing.
        Ok(Some(Err(Reason::NotSupported)) | None) => {}
        Ok(Some(Err(reason))) | Err(reason) => {
            let there = lock(&FANS).are_there() | 1;
            let mut readings = report.device(device());
            for place in (0..32).filter(|place| there >> place & 1 == 1) {
                readings.given(What::Fan.of(place + 1), Err(reason));
            }
        }
    }
}
fn device() -> Device {
    let name = cpu::text(windows_sys::w!(r"HARDWARE\DESCRIPTION\System\BIOS"), windows_sys::w!("BaseBoardProduct"));
    // "MAG Z790 TOMAHAWK MAX WIFI (MS-7E25)"
    let name = name.map(|name| name.split('(').next().unwrap_or_default().trim().to_owned()).filter(|name| !name.is_empty());
    Device { id: "board".into(), kind: Kind::Board, name: name.unwrap_or_else(|| "Motherboard".into()), detail: String::new(), limit: None, rank: 0 }
}
/// The memory's temperature: the warmest of its modules, and each by its slot.
fn modules(round: Result<Round, Reason>, report: &mut Report) {
    match round.map(|round| round.memory) {
        Ok(Some(Ok(memory))) => {
            let mut readings = report.device(Device { limit: memory.limit, ..memory::device() });
            readings.given(What::Temperature, degrees(memory.modules.iter().filter_map(|(_, degrees)| *degrees).max_by(f32::total_cmp)));
            for (slot, one) in memory.modules {
                readings.given(What::Temperature.of(slot.into()), degrees(one));
            }
        }
        Ok(None) => {}
        Ok(Some(Err(reason))) | Err(reason) => {
            report.device(memory::device()).given(What::Temperature, Err(reason));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{Given, Value};
    use crate::model::Metric;
    use crate::wire;

    /// The tests share what has been seen, and look at it one after the other.
    static ONE: Mutex<()> = Mutex::new(());
    fn told(tell: fn(Result<Round, Reason>, &mut Report), round: Result<Round, Reason>) -> Option<(Device, Vec<(Metric, Given)>)> {
        let mut report = Report::default();
        tell(round, &mut report);
        report.devices.pop()
    }
    fn is(value: f64) -> Given {
        Ok(Value { mean: value, peak: value })
    }

    #[test]
    fn the_chip_and_its_hottest_core_have_a_number_each() {
        let _one = lock(&ONE);
        CORES.store(false, Ordering::SeqCst);
        let say = |cpu| told(heat, Ok(Round { cpu, ..Round::default() })).map(|(device, readings)| (device.limit, readings)).unwrap();
        let whole = |given| (What::Temperature.into(), given);
        let hottest = |given| (What::Temperature.of(1), given);
        assert_eq!(told(heat, Err(Reason::NeedsApproval)).unwrap().1, [whole(Err(Reason::NeedsApproval))]);
        assert_eq!(say(Some(Ok(wire::Heat::default()))), (None, vec![whole(Err(Reason::NotSupported))]));
        assert_eq!(say(None).1, [whole(Err(Reason::Waiting))]);
        let all = wire::Heat { limit: Some(100.0), package: Some(61.0), cores: vec![Some(52.0), None, Some(60.0)] };
        assert_eq!(say(Some(Ok(all.clone()))), (Some(100.0), vec![whole(is(61.0)), hottest(is(60.0))]));
        assert_eq!(say(Some(Ok(wire::Heat { package: None, ..all }))).1[0], whole(is(60.0)));
        // Turned off after a while, neither of them goes on with its last number.
        assert_eq!(told(heat, Err(Reason::TurnedOff)).unwrap().1, [whole(Err(Reason::TurnedOff)), hottest(Err(Reason::TurnedOff))]);
    }
    #[test]
    fn a_place_without_a_fan_is_no_fan_that_stands_still() {
        let _one = lock(&ONE);
        *lock(&FANS) = Places::NONE;
        let listener = Listener::default();
        let say = |fans: &[Option<u16>], degrees: &[Option<f32>]| {
            listener.heard(Round { board: Some(Ok(wire::Board { fans: fans.to_vec(), degrees: degrees.to_vec() })), ..Round::default() });
            told(board, listener.now()).unwrap().1
        };
        let (fan, warm) = (|place| What::Fan.of(place), |place| What::Temperature.of(place));
        for _ in 0..Places::SURE {
            assert_eq!(say(&[Some(1180), Some(0), Some(800), None], &[Some(52.5), None, Some(41.0)]), [(fan(1), is(1180.0)), (fan(3), is(800.0)), (warm(1), is(52.5)), (warm(3), is(41.0))]);
        }
        assert_eq!(say(&[Some(1180), Some(0), Some(0), None], &[]), [(fan(1), is(1180.0)), (fan(3), is(0.0))], "this one has turned, and is off now");
        assert_eq!(say(&[Some(1180), Some(0), None, None], &[])[1], (fan(3), Err(Reason::Failed)));
        assert_eq!(told(board, Err(Reason::TurnedOff)).unwrap().1, [(fan(1), Err(Reason::TurnedOff)), (fan(3), Err(Reason::TurnedOff))]);
        fans_are_there([2, 0, 32, 200]);
        assert_eq!(say(&[Some(1180), Some(0), Some(0), Some(0)], &[])[1], (fan(2), is(0.0)), "the user knows of this one, which has not turned yet");
        let none = |why| told(board, Ok(Round { board: why, ..Round::default() }));
        assert_eq!((none(None), none(Some(Err(Reason::NotSupported)))), (None, None), "not a word about a board with another chip");
        *lock(&FANS) = Places::NONE;
        let (device, readings) = told(board, Err(Reason::NeedsApproval)).unwrap();
        assert_eq!((device.kind, readings), (Kind::Board, vec![(fan(1), Err(Reason::NeedsApproval))]));
        assert!(!device.name.is_empty() && !device.name.contains('('), "{}", device.name);
    }
    #[test]
    fn an_empty_plug_that_says_something_for_a_moment_is_no_fan() {
        let mut places = Places::NONE;
        let mut hear = |second: u16| {
            places.hear(&[Some(900), Some(second)]);
            places.are_there()
        };
        assert_eq!((hear(1100), hear(0)), (0b11, 0b01), "at the very beginning it is believed until it stops");
        // As SYS_FAN5 of a Z790 TOMAHAWK did, when the processor had work and the fans beside it sped up.
        for rounds in [0, 0, 1051, 1051, 0, 0, 0, 0, 0, 1235, 1139, 0, 0, 0, 1154, 0] {
            assert_eq!(hear(rounds), 0b01, "{rounds}");
        }
        // One that stands still while the PC is cool, and begins later.
        assert_eq!([400, 500, 600, 600, 600, 0].map(hear), [0b01, 0b01, 0b01, 0b01, 0b11, 0b11]);
    }
    #[test]
    fn the_memory_is_as_warm_as_its_warmest_module() {
        let say = |memory| told(modules, Ok(Round { memory, ..Round::default() }));
        let (all, slot) = (|given| (What::Temperature.into(), given), |slot, given| (What::Temperature.of(slot), given));
        let two = wire::Memory { limit: Some(85.0), modules: vec![(2, Some(41.25)), (4, Some(39.5))] };
        let (device, readings) = say(Some(Ok(two))).unwrap();
        assert_eq!((device.id.as_str(), device.limit, readings), ("memory", Some(85.0), vec![all(is(41.25)), slot(2, is(41.25)), slot(4, is(39.5))]));
        assert_eq!(say(Some(Ok(wire::Memory { limit: None, modules: vec![(2, None)] }))).unwrap().1, [all(Err(Reason::NotSupported)), slot(2, Err(Reason::NotSupported))]);
        assert_eq!(say(None), None);
        assert_eq!(told(modules, Err(Reason::NeedsApproval)).unwrap().1, [all(Err(Reason::NeedsApproval))]);
    }
    #[test]
    fn without_the_users_word_nobody_is_asked() {
        // The tests never say that they want it, so nothing is started on a PC where it is there.
        let mut asks = Asks::default();
        assert!(matches!(asks.now(), Err(Reason::NeedsApproval | Reason::TurnedOff)));
        assert!(asks.0.is_none());
    }
    #[test]
    fn what_was_said_long_ago_is_not_of_now() {
        let listener = Listener::default();
        assert_eq!(listener.now(), Err(Reason::Waiting));
        let round = Round { cpu: Some(Err(Reason::DriverMissing)), ..Round::default() };
        listener.heard(round.clone());
        assert_eq!(listener.now(), Ok(round));
        lock(&listener.last).as_mut().unwrap().0 = Instant::now().checked_sub(OLD).unwrap();
        assert_eq!(listener.now(), Err(Reason::Failed));
    }
    #[test]
    fn it_listens_as_long_as_somebody_wants_to_know() {
        use std::io::{Write, pipe};
        use std::os::windows::io::OwnedHandle;
        let _one = lock(&ONE);
        let line = || {
            let (hears, says) = pipe().unwrap();
            (BufReader::new(File::from(OwnedHandle::from(hears))), says)
        };
        let listens = |line, listener: &Arc<Listener>| {
            let weak = Arc::downgrade(listener);
            std::thread::spawn(move || listen(line, &weak))
        };
        let until = |what: &dyn Fn() -> bool| (0..500).any(|_| what() || { std::thread::sleep(Duration::from_millis(10)); false });
        let package = |listener: &Listener| listener.now().ok()?.cpu?.ok()?.package;

        let (first, mut says) = line();
        let listener = Arc::new(Listener::default());
        let thread = listens(first, &listener);
        says.write_all(b"cpu 100 54 52\nfans 900\n").unwrap();
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(listener.now(), Err(Reason::Waiting), "not all of it was said");
        says.write_all(b"\n").unwrap();
        assert!(until(&|| package(&listener) == Some(54.0)));
        // The service is gone, or was cut off in the middle of it.
        says.write_all(b"cpu 100 99\n").unwrap();
        drop(says);
        thread.join().unwrap();
        assert_eq!((listener.is_there(), package(&listener)), (false, Some(54.0)));

        // Nobody wants to know any more: with the next round that it hears it hangs up.
        let (second, mut says) = line();
        let listener = Arc::new(Listener::default());
        let thread = listens(second, &listener);
        drop(listener);
        says.write_all(b"cpu 100 54 52\n\n").unwrap();
        thread.join().unwrap();
        assert!(says.write_all(b"cpu 100 54 52\n\n").is_err());
    }
}
