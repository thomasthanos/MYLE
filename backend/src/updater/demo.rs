//! Debug builds only: `MYLE_UPDATER_DEMO=1` makes up an update, its download
//! and its installation, so the splash, the title bar and Settings can be
//! tried without a release; `=offline` makes the check fail, `=slow` takes
//! its time, `=broken` fails while installing, `=none` finds nothing. A
//! trial copy (`one_copy::trial`) never sees a real update either: its setup
//! would go over the installed MYLE.
use std::time::Duration;
use semver::Version;
use super::feed::Found;
use super::install::Failure;
use super::stage::Part;
use super::state::Step;

const SIZE: u64 = 13_600_000;

pub(super) fn mode() -> Option<String> {
    let asked = std::env::var("MYLE_UPDATER_DEMO").ok().filter(|mode| !mode.is_empty());
    asked.or_else(|| crate::one_copy::trial().map(|_| "none".into()))
}
pub(super) async fn newest(mode: &str) -> Result<Option<Found>, String> {
    tokio::time::sleep(Duration::from_millis(300)).await;
    match mode {
        "offline" => return Err("MYLE could not reach the update server. Check your internet connection.".into()),
        "none" => return Ok(None),
        _ => {}
    }
    Ok(Some(Found { version: Version::new(99, 9, 9), url: String::new(), size: SIZE, sha256: String::new() }))
}
pub(super) async fn fetch(_found: &Found, on: impl Fn(Part), cancelled: impl Fn() -> bool) -> Result<(), String> {
    let steps = if mode().as_deref() == Some("slow") { 300 } else { 40 };
    for step in 0..=steps {
        if cancelled() {
            return Err(crate::download::CANCELLED.into());
        }
        on(Part::Bytes(SIZE * step / steps, Some(SIZE)));
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    on(Part::Checking);
    tokio::time::sleep(Duration::from_millis(600)).await;
    Ok(())
}
/// Goes through the motions and ends as if the new version had not opened.
pub(super) async fn install(on: impl Fn(Step)) -> Result<(), Failure> {
    on(Step::Installing);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    if mode().as_deref() == Some("broken") {
        return Err(Failure::NotInstalled("The setup closed before its window opened (exit code: 1).".into()));
    }
    on(Step::Restarting);
    tokio::time::sleep(Duration::from_millis(1200)).await;
    Err(Failure::NotOpened("This was only a demonstration: nothing was installed.".into()))
}
