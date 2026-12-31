//! The drives: what they do every second, and now and then how they are. They
//! are opened without the right to read or write, only to be asked, and
//! closed again at once: an open one could not be removed safely.
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows_sys::Win32::Storage::FileSystem::{FILE_DEVICE_DISK, GetLogicalDrives};
use windows_sys::Win32::System::Power::GetDevicePowerState;
use windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows_sys::core::GUID;
use crate::board::Report;
use crate::device::{Open, paths, u16_at, u32_at, u64_at};
use crate::model::{Device, Kind, Reason, What, mark};
use crate::rate::Rate;
use crate::threads::Source;

/// `GUID_DEVINTERFACE_DISK`: every drive that is there.
const DRIVES: GUID = GUID::from_u128(0x53f56307_b6bf_11d0_94f2_00a0c91efb8b);
/// These ask and change nothing (`FILE_ANY_ACCESS`, winioctl.h).
const QUERY_PROPERTY: u32 = 0x002D_1400;
const DEVICE_NUMBER: u32 = 0x002D_1080;
const PERFORMANCE: u32 = 0x0007_0020;
/// An ATA drive's own health data (SMART), which Windows fetches for whoever asks.
const PREDICT_FAILURE: u32 = 0x002D_1100;
/// `STORAGE_PROPERTY_ID` and `STORAGE_BUS_TYPE`.
const DESCRIPTION: u32 = 0;
const NVME_LOG: u32 = 50;
const TEMPERATURE: u32 = 52;
const BUS_ATA: u32 = 3;
const BUS_SATA: u32 = 11;
const BUS_NVME: u32 = 17;
const LOG_SIZE: usize = 512;
/// The numbers of what an ATA drive knows about itself: its temperature, and the one of the air around it, which is all that some have.
const DEGREES: [u8; 2] = [194, 190];
/// How much of its life is left, as Samsung counts it. Others mean something else by the same number.
const SAMSUNGS_LIFE: u8 = 177;
/// Drives come and go, and so do their letters.
const LIST_AGAIN: Duration = Duration::from_secs(10);

impl Open {
    /// Asking for this wakes nothing up.
    fn is_awake(&self) -> bool {
        let mut on = 1;
        // SAFETY: the handle is open, and the answer is a local. A drive that does not say is on.
        unsafe { GetDevicePowerState(self.0, &mut on) == 0 || on != 0 }
    }
    fn property(&self, property: u32) -> Option<Vec<u8>> {
        // STORAGE_PROPERTY_QUERY: which one, the plain question, and nothing more.
        let question: Vec<u8> = [property, 0, 0].iter().flat_map(|part| part.to_le_bytes()).collect();
        self.ask(QUERY_PROPERTY, &question, 1024)
    }
    /// Windows' number of the drive that this is, or is on.
    fn number(&self) -> Option<u32> {
        number(&self.ask(DEVICE_NUMBER, &[], 12)?)
    }
}
/// `STORAGE_DEVICE_NUMBER`. A letter that is only made up, like Google Drive's, calls itself something else and is on no drive, whatever number it gives.
fn number(answer: &[u8]) -> Option<u32> {
    (u32_at(answer, 0)? == FILE_DEVICE_DISK).then(|| u32_at(answer, 4))?
}
/// `STORAGE_DEVICE_DESCRIPTOR`: its name, and how it is connected.
fn description(answer: &[u8]) -> Option<(String, u32)> {
    let word = |at: usize| {
        let start = u32_at(answer, at)? as usize;
        let word = answer.get(start..).filter(|_| start > 0)?.split(|&byte| byte == 0).next()?;
        Some(String::from_utf8_lossy(word).trim().to_string())
    };
    let name = [word(12), word(16)].into_iter().flatten().filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
    Some((name, u32_at(answer, 28)?))
}
/// `STORAGE_TEMPERATURE_DATA_DESCRIPTOR`: at how many degrees it warns.
fn warns_at(answer: &[u8]) -> Option<f32> {
    u16_at(answer, 10).map(|degrees| degrees as i16).filter(|degrees| (30..=120).contains(degrees)).map(f32::from)
}
/// The first bytes of an NVMe drive's own health log: °C, and percent of its life used.
fn health(log: &[u8]) -> Option<(f64, f64)> {
    // It counts from absolute zero; 0 is a drive that does not measure.
    let kelvin = u16_at(log, 1).filter(|&kelvin| kelvin > 0)?;
    Some((f64::from(kelvin) - 273.0, f64::from(*log.get(5)?)))
}
/// `STORAGE_PREDICT_FAILURE`: °C, and percent of its life used.
fn ata_health(answer: &[u8], name: &str) -> Option<(f64, Option<f64>)> {
    // Behind whether it expects to fail soon. All bytes of it together make a round number, by which the drive says that they are right.
    let data = answer.get(4..4 + LOG_SIZE).filter(|data| data.iter().fold(0_u8, |sum, byte| sum.wrapping_add(*byte)) == 0)?;
    // Thirty of 12 bytes: its number, two of flags, how good it is (100 is as new) and was at worst, and what the drive counted.
    let one = |number: u8| data[2..2 + 30 * 12].as_chunks::<12>().0.iter().find(|one| one[0] == number);
    let degrees = DEGREES.into_iter().filter_map(one).map(|one| f64::from(one[5])).find(|degrees| (5.0..=125.0).contains(degrees))?;
    let life = one(SAMSUNGS_LIFE).filter(|_| name.starts_with("Samsung")).map(|one| 100.0 - f64::from(one[3].min(100)));
    Some((degrees, life))
}
fn health_log(drive: &Open) -> Option<Vec<u8>> {
    // STORAGE_PROPERTY_QUERY with STORAGE_PROTOCOL_SPECIFIC_DATA: NVMe, log page, 2 for health; the answer comes 40 bytes after that begins.
    let mut question: Vec<u8> = [NVME_LOG, 0, 3, 2, 2, 0, 40, LOG_SIZE as u32, 0, 0, 0, 0].iter().flat_map(|part: &u32| part.to_le_bytes()).collect();
    let room = question.len() + LOG_SIZE;
    question.resize(room, 0);
    let answer = drive.ask(QUERY_PROPERTY, &question, room)?;
    let start = 8 + u32_at(&answer, 24)? as usize;
    answer.get(start..start + LOG_SIZE).map(<[u8]>::to_vec)
}

