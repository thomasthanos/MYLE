//! A thread for every source. It rests while nobody looks at its part of the
//! PC, and one that hangs in a driver, or does not work, holds up no other.
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use crate::board::{Board, Moment, Report, Shown};
use crate::model::{Kind, Metric, Reason};

/// What a test sets for itself.
#[derive(Clone, Copy)]
struct Times {
    /// After a failure, each time a little later.
    waits: [Duration; 4],
    /// Milliseconds of a clock that goes on while the PC sleeps.
    clock: fn() -> u64,
}
const TIMES: Times = Times { waits: [Duration::from_secs(5), Duration::from_secs(10), Duration::from_secs(30), Duration::from_secs(60)], clock };
/// How often the fast sources report, and what the user may make of it.
const PACE: Duration = Duration::from_secs(1);
const PACES: (Duration, Duration) = (Duration::from_millis(500), Duration::from_secs(5));
/// The page is told this long after the sources have looked.
const AFTER: Duration = Duration::from_millis(60);
/// How many looks of each source are remembered for `costs`.
const COSTS: usize = 600;
const STACK: usize = 256 * 1024;

/// One place readings come from. Made, used and let go of on its own thread.
pub(crate) trait Source {
    /// An error ends it: it is opened anew after a while.
    fn look(&mut self, report: &mut Report) -> Result<(), Reason>;
}
pub(crate) type Open = Box<dyn Fn() -> Result<Box<dyn Source>, Reason> + Send>;
pub(crate) struct Spec {
    pub(crate) name: &'static str,
    pub(crate) kind: Kind,
    /// How often it reports, at the pace the dashboard has.
    pub(crate) every: fn(Duration) -> Duration,
    /// How often it looks for one report, so that a peak in between is not lost.
    pub(crate) looks: u32,
    pub(crate) open: Open,
}

#[derive(Clone, Default)]
struct Wanted {
    kinds: Vec<Kind>,
    pace: Duration,
    end: bool,
    /// Goes up with every change.
    version: u64,
}
struct Shared {
    /// Everybody's looks fall on whole steps from here: the PC wakes up once for all of them.
    begun: Instant,
    times: Times,
    wanted: Mutex<Wanted>,
    changed: Condvar,
    board: Mutex<Board>,
    costs: Mutex<BTreeMap<&'static str, Vec<u32>>>,
}
fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The readings of this PC. Nothing is read until something is wanted, and
/// all of it ends with this.
pub struct Sensors {
    shared: Arc<Shared>,
    /// Their part has not been wanted yet.
    idle: Mutex<Vec<Spec>>,
}
impl Default for Sensors {
    fn default() -> Self {
        Self::with(crate::sources(), TIMES)
    }
}
impl Sensors {
    fn with(specs: Vec<Spec>, times: Times) -> Self {
        let wanted = Wanted { pace: PACE, ..Default::default() };
        let shared = Shared { begun: Instant::now(), times, wanted: Mutex::new(wanted), changed: Condvar::new(), board: Mutex::default(), costs: Mutex::default() };
        Self { shared: Arc::new(shared), idle: Mutex::new(specs) }
    }
    /// The parts that are looked at from now on. With none of them, everything rests.
    pub fn want(&self, kinds: &[Kind]) {
        self.shared.change(|wanted| wanted.kinds = kinds.to_vec());
        let mut idle = lock(&self.idle);
        let (now, later) = std::mem::take(&mut *idle).into_iter().partition::<Vec<_>, _>(|spec| kinds.contains(&spec.kind));
        *idle = later;
        for spec in now {
            let shared = self.shared.clone();
            let name = spec.name;
            if std::thread::Builder::new().name(format!("sensor-{name}")).stack_size(STACK).spawn(move || work(&spec, &shared)).is_err() {
                lock(&self.shared.board).failed(name, Reason::Failed);
            }
        }
    }
    /// How often the fast ones report.
    pub fn set_pace(&self, pace: Duration) {
        self.shared.change(|wanted| wanted.pace = pace.clamp(PACES.0, PACES.1));
    }
    /// The wanted parts, as they are now.
    pub fn now(&self) -> Vec<Shown> {
        let kinds = lock(&self.shared.wanted).kinds.clone();
        lock(&self.shared.board).show(&kinds, Instant::now())
    }
    /// The last five minutes of one reading, the oldest first.
    pub fn history(&self, kind: Kind, device: &str, metric: Metric) -> Vec<Moment> {
        lock(&self.shared.board).history(kind, device, metric, Instant::now())
    }
    /// How long until there is something new to tell.
    pub fn until_next(&self) -> Duration {
        let pace = lock(&self.shared.wanted).pace;
        self.shared.next(pace).saturating_duration_since(Instant::now()) + AFTER
    }
    /// What the last looks of every source took, in microseconds.
    pub fn costs(&self) -> BTreeMap<&'static str, Vec<u32>> {
        lock(&self.shared.costs).clone()
    }
}
impl Drop for Sensors {
    fn drop(&mut self) {
        // Nobody waits for them: one may hang in a driver.
        self.shared.change(|wanted| wanted.end = true);
    }
}

