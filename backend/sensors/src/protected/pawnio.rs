//! The driver that may read what Windows keeps for itself. PawnIO runs small
//! programs, and only those that its author has signed. MYLE hands it three,
//! unaltered (modules/NOTICE.txt).
use crate::device::{Open, u64_at};
use crate::model::Reason;

const DEVICE: &str = r"\\?\GLOBALROOT\Device\PawnIO";
/// `IOCTL_PIO_LOAD_BINARY` and `IOCTL_PIO_EXECUTE_FN`.
const LOAD: u32 = 0xA1B2_2084;
const RUN: u32 = 0xA1B2_2104;
/// The room for the name of what is to be run, with a zero at its end.
const NAME: usize = 32;

/// Reads a few registers of an Intel processor, and has no way to write to one.
pub(super) const PROCESSOR: &[u8] = include_bytes!("../../modules/IntelMSR.bin");
/// The bus on which the board's own chip is. It writes as well, because that is how such a chip is told what to say next:
/// `nct6687` sees to it that nothing else is ever written.
pub(super) const BOARD: &[u8] = include_bytes!("../../modules/LpcIO.bin");
/// The bus on which the memory is. It could write as well, and `spd5118` never does.
pub(super) const MEMORY: &[u8] = include_bytes!("../../modules/SmbusI801.bin");

/// Numbers for numbers. In a test somebody else answers, and sees all that is asked.
pub(super) trait Asks {
    fn ask(&self, name: &str, given: &[u64], answers: usize) -> Option<Vec<u64>>;
    /// Where the answer is one number.
    fn one(&self, name: &str, given: &[u64]) -> Option<u64> {
        self.ask(name, given, 1)?.first().copied()
    }
}
/// One of the small programs, in the driver as long as this is there.
pub(super) struct Module(Open);
impl Module {
    pub(super) fn load(program: &[u8]) -> Result<Self, Reason> {
        let driver = Open::as_administrator(DEVICE).ok_or(Reason::DriverMissing)?;
        // The driver takes none that was altered, and each of them looks first whether this is a PC for it.
        driver.ask(LOAD, program, 0).ok_or(Reason::NotSupported)?;
        Ok(Self(driver))
    }
}
impl Asks for Module {
    fn ask(&self, name: &str, given: &[u64], answers: usize) -> Option<Vec<u64>> {
        let answer = self.0.ask(RUN, &question(name, given), answers * 8)?;
        (0..answers).map(|at| u64_at(&answer, at * 8)).collect()
    }
}
fn question(name: &str, given: &[u64]) -> Vec<u8> {
    let mut question = name.as_bytes().to_vec();
    question.truncate(NAME - 1);
    question.resize(NAME, 0);
    question.extend(given.iter().flat_map(|number| number.to_le_bytes()));
    question
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has(program: &[u8], word: &str) -> bool {
        program.windows(word.len()).any(|bytes| bytes == word.as_bytes())
    }
    #[test]
    fn they_are_what_they_were_taken_for() {
        assert!(has(PROCESSOR, "ioctl_read_msr"));
        assert!(!has(PROCESSOR, "ioctl_write") && !has(PROCESSOR, "write_msr"), "a version that can change the processor must never come in here");
        for name in ["ioctl_select_slot", "ioctl_find_bars", "ioctl_pio_inb", "ioctl_pio_outb", "ioctl_superio_inb", "ioctl_superio_inw", "ioctl_superio_outb"] {
            assert!(has(BOARD, name) && name.len() < NAME, "{name}");
        }
        assert!(has(MEMORY, "ioctl_smbus_xfer"));
        for program in [PROCESSOR, BOARD, MEMORY] {
            // The signature and its length, and then the program with its length and the mark of one for 64 bits.
            let length = |at: usize| u32::from_le_bytes(program[at..at + 4].try_into().unwrap()) as usize;
            let begins = 4 + length(0);
            assert_eq!((begins + length(begins), &program[begins + 4..begins + 6]), (program.len(), &[0xE1, 0xF1][..]));
        }
    }
    #[test]
    fn a_question_is_a_name_and_numbers() {
        let asked = question("ioctl_read_msr", &[0x1B1]);
        assert_eq!((asked.len(), &asked[..15], &asked[32..]), (40, b"ioctl_read_msr\0".as_slice(), [0xB1, 1, 0, 0, 0, 0, 0, 0].as_slice()));
        assert_eq!((question("x", &[]).len(), question("x", &[1, 2, 3]).len()), (32, 56));
        assert_eq!(question(&"x".repeat(99), &[])[31], 0, "a name that is too long still ends");
    }
    #[test]
    fn without_the_rights_or_the_driver_it_says_so() {
        // Neither a runner nor an ordinary user gets any further.
        if let Err(reason) = Module::load(PROCESSOR) {
            assert_eq!(reason, Reason::DriverMissing);
        }
    }
}
