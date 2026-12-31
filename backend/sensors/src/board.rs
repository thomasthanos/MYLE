//! The last readings of every source, how old they are, and the five minutes before.
use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};
use serde::Serialize;
use crate::model::{Device, Kind, Metric, Reading, Reason, State, What};

/// How far back a graph goes.
const HISTORY: Duration = Duration::from_secs(5 * 60);
/// Nothing in a PC that works is colder or hotter than this.
const BELIEVABLE: std::ops::RangeInclusive<f64> = 5.0..=125.0;
/// A temperature that jumps further than this between two readings has to say so twice.
const JUMP: f64 = 40.0;
/// How many times a reading may be left out before it is old, and before it is gone; and at least how long.
const OLD: (u32, Duration) = (3, Duration::from_secs(3));
const GONE: (u32, Duration) = (10, Duration::from_secs(30));

/// The mean since the last one, and the highest in between.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Value {
    pub(crate) mean: f64,
    pub(crate) peak: f64,
}
/// One look: the highest is what there is.
impl From<f64> for Value {
    fn from(value: f64) -> Self {
        Self { mean: value, peak: value }
    }
}
pub(crate) type Given = Result<Value, Reason>;

/// What one look at a source found.
#[derive(Default)]
pub(crate) struct Report {
    /// Which look of its round this is; 0 is the one that reports (`threads::Spec::looks`).
    pub(crate) turn: u32,
    pub(crate) devices: Vec<(Device, Vec<(Metric, Given)>)>,
}
impl Report {
    pub(crate) fn device(&mut self, device: Device) -> Readings<'_> {
        self.devices.push((device, Vec::new()));
        Readings(&mut self.devices.last_mut().expect("just added").1)
    }
}
pub(crate) struct Readings<'a>(&'a mut Vec<(Metric, Given)>);
impl Readings<'_> {
    /// `None`: not yet. The first look at a counter has nothing to measure from.
    pub(crate) fn value(&mut self, metric: impl Into<Metric>, value: Option<f64>) -> &mut Self {
        self.0.push((metric.into(), value.map(Value::from).ok_or(Reason::Waiting)));
        self
    }
    pub(crate) fn given(&mut self, metric: impl Into<Metric>, given: Given) -> &mut Self {
        self.0.push((metric.into(), given));
        self
    }
}

struct Kept {
    source: &'static str,
    given: Given,
    at: Instant,
    /// The source reports this often.
    every: Duration,
    /// A temperature that is not believed yet.
    suspect: Option<f64>,
    history: VecDeque<(Instant, Value)>,
}
struct Known {
    device: Device,
    /// Which sources know it, and whether each found it at its last look.
    found: BTreeMap<&'static str, bool>,
    readings: BTreeMap<Metric, Kept>,
}
#[derive(Default)]
pub(crate) struct Board {
    devices: BTreeMap<(Kind, String), Known>,
    /// Sources that do not work now, and why.
    failing: BTreeMap<&'static str, Reason>,
}

/// A device as the page gets it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Shown {
    #[serde(flatten)]
    pub device: Device,
    /// The one of its kind that stands for all of them on a small card.
    pub main: bool,
    pub readings: BTreeMap<Metric, Reading>,
}
/// One moment of a graph: seconds ago, the mean, the highest.
pub type Moment = (f32, f32, f32);

impl Board {
    pub(crate) fn publish(&mut self, source: &'static str, every: Duration, report: Report, now: Instant) {
        self.failing.remove(source);
        for known in self.devices.values_mut() {
            if let Some(found) = known.found.get_mut(source) {
                *found = false;
            }
        }
        for (device, readings) in report.devices {
            let known = self.devices.entry((device.kind, device.id.clone())).or_insert_with(|| Known { device: device.clone(), found: BTreeMap::new(), readings: BTreeMap::new() });
            // Two sources can know a device; what only one of them knows of it stays.
            known.device = Device { limit: device.limit.or(known.device.limit), ..device };
            known.found.insert(source, true);
            for (metric, given) in readings {
                let kept = known.readings.entry(metric).or_insert_with(|| Kept { source, given: Err(Reason::Waiting), at: now, every, suspect: None, history: VecDeque::new() });
                kept.take(metric.what, given, now);
                (kept.source, kept.every) = (source, every);
            }
        }
    }
    /// What it gave before grows old, and then the reason takes its place.
    pub(crate) fn failed(&mut self, source: &'static str, reason: Reason) {
        self.failing.insert(source, reason);
    }
    /// After a rest the last readings say nothing about now. The graph keeps them.
    pub(crate) fn rested(&mut self, source: &'static str) {
        for kept in self.devices.values_mut().flat_map(|known| known.readings.values_mut()).filter(|kept| kept.source == source) {
            kept.given = Err(Reason::Waiting);
            kept.suspect = None;
        }
    }

