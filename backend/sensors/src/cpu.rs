//! The processor. Its load is the time its cores had work, which is what Task
//! Manager shows since Windows 11 24H2 (before that it counted how fast they
//! ran as well, and showed more). The speed is Windows' own count of it, and the
//! power comes from the processor's meter.
use std::collections::VecDeque;
use std::ptr::null_mut;
use windows_sys::Wdk::System::SystemInformation::{NtQuerySystemInformation, SystemProcessorPerformanceInformation};
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows_sys::Win32::System::WindowsProgramming::SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION;
use windows_sys::core::GUID;
use crate::board::{Report, Value};
use crate::counters::{Counter, Query};
use crate::device::{Open, paths, u16_at, u64_at};
use crate::model::{Device, Kind, Reason, What, tidy};
use crate::threads::Source;

/// The looks one report is made of.
pub(crate) const LOOKS: u32 = 4;
const MOST_CORES: usize = 256;

fn device() -> Device {
    Device { id: "cpu".into(), kind: Kind::Cpu, name: name().map_or_else(|| "Processor".into(), |name| tidy(&name)), detail: String::new(), limit: None, rank: 0 }
}
fn name() -> Option<String> {
    let mut name = [0_u16; 128];
    let mut bytes = size_of_val(&name) as u32;
    // SAFETY: both names end with a zero, and the room is as large as it is said to be.
    let read = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            windows_sys::w!(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0"),
            windows_sys::w!("ProcessorNameString"),
            RRF_RT_REG_SZ,
            null_mut(),
            name.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    (read == 0).then(|| String::from_utf16_lossy(&name[..(bytes as usize / 2).saturating_sub(1).min(name.len())]))
}

/// How long a core has been at work, and how long it has been there at all.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Time {
    busy: i64,
    all: i64,
}
impl Time {
    fn percent(self) -> Option<f64> {
        (self.all > 0).then(|| (100.0 * self.busy as f64 / self.all as f64).clamp(0.0, 100.0))
    }
}
impl std::iter::Sum for Time {
    fn sum<I: Iterator<Item = Self>>(times: I) -> Self {
        times.fold(Self::default(), |sum, time| Self { busy: sum.busy + time.busy, all: sum.all + time.all })
    }
}

pub(crate) struct Load {
    device: Device,
    last: Vec<Time>,
    /// What every core did in each of the last looks.
    round: VecDeque<Vec<Time>>,
}
impl Load {
    pub(crate) fn open() -> Result<Box<dyn Source>, Reason> {
        Ok(Box::new(Self { device: device(), last: Vec::new(), round: VecDeque::new() }))
    }
    fn report(&self, report: &mut Report) {
        let all = |core: usize| self.round.iter().filter_map(move |look| look.get(core)).copied();
        let looks: Vec<f64> = self.round.iter().filter_map(|look| look.iter().copied().sum::<Time>().percent()).collect();
        let whole = self.round.iter().flatten().copied().sum::<Time>().percent();
        let mut readings = report.device(self.device.clone());
        readings.given(What::Load, whole.map(|mean| Value { mean, peak: looks.iter().copied().fold(mean, f64::max) }).ok_or(Reason::Waiting));
        for core in 0..self.last.len() {
            readings.value(What::Load.of(core + 1), all(core).sum::<Time>().percent());
        }
    }
}
impl Source for Load {
    fn look(&mut self, report: &mut Report) -> Result<(), Reason> {
        let now = times().ok_or(Reason::Failed)?;
        let before = std::mem::replace(&mut self.last, now);
        if before.len() == self.last.len() {
            let look = self.last.iter().zip(&before).map(|(now, then)| Time { busy: now.busy - then.busy, all: now.all - then.all });
            self.round.push_back(look.collect());
            if self.round.len() > LOOKS as usize {
                self.round.pop_front();
            }
        } else {
            self.round.clear();
        }
        // The first ones are told at once: somebody has just opened the dashboard.
        if report.turn == 0 || self.round.len() < LOOKS as usize {
            self.report(report);
        }
        Ok(())
    }
}
fn times() -> Option<Vec<Time>> {
    let mut cores = vec![SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION::default(); MOST_CORES];
    let mut bytes = 0;
    // SAFETY: the list is as long as it is said to be.
    let status = unsafe {
        NtQuerySystemInformation(SystemProcessorPerformanceInformation, cores.as_mut_ptr().cast(), size_of_val(&cores[..]) as u32, &mut bytes)
    };
    cores.truncate(bytes as usize / size_of::<SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION>());
    // The time in the kernel has the idle time in it.
    let times = cores.iter().map(|core| Time { busy: core.KernelTime - core.IdleTime + core.UserTime, all: core.KernelTime + core.UserTime });
    (status == 0 && !cores.is_empty()).then(|| times.collect())
}

