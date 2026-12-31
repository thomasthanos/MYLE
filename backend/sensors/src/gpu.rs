//! The NVIDIA card, through the library its driver installs (`nvml.dll`, what
//! `nvidia-smi` uses). It is looked for in System32 only, never next to MYLE.
use std::ffi::{CStr, c_char, c_void};
use serde::Serialize;
use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use crate::memory::Memory;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Gpu {
    pub name: String,
    /// Percent of the last moments in which the card had work.
    pub load: Option<f32>,
    /// °C.
    pub temperature: Option<f32>,
    /// The card's own memory.
    pub memory: Option<Memory>,
}

type Device = *mut c_void;
/// 0 is success for every call.
type Status = i32;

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
const MEMORY_INFO_VERSION: u32 = size_of::<MemoryInfo>() as u32 | 2 << 24;
const TEMPERATURE_GPU: u32 = 0;
const NAME_LENGTH: usize = 96;

type Plain = unsafe extern "C" fn() -> Status;
type Count = unsafe extern "C" fn(*mut u32) -> Status;
type ByIndex = unsafe extern "C" fn(u32, *mut Device) -> Status;
type Name = unsafe extern "C" fn(Device, *mut c_char, u32) -> Status;
type Load = unsafe extern "C" fn(Device, *mut Utilization) -> Status;
type Temperature = unsafe extern "C" fn(Device, u32, *mut u32) -> Status;
type OwnMemory = unsafe extern "C" fn(Device, *mut MemoryInfo) -> Status;

struct Library {
    module: HMODULE,
    shutdown: Plain,
    count: Count,
    by_index: ByIndex,
    name: Name,
    utilization: Load,
    temperature: Temperature,
    memory: OwnMemory,
}

impl Library {
    fn load() -> Option<Self> {
        // SAFETY: the name ends with a zero, and only System32 is searched.
        let module = unsafe {
            LoadLibraryExW(windows_sys::w!("nvml.dll"), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32)
        };
        if module.is_null() {
            return None;
        }
        // SAFETY: the signatures are those of NVIDIA's `nvml.h`.
        let started = unsafe { Self::start(module) };
        if started.is_none() {
            // SAFETY: loaded above, and nothing of it is kept.
            unsafe { FreeLibrary(module) };
        }
        started
    }

    /// # Safety
    /// `module` is NVML, whose functions have the types they are given here.
    unsafe fn start(module: HMODULE) -> Option<Self> {
        macro_rules! function {
            ($name:literal as $kind:ty) => {
                // SAFETY: the caller's promise.
                unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, $kind>(GetProcAddress(module, windows_sys::s!($name))?) }
            };
        }
        let init = function!("nvmlInit_v2" as Plain);
        let library = Self {
            module,
            shutdown: function!("nvmlShutdown" as Plain),
            count: function!("nvmlDeviceGetCount_v2" as Count),
            by_index: function!("nvmlDeviceGetHandleByIndex_v2" as ByIndex),
            name: function!("nvmlDeviceGetName" as Name),
            utilization: function!("nvmlDeviceGetUtilizationRates" as Load),
            temperature: function!("nvmlDeviceGetTemperature" as Temperature),
            memory: function!("nvmlDeviceGetMemoryInfo_v2" as OwnMemory),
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

    fn memory(&self, device: Device) -> Option<Memory> {
        let mut info = MemoryInfo { version: MEMORY_INFO_VERSION, ..Default::default() };
        // SAFETY: a device of this library and a struct of the version it says.
        (unsafe { (self.memory)(device, &mut info) } == 0).then_some(Memory { used: info.used, total: info.total })
    }

    fn name(&self, device: Device) -> Option<String> {
        let mut name = [0 as c_char; NAME_LENGTH];
        // SAFETY: the buffer has the length it is said to have.
        if unsafe { (self.name)(device, name.as_mut_ptr(), NAME_LENGTH as u32) } != 0 {
            return None;
        }
        *name.last_mut()? = 0;
        // SAFETY: it ends with a zero at the latest there.
        let name = unsafe { CStr::from_ptr(name.as_ptr()) }.to_string_lossy();
        Some(name.trim_start_matches("NVIDIA ").trim_start_matches("GeForce ").to_string())
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: started by `start`, and no device of it is used after this.
        unsafe {
            (self.shutdown)();
            FreeLibrary(self.module);
        }
    }
}

pub(crate) struct Card {
    library: Library,
    device: Device,
    name: String,
}

impl Card {
    /// The card with the most memory of its own.
    pub(crate) fn open() -> Option<Self> {
        let library = Library::load()?;
        let mut count = 0;
        // SAFETY: the library has been started, and the number is a local.
        if unsafe { (library.count)(&mut count) } != 0 {
            return None;
        }
        let device = (0..count)
            .filter_map(|index| {
                let mut device = std::ptr::null_mut();
                // SAFETY: as above.
                (unsafe { (library.by_index)(index, &mut device) } == 0).then_some(device)
            })
            .max_by_key(|&device| library.memory(device).map_or(0, |memory| memory.total))?;
        let name = library.name(device)?;
        Some(Self { library, device, name })
    }

    /// `None` once the card does not answer at all: the driver was updated or stopped.
    pub(crate) fn read(&mut self) -> Option<Gpu> {
        let mut utilization = Utilization::default();
        let mut temperature = 0;
        // SAFETY: the device belongs to the started library, and both results are locals.
        let (load, degrees) = unsafe {
            (
                (self.library.utilization)(self.device, &mut utilization) == 0,
                (self.library.temperature)(self.device, TEMPERATURE_GPU, &mut temperature) == 0,
            )
        };
        let memory = self.library.memory(self.device);
        (load || degrees || memory.is_some()).then(|| Gpu {
            name: self.name.clone(),
            load: load.then_some(utilization.gpu.min(100) as f32),
            temperature: degrees.then_some(temperature as f32).and_then(believable),
            memory,
        })
    }
}

/// Nothing inside a PC that works is colder or hotter than this.
fn believable(degrees: f32) -> Option<f32> {
    (5.0..=125.0).contains(&degrees).then_some(degrees)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_structs_are_the_ones_nvml_expects() {
        assert_eq!(size_of::<Utilization>(), 8);
        assert_eq!(size_of::<MemoryInfo>(), 40);
        assert_eq!(MEMORY_INFO_VERSION, 0x0200_0028);
    }

    #[test]
    fn a_temperature_nothing_can_have_is_none() {
        assert_eq!(believable(36.0), Some(36.0));
        assert_eq!(believable(0.0), None);
        assert_eq!(believable(255.0), None);
    }
}
