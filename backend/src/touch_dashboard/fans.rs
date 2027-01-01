//! The fans that are plugged into the board. It knows them by the plug alone,
//! so the user can give each the name they know it by: on MYLE's own page,
//! where there is a keyboard, and where they turn while the names are typed.
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use myle_sensors::{Kind, What};
use super::{CHANGED, Dashboard, sensors, store};

/// By the number of the plug, counted from 1, as the board's chip does.
pub(crate) type Names = BTreeMap<u8, String>;
const MOST: u8 = 32;
const LONGEST: usize = 24;

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}
#[derive(Default)]
pub(super) struct Fans {
    /// As they were chosen, for the dashboard, which is told every second.
    names: Mutex<Option<Names>>,
}
impl Fans {
    pub(super) fn names(&self) -> Names {
        let read = || {
            let names = store::load().fans;
            myle_sensors::fans_are_there(names.keys().copied());
            names
        };
        lock(&self.names).get_or_insert_with(read).clone()
    }
}
/// A name is short, and one that says nothing is none.
pub(super) fn tidy(name: &str) -> Option<String> {
    let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|letter| !letter.is_control()).take(LONGEST).collect();
    Some(name.trim_end().to_owned()).filter(|name| !name.is_empty())
}
/// A file that somebody changed by hand has no names without end either.
pub(super) fn within_bounds(names: Names) -> Names {
    names.into_iter().filter(|(plug, _)| (1..=MOST).contains(plug)).filter_map(|(plug, name)| Some((plug, tidy(&name)?))).collect()
}

#[derive(Serialize)]
pub(crate) struct Fan {
    plug: u8,
    /// `None` while it is not known.
    rounds: Option<f64>,
    name: Option<String>,
}
/// Every fan that turns, and every one that has a name.
#[tauri::command(async)]
pub(crate) fn touch_dashboard_fans(state: State<'_, Dashboard>) -> Vec<Fan> {
    sensors::begin();
    let mut names = state.fans.names();
    let readings = state.looks.now(&[Kind::Board]).into_iter().flat_map(|board| board.readings).filter(|(metric, _)| metric.what == What::Fan);
    let mut fans: Vec<_> = readings.map(|(metric, reading)| Fan { plug: metric.number, rounds: reading.value, name: names.remove(&metric.number) }).collect();
    fans.extend(names.into_iter().map(|(plug, name)| Fan { plug, rounds: None, name: Some(name) }));
    fans.sort_by_key(|fan| fan.plug);
    fans
}
/// An empty name gives it back the one of its plug.
#[tauri::command(async)]
pub(crate) fn touch_dashboard_name_fan(app: AppHandle, state: State<'_, Dashboard>, plug: u8, name: String) -> Result<(), String> {
    if !(1..=MOST).contains(&plug) {
        return Err("There is no such fan.".into());
    }
    store::change(|settings| {
        match tidy(&name) {
            Some(name) => settings.fans.insert(plug, name),
            None => settings.fans.remove(&plug),
        };
    })?;
    *lock(&state.fans.names) = None;
    state.feed.say_now();
    let _ = app.emit_to("main", CHANGED, ());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_short_and_says_something() {
        assert_eq!(tidy("  Front \t top "), Some("Front top".into()));
        assert_eq!((tidy(""), tidy(" \n "), tidy("\u{7}")), (None, None, None));
        assert_eq!(tidy(&"Εμπρός ".repeat(9)).unwrap(), "Εμπρός Εμπρός Εμπρός Εμπ", "whole letters, whatever they take");
        assert_eq!(tidy(&format!("{} y", "x".repeat(LONGEST - 1))).unwrap().len(), LONGEST - 1, "and no space at its end");
        let names = [(1, "CPU"), (3, "  "), (0, "none"), (200, "far")].map(|(plug, name)| (plug, name.to_owned()));
        assert_eq!(within_bounds(names.into()), Names::from([(1, "CPU".into())]));
    }
}