impl Shared {
    fn change(&self, change: impl FnOnce(&mut Wanted)) {
        let mut wanted = lock(&self.wanted);
        change(&mut wanted);
        wanted.version += 1;
        drop(wanted);
        self.changed.notify_all();
    }
    /// Blocks while nobody wants `kind`, and lets go of what it was read with before that. `None`: it is over. The flag: it had to wait.
    fn until_wanted(&self, kind: Kind, mut let_go: impl FnMut()) -> Option<(Wanted, bool)> {
        let mut wanted = lock(&self.wanted);
        let mut rested = false;
        while !wanted.end && !wanted.kinds.contains(&kind) {
            if !rested {
                rested = true;
                // It may take a while, and nobody else should wait for it. Meanwhile it can be wanted again.
                drop(wanted);
                let_go();
                wanted = lock(&self.wanted);
                continue;
            }
            wanted = self.changed.wait(wanted).unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        (!wanted.end).then(|| (wanted.clone(), rested))
    }
    /// The next whole step of `every`.
    fn next(&self, every: Duration) -> Instant {
        let steps = self.begun.elapsed().as_nanos() / every.as_nanos().max(1) + 1;
        self.begun + Duration::from_nanos((steps * every.as_nanos()) as u64)
    }
    /// Until then, or until something else is wanted.
    fn pause(&self, until: Instant, version: u64) {
        let mut wanted = lock(&self.wanted);
        while wanted.version == version {
            let Some(left) = until.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()) else { return };
            wanted = self.changed.wait_timeout(wanted, left).unwrap_or_else(|poisoned| poisoned.into_inner()).0;
        }
    }
}

fn clock() -> u64 {
    // SAFETY: a plain query.
    unsafe { GetTickCount64() }
}
fn work(spec: &Spec, shared: &Shared) {
    let mut source: Option<Box<dyn Source>> = None;
    let mut failures = 0;
    let mut last = None::<u64>;
    let mut due = Instant::now();
    let mut pace = None;
    while let Some((wanted, rested)) = shared.until_wanted(spec.kind, || source = None) {
        let every = (spec.every)(wanted.pace);
        let step = every / spec.looks;
        if rested {
            lock(&shared.board).rested(spec.name);
        }
        if rested || pace.replace(every) != Some(every) {
            due = Instant::now();
        }
        // Woken up for something that was not meant for this one, it goes on waiting.
        if Instant::now() < due {
            shared.pause(due, wanted.version);
            continue;
        }
        // The PC slept: what a counter gained since then is no reading of now.
        let gap = (every * 3).max(Duration::from_secs(5)).as_millis() as u64;
        let clock = (shared.times.clock)();
        if last.replace(clock).is_some_and(|last| clock.saturating_sub(last) > gap) && failures == 0 {
            source = None;
        }
        let began = Instant::now();
        let turn = (shared.begun.elapsed().as_nanos() / step.as_nanos().max(1)) as u64 % u64::from(spec.looks);
        let mut report = Report { turn: turn as u32, ..Default::default() };
        let looked = catch_unwind(AssertUnwindSafe(|| {
            let source = match &mut source {
                Some(source) => source,
                none => none.insert((spec.open)()?),
            };
            source.look(&mut report)
        }));
        shared.cost(spec.name, began.elapsed());
        due = match looked.unwrap_or(Err(Reason::Failed)) {
            Ok(()) => {
                failures = 0;
                if !report.devices.is_empty() {
                    lock(&shared.board).publish(spec.name, every, report, Instant::now());
                }
                shared.next(step)
            }
            Err(reason) => {
                source = None;
                lock(&shared.board).failed(spec.name, reason);
                failures += 1;
                Instant::now() + shared.times.waits[(failures - 1).min(shared.times.waits.len() - 1)]
            }
        };
    }
}
impl Shared {
    fn cost(&self, name: &'static str, took: Duration) {
        let mut costs = lock(&self.costs);
        let last = costs.entry(name).or_default();
        if last.len() == COSTS {
            last.remove(0);
        }
        last.push(took.as_micros() as u32);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::SeqCst};
    use super::*;
    use crate::model::{Device, State, What};

    const FAST: Duration = Duration::from_millis(20);