/// Speed and power. The first look at a counter of Windows can take a quarter of a second, so they do not share a thread with the load.
pub(crate) struct Speed {
    device: Device,
    clock: Option<(Query, Counter)>,
    meter: Option<Meter>,
}
impl Speed {
    pub(crate) fn open() -> Result<Box<dyn Source>, Reason> {
        let clock = Query::open().and_then(|query| query.add(r"\Processor Information(*)\Actual Frequency").map(|clock| (query, clock)));
        Ok(Box::new(Self { device: device(), clock, meter: Meter::find() }))
    }
}
impl Source for Speed {
    fn look(&mut self, report: &mut Report) -> Result<(), Reason> {
        let mut readings = report.device(self.device.clone());
        match &self.clock {
            Some((query, clock)) => {
                let cores = if query.collect() { query.values(*clock) } else { return Err(Reason::Failed) };
                let (all, fastest) = speeds(&cores);
                readings.value(What::Clock, all).value(What::Clock.of(1), fastest)
            }
            None => readings.given(What::Clock, Err(Reason::NotSupported)),
        };
        match &mut self.meter {
            Some(meter) => readings.value(What::Power, meter.watts().ok_or(Reason::Failed)?),
            None => readings.given(What::Power, Err(Reason::NotSupported)),
        };
        // The processor knows it, and Windows lets only administrators ask. What Windows itself calls a
        // thermal zone is not it: that said 28° on this kind of board while the processor drew 55 W.
        readings.given(What::Temperature, Err(Reason::NeedsApproval));
        Ok(())
    }
}
/// The mean of all cores, as Task Manager has it, and the fastest one. In MHz.
fn speeds(cores: &[(String, f64)]) -> (Option<f64>, Option<f64>) {
    let all = cores.iter().find(|(name, _)| name == "_Total").map(|(_, clock)| *clock);
    let fastest = cores.iter().filter(|(name, _)| !name.ends_with("_Total")).map(|(_, clock)| *clock).max_by(f64::total_cmp);
    (all.filter(|&clock| clock > 0.0), fastest.filter(|&clock| clock > 0.0))
}

