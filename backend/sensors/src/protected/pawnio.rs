//! The driver that may read what Windows keeps for itself. PawnIO runs small
//! programs, and only those that its author has signed. MYLE hands it one, which
//! reads a few registers of an Intel processor and has no way to write to one.
use crate::device::{Open, u64_at};
use crate::model::Reason;

const DEVICE: &str = r"\\?\GLOBALROOT\Device\PawnIO";
/// `IOCTL_PIO_LOAD_BINARY` and `IOCTL_PIO_EXECUTE_FN`.
const LOAD: u32 = 0xA1B2_2084;
const RUN: u32 = 0xA1B2_2104;
/// The room for the name of what is to be run, with a zero at its end.
const NAME: usize = 32;
const READ: &str = "ioctl_read_msr";
/// modules/NOTICE.txt says where it is from.
const INTEL: &[u8] = include_bytes!("../../modules/IntelMSR.bin");

/// What is read, and nothing else (Intel's manual, volume 4).
#[derive(Clone, Copy, Debug)]
#[repr(u64)]
pub(super) enum Register {
    /// `IA32_THERM_STATUS`: of the core that is asked.
    Core = 0x19C,
    /// `MSR_TEMPERATURE_TARGET`
    Limit = 0x1A2,
    /// `IA32_PACKAGE_THERM_STATUS`
    Package = 0x1B1,
}

/// The driver with the module in it, which goes when this does.
pub(super) struct Registers(Open);
impl Registers {
    pub(super) fn open() -> Result<Self, Reason> {
        let driver = Open::as_administrator(DEVICE).ok_or(Reason::DriverMissing)?;
        // It takes no module that was altered, and this one no other maker's processor.
        driver.ask(LOAD, INTEL, 0).ok_or(Reason::NotSupported)?;
        Ok(Self(driver))
    }
    /// From the core that this thread runs on.
    pub(super) fn read(&self, register: Register) -> Option<u64> {
        u64_at(&self.0.ask(RUN, &question(READ, register as u64), 8)?, 0)
    }
}
fn question(name: &str, given: u64) -> Vec<u8> {
    let mut question = name.as_bytes().to_vec();
    question.truncate(NAME - 1);
    question.resize(NAME, 0);
    question.extend(given.to_le_bytes());
    question
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_module_can_only_read() {
        let has = |word: &str| INTEL.windows(word.len()).any(|bytes| bytes == word.as_bytes());
        assert!(has(READ));
        assert!(!has("ioctl_write") && !has("write_msr"), "a version of it that can change the processor must never come in here");
        // The signature and its length, and then the program with the length and the mark of one for 64 bits.
        let length = |at: usize| u32::from_le_bytes(INTEL[at..at + 4].try_into().unwrap()) as usize;
        let program = 4 + length(0);
        assert_eq!((program + length(program), &INTEL[program + 4..program + 6]), (INTEL.len(), &[0xE1, 0xF1][..]));
    }
    #[test]
    fn a_question_is_a_name_and_a_number() {
        let question = question(READ, Register::Package as u64);
        assert_eq!((question.len(), &question[..15], &question[32..]), (40, b"ioctl_read_msr\0".as_slice(), [0xB1, 1, 0, 0, 0, 0, 0, 0].as_slice()));
        assert_eq!(super::question(&"x".repeat(99), 0)[31], 0, "a name that is too long still ends");
    }
    #[test]
    fn without_the_rights_or_the_driver_it_says_so() {
        // Neither a runner nor an ordinary user gets any further.
        if let Err(reason) = Registers::open() {
            assert_eq!(reason, Reason::DriverMissing);
        }
    }
}
