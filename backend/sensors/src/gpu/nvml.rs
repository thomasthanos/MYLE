//! NVIDIA's cards, through the library their driver installs (`nvml.dll`, what
//! `nvidia-smi` uses). It is looked for in System32 only, never next to MYLE.
//! It reads and changes nothing.
use std::ffi::{CStr, c_char, c_void};
use std::sync::atomic::Ordering;
use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use super::{NVIDIA_READS, id};
use crate::board::{Report, Value};
use crate::model::{Device, Kind, Reason, What, tidy};
use crate::threads::Source;

type Handle = *mut c_void;
/// 0 is success for every call.
type Status = i32;

/// The structs say their size and version themselves (`NVML_STRUCT_VERSION`).
const fn version<T>(number: u32) -> u32 {
    size_of::<T>() as u32 | number << 24
}
#[repr(C)]
#[derive(Default)]
struct Utilization {
    gpu: u32,
    memory: u32,
}
/// The second version, which leaves out what the driver keeps for itself, as `nvidia-smi` does.
#[repr(C)]
#[derive(Default)]
struct MemoryInfo {
    version: u32,
    total: u64,
    reserved: u64,
    free: u64,
    used: u64,
}
#[repr(C)]
#[derive(Default)]
struct FanSpeed {
    version: u32,
    fan: u32,
    rpm: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Sample {
    /// Microseconds.
    at: u64,
    /// A union of numbers; for the load it is an unsigned one.
    value: u32,
    rest: u32,
}
#[repr(C)]
struct Pci {
    old_id: [c_char; 16],
    domain: u32,
    bus: u32,
    device: u32,
    ids: [u32; 2],
    id: [c_char; 32],
}
const LOAD_SAMPLES: i32 = 1;
const SLOWDOWN: i32 = 1;
const GRAPHICS_CLOCK: i32 = 0;
const CORE_SENSOR: u32 = 0;
const NAME_LENGTH: usize = 96;

type Plain = unsafe extern "C" fn() -> Status;
type Count = unsafe extern "C" fn(*mut u32) -> Status;
type ByIndex = unsafe extern "C" fn(u32, *mut Handle) -> Status;
type Name = unsafe extern "C" fn(Handle, *mut c_char, u32) -> Status;
type Place = unsafe extern "C" fn(Handle, *mut Pci) -> Status;
type Load = unsafe extern "C" fn(Handle, *mut Utilization) -> Status;
type Samples = unsafe extern "C" fn(Handle, i32, u64, *mut i32, *mut u32, *mut Sample) -> Status;
type Number = unsafe extern "C" fn(Handle, *mut u32) -> Status;
type NumberOf = unsafe extern "C" fn(Handle, i32, *mut u32) -> Status;
type Temperature = unsafe extern "C" fn(Handle, u32, *mut u32) -> Status;
type OwnMemory = unsafe extern "C" fn(Handle, *mut MemoryInfo) -> Status;
type Fan = unsafe extern "C" fn(Handle, *mut FanSpeed) -> Status;

struct Library {
    module: HMODULE,
    shutdown: Plain,
    count: Count,
    by_index: ByIndex,
    name: Name,
    place: Place,
    load: Load,
    temperature: Temperature,
    memory: OwnMemory,
    power: Number,
    clock: NumberOf,
    // Older drivers lack these.
    samples: Option<Samples>,
    limit: Option<NumberOf>,
    fans: Option<Number>,
    fan: Option<Fan>,
}
impl Library {
    fn open() -> Result<Self, Reason> {
        // SAFETY: the name ends with a zero, and only System32 is searched.
        let module = unsafe { LoadLibraryExW(windows_sys::w!("nvml.dll"), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if module.is_null() {
            return Err(Reason::DriverMissing);
        }
        // SAFETY: the signatures are those of NVIDIA's `nvml.h`.
        let started = unsafe { Self::start(module) };
        if started.is_none() {
            // SAFETY: loaded above, and nothing of it is kept.
            unsafe { FreeLibrary(module) };
        }
        started.ok_or(Reason::Failed)
    }
    /// # Safety
    /// `module` is NVML, whose functions have the types they are given here.
    unsafe fn start(module: HMODULE) -> Option<Self> {
        macro_rules! function {
            ($name:literal as $kind:ty) => {
                // SAFETY: the caller's promise.
                unsafe { GetProcAddress(module, windows_sys::s!($name)).map(|found| std::mem::transmute::<unsafe extern "system" fn() -> isize, $kind>(found)) }
            };
        }
        let init = function!("nvmlInit_v2" as Plain)?;
        let library = Self {
            module,
            shutdown: function!("nvmlShutdown" as Plain)?,
            count: function!("nvmlDeviceGetCount_v2" as Count)?,
            by_index: function!("nvmlDeviceGetHandleByIndex_v2" as ByIndex)?,
            name: function!("nvmlDeviceGetName" as Name)?,
            place: function!("nvmlDeviceGetPciInfo_v3" as Place)?,
            load: function!("nvmlDeviceGetUtilizationRates" as Load)?,
            temperature: function!("nvmlDeviceGetTemperature" as Temperature)?,
            memory: function!("nvmlDeviceGetMemoryInfo_v2" as OwnMemory)?,
            power: function!("nvmlDeviceGetPowerUsage" as Number)?,
            clock: function!("nvmlDeviceGetClockInfo" as NumberOf)?,
            samples: function!("nvmlDeviceGetSamples" as Samples),
            limit: function!("nvmlDeviceGetTemperatureThreshold" as NumberOf),
            fans: function!("nvmlDeviceGetNumFans" as Number),
            fan: function!("nvmlDeviceGetFanSpeedRPM" as Fan),
        };
        // SAFETY: the first call into the library; `Drop` shuts it down only after this succeeded.
        if unsafe { init() } == 0 {
            Some(library)
        } else {
            // Not started, so not shut down either; the module is freed by the caller.
            std::mem::forget(library);
            None
        }
    }
}
impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: started by `start`, and no card of it is used after this.
        unsafe {
            (self.shutdown)();
            FreeLibrary(self.module);
        }
    }
}
/// One of the calls that answer with a number.
fn number(call: impl FnOnce(*mut u32) -> Status) -> Option<f64> {
    let mut number = 0;
    (call(&mut number) == 0).then_some(f64::from(number))
}

struct Card {
    handle: Handle,
    device: Device,
    fans: u32,
    /// The newest load that was read, by the card's own time.
    newest: u64,
}
pub(crate) struct Nvidia {
    cards: Vec<Card>,
    library: Library,
}
impl Nvidia {
    pub(crate) fn open() -> Result<Box<dyn Source>, Reason> {
        // Until it is known to work, Windows shows NVIDIA's cards as well as it can.
        NVIDIA_READS.store(false, Ordering::SeqCst);
        let library = Library::open()?;
        // SAFETY: the library has been started, here and in everything below, and every result is a local.
        let count = number(|count| unsafe { (library.count)(count) }).ok_or(Reason::Failed)?;
        let cards: Vec<_> = (0..count as u32).filter_map(|index| library.card(index)).collect();
        if cards.is_empty() {
            return Err(Reason::Failed);
        }
        NVIDIA_READS.store(true, Ordering::SeqCst);
        Ok(Box::new(Self { cards, library }))
    }
}
impl Drop for Nvidia {
    fn drop(&mut self) {
        NVIDIA_READS.store(false, Ordering::SeqCst);
    }
}
impl Library {
    fn card(&self, index: u32) -> Option<Card> {
        let mut handle = std::ptr::null_mut();
        let mut name = [0 as c_char; NAME_LENGTH];
        // SAFETY: as in `Nvidia::open`; the room for the name has the length it is said to have, and all numbers of `Pci` may be 0.
        let place = unsafe {
            let mut place: Pci = std::mem::zeroed();
            let known = (self.by_index)(index, &mut handle) == 0
                && (self.name)(handle, name.as_mut_ptr(), NAME_LENGTH as u32) == 0
                && (self.place)(handle, &mut place) == 0;
            known.then_some(place)?
        };
        *name.last_mut()? = 0;
        // SAFETY: it ends with a zero at the latest there.
        let name = unsafe { CStr::from_ptr(name.as_ptr()) }.to_string_lossy();
        // SAFETY: as above.
        let (limit, fans) = unsafe {
            (self.limit.and_then(|limit| number(|to| limit(handle, SLOWDOWN, to))), self.fans.and_then(|fans| number(|to| fans(handle, to))))
        };
        let rank = self.memory(handle).map_or(0, |memory| memory.total);
        let device = Device { id: id(place.bus, place.device), kind: Kind::Gpu, name: tidy(&name), detail: String::new(), limit: limit.map(|limit| limit as f32), rank };
        Some(Card { handle, device, fans: fans.map_or(0, |fans| fans as u32), newest: 0 })
    }
    fn memory(&self, card: Handle) -> Option<MemoryInfo> {
        let mut info = MemoryInfo { version: version::<MemoryInfo>(2), ..Default::default() };
        // SAFETY: a card of this library and a struct of the version it says.
        (unsafe { (self.memory)(card, &mut info) } == 0).then_some(info)
    }
    /// The card measures its load about five times a second and keeps that:
    /// the mean and the highest since the last time. What it says at one
    /// moment jumps, and hides both.
    fn load(&self, card: &mut Card) -> Option<Value> {
        let kept = self.samples.map(|samples| {
            let (mut kind, mut count) = (0, 0);
            // SAFETY: without room, it only says how many there can be; then the room is that large.
            unsafe {
                if samples(card.handle, LOAD_SAMPLES, card.newest, &mut kind, &mut count, std::ptr::null_mut()) != 0 {
                    return Vec::new();
                }
                let mut room = vec![Sample::default(); count as usize];
                let read = samples(card.handle, LOAD_SAMPLES, card.newest, &mut kind, &mut count, room.as_mut_ptr());
                room.truncate(if read == 0 { count as usize } else { 0 });
                room
            }
        });
        newer(&kept.unwrap_or_default(), &mut card.newest).or_else(|| {
            let mut now = Utilization::default();
            // SAFETY: a card of this library, and a local.
            (unsafe { (self.load)(card.handle, &mut now) } == 0).then(|| f64::from(now.gpu).into())
        })
    }
    fn fan(&self, card: Handle, fan: u32) -> Option<f64> {
        let mut speed = FanSpeed { version: version::<FanSpeed>(1), fan, rpm: 0 };
        // SAFETY: a card of this library and a struct of the version it says.
        (unsafe { self.fan?(card, &mut speed) } == 0).then_some(f64::from(speed.rpm))
    }
}
/// Of the samples only the new ones. The first time there is a whole minute of them, and the last second counts.
fn newer(samples: &[Sample], newest: &mut u64) -> Option<Value> {
    const SECOND: u64 = 1_000_000;
    let last = samples.iter().map(|sample| sample.at).max()?;
    let since = if *newest == 0 { last.saturating_sub(SECOND) } else { *newest };
    let new: Vec<_> = samples.iter().filter(|sample| sample.at > since && sample.value <= 100).collect();
    if new.is_empty() {
        return None;
    }
    *newest = last;
    let values = || new.iter().map(|sample| f64::from(sample.value));
    Some(Value { mean: values().sum::<f64>() / new.len() as f64, peak: values().fold(0.0, f64::max) })
}
impl Source for Nvidia {
    fn look(&mut self, report: &mut Report) -> Result<(), Reason> {
        let library = &self.library;
        let mut answered = false;
        for card in &mut self.cards {
            let handle = card.handle;
            let load = library.load(card);
            // SAFETY: a card of the started library, and locals.
            let (temperature, power, clock) = unsafe {
                (
                    number(|to| (library.temperature)(handle, CORE_SENSOR, to)),
                    number(|to| (library.power)(handle, to)),
                    number(|to| (library.clock)(handle, GRAPHICS_CLOCK, to)),
                )
            };
            let memory = library.memory(handle);
            answered |= load.is_some() || temperature.is_some() || memory.is_some();
            let known = |value: Option<f64>| value.map(Value::from).ok_or(Reason::NotSupported);
            let mut readings = report.device(card.device.clone());
            readings
                .given(What::Load, load.ok_or(Reason::NotSupported))
                .given(What::Temperature, known(temperature))
                .given(What::Power, known(power.map(|milliwatts| milliwatts / 1000.0)))
                .given(What::Clock, known(clock))
                .given(What::Used, known(memory.as_ref().map(|memory| memory.used as f64)))
                .given(What::Total, known(memory.as_ref().map(|memory| memory.total as f64)));
            for fan in 0..card.fans {
                readings.given(What::Fan.of(fan as usize), known(library.fan(handle, fan)));
            }
        }
        // The driver was updated or stopped: opened anew, it may answer again.
        if answered { Ok(()) } else { Err(Reason::Failed) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_structs_are_the_ones_nvml_expects() {
        assert_eq!((version::<MemoryInfo>(2), version::<FanSpeed>(1)), (0x0200_0028, 0x0100_000C));
        assert_eq!((size_of::<Utilization>(), size_of::<Sample>(), size_of::<Pci>()), (8, 16, 68));
    }
    #[test]
    fn a_load_is_the_mean_since_the_last_time_with_its_peak() {
        let sample = |at, value| Sample { at, value, rest: 0 };
        let mut newest = 0;
        // The room after the last sample is empty.
        let load = newer(&[sample(100, 20), sample(300, 80), sample(200, 20), sample(0, 0), sample(0, 0)], &mut newest);
        assert_eq!((load, newest), (Some(Value { mean: 40.0, peak: 80.0 }), 300));
        assert_eq!(newer(&[sample(200, 20), sample(300, 80)], &mut newest), None, "both were read before");
        assert_eq!(newer(&[sample(400, 10), sample(500, 0xFFFF)], &mut newest), Some(Value { mean: 10.0, peak: 10.0 }), "no load is above 100");
        assert_eq!(newer(&[], &mut newest), None);
        // A minute of them, five a second, that ends with a second of work.
        let minute: Vec<_> = (1..=300).map(|at| sample(at * 200_000, if at > 295 { 50 } else { 0 })).collect();
        assert_eq!(newer(&minute, &mut 0), Some(Value { mean: 50.0, peak: 50.0 }), "the first time");
        // Read every five seconds, the work at the beginning of them counts as well.
        assert_eq!(newer(&minute, &mut (54 * 1_000_000)), Some(Value { mean: 250.0 / 30.0, peak: 50.0 }));
    }
}