#[derive(Clone)]
struct Drive {
    path: String,
    bus: u32,
    device: Device,
}
/// The drives that are there, asked about once each.
#[derive(Default)]
struct Drives {
    list: Vec<Drive>,
    known: HashMap<String, (String, u32, Option<f32>)>,
    listed: Option<Instant>,
}
impl Drives {
    fn now(&mut self) -> &[Drive] {
        if self.listed.is_none_or(|at| at.elapsed() > LIST_AGAIN) {
            self.listed = Some(Instant::now());
            let letters = letters();
            let system = system_letter();
            self.list = paths(&DRIVES)
                .into_iter()
                .filter_map(|path| {
                    let drive = Open::ask_only(&path)?;
                    let (name, bus, limit) = match self.known.get(&path) {
                        Some(known) => known.clone(),
                        None => {
                            let (name, bus) = description(&drive.property(DESCRIPTION)?)?;
                            let known = (name, bus, drive.property(TEMPERATURE).as_deref().and_then(warns_at));
                            self.known.insert(path.clone(), known.clone());
                            known
                        }
                    };
                    let number = drive.number();
                    let own: Vec<char> = letters.iter().filter(|(_, on)| Some(*on) == number).map(|(letter, _)| *letter).collect();
                    let detail = own.iter().map(|letter| format!("{letter}:")).collect::<Vec<_>>().join(" ");
                    let device = Device { id: format!("disk:{}", mark(&path.to_lowercase())), kind: Kind::Disk, name, detail, limit, rank: own.contains(&system).into() };
                    Some(Drive { path, bus, device })
                })
                .collect();
        }
        &self.list
    }
    /// One did not open: whatever is there now is looked for at once.
    fn again(&mut self) {
        self.listed = None;
    }
}
/// The letters that are in use.
pub(crate) fn used_letters() -> impl Iterator<Item = char> {
    // SAFETY: a plain query.
    let used = unsafe { GetLogicalDrives() };
    ('A'..='Z').enumerate().filter(move |(at, _)| used >> at & 1 == 1).map(|(_, letter)| letter)
}
/// Which drive each letter is on.
fn letters() -> Vec<(char, u32)> {
    used_letters().filter_map(|letter| Some((letter, Open::ask_only(&format!(r"\\.\{letter}:"))?.number()?))).collect()
}
/// Where Windows is.
pub(crate) fn system_letter() -> char {
    let mut folder = [0_u16; 260];
    // SAFETY: the room has the length it is said to have.
    unsafe { GetSystemWindowsDirectoryW(folder.as_mut_ptr(), folder.len() as u32) };
    char::from_u32(u32::from(folder[0])).filter(char::is_ascii_alphabetic).unwrap_or('C').to_ascii_uppercase()
}

