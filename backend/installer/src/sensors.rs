//! MYLE Sensors, the small service behind the Touch Dashboard's temperatures
//! (`backend/sensors`). It stands in Program Files, so only an administrator
//! can take it away: this program is started once more for that alone.
use myle_sensors::setup::{self, Failure};
use myle_sensors::{Standing, standing};

const REMOVE: &str = "--remove-myle-sensors";

/// The administrator's half. It ends with one of `Failure`'s numbers.
pub fn run_from_args() -> Option<i32> {
    let mut arguments = std::env::args_os().skip(1);
    (arguments.next()? == REMOVE).then(|| if arguments.next().is_none() { setup::remove().err().map_or(0, Failure::code) } else { 1 })
}

/// Nothing happens where it was never approved, or for another account only.
pub fn remove() -> Result<(), String> {
    if standing() == Standing::Missing {
        return Ok(());
    }
    let own = std::env::current_exe().map_err(|error| error.to_string())?;
    said(crate::publisher::run_elevated(&own, REMOVE)?)
}
fn said(code: Option<u32>) -> Result<(), String> {
    let why = match code {
        Some(0) => return Ok(()),
        Some(code) => i32::try_from(code).ok().and_then(Failure::from_code).map_or("It could not be taken away.", Failure::text),
        None => "Windows did not get your OK.",
    };
    Err(format!("Nothing was removed yet. MYLE Sensors, which reads the processor's temperature for the Touch Dashboard, goes first, and Windows lets only an administrator take it away. {why}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_says_no_keeps_all_of_it_and_is_told() {
        assert_eq!(said(Some(0)), Ok(()));
        for (code, word) in [(None, "did not get your OK"), (Some(Failure::Runs.code() as u32), "did not stop"), (Some(0xC000_0005), "could not be taken away")] {
            let text = said(code).unwrap_err();
            assert!(text.contains(word) && text.starts_with("Nothing was removed yet."), "{text}");
        }
    }
}
