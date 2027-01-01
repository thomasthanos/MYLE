//! The chip on the board that watches its fans and temperatures: a Nuvoton
//! NCT6687D, which MSI uses. It is asked through ports: once, in its own book of
//! settings, where its readings are, and from then on only there.
//!
//! A register is read by first writing which one. Nothing else is ever written:
//! not the settings by which LibreHardwareMonitor turns on its voltages (0x180
//! and 0x1BB to 0x1BF), and none by which a fan is told anything.
use std::thread::sleep;
use std::time::Duration;
use super::pawnio::Asks;
use crate::model::Reason;

/// The two places such a chip can be at: the port of its book, and the module's number for it.
const PLACES: [(u64, u64); 2] = [(0x2E, 0), (0x4E, 1)];
/// Written twice it opens the book, and the other one closes it.
const OPEN: u64 = 0x87;
const CLOSE: u64 = 0xAA;
/// In the book: which chip it is, which part of it is asked about, and where the readings of that part are.
const CHIP: [u64; 2] = [0x20, 0x21];
const PART: u64 = 0x07;
const READINGS_AT: u64 = 0x60;
/// The part that watches the board.
const WATCH: u64 = 0x0B;
const NCT6687D: [u64; 2] = [0xD5, 0x90];
/// Its readings, 256 on a page: the ports for the page, for the place on it, and for what is there.
const PAGE: u64 = 4;
const INDEX: u64 = 5;
const DATA: u64 = 6;
/// To be written before a page.
const ANOTHER_PAGE: u64 = 0xFF;

/// One after the other, two bytes each: the processor, the board, the voltage regulators, the chipset, the processor's
/// socket, the first PCIe slot and the first M.2 slot.
const DEGREES: u16 = 0x100;
const PLACES_MEASURED: u16 = 7;
/// The same for fans: the processor's, the pump, and six others.
const ROUNDS: u16 = 0x140;
const PLACES_FOR_FANS: u16 = 8;