/// What the whole chip draws, by its own meter ("Energy Metering Interface", emi.h). Windows' counters
/// tell the same, but took up to 50 ms for it where this takes a twentieth of one.
struct Meter {
    device: Open,
    /// Which of its numbers is the whole chip: the others are parts of it.
    channel: usize,
    last: Option<(u64, u64)>,
}
/// `GUID_DEVICE_ENERGY_METER`, and its questions (`FILE_READ_ACCESS`: they change nothing).
const METERS: GUID = GUID::from_u128(0x45bd8344_7ed6_49cf_a440_c276c933b053);
const METER_VERSION: u32 = 0x0022_4000;
const METER_NAMES: u32 = 0x0022_4008;
const MEASURE: u32 = 0x0022_400C;
impl Meter {
    fn find() -> Option<Self> {
        paths(&METERS).into_iter().find_map(|path| {
            let device = Open::to_read(&path)?;
            // The first version has one number for a whole device, and does not say what it is.
            (u16_at(&device.ask(METER_VERSION, &[], 2)?, 0)? == 2).then_some(())?;
            let channel = whole_chip(&device.ask(METER_NAMES, &[], 8192)?)?;
            Some(Self { device, channel, last: None })
        })
    }
    /// The mean since the last time. The outer `None`: it does not answer.
    fn watts(&mut self) -> Option<Option<f64>> {
        let answer = self.device.ask(MEASURE, &[], 4096)?;
        // EMI_CHANNEL_MEASUREMENT_DATA: the energy, and when.
        let now = (u64_at(&answer, self.channel * 16)?, u64_at(&answer, self.channel * 16 + 8)?);
        Some(self.last.replace(now).and_then(|then| power(then, now)))
    }
}
/// Picowatt-hours, over steps of 100 ns.
fn power(then: (u64, u64), now: (u64, u64)) -> Option<f64> {
    let (energy, time) = (now.0.checked_sub(then.0)?, now.1.checked_sub(then.1)?);
    // Nothing at all is a meter that has not measured since: no processor draws nothing.
    (energy > 0 && time > 0).then(|| energy as f64 * 3.6e-9 / (time as f64 * 1e-7))
}
/// `EMI_METADATA_V2`: which channel is the package, `RAPL_Package0_PKG`.
fn whole_chip(names: &[u8]) -> Option<usize> {
    /// The maker and the model, 16 letters each, and a number.
    const COUNT: usize = 66;
    let mut at = COUNT + 2;
    (0..usize::from(u16_at(names, COUNT)?)).find(|_| {
        // EMI_CHANNEL_V2: the unit, how many bytes the name has, and the name.
        let name = u16_at(names, at + 4).and_then(|length| names.get(at + 6..at + 6 + usize::from(length))).unwrap_or_default();
        at += 6 + name.len();
        let name: Vec<u16> = name.as_chunks().0.iter().map(|unit| u16::from_le_bytes(*unit)).take_while(|&unit| unit != 0).collect();
        String::from_utf16_lossy(&name).to_ascii_uppercase().ends_with("_PKG")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(looks: &[&[(i64, i64)]]) -> Load {
        let look = |cores: &&[(i64, i64)]| cores.iter().map(|&(busy, all)| Time { busy, all }).collect();
        Load { device: device(), last: vec![Time::default(); looks[0].len()], round: looks.iter().map(look).collect() }
    }
    fn told(load: &Load) -> Vec<(String, Option<(f64, f64)>)> {
        let mut report = Report::default();
        load.report(&mut report);
        report.devices.remove(0).1.into_iter().map(|(metric, given)| (metric.to_string(), given.ok().map(|value| (value.mean, value.peak)))).collect()
    }

    #[test]
    fn the_load_is_the_time_at_work_and_the_peak_is_kept() {
        let load = load(&[&[(10, 100), (0, 100)], &[(10, 100), (0, 100)], &[(100, 100), (80, 100)], &[(0, 100), (0, 100)]]);
        assert_eq!(told(&load), [("load".into(), Some((25.0, 90.0))), ("load.1".into(), Some((30.0, 30.0))), ("load.2".into(), Some((20.0, 20.0)))]);
    }
    #[test]
    fn no_time_gone_by_is_no_load() {
        assert_eq!(told(&load(&[&[(0, 0)]])), [("load".into(), None), ("load.1".into(), None)]);
    }
    #[test]
    fn the_whole_and_the_fastest_core_are_told_apart() {
        let cores = [("0,0", 5190.0), ("0,12", 1600.0), ("0,_Total", 4200.0), ("_Total", 4201.0)].map(|(name, clock)| (name.to_string(), clock));
        assert_eq!(speeds(&cores), (Some(4201.0), Some(5190.0)));
        assert_eq!(speeds(&[]), (None, None));
    }
    #[test]
    fn the_chip_is_one_meter_and_not_the_sum_of_its_parts() {
        let names = |channels: &[&str]| {
            let mut bytes = vec![0_u8; 66];
            bytes.extend((channels.len() as u16).to_le_bytes());
            for name in channels {
                // Every name has more room than it needs.
                let mut name: Vec<u16> = name.encode_utf16().collect();
                name.resize(50, 0);
                bytes.extend([0, 0, 0, 0, 100, 0]);
                bytes.extend(name.iter().flat_map(|unit| unit.to_le_bytes()));
            }
            bytes
        };
        assert_eq!(whole_chip(&names(&["RAPL_Package0_PKG", "RAPL_Package0_DRAM", "RAPL_Package0_PP0"])), Some(0));
        assert_eq!(whole_chip(&names(&["RAPL_Package0_Core0_CORE", "RAPL_Package0_PKG"])), Some(1));
        assert_eq!(whole_chip(&names(&["RAPL_Package0_DRAM"])), None);
        assert_eq!(whole_chip(&names(&["RAPL_Package0_PKG"])[..80]), None, "an answer that was cut off");
        assert_eq!(whole_chip(&[]), None);
    }
    #[test]
    fn the_power_is_the_energy_over_the_time() {
        // 55 W for a second: 55 J, or 15 277 777 778 pWh.
        let watts = power((1000, 5000), (1000 + 15_277_777_778, 5000 + 10_000_000)).unwrap();
        assert!((watts - 55.0).abs() < 1e-6, "{watts}");
        assert_eq!(power((1000, 5000), (1000, 10_005_000)), None, "never a 0 for something that is not known");
        assert_eq!(power((1000, 5000), (2000, 5000)), None);
        assert_eq!(power((1000, 5000), (10, 10_005_000)), None, "it began anew");
    }
    #[test]
    fn windows_gives_the_load_of_every_core() {
        let mut load = Load { device: device(), last: Vec::new(), round: VecDeque::new() };
        load.look(&mut Report::default()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        let mut report = Report::default();
        load.look(&mut report).unwrap();
        let (device, readings) = &report.devices[0];
        assert!(!device.name.is_empty() && !device.name.contains("(R)"), "{device:?}");
        assert_eq!(readings.len(), std::thread::available_parallelism().unwrap().get() + 1);
        assert!(readings.iter().all(|(_, given)| given.is_ok_and(|value| (0.0..=100.0).contains(&value.mean))), "{readings:?}");
    }
}
