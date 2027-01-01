//! The fans that are plugged into the board. It knows them by the plug alone,
//! so the user can give each the name they know it by: on MYLE's own page,
//! where there is a keyboard, and where they turn while the names are typed.
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use myle_sensors::{Kind, Sensors, What};
use super::{CHANGED, Dashboard, sensors, store};

/// By the number of the plug, counted from 1, as the board's chip does.
pub(crate) type Names = BTreeMap<u8, String>;
const MOST: u8 = 32;
const LONGEST: usize = 24;
/// The page asks every second. When it does not any more, nothing is read for it.
const STILL_ASKS: Duration = Duration::from_secs(4);

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}
#[derive(Default)]
pub(super) struct Fans {
    /// While the page asks, and since when it did last.
    looks: Arc<Mutex<Option<(Sensors, Instant)>>>,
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
    /// Rounds per minute by the plug, of each that has ever turned or has a name.
    fn turning(&self) -> BTreeMap<u8, Option<f64>> {
        let mut looks = lock(&self.looks);
        if looks.is_none() {
            let sensors = Sensors::default();
            sensors.want(&[Kind::Board]);
            *looks = Some((sensors, Instant::now()));
            let looks = self.looks.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(STILL_ASKS / 2).await;
                    let mut looks = lock(&looks);
                    if looks.take_if(|(_, asked)| asked.elapsed() > STILL_ASKS).is_some() || looks.is_none() {
                        return;
                    }
                }
            });
        }
        let Some((sensors, asked)) = &mut *looks else { return BTreeMap::new() };
        *asked = Instant::now();
        let readings = sensors.now().into_iter().flat_map(|board| board.readings);
        readings.filter(|(metric, _)| metric.what == What::Fan).map(|(metric, reading)| (metric.number, reading.value)).collect()
    }
}
/// A name is short, and one that says nothing is none.
fn tidy(name: &str) -> Option<String> {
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
    let mut fans: Vec<_> = state.fans.turning().into_iter().map(|(plug, rounds)| Fan { plug, rounds, name: names.remove(&plug) }).collect();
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