pub(super) struct Chip<A> {
    ports: A,
    readings: u64,
}
impl<A: Asks> Chip<A> {
    /// Whoever calls this has the turn on the bus.
    pub(super) fn find(ports: A) -> Result<Self, Reason> {
        let found = PLACES.into_iter().find_map(|(port, place)| {
            ports.ask("ioctl_select_slot", &[place], 0)?;
            for _ in 0..2 {
                ports.ask("ioctl_pio_outb", &[port, OPEN], 0)?;
            }
            let readings = look_up(&ports);
            // Closed again whatever came of it.
            ports.ask("ioctl_pio_outb", &[port, CLOSE], 0);
            readings
        });
        found.map(|readings| Self { ports, readings }).ok_or(Reason::NotSupported)
    }
    fn register(&self, address: u16) -> Option<u8> {
        let [page, index] = address.to_be_bytes().map(u64::from);
        for (port, value) in [(PAGE, ANOTHER_PAGE), (PAGE, page), (INDEX, index)] {
            self.ports.ask("ioctl_pio_outb", &[self.readings + port, value], 0)?;
        }
        self.ports.one("ioctl_pio_inb", &[self.readings + DATA]).map(|value| value as u8)
    }
    /// Two bytes that belong together. They may change in between, so the first is looked at twice.
    fn pair(&self, address: u16) -> Option<[u8; 2]> {
        let mut first = self.register(address)?;
        for _ in 0..3 {
            let second = self.register(address + 1)?;
            let again = self.register(address)?;
            if again == first {
                return Some([first, second]);
            }
            first = again;
        }
        None
    }
    /// Rounds per minute, where a fan could be. 0: it stands still, or there is none.
    pub(super) fn fans(&self) -> Vec<Option<u16>> {
        (0..PLACES_FOR_FANS).map(|place| self.pair(ROUNDS + 2 * place).map(u16::from_be_bytes).filter(|&rounds| rounds < 20_000)).collect()
    }
    /// °C.
    pub(super) fn degrees(&self) -> Vec<Option<f32>> {
        (0..PLACES_MEASURED).map(|place| self.pair(DEGREES + 2 * place).and_then(degrees)).collect()
    }
}
/// Whole degrees, below zero as well, and a half in the highest bit behind them. A place without a sensor says something that cannot be.
fn degrees([whole, half]: [u8; 2]) -> Option<f32> {
    let degrees = f32::from(whole as i8) + f32::from(half >> 7) / 2.0;
    (1.0..=125.0).contains(&degrees).then_some(degrees)
}
/// In the open book: where the readings are, if this is the chip.
fn look_up(ports: &impl Asks) -> Option<u64> {
    let read = |register: u64| ports.one("ioctl_superio_inb", &[register]);
    // The lowest bits only count its revisions.
    if [read(CHIP[0])?, read(CHIP[1])? & 0xF0] != NCT6687D {
        return None;
    }
    // The module only lets anybody at ports that it has found in the book itself.
    ports.ask("ioctl_find_bars", &[], 0)?;
    ports.ask("ioctl_superio_outb", &[PART, WATCH], 0)?;
    let at = || ports.one("ioctl_superio_inw", &[READINGS_AT]);
    let first = at()?;
    sleep(Duration::from_millis(1));
    // Some boards leave a mark in the lowest bits.
    let base = if first & 7 == 5 { first & !7 } else { first };
    (at()? == first && base >= 0x100 && base & 0xF007 == 0).then_some(base)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use super::*;

    const READINGS: u64 = 0xA20;

    /// The module with a chip behind it. Whatever is written to it that is no question ends the test.
    struct Fake {
        port: u64,
        id: [u64; 2],
        base: u64,
        state: RefCell<State>,
        registers: RefCell<BTreeMap<u16, Vec<u8>>>,
    }
    #[derive(Default)]
    struct State {
        slot: Option<u64>,
        keys: u8,
        open: bool,
        part: u64,
        allowed: bool,
        page: Option<u8>,
        index: u8,
    }
    impl Fake {
        /// `registers`: what each says, the last of them for ever.
        fn new(port: u64, id: [u64; 2], base: u64, registers: &[(u16, &[u8])]) -> Self {
            let registers = registers.iter().map(|(address, says)| (*address, says.to_vec())).collect();
            Self { port, id, base, state: RefCell::default(), registers: RefCell::new(registers) }
        }
        /// What a MAG Z790 TOMAHAWK MAX WIFI said on 1 January 2027, when MSI Center showed 754, 783, 0, 677, 1095, 806, 0 and 1019 rounds.
        fn recorded(port: u64, base: u64) -> Self {
            let rows = [
                (0x100, [0x28, 0x00, 0x22, 0x00, 0x21, 0x00, 0x2C, 0x00, 0x1F, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]),
                (0x140, [0x02, 0xF1, 0x03, 0x0F, 0x00, 0x00, 0x02, 0xAC, 0x04, 0x4A, 0x03, 0x25, 0x00, 0x00, 0x03, 0xF5]),
            ];
            let registers = rows.iter().flat_map(|(row, bytes)| bytes.chunks(1).zip(*row..).map(|(says, address)| (address, says)));
            Self::new(port, [0xD5, 0x92], base, &registers.collect::<Vec<_>>())
        }
        fn there(&self, state: &State) -> bool {
            state.slot == Some(self.port)
        }
    }
    impl Asks for &Fake {
        fn ask(&self, name: &str, given: &[u64], answers: usize) -> Option<Vec<u64>> {
            let mut state = self.state.borrow_mut();
            let (says, there) = (|value: u64| Some(vec![value]), self.there(&state));
            let answer = match (name, given) {
                ("ioctl_select_slot", &[slot @ (0 | 1)]) => {
                    assert!(!state.open, "the book was left open");
                    *state = State { slot: Some([0x2E, 0x4E][slot as usize]), ..State::default() };
                    Some(vec![])
                }
                ("ioctl_pio_outb", &[port, value]) if Some(port) == state.slot => {
                    match value {
                        OPEN => state.keys += 1,
                        CLOSE => (state.keys, state.open) = (0, false),
                        other => panic!("{other:#x} is no key of the book"),
                    }
                    state.open |= there && state.keys == 2;
                    Some(vec![])
                }
                ("ioctl_superio_inb", &[register]) => says(match register {
                    _ if !state.open => 0xFF,
                    0x20 => self.id[0],
                    0x21 => self.id[1],
                    other => panic!("{other:#x} was never asked for"),
                }),
                ("ioctl_find_bars", []) => {
                    assert!(state.open);
                    state.allowed = true;
                    Some(vec![])
                }
                ("ioctl_superio_outb", &[register, value]) => {
                    assert_eq!((state.open, register), (true, PART), "a setting was written");
                    state.part = value;
                    Some(vec![])
                }
                ("ioctl_superio_inw", &[READINGS_AT]) => says(if state.open && state.part == WATCH { self.base } else { 0xFFFF }),
                // Its readings: only where they are looked for may be written.
                ("ioctl_pio_outb", &[port, value]) if state.allowed && port == READINGS + PAGE => {
                    state.page = (value != ANOTHER_PAGE).then_some(value as u8);
                    Some(vec![])
                }
                ("ioctl_pio_outb", &[port, value]) if state.allowed && port == READINGS + INDEX => {
                    state.index = value as u8;
                    Some(vec![])
                }
                ("ioctl_pio_inb", &[port]) if state.allowed && port == READINGS + DATA => {
                    let address = u16::from_be_bytes([state.page.expect("a page was chosen"), state.index]);
                    let mut registers = self.registers.borrow_mut();
                    let there = registers.entry(address).or_insert_with(|| vec![0]);
                    says(u64::from(if there.len() > 1 { there.remove(0) } else { there[0] }))
                }
                other => panic!("nobody may ask that: {other:x?}"),
            };
            answer.inspect(|answer| assert_eq!(answer.len(), answers))
        }
    }

    #[test]
    fn it_is_found_at_either_place_and_only_read() {
        for port in [0x2E, 0x4E] {
            for base in [READINGS, READINGS | 5] {
                let fake = Fake::recorded(port, base);
                let chip = Chip::find(&fake).unwrap();
                assert_eq!(chip.readings, READINGS);
                assert!(!fake.state.borrow().open, "its book is closed");
                assert_eq!(chip.fans(), [Some(753), Some(783), Some(0), Some(684), Some(1098), Some(805), Some(0), Some(1013)]);
                assert_eq!(chip.degrees(), [Some(40.0), Some(34.0), Some(33.0), Some(44.0), Some(31.5), None, None]);
            }
        }
    }
    #[test]
    fn another_chip_is_left_alone() {
        for (id, base) in [([0xD4, 0x28], READINGS), ([0xFF, 0xFF], READINGS), (NCT6687D, 0), (NCT6687D, 0xFFFF), (NCT6687D, 0x0F03)] {
            let fake = Fake::new(0x2E, id, base, &[]);
            assert_eq!(Chip::find(&fake).err(), Some(Reason::NotSupported), "{id:x?} at {base:#x}");
            assert!(!fake.state.borrow().open, "its book is closed");
        }
    }
    #[test]
    fn two_bytes_that_changed_in_between_are_read_again() {
        // 1023 becomes 1024: the old first half with the new second one would be 768, and the other way round 1279.
        let fake = Fake::new(0x2E, NCT6687D, READINGS, &[(0x140, &[0x03, 0x04]), (0x141, &[0x00])]);
        assert_eq!(Chip::find(&fake).unwrap().fans()[0], Some(0x0400));
        let restless = Fake::new(0x2E, NCT6687D, READINGS, &[(0x140, &[1, 2, 3, 4, 5, 6, 7, 8])]);
        assert_eq!(Chip::find(&restless).unwrap().fans()[0], None, "rather nothing than a guess");
    }
    #[test]
    fn what_cannot_be_is_no_reading() {
        assert_eq!((degrees([25, 0x7F]), degrees([25, 0x80]), degrees([0, 0]), degrees([0x80, 0]), degrees([0xFF, 0x80]), degrees([127, 0x80])), (Some(25.0), Some(25.5), None, None, None, None));
        let fake = Fake::new(0x2E, NCT6687D, READINGS, &[(0x142, &[0xFF]), (0x143, &[0xFF])]);
        assert_eq!(Chip::find(&fake).unwrap().fans()[1], None, "65535 rounds");
    }
}
