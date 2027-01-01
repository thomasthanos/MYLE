//! MYLE Sensors: what Windows tells administrators only, some temperatures and
//! the speeds of the fans, after one approval. The program itself, and what is
//! done with it once Windows has asked, is `backend/sensors`.
use std::sync::atomic::{AtomicBool, Ordering};
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use myle_sensors::setup::{self, Failure};
use super::{CHANGED, store};
use crate::apps::process::{self, ERROR_CANCELLED};

/// MYLE, started as an administrator for one of the two things below, and nothing else.
const FLAG: &str = "--myle-sensors";
const INSTALL: &str = "install";
const REMOVE: &str = "remove";

/// Windows is asking, or an administrator is at work: one thing at a time, and meanwhile nobody starts it.
static CHANGING: AtomicBool = AtomicBool::new(false);
struct Changing;
impl Changing {
    fn begin() -> Option<Self> {
        (!CHANGING.swap(true, Ordering::SeqCst)).then(|| Self)
    }
}
impl Drop for Changing {
    fn drop(&mut self) {
        CHANGING.store(false, Ordering::SeqCst);
        myle_sensors::look_again();
        begin();
    }
}

#[derive(Serialize)]
pub(crate) struct Temperatures {
    standing: myle_sensors::Standing,
    /// PawnIO is on this PC. Without it nobody can ask the processor.
    driver: bool,
}
/// Whether it may be asked, as it was chosen. Neither a copy that tries things out nor a test ever does: the service is this PC's.
pub(super) fn begin() {
    let may = !CHANGING.load(Ordering::SeqCst) && crate::one_copy::trial().is_none() && !cfg!(test);
    myle_sensors::use_service(may && store::load().temperatures);
}
#[tauri::command(async)]
pub(crate) fn touch_dashboard_sensors() -> Temperatures {
    begin();
    Temperatures { standing: myle_sensors::standing(), driver: myle_sensors::has_driver() }
}
/// The switch, for a game that does not like it: off, it is stopped at once.
#[tauri::command(async)]
pub(crate) fn touch_dashboard_sensors_use(app: AppHandle, on: bool) -> Result<(), String> {
    store::change(|settings| settings.temperatures = on)?;
    begin();
    let _ = app.emit_to("main", CHANGED, ());
    Ok(())
}
/// Installs it. Windows asks for an approval, once.
#[tauri::command]
pub(crate) async fn touch_dashboard_sensors_approve(app: AppHandle) -> Result<(), String> {
    let account = crate::elevated_pipe::process_account(std::process::id()).ok_or(Failure::Account.text())?;
    as_administrator(&[INSTALL, &account]).await?;
    touch_dashboard_sensors_use(app, true)
}
#[tauri::command]
pub(crate) async fn touch_dashboard_sensors_remove(app: AppHandle) -> Result<(), String> {
    as_administrator(&[REMOVE]).await?;
    let _ = app.emit_to("main", CHANGED, ());
    Ok(())
}
async fn as_administrator(what: &[&str]) -> Result<(), String> {
    if crate::one_copy::trial().is_some() {
        return Err("This copy of MYLE tries things out, and leaves the PC as it is.".into());
    }
    let myle = std::env::current_exe().map_err(|error| error.to_string())?;
    let arguments: Vec<_> = [FLAG].iter().chain(what).map(ToString::to_string).collect();
    let Some(_changing) = Changing::begin() else { return Err("Windows is asking you already.".into()) };
    begin();
    said(process::run_elevated(&myle.to_string_lossy(), &arguments, true).await?)
}
fn said(code: i32) -> Result<(), String> {
    match code {
        0 => Ok(()),
        ERROR_CANCELLED => Err("Windows did not get your OK.".into()),
        code => Err(Failure::from_code(code).map_or_else(|| format!("MYLE Sensors could not be changed (code {code})."), |failure| failure.text().into())),
    }
}

/// The administrator's half. It ends with one of `Failure`'s numbers.
pub(crate) fn run_from_args() -> Option<i32> {
    run(&crate::arguments().skip(1).collect::<Vec<_>>())
}
fn run(arguments: &[String]) -> Option<i32> {
    let (flag, what) = arguments.split_first()?;
    let done = match what.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        _ if flag != FLAG => return None,
        [INSTALL, account] => program().ok_or(Failure::Program).and_then(|program| setup::install(&program, account)),
        [REMOVE] => setup::remove(),
        _ => return Some(1),
    };
    Some(done.err().map_or(0, Failure::code))
}
/// The one beside MYLE that came with it.
fn program() -> Option<Vec<u8>> {
    crate::updater::read_own(&std::env::current_exe().ok()?.with_file_name(setup::PROGRAM)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_it_is_for_makes_it_an_administrators_program() {
        let run = |arguments: &[&str]| run(&arguments.iter().map(ToString::to_string).collect::<Vec<_>>());
        assert_eq!((run(&[]), run(&["--autostart"]), run(&["install", FLAG])), (None, None, None), "MYLE itself starts");
        for wrong in [&[FLAG][..], &[FLAG, "install"], &[FLAG, "start"], &[FLAG, "remove", "everything"], &[FLAG, "install", "S-1-5-21-1-2-3-1001", r"C:\another.exe"]] {
            assert_eq!(run(wrong), Some(1), "{wrong:?}");
        }
    }
    #[test]
    fn one_thing_at_a_time() {
        let first = Changing::begin();
        assert!(first.is_some() && Changing::begin().is_none());
        assert!(CHANGING.load(Ordering::SeqCst), "whoever came second did not end what the first began");
        drop(first);
        assert!(!CHANGING.load(Ordering::SeqCst));
    }
    #[test]
    fn what_went_wrong_is_said_in_words() {
        assert_eq!(said(0), Ok(()));
        assert!(said(ERROR_CANCELLED).unwrap_err().contains("your OK"));
        assert_eq!(said(Failure::Runs.code()), Err(Failure::Runs.text().into()));
        assert!(said(5).unwrap_err().contains("code 5"));
    }
}
