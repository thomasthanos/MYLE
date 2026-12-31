//! What MYLE Sensors tells the dashboard. It goes one way only: the service
//! never reads anything, so there is nothing anybody could ask of it.
//!
//! ```text
//! MYLE Sensors 1
//! 100 54 52 - 49     once a second: the limit, the whole chip, and each core
//! ! driver           or why there is no number
//! ```
use crate::model::Reason;

/// Goes up when the two no longer understand each other: then, and only then, it has to be approved anew.
const PROTOCOL: u32 = 1;
/// One that was built to try things out says so. A MYLE that is given to anybody does not take it for the real one, so nobody goes on with it for ever.
const TRIAL: u32 = 1000;
pub(crate) const PIPE: &str = r"\\.\pipe\MYLE Sensors";
const NAME: &str = "MYLE Sensors ";
/// Nothing that is said is longer than this.
pub(crate) const LONGEST_LINE: usize = 4096;
const MOST_CORES: usize = 256;

/// How hot the processor is, in °C.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Heat {
    /// Where it slows itself down.
    pub(crate) limit: Option<f32>,
    pub(crate) package: Option<f32>,
    pub(crate) cores: Vec<Option<f32>>,
}
impl Heat {
    pub(crate) fn hottest(&self) -> Option<f32> {
        self.cores.iter().flatten().copied().max_by(f32::total_cmp)
    }
}

/// Only these reasons can come from the service.
const REASONS: [(Reason, &str); 3] = [(Reason::DriverMissing, "driver"), (Reason::NotSupported, "unsupported"), (Reason::Failed, "failed")];

pub(crate) fn greeting() -> String {
    format!("{NAME}{}\n", PROTOCOL + if cfg!(debug_assertions) { TRIAL } else { 0 })
}
/// Whether the first line is of one that is understood. `None`: that is not MYLE Sensors.
pub(crate) fn greets(line: &str) -> Option<bool> {
    let protocol: u32 = line.strip_prefix(NAME)?.trim_end().parse().ok()?;
    Some(protocol == PROTOCOL || (cfg!(debug_assertions) && protocol == PROTOCOL + TRIAL))
}
pub(crate) fn write(said: &Result<Heat, Reason>) -> String {
    match said {
        Ok(heat) => {
            let numbers = [heat.limit, heat.package].into_iter().chain(heat.cores.iter().copied());
            numbers.map(|value| value.map_or_else(|| "-".into(), |value| format!("{value:.0}"))).collect::<Vec<_>>().join(" ") + "\n"
        }
        Err(reason) => format!("! {}\n", REASONS.iter().find(|(known, _)| known == reason).map_or("failed", |(_, word)| word)),
    }
}
/// Whole degrees, and none that nothing in a PC can have. What makes no sense is no number.
pub(crate) fn read(line: &str) -> Result<Heat, Reason> {
    let mut words = line.split_whitespace().peekable();
    if words.next_if_eq(&"!").is_some() {
        return Err(REASONS.iter().find(|(_, word)| words.peek() == Some(word)).map_or(Reason::Failed, |(reason, _)| *reason));
    }
    let mut numbers = words.map(|word| word.parse::<u8>().ok().map(f32::from));
    Ok(Heat { limit: numbers.next().flatten(), package: numbers.next().flatten(), cores: numbers.take(MOST_CORES).collect() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_said_is_what_is_heard() {
        let heat = Heat { limit: Some(100.0), package: Some(54.0), cores: vec![Some(52.0), None, Some(49.0)] };
        assert_eq!(write(&Ok(heat.clone())), "100 54 52 - 49\n");
        assert_eq!(heat.hottest(), Some(52.0));
        for said in [Ok(heat), Err(Reason::DriverMissing), Err(Reason::NotSupported), Err(Reason::Failed)] {
            assert_eq!(read(write(&said).trim_end()), said);
        }
        assert_eq!(write(&Err(Reason::Waiting)), "! failed\n", "that is none of the service's");
    }
    #[test]
    fn nonsense_is_no_number() {
        assert_eq!(read("100 999 52 -4 5x"), Ok(Heat { limit: Some(100.0), package: None, cores: vec![Some(52.0), None, None] }));
        for line in ["", "-", r"C:\Windows"] {
            assert_eq!(read(line), Ok(Heat::default()), "{line}");
        }
        assert_eq!((read("!"), read("! something new")), (Err(Reason::Failed), Err(Reason::Failed)));
        assert_eq!(read(&format!("100 50{}", " 40".repeat(5000))).unwrap().cores.len(), MOST_CORES);
    }
    #[test]
    fn it_says_which_language_it_speaks() {
        assert_eq!(greets(greeting().trim_end()), Some(true));
        assert_eq!(greets("MYLE Sensors 1\r"), Some(true), "one that was given to somebody is understood by both");
        assert_eq!((greets("MYLE Sensors 7"), greets("MYLE Sensors 1007")), (Some(false), Some(false)));
        assert_eq!(greets("MYLE Sensors 1001"), Some(cfg!(debug_assertions)));
        for other in ["", "MYLE Sensors", "MYLE Sensors x", "HTTP/1.1 200 OK"] {
            assert_eq!(greets(other), None, "{other}");
        }
    }
}