/// Reading and writing, and how much of the time.
#[derive(Default)]
pub(crate) struct Activity {
    drives: Drives,
    counters: HashMap<String, Counters>,
}
#[derive(Default)]
struct Counters {
    read: Rate,
    written: Rate,
    /// The time it had nothing to do, and the time there was, both by the drive's own clock.
    idle: Option<(u64, u64)>,
}
impl Counters {
    /// `DISK_PERFORMANCE`: read, written and busy, since the last time.
    fn since(&mut self, now: Instant, answer: &[u8]) -> Option<[Option<f64>; 3]> {
        let (read, written, idle, clock) = (u64_at(answer, 0)?, u64_at(answer, 8)?, u64_at(answer, 32)?, u64_at(answer, 56)?);
        let busy = self.idle.replace((idle, clock)).and_then(|(idle_then, then)| {
            let all = clock.checked_sub(then).filter(|&all| all > 0)?;
            Some((100.0 * (1.0 - idle.checked_sub(idle_then)? as f64 / all as f64)).clamp(0.0, 100.0))
        });
        Some([self.read.per_second(now, read), self.written.per_second(now, written), busy])
    }
}
impl Activity {
    pub(crate) fn open() -> Result<Box<dyn Source>, Reason> {
        Ok(Box::new(Self::default()))
    }
}
impl Source for Activity {
    fn look(&mut self, report: &mut Report) -> Result<(), Reason> {
        let mut lost = false;
        for drive in self.drives.now() {
            let Some(open) = Open::ask_only(&drive.path) else {
                lost = true;
                continue;
            };
            let answer = open.ask(PERFORMANCE, &[], 128);
            let mut readings = report.device(drive.device.clone());
            match answer.and_then(|answer| self.counters.entry(drive.path.clone()).or_default().since(Instant::now(), &answer)) {
                Some([read, written, busy]) => readings.value(What::Load, busy).value(What::Read, read).value(What::Write, written),
                None => readings.given(What::Load, Err(Reason::NotSupported)),
            };
        }
        if lost {
            self.drives.again();
        }
        Ok(())
    }
}