    pub(crate) fn show(&self, kinds: &[Kind], now: Instant) -> Vec<Shown> {
        let mut shown: Vec<_> = self
            .devices
            .iter()
            .filter(|((kind, _), _)| kinds.contains(kind))
            .map(|(_, known)| {
                let there = known.found.values().any(|&found| found);
                let readings = known.readings.iter().map(|(&metric, kept)| (metric, self.reading(kept, there, now))).collect();
                (there, Shown { device: known.device.clone(), main: false, readings })
            })
            .collect();
        // The most important first, and one that has left after the ones that are there.
        shown.sort_by_key(|(there, one)| (one.device.kind, !there, std::cmp::Reverse(one.device.rank)));
        let mut before = None;
        for (_, one) in &mut shown {
            one.main = before.replace(one.device.kind) != Some(one.device.kind);
        }
        shown.into_iter().map(|(_, one)| one).collect()
    }
    fn reading(&self, kept: &Kept, there: bool, now: Instant) -> Reading {
        let missing = |reason| Reading { value: None, peak: None, state: State::Missing(reason) };
        if !there {
            return missing(Reason::Disconnected);
        }
        let value = match kept.given {
            Ok(value) => value,
            Err(Reason::Waiting) => return missing(self.failing.get(kept.source).copied().unwrap_or(Reason::Waiting)),
            Err(reason) => return missing(reason),
        };
        let age = now.saturating_duration_since(kept.at);
        let past = |(times, least): (u32, Duration)| age > (kept.every * times).max(least);
        if past(GONE) {
            return missing(self.failing.get(kept.source).copied().unwrap_or(Reason::Failed));
        }
        Reading {
            value: Some(short(value.mean)),
            peak: (value.peak > value.mean).then_some(short(value.peak)),
            state: if past(OLD) { State::Stale } else { State::Fresh },
        }
    }
    pub(crate) fn history(&self, kind: Kind, device: &str, metric: Metric, now: Instant) -> Vec<Moment> {
        let kept = self.devices.get(&(kind, device.to_owned())).and_then(|known| known.readings.get(&metric));
        let moments = kept.into_iter().flat_map(|kept| &kept.history);
        moments.map(|&(at, value)| (now.saturating_duration_since(at).as_secs_f32(), value.mean as f32, value.peak as f32)).filter(|moment| moment.0 <= HISTORY.as_secs_f32()).collect()
    }
}
/// More digits than anybody reads would only make the message longer.
fn short(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}
impl Kept {
    fn take(&mut self, what: What, given: Given, now: Instant) {
        if let (What::Temperature, Ok(value)) = (what, given) {
            if !BELIEVABLE.contains(&value.mean) {
                // As if it had not answered: the last one grows old.
                return;
            }
            let near = |other: f64| (other - value.mean).abs() <= JUMP;
            if self.given.is_ok_and(|last| !near(last.mean)) && !self.suspect.replace(value.mean).is_some_and(near) {
                return;
            }
            self.suspect = None;
        }
        // A counter that begins anew has nothing to say for one round: the last value stays that long.
        if given == Err(Reason::Waiting) && self.given.is_ok() {
            return;
        }
        (self.given, self.at) = (given, now);
        if let Ok(value) = given {
            self.history.push_back((now, value));
            while self.history.front().is_some_and(|(at, _)| now.saturating_duration_since(*at) > HISTORY) {
                self.history.pop_front();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    fn device(id: &str, rank: u64) -> Device {
        Device { id: id.into(), kind: Kind::Gpu, name: id.to_uppercase(), detail: String::new(), limit: None, rank }
    }
    struct Trial {
        board: Board,
        now: Instant,
    }
    impl Trial {
        fn new() -> Self {
            Self { board: Board::default(), now: Instant::now() }
        }
        fn publish(&mut self, source: &'static str, readings: &[(&str, Metric, Given)]) {
            let mut report = Report::default();
            for (id, metric, given) in readings {
                report.device(device(id, 0)).given(*metric, *given);
            }
            self.board.publish(source, SECOND, report, self.now);
        }
        fn wait(&mut self, seconds: u64) -> &mut Self {
            self.now += SECOND * seconds as u32;
            self
        }
        fn state(&self, id: &str, metric: impl Into<Metric>) -> (Option<f64>, State) {
            let shown = self.board.show(&Kind::ALL, self.now);
            let reading = shown.iter().find(|one| one.device.id == id).expect("the device").readings[&metric.into()];
            (reading.value, reading.state)
        }
    }
    fn is(value: f64) -> Given {
        Ok(Value { mean: value, peak: value })
    }

    #[test]
    fn a_reading_grows_old_and_then_there_is_none() {
        let mut trial = Trial::new();
        trial.publish("a", &[("card", What::Load.into(), is(40.0))]);
        assert_eq!(trial.state("card", What::Load), (Some(40.0), State::Fresh));
        assert_eq!(trial.wait(3).state("card", What::Load), (Some(40.0), State::Fresh));
        assert_eq!(trial.wait(1).state("card", What::Load), (Some(40.0), State::Stale));
        assert_eq!(trial.wait(27).state("card", What::Load), (None, State::Missing(Reason::Failed)));
        trial.publish("a", &[("card", What::Load.into(), is(41.0))]);
        assert_eq!(trial.state("card", What::Load), (Some(41.0), State::Fresh), "and it is back at once");
    }
    #[test]
    fn what_is_read_seldom_is_not_old_so_soon() {
        let mut trial = Trial::new();
        let mut report = Report::default();
        report.device(device("drive", 0)).value(What::Used, Some(1e9));
        trial.board.publish("space", SECOND * 30, report, trial.now);
        assert_eq!(trial.wait(89).state("drive", What::Used).1, State::Fresh);
        assert_eq!(trial.wait(2).state("drive", What::Used).1, State::Stale);
    }
    #[test]
    fn a_source_that_fails_says_why_and_leaves_the_others_alone() {
        let mut trial = Trial::new();
        trial.publish("a", &[("card", What::Load.into(), is(40.0))]);
        trial.board.failed("a", Reason::DriverMissing);
        for _ in 0..31 {
            trial.wait(1);
            trial.publish("b", &[("other", What::Load.into(), is(7.0))]);
        }
        assert_eq!(trial.state("card", What::Load), (None, State::Missing(Reason::DriverMissing)));
        assert_eq!(trial.state("other", What::Load), (Some(7.0), State::Fresh));
    }
    #[test]
    fn a_device_that_leaves_keeps_its_place_and_goes_on_when_it_is_back() {
        let mut trial = Trial::new();
        let both = [("one", What::Read.into(), is(1.0)), ("two", What::Read.into(), is(2.0))];
        trial.publish("a", &both);
        trial.wait(1).publish("a", &both[..1]);
        assert_eq!(trial.state("two", What::Read), (None, State::Missing(Reason::Disconnected)));
        assert_eq!(trial.state("one", What::Read).1, State::Fresh);
        trial.wait(1).publish("a", &both);
        assert_eq!(trial.state("two", What::Read), (Some(2.0), State::Fresh));
    }
    #[test]
    fn two_sources_can_know_the_same_device() {
        let mut trial = Trial::new();
        trial.publish("activity", &[("drive", What::Load.into(), is(3.0))]);
        let mut report = Report::default();
        report.device(Device { limit: Some(81.0), ..device("drive", 0) }).value(What::Temperature, Some(42.0));
        trial.board.publish("health", SECOND * 5, report, trial.now);
        trial.publish("activity", &[("drive", What::Load.into(), is(4.0))]);
        let shown = trial.board.show(&[Kind::Gpu], trial.now);
        assert_eq!((shown.len(), shown[0].device.limit, shown[0].readings.len()), (1, Some(81.0), 2));
        // Gone only when none of them finds it any more.
        trial.publish("activity", &[]);
        assert_eq!(trial.state("drive", What::Temperature).0, Some(42.0));
        trial.board.publish("health", SECOND * 5, Report::default(), trial.now);
        assert_eq!(trial.state("drive", What::Temperature).1, State::Missing(Reason::Disconnected));
    }
    #[test]
    fn a_temperature_nothing_can_have_is_not_shown() {
        let mut trial = Trial::new();
        let read = |trial: &mut Trial, degrees| trial.wait(1).publish("a", &[("card", What::Temperature.into(), is(degrees))]);
        read(&mut trial, 0.0);
        assert_eq!(trial.state("card", What::Temperature), (None, State::Missing(Reason::Waiting)));
        read(&mut trial, 42.0);
        read(&mut trial, 255.0);
        assert_eq!(trial.state("card", What::Temperature).0, Some(42.0));
        // A jump has to be seen twice; one that was a slip is forgotten.
        read(&mut trial, 95.0);
        assert_eq!(trial.state("card", What::Temperature).0, Some(42.0));
        read(&mut trial, 43.0);
        assert_eq!(trial.state("card", What::Temperature).0, Some(43.0));
        read(&mut trial, 96.0);
        read(&mut trial, 97.0);
        assert_eq!(trial.state("card", What::Temperature).0, Some(97.0));
    }
    #[test]
    fn a_graph_keeps_five_minutes_the_peaks_and_the_gaps() {
        let mut trial = Trial::new();
        for second in 0..400 {
            // Put away for a minute.
            if !(200..260).contains(&second) {
                trial.publish("a", &[("card", What::Load.into(), Ok(Value { mean: 10.0, peak: if second == 390 { 99.0 } else { 10.0 } }))]);
            }
            trial.wait(1);
        }
        let graph = trial.board.history(Kind::Gpu, "card", What::Load.into(), trial.now);
        assert_eq!(graph.len(), 300 - 60, "{:?} … {:?}", graph.first(), graph.last());
        assert!(graph.iter().any(|&(ago, mean, peak)| ago == 10.0 && mean == 10.0 && peak == 99.0));
        assert!(graph.windows(2).any(|two| two[0].0 - two[1].0 > 59.0), "the minute it was away is a gap, not a line");
        assert!(trial.board.history(Kind::Gpu, "nobody", What::Load.into(), trial.now).is_empty());
    }
    #[test]
    fn after_a_rest_the_last_readings_are_not_shown_as_now() {
        let mut trial = Trial::new();
        trial.publish("a", &[("card", What::Load.into(), is(40.0))]);
        trial.wait(600).board.rested("a");
        assert_eq!(trial.state("card", What::Load), (None, State::Missing(Reason::Waiting)));
    }
    #[test]
    fn the_first_of_a_kind_is_the_one_that_counts() {
        let mut board = Board::default();
        let now = Instant::now();
        let mut report = Report::default();
        report.device(device("built in", 0)).value(What::Load, Some(1.0));
        report.device(device("card", 16 << 30)).value(What::Load, Some(2.0));
        board.publish("a", SECOND, report, now);
        let order = |board: &Board| board.show(&[Kind::Gpu], now).iter().map(|one| (one.device.id.clone(), one.main)).collect::<Vec<_>>();
        assert_eq!(order(&board), [("card".into(), true), ("built in".into(), false)]);
        // Without it, the other one stands in.
        let mut report = Report::default();
        report.device(device("built in", 0)).value(What::Load, Some(1.0));
        board.publish("a", SECOND, report, now);
        assert_eq!(order(&board), [("built in".into(), true), ("card".into(), false)]);
        assert!(board.show(&[Kind::Cpu], now).is_empty(), "nobody asked for it");
    }
}
