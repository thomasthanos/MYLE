//! How warm the memory is. Every DDR5 module has a small chip that says what
//! the module is (JEDEC's SPD5118), and a thermometer in it. It is only ever
//! read: whoever writes to that chip can spoil the module.
use super::pawnio::Asks;
use crate::model::Reason;

/// Where the chips of the modules are on the bus, one for each slot.
const SLOTS: std::ops::Range<u64> = 0x50..0x58;
const READ: u64 = 1;
/// How much is asked for: one register, or two that belong together, the lower half first.
const BYTE: u64 = 2;
const WORD: u64 = 3;

/// The first two registers of every such chip.
const KIND: u64 = 0x00;
const SPD5118: u64 = 0x1851;
/// What it can do. The second bit: it measures.
const ABLE: u64 = 0x05;
/// Which part of its memory it shows. Some chips show the thermometer only beside the first.
const PART: u64 = 0x0B;
/// The first bit: the thermometer is turned off.
const OFF: u64 = 0x1A;
const DEGREES: u64 = 0x31;
/// How warm it may get before the module itself gives the alarm.
const ALARM: u64 = 0x20;

pub(super) struct Modules<A> {
    bus: A,
    /// The ones that measure, by their place on the bus.
    there: Vec<u64>,
}
impl<A: Asks> Modules<A> {
    /// Whoever calls this has the turn on the bus.
    pub(super) fn find(bus: A) -> Result<Self, Reason> {
        let there: Vec<_> = SLOTS.filter(|&place| read(&bus, place, KIND, WORD) == Some(SPD5118) && read(&bus, place, ABLE, BYTE).is_some_and(|able| able & 2 != 0)).collect();
        if there.is_empty() { Err(Reason::NotSupported) } else { Ok(Self { bus, there }) }
    }
    /// Where the first of them gives the alarm.
    pub(super) fn limit(&self) -> Option<f32> {
        let alarms = self.there.iter().filter_map(|&place| read(&self.bus, place, ALARM, WORD).and_then(degrees));
        alarms.filter(|alarm| (50.0..=110.0).contains(alarm)).min_by(f32::total_cmp)
    }
    /// °C, with the number of each slot, counted from 1.
    pub(super) fn degrees(&self) -> Vec<(u8, Option<f32>)> {
        self.there.iter().map(|&place| ((place - SLOTS.start + 1) as u8, self.one(place))).collect()
    }
    fn one(&self, place: u64) -> Option<f32> {
        // Somebody else may be reading the rest of its memory, a part at a time.
        let at_the_first = read(&self.bus, place, PART, BYTE)? & 0x0F == 0;
        let measures = read(&self.bus, place, OFF, BYTE)? & 1 == 0;
        (at_the_first && measures).then(|| read(&self.bus, place, DEGREES, WORD)).flatten().and_then(degrees)
    }
}
fn read(bus: &impl Asks, place: u64, register: u64, size: u64) -> Option<u64> {
    bus.one("ioctl_smbus_xfer", &[place, READ, register, size])
}
/// A quarter of a degree in the third bit, and the sign in the thirteenth.
fn degrees(word: u64) -> Option<f32> {
    let quarters = ((word as u16) << 3) as i16 >> 5;
    let degrees = f32::from(quarters) / 4.0;
    (1.0..=125.0).contains(&degrees).then_some(degrees)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use super::*;

    /// The bus with modules on it. Writing to one ends the test.
    struct Fake(BTreeMap<u64, [u8; 128]>);
    impl Fake {
        fn new(modules: &[(u64, [u8; 128])]) -> Self {
            Self(modules.iter().copied().collect())
        }
    }
    impl Asks for &Fake {
        fn ask(&self, name: &str, given: &[u64], answers: usize) -> Option<Vec<u64>> {
            assert_eq!((name, given.len(), answers), ("ioctl_smbus_xfer", 4, 1));
            assert_eq!(given[1], 1, "nothing is ever written to a module: {given:x?}");
            assert!((0x50..0x58).contains(&given[0]), "that is no memory: {given:x?}");
            let module = self.0.get(&given[0])?;
            let at = |register: u64| u64::from(module[register as usize]);
            match given[3] {
                2 => Some(vec![at(given[2])]),
                3 => Some(vec![at(given[2]) | at(given[2] + 1) << 8]),
                other => panic!("nobody may ask that way: {other}"),
            }
        }
    }
    /// What the two Kingston KF560C36-16 of this PC said on 1 January 2027, and how warm it is, as they say it.
    fn module(degrees: u16) -> [u8; 128] {
        let mut module = [0; 128];
        module[..6].copy_from_slice(&[0x51, 0x18, 0x0A, 0, 0, 0x03]);
        module[0x20..0x22].copy_from_slice(&0x0550_u16.to_le_bytes());
        module[0x31..0x33].copy_from_slice(&degrees.to_le_bytes());
        module
    }

    #[test]
    fn each_module_says_how_warm_it_is() {
        // As here: two of four slots, the second and the fourth.
        let bus = Fake::new(&[(0x51, module(0x020C)), (0x53, module(0x0200))]);
        let modules = Modules::find(&bus).unwrap();
        assert_eq!((modules.degrees(), modules.limit()), (vec![(2, Some(32.75)), (4, Some(32.0))], Some(85.0)));
    }
    #[test]
    fn what_is_no_ddr5_or_has_no_thermometer_is_left_alone() {
        let mut older = [0; 128];
        older[..4].copy_from_slice(&[0x23, 0x11, 0x0C, 0x02]);
        let mut without = module(0x0200);
        without[5] = 0;
        let bus = Fake::new(&[(0x50, older), (0x52, without)]);
        assert_eq!(Modules::find(&bus).err(), Some(Reason::NotSupported));
        assert_eq!(Modules::find(&Fake::new(&[])).err(), Some(Reason::NotSupported));
    }
    #[test]
    fn while_somebody_reads_the_rest_of_it_there_is_no_number() {
        let (mut turned, mut off) = (module(0x0200), module(0x0200));
        turned[0x0B] = 3;
        off[0x1A] = 1;
        let bus = Fake::new(&[(0x50, turned), (0x51, off), (0x52, module(0x0200))]);
        assert_eq!(Modules::find(&bus).unwrap().degrees(), [(1, None), (2, None), (3, Some(32.0))]);
    }
    #[test]
    fn a_quarter_of_a_degree_and_a_sign() {
        // JEDEC's own examples: 125, 25, a quarter, and below zero.
        assert_eq!((degrees(0x07D0), degrees(0x0190), degrees(0x0004), degrees(0x1FFC), degrees(0x1E70)), (Some(125.0), Some(25.0), None, None, None));
        assert_eq!(degrees(0x0292), Some(41.0), "the two lowest bits say nothing");
        assert_eq!(degrees(0xE294), Some(41.25), "nor do the three highest");
    }
}