    struct Fake<F>(F);
    impl<F: FnMut(&mut Report) -> Result<(), Reason>> Source for Fake<F> {
        fn look(&mut self, report: &mut Report) -> Result<(), Reason> {
            (self.0)(report)
        }
    }
    fn device(kind: Kind) -> Device {
        Device { id: "it".into(), kind, name: "It".into(), detail: String::new(), limit: None, rank: 0 }
    }
    fn spec(kind: Kind, look: impl Fn(&mut Report) -> Result<(), Reason> + Send + Sync + Clone + 'static) -> Spec {
        Spec { name: "it", kind, every: |_| FAST, looks: 1, open: Box::new(move || Ok(Box::new(Fake(look.clone())))) }
    }
    /// Reports how often it has looked.
    fn counting(kind: Kind, looks: &Arc<AtomicU32>) -> Spec {
        let looks = looks.clone();
        spec(kind, move |report| {
            report.device(device(kind)).value(What::Load, Some(f64::from(looks.fetch_add(1, SeqCst) + 1)));
            Ok(())
        })
    }
    fn state(sensors: &Sensors, kind: Kind) -> Option<State> {
        sensors.now().iter().find(|one| one.device.kind == kind).map(|one| one.readings[&What::Load.into()].state)
    }
    fn eventually(what: &str, mut is_so: impl FnMut() -> bool) {
        let until = Instant::now() + Duration::from_secs(5);
        while !is_so() {
            assert!(Instant::now() < until, "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn nothing_is_read_that_nobody_looks_at() {
        let looks = [Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0))];
        let sensors = Sensors::with(vec![counting(Kind::Cpu, &looks[0]), counting(Kind::Disk, &looks[1])], TIMES);
        std::thread::sleep(FAST * 3);
        assert_eq!(looks[0].load(SeqCst), 0, "nothing was wanted yet");
        sensors.want(&[Kind::Cpu]);
        eventually("the processor is read", || looks[0].load(SeqCst) > 3);
        assert_eq!(looks[1].load(SeqCst), 0);
        // Put away.
        sensors.want(&[]);
        std::thread::sleep(FAST * 2);
        let then = looks[0].load(SeqCst);
        std::thread::sleep(FAST * 6);
        assert_eq!(looks[0].load(SeqCst), then, "and it rests");
        assert!(sensors.now().is_empty());
        sensors.want(&[Kind::Cpu, Kind::Disk]);
        eventually("both are read", || looks[0].load(SeqCst) > then && looks[1].load(SeqCst) > 0);
        drop(sensors);
        std::thread::sleep(FAST * 2);
        let end = looks[0].load(SeqCst);
        std::thread::sleep(FAST * 6);
        assert_eq!(looks[0].load(SeqCst), end, "it ended with the last who looked");
    }
    #[test]
    fn one_that_hangs_holds_up_nobody() {
        let looks = Arc::new(AtomicU32::new(0));
        let let_go = Arc::new(AtomicBool::new(false));
        let stuck = let_go.clone();
        let sensors = Sensors::with(
            vec![
                counting(Kind::Cpu, &looks),
                spec(Kind::Gpu, move |_| {
                    while !stuck.load(SeqCst) {
                        std::thread::sleep(FAST);
                    }
                    Ok(())
                }),
            ],
            TIMES,
        );
        sensors.want(&[Kind::Cpu, Kind::Gpu]);
        eventually("the other one goes on", || looks.load(SeqCst) > 5);
        assert_eq!(state(&sensors, Kind::Cpu), Some(State::Fresh));
        assert_eq!(state(&sensors, Kind::Gpu), None);
        // Nobody waits for it, and it ends when it is let go.
        let began = Instant::now();
        drop(sensors);
        assert!(began.elapsed() < Duration::from_millis(200));
        let_go.store(true, SeqCst);
    }
    #[test]
    fn one_that_fails_is_opened_again_later_each_time() {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let works = Arc::new(AtomicBool::new(false));
        let (times, good) = (opened.clone(), works.clone());
        let flaky = Spec {
            name: "flaky",
            kind: Kind::Gpu,
            every: |_| FAST,
            looks: 1,
            open: Box::new(move || {
                lock(&times).push(Instant::now());
                let good = good.clone();
                Ok(Box::new(Fake(move |report: &mut Report| {
                    if !good.load(SeqCst) {
                        return Err(Reason::DriverMissing);
                    }
                    report.device(device(Kind::Gpu)).value(What::Load, Some(1.0));
                    Ok(())
                })))
            }),
        };
        let sensors = Sensors::with(vec![flaky], Times { waits: [30, 60, 120, 120].map(Duration::from_millis), ..TIMES });
        sensors.want(&[Kind::Gpu]);
        eventually("it was tried four times", || lock(&opened).len() >= 4);
        let tried = lock(&opened).clone();
        let waits: Vec<_> = tried.windows(2).map(|two| two[1] - two[0]).collect();
        assert!(waits[0] >= Duration::from_millis(30) && waits[1] >= Duration::from_millis(60) && waits[2] >= Duration::from_millis(120), "{waits:?}");
        works.store(true, SeqCst);
        eventually("it is back", || state(&sensors, Kind::Gpu) == Some(State::Fresh));
        let opened_by_then = lock(&opened).len();
        std::thread::sleep(FAST * 6);
        assert_eq!(lock(&opened).len(), opened_by_then, "it stays open while it works");
    }
    #[test]
    fn a_source_that_panics_is_one_that_failed() {
        let looks = Arc::new(AtomicU32::new(0));
        let sensors = Sensors::with(vec![spec(Kind::Gpu, |_| panic!("a mistake in a source")), counting(Kind::Cpu, &looks)], TIMES);
        sensors.want(&[Kind::Gpu, Kind::Cpu]);
        eventually("the other one goes on", || looks.load(SeqCst) > 5);
        assert_eq!(lock(&sensors.shared.board).show(&[Kind::Gpu], Instant::now()), []);
    }
    /// What it counted before a sleep and after it would be one reading, of hours.
    #[test]
    fn after_a_sleep_of_the_pc_a_source_begins_anew() {
        static SLEPT: AtomicU64 = AtomicU64::new(0);
        let opened = Arc::new(AtomicU32::new(0));
        let times = opened.clone();
        let sensors = Sensors::with(
            vec![Spec {
                name: "counter",
                kind: Kind::Network,
                every: |_| FAST,
                looks: 1,
                open: Box::new(move || {
                    times.fetch_add(1, SeqCst);
                    Ok(Box::new(Fake(|report: &mut Report| {
                        report.device(device(Kind::Network)).value(What::Load, Some(1.0));
                        Ok(())
                    })))
                }),
            }],
            Times { clock: || clock() + SLEPT.load(SeqCst), ..TIMES },
        );
        sensors.want(&[Kind::Network]);
        eventually("it reads", || state(&sensors, Kind::Network) == Some(State::Fresh));
        std::thread::sleep(FAST * 4);
        assert_eq!(opened.load(SeqCst), 1);
        SLEPT.store(3_600_000, SeqCst);
        eventually("it is opened again", || opened.load(SeqCst) == 2);
        std::thread::sleep(FAST * 4);
        assert_eq!((opened.load(SeqCst), state(&sensors, Kind::Network)), (2, Some(State::Fresh)));
    }
    #[test]
    fn what_it_reads_with_is_let_go_of_as_soon_as_nobody_looks() {
        struct Held(Arc<AtomicU32>);
        impl Source for Held {
            fn look(&mut self, report: &mut Report) -> Result<(), Reason> {
                report.device(device(Kind::Network)).value(What::Load, Some(1.0));
                Ok(())
            }
        }
        impl Drop for Held {
            fn drop(&mut self) {
                self.0.fetch_sub(1, SeqCst);
            }
        }
        let held = Arc::new(AtomicU32::new(0));
        let count = held.clone();
        let open: Open = Box::new(move || {
            count.fetch_add(1, SeqCst);
            Ok(Box::new(Held(count.clone())))
        });
        let sensors = Sensors::with(vec![Spec { name: "held", kind: Kind::Network, every: |_| FAST, looks: 1, open }], TIMES);
        for _ in 0..2 {
            sensors.want(&[Kind::Network]);
            eventually("it reads", || held.load(SeqCst) == 1);
            sensors.want(&[]);
            eventually("nothing is held for nobody", || held.load(SeqCst) == 0);
        }
    }
    #[test]
    fn what_changes_for_one_does_not_hurry_the_others() {
        let looks = Arc::new(AtomicU32::new(0));
        let sensors = Sensors::with(vec![Spec { every: |pace| pace.max(Duration::from_secs(60)), ..counting(Kind::Volume, &looks) }], TIMES);
        sensors.want(&[Kind::Volume]);
        eventually("the first look is at once", || looks.load(SeqCst) == 1);
        sensors.want(&[Kind::Volume, Kind::Cpu]);
        sensors.set_pace(PACES.1);
        std::thread::sleep(FAST * 3);
        assert_eq!(looks.load(SeqCst), 1);
        // Out of sight and back, it does look.
        sensors.want(&[]);
        std::thread::sleep(FAST);
        sensors.want(&[Kind::Volume]);
        eventually("it was away", || looks.load(SeqCst) == 2);
    }
    #[test]
    fn everybody_looks_at_the_same_moments() {
        let sensors = Sensors::with(vec![], TIMES);
        let shared = &sensors.shared;
        let next = shared.next(FAST);
        assert!(next > Instant::now() && next <= Instant::now() + FAST);
        let steps = (next - shared.begun).as_nanos();
        assert_eq!(steps % FAST.as_nanos(), 0);
        assert!(sensors.until_next() <= PACE + AFTER);
        sensors.set_pace(Duration::from_millis(1));
        assert_eq!(lock(&shared.wanted).pace, PACES.0, "never faster than that");
    }
}
