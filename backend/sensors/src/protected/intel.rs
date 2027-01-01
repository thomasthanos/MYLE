//! How hot an Intel processor is, by its own sensors: one in every core, and
//! the hottest place of the whole chip. They say how far they are below the
//! limit at which the processor slows itself down.
use std::ptr::null_mut;
use windows_sys::Win32::System::SystemInformation::{GROUP_AFFINITY, GetLogicalProcessorInformationEx, RelationProcessorCore};
use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadGroupAffinity};
use super::pawnio::{Asks, Module, PROCESSOR};
use crate::device::{u16_at, u32_at, u64_at};
use crate::model::Reason;
use crate::wire::Heat;

/// What is read, and nothing else (Intel's manual, volume 4).
#[derive(Clone, Copy, Debug)]
#[repr(u64)]
enum Register {
    /// `IA32_THERM_STATUS`: of the core that is asked.
    Core = 0x19C,
    /// `MSR_TEMPERATURE_TARGET`
    Limit = 0x1A2,
    /// `IA32_PACKAGE_THERM_STATUS`
    Package = 0x1B1,
}
/// From the core that this thread runs on.
fn read(registers: &Module, register: Register) -> Option<u64> {
    registers.one("ioctl_read_msr", &[register as u64])
}

/// How far below its limit. The highest bit says whether the sensor has anything to say at all.
fn below(status: u64) -> Option<f32> {
    (status >> 31 & 1 == 1).then_some((status >> 16 & 0x7F) as f32)
}
fn limit(target: u64) -> Option<f32> {
    let degrees = (target >> 16 & 0xFF) as f32;
    (60.0..=125.0).contains(&degrees).then_some(degrees)
}

/// One core, by the first of its threads.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Core {
    group: u16,
    mask: u64,
}
/// `SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX`, one after the other, each as long as it says.
fn cores_in(answer: &[u8]) -> Vec<Core> {
    let mut at = 0;
    std::iter::from_fn(|| {
        let length = u32_at(answer, at + 4)? as usize;
        // The group and the threads of the core are behind its kind, its length and 24 bytes more.
        let core = Core { mask: u64_at(answer, at + 32)?, group: u16_at(answer, at + 40)? };
        at += length.max(8);
        Some(Core { mask: core.mask & core.mask.wrapping_neg(), ..core })
    })
    .filter(|core| core.mask != 0)
    .collect()
}
fn cores() -> Vec<Core> {
    let mut length = 0;
    // SAFETY: the first call says how much room the second one needs, and both know the length.
    unsafe {
        GetLogicalProcessorInformationEx(RelationProcessorCore, null_mut(), &mut length);
        // In numbers of 8 bytes, as the structures want to begin.
        let mut answer = vec![0_u64; (length as usize).div_ceil(8)];
        if GetLogicalProcessorInformationEx(RelationProcessorCore, answer.as_mut_ptr().cast(), &mut length) == 0 {
            return Vec::new();
        }
        let bytes: Vec<u8> = answer.iter().flat_map(|part| part.to_le_bytes()).take(length as usize).collect();
        cores_in(&bytes)
    }
}
/// Does it on this core, and is back where it was afterwards.
fn on<T>(core: Core, work: impl FnOnce() -> T) -> Option<T> {
    let there = GROUP_AFFINITY { Mask: core.mask as usize, Group: core.group, Reserved: [0; 3] };
    let mut before = GROUP_AFFINITY::default();
    // SAFETY: a thread of its own process, and two locals.
    unsafe {
        if SetThreadGroupAffinity(GetCurrentThread(), &there, &mut before) == 0 {
            return None;
        }
        let done = work();
        SetThreadGroupAffinity(GetCurrentThread(), &before, null_mut());
        Some(done)
    }
}

pub(super) struct Intel {
    registers: Module,
    /// Each core with its own limit.
    cores: Vec<(Core, f32)>,
}
impl Intel {
    pub(super) fn open() -> Result<Self, Reason> {
        let registers = Module::load(PROCESSOR)?;
        let cores = cores().into_iter().filter_map(|core| Some((core, on(core, || read(&registers, Register::Limit)).flatten().and_then(limit)?))).collect::<Vec<_>>();
        if cores.is_empty() { Err(Reason::NotSupported) } else { Ok(Self { registers, cores }) }
    }
    pub(super) fn heat(&self) -> Result<Heat, Reason> {
        let ask = |core: Core, limit: f32, register| on(core, || read(&self.registers, register)).flatten().and_then(below).map(|below| limit - below);
        let cores: Vec<_> = self.cores.iter().map(|&(core, limit)| ask(core, limit, Register::Core)).collect();
        let first = self.cores.first().copied();
        let package = first.and_then(|(core, limit)| ask(core, limit, Register::Package));
        if package.is_none() && cores.iter().all(Option::is_none) {
            return Err(Reason::Failed);
        }
        Ok(Heat { limit: first.map(|(_, limit)| limit), package, cores })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sensor_counts_down_from_its_limit() {
        // 0x8830_0000: valid, 48 below; the other bits say things that nobody asked for.
        assert_eq!(below(0x8830_0000), Some(48.0));
        assert_eq!(below(0x8800_0000), Some(0.0), "at the limit");
        assert_eq!(below(0x0830_0000), None, "it has nothing to say");
        assert_eq!(below(0xFFFF_FFFF_8830_0000), Some(48.0), "what is above it is somebody else's");
        assert_eq!(limit(0x0064_0000), Some(100.0));
        assert_eq!(limit(0x8064_1400), Some(100.0));
        assert_eq!(limit(0), None, "never a limit of 0, which would make every temperature a wrong one");
    }
    #[test]
    fn every_core_is_asked_by_one_of_its_threads() {
        let core = |mask: u64, group: u16, length: u32| {
            let mut bytes = vec![0_u8; length as usize];
            bytes[4..8].copy_from_slice(&length.to_le_bytes());
            bytes[32..40].copy_from_slice(&mask.to_le_bytes());
            bytes[40..42].copy_from_slice(&group.to_le_bytes());
            bytes
        };
        // Two with two threads each, one with one, and one of a later Windows that says more.
        let all: Vec<u8> = [core(0b11, 0, 48), core(0b1100, 0, 48), core(1 << 63, 0, 48), core(1, 1, 64)].concat();
        assert_eq!(cores_in(&all), [Core { group: 0, mask: 1 }, Core { group: 0, mask: 4 }, Core { group: 0, mask: 1 << 63 }, Core { group: 1, mask: 1 }]);
        assert_eq!(cores_in(&all[..60]).len(), 1, "an answer that was cut off");
        assert!(cores_in(&[0; 200]).is_empty() && cores_in(&[]).is_empty());
    }
    #[test]
    fn the_work_is_done_on_that_core_and_nowhere_else() {
        use windows_sys::Win32::System::Threading::GetCurrentProcessorNumber;
        // SAFETY: a plain question.
        let here = || 1_u64 << unsafe { GetCurrentProcessorNumber() };
        let all = cores();
        assert!(!all.is_empty() && all.len() <= std::thread::available_parallelism().unwrap().get());
        for core in all {
            assert_eq!(on(core, here), Some(core.mask));
        }
    }
}
