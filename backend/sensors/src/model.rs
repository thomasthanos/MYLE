//! What is read, from which part of the PC, and how sure it is.
use std::fmt;
use std::str::FromStr;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A part of the PC. Only the parts somebody looks at are read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Cpu,
    /// The motherboard, with the fans that are plugged into it.
    Board,
    Memory,
    Gpu,
    Disk,
    Volume,
    Network,
}
impl Kind {
    pub const ALL: [Self; 7] = [Self::Cpu, Self::Board, Self::Memory, Self::Gpu, Self::Disk, Self::Volume, Self::Network];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum What {
    /// Percent of what it can do.
    Load,
    /// MHz.
    Clock,
    /// Watts.
    Power,
    /// °C.
    Temperature,
    /// Rounds per minute.
    Fan,
    /// Bytes.
    Used,
    Total,
    /// Bytes per second.
    Read,
    Write,
    Down,
    Up,
    /// Percent of the life its maker gave a drive.
    Wear,
}

/// One reading of a device. `number` is 0 for the whole of it, or for the only
/// one; the parts count from 1: the load of a core, a second fan.
/// Written as `load`, `load.3`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Metric {
    pub what: What,
    pub number: u8,
}
impl From<What> for Metric {
    fn from(what: What) -> Self {
        Self { what, number: 0 }
    }
}
impl What {
    pub fn of(self, number: usize) -> Metric {
        Metric { what: self, number: u8::try_from(number).unwrap_or(u8::MAX) }
    }
    const NAMES: [(Self, &'static str); 12] = [
        (Self::Load, "load"),
        (Self::Clock, "clock"),
        (Self::Power, "power"),
        (Self::Temperature, "temperature"),
        (Self::Fan, "fan"),
        (Self::Used, "used"),
        (Self::Total, "total"),
        (Self::Read, "read"),
        (Self::Write, "write"),
        (Self::Down, "down"),
        (Self::Up, "up"),
        (Self::Wear, "wear"),
    ];
}
impl fmt::Display for Metric {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = What::NAMES.iter().find(|(what, _)| *what == self.what).map_or("", |(_, name)| name);
        if self.number == 0 { f.write_str(name) } else { write!(f, "{name}.{}", self.number) }
    }
}
impl FromStr for Metric {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        let (name, number) = text.split_once('.').unwrap_or((text, "0"));
        let what = What::NAMES.iter().find(|(_, known)| *known == name).map(|(what, _)| *what);
        what.zip(number.parse().ok()).map(|(what, number)| Self { what, number }).ok_or_else(|| format!("No such reading: {text}"))
    }
}
impl Serialize for Metric {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_str(self)
    }
}
impl<'de> Deserialize<'de> for Metric {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        String::deserialize(from)?.parse().map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    /// The same after a restart. It says nothing about the PC: no serial number, no path.
    pub id: String,
    pub kind: Kind,
    pub name: String,
    /// What tells it from another of its kind: a drive's letters, say.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub detail: String,
    /// °C at which it slows down, or warns, by its own word.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<f32>,
    /// The first of its kind is the one with the most of this: the card with the most memory, the drive with Windows on it.
    #[serde(skip)]
    pub rank: u64,
}

/// Why there is no number. The page says it in a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    /// Nothing was read yet, or there is only one point of time to measure from.
    Waiting,
    /// The device was there and has left.
    Disconnected,
    NotSupported,
    /// Windows gives it to administrators only, and MYLE Sensors, which asks for MYLE, is not there.
    NeedsApproval,
    /// The user does not want MYLE Sensors to be asked.
    TurnedOff,
    /// A drive that rests: the question would wake it up.
    Asleep,
    DriverMissing,
    Failed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Fresh,
    /// It should have been read again by now.
    Stale,
    Missing(Reason),
}
impl Serialize for State {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Fresh => to.serialize_str("fresh"),
            Self::Stale => to.serialize_str("stale"),
            Self::Missing(reason) => reason.serialize(to),
        }
    }
}

/// As the page gets it. Never a 0 or a guess for a value that is not known.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Reading {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    /// The highest of the last moments, where that is more than the value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak: Option<f64>,
    #[serde(skip_serializing_if = "fresh")]
    pub state: State,
}
fn fresh(state: &State) -> bool {
    *state == State::Fresh
}

/// The names the makers use are long: "13th Gen Intel(R) Core(TM) i5-13600K".
pub(crate) fn tidy(name: &str) -> String {
    let mut name = name.split('@').next().unwrap_or_default().replace(['(', ')'], " ");
    for mark in [" R ", " TM ", " C ", " CPU ", " Processor ", "NVIDIA GeForce ", "NVIDIA ", "Intel ", "AMD "] {
        name = format!(" {name} ").replace(mark, " ");
    }
    let words: Vec<_> = name.split_whitespace().collect();
    // "13th Gen"
    let gen_first = words.len() > 2 && words[1] == "Gen" && words[0].starts_with(|first: char| first.is_ascii_digit());
    words[if gen_first { 2 } else { 0 }..].join(" ")
}
/// FNV-1a: short, and the same in every version of MYLE, unlike the standard library's.
pub(crate) fn mark(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3));
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reading_is_written_the_way_it_is_read() {
        for (metric, text) in [(What::Load.into(), "load"), (What::Load.of(12), "load.12"), (What::Fan.of(1), "fan.1"), (What::Wear.into(), "wear")] {
            assert_eq!(metric.to_string(), text);
            assert_eq!(text.parse(), Ok(metric));
        }
        for wrong in ["", "speed", "load.x", "load.999"] {
            assert!(wrong.parse::<Metric>().is_err(), "{wrong}");
        }
        assert_eq!(What::NAMES.map(|(what, name)| serde_json::to_value(what).unwrap() == name), [true; 12]);
    }
    #[test]
    fn the_page_gets_no_number_that_is_not_known() {
        let json = |value, state| serde_json::to_string(&Reading { value, peak: None, state }).unwrap();
        assert_eq!(json(Some(12.5), State::Fresh), r#"{"value":12.5}"#);
        assert_eq!(json(Some(12.5), State::Stale), r#"{"value":12.5,"state":"stale"}"#);
        assert_eq!(json(None, State::Missing(Reason::NeedsApproval)), r#"{"state":"needsApproval"}"#);
    }
    #[test]
    fn names_are_what_people_call_it() {
        for (long, short) in [
            ("13th Gen Intel(R) Core(TM) i5-13600K", "Core i5-13600K"),
            ("Intel(R) Core(TM) i7-9700K CPU @ 3.60GHz", "Core i7-9700K"),
            ("AMD Ryzen 7 7800X3D 8-Core Processor", "Ryzen 7 7800X3D 8-Core"),
            ("NVIDIA GeForce RTX 5060 Ti", "RTX 5060 Ti"),
            ("Intel(R) UHD Graphics 770", "UHD Graphics 770"),
            ("Samsung SSD 990 EVO Plus 1TB", "Samsung SSD 990 EVO Plus 1TB"),
        ] {
            assert_eq!(tidy(long), short);
        }
        assert_eq!(mark("a"), "af63dc4c8601ec8c", "it must never change: layouts name devices by it");
    }
}