/// How warm it is, and how much of its life is used.
#[derive(Default)]
pub(crate) struct Health {
    drives: Drives,
}
impl Health {
    pub(crate) fn open() -> Result<Box<dyn Source>, Reason> {
        Ok(Box::new(Self::default()))
    }
}
impl Source for Health {
    fn look(&mut self, report: &mut Report) -> Result<(), Reason> {
        let mut lost = false;
        for drive in self.drives.now() {
            let Some(open) = Open::ask_only(&drive.path) else {
                lost = true;
                continue;
            };
            let found = match drive.bus {
                BUS_NVME | BUS_ATA | BUS_SATA if !open.is_awake() => Err(Reason::Asleep),
                BUS_NVME => health_log(&open).as_deref().and_then(health).map(|(degrees, wear)| (degrees, Some(wear))).ok_or(Reason::NotSupported),
                BUS_ATA | BUS_SATA => open.ask(PREDICT_FAILURE, &[], 4 + LOG_SIZE).and_then(|answer| ata_health(&answer, &drive.device.name)).ok_or(Reason::NotSupported),
                _ => Err(Reason::NotSupported),
            };
            let mut readings = report.device(drive.device.clone());
            match found {
                Ok((degrees, None)) => readings.value(What::Temperature, Some(degrees)),
                Ok((degrees, wear)) => readings.value(What::Temperature, Some(degrees)).value(What::Wear, wear),
                Err(reason) => readings.given(What::Temperature, Err(reason)),
            };
        }
        if lost {
            self.drives.again();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_health_log_is_read_as_the_drive_wrote_it() {
        // The first bytes of a real one: 44 °C, all of the spare left, 8 % used.
        let mut log = vec![0_u8; LOG_SIZE];
        log[..6].copy_from_slice(&[0, 0x3D, 0x01, 100, 10, 8]);
        assert_eq!(health(&log), Some((44.0, 8.0)));
        log[1] = 0;
        log[2] = 0;
        assert_eq!(health(&log), None, "a drive that does not measure");
        assert_eq!(health(&[0, 1]), None);
    }
    #[test]
    fn an_ata_drive_says_how_warm_it_is_and_how_much_it_was_used() {
        let answer = |known: &[(u8, u8, u8)]| {
            let mut answer = vec![0_u8; 4 + LOG_SIZE];
            for (index, &(number, good, counted)) in known.iter().enumerate() {
                let at = 6 + index * 12;
                (answer[at], answer[at + 3], answer[at + 5]) = (number, good, counted);
            }
            let sum = answer.iter().fold(0_u8, |sum, byte| sum.wrapping_add(*byte));
            *answer.last_mut().unwrap() = 0_u8.wrapping_sub(sum);
            answer
        };
        // As a Samsung SSD 860 EVO said it: 31°, and 19% of its life gone.
        let evo = answer(&[(5, 100, 0), (9, 94, 0), (12, 95, 0x17), (177, 81, 0x15), (190, 69, 31), (241, 99, 0xFA)]);
        assert_eq!(ata_health(&evo, "Samsung SSD 860 EVO 1TB"), Some((31.0, Some(19.0))));
        assert_eq!(ata_health(&evo, "Another SSD"), Some((31.0, None)), "nobody knows how the others count");
        assert_eq!(ata_health(&answer(&[(190, 55, 45), (194, 62, 38)]), ""), Some((38.0, None)), "its own before the air around it");
        assert_eq!(ata_health(&answer(&[(194, 0, 0), (190, 59, 41)]), ""), Some((41.0, None)), "one of the two is not measured");
        assert_eq!(ata_health(&answer(&[(9, 100, 33)]), ""), None, "it has no temperature");
        let mut wrong = evo.clone();
        wrong[400] ^= 1;
        assert_eq!(ata_health(&wrong, ""), None, "the bytes do not add up");
        assert_eq!((ata_health(&evo[..300], ""), ata_health(&[], "")), (None, None));
    }
    #[test]
    fn a_drive_says_its_name_and_when_it_is_too_warm() {
        let mut answer = vec![0_u8; 40];
        answer[16..20].copy_from_slice(&40_u32.to_le_bytes());
        answer[28..32].copy_from_slice(&BUS_NVME.to_le_bytes());
        answer.extend(b"Samsung SSD 990 EVO Plus 1TB   \0");
        assert_eq!(description(&answer), Some(("Samsung SSD 990 EVO Plus 1TB".into(), BUS_NVME)));
        assert_eq!(description(&answer[..20]), None);
        let mut temperatures = vec![0_u8; 24];
        temperatures[10..12].copy_from_slice(&81_i16.to_le_bytes());
        assert_eq!(warns_at(&temperatures), Some(81.0));
        temperatures[10..12].copy_from_slice(&(-274_i16).to_le_bytes());
        assert_eq!(warns_at(&temperatures), None, "it does not say");
    }
    #[test]
    fn the_work_of_a_drive_is_what_was_done_since_the_last_time() {
        let answer = |read: u64, written: u64, idle: u64, clock: u64| {
            let mut bytes = vec![0_u8; 88];
            for (at, value) in [(0, read), (8, written), (32, idle), (56, clock)] {
                bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
            }
            bytes
        };
        let mut counters = Counters::default();
        let start = Instant::now();
        assert_eq!(counters.since(start, &answer(1000, 0, 0, 0)), Some([None, None, None]));
        assert_eq!(counters.since(start + Duration::from_secs(1), &answer(5000, 500, 7_500_000, 10_000_000)), Some([Some(4000.0), Some(500.0), Some(25.0)]));
        assert_eq!(counters.since(start + Duration::from_secs(2), &answer(5000, 500, 7_500_000, 10_000_000)).unwrap()[2], None, "its clock stood still");
        assert_eq!(counters.since(start, &[0; 8]), None);
    }
    #[test]
    fn a_letter_that_is_made_up_is_on_no_drive() {
        let answer = |kind: u32, number: u32| [kind, number, 3].iter().flat_map(|part| part.to_le_bytes()).collect::<Vec<_>>();
        assert_eq!(number(&answer(FILE_DEVICE_DISK, 2)), Some(2));
        // What Google Drive's says of itself: a file system, on the first drive.
        assert_eq!(number(&answer(8, 0)), None);
        assert_eq!(number(&[7, 0]), None);
    }
    #[test]
    fn the_drive_with_windows_comes_first() {
        let mut drives = Drives::default();
        let list = drives.now();
        // A runner without a drive of its own to ask about has none.
        for drive in list {
            assert!(!drive.device.name.is_empty() && drive.device.id.starts_with("disk:") && !drive.device.id.contains('#'), "{:?}", drive.device);
        }
        assert!(list.iter().filter(|drive| drive.device.rank == 1).count() <= 1);
        assert!(used_letters().any(|letter| letter == system_letter()));
    }
}
