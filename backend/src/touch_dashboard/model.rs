//! Profiles, their pages, and the cards on them. The page makes them and knows
//! what its words mean (`frontend/touch-dashboard/widgets.ts`); here they are
//! kept within bounds, and freed of what belongs to this PC alone before they
//! are given away.
use std::collections::BTreeMap;
use serde::{Deserialize, Serialize};
use myle_sensors::{Kind, Metric};
use super::fans::tidy;

pub(super) const MOST_PROFILES: usize = 20;
const PAGES: usize = 4;
const GRIDS: usize = 8;
const WIDGETS: usize = 24;
const SENSORS: usize = 40;
const GAMES: usize = 10;
const WORD: usize = 64;

/// Which reading: of the device that stands for its kind, or of a certain one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Sensor {
    kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    device: Option<String>,
    metric: Metric,
}
/// A card, in cells of its grid.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Widget {
    id: u32,
    kind: String,
    x: u8,
    y: u8,
    w: u8,
    h: u8,
    /// What a reading shows, or the device a card is about.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    sensors: Vec<Sensor>,
    /// Lines that are not wanted.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    hidden: Vec<Sensor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    look: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    minutes: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    colour: Option<String>,
    /// Where it takes on the colours of warm and of hot.
    #[serde(skip_serializing_if = "Option::is_none")]
    warn: Option<[f64; 2]>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Page {
    id: u32,
    name: String,
    /// The ready layout it began as.
    ready: String,
    /// What was made of it, for each grid that it was made on.
    own: BTreeMap<String, Vec<Widget>>,
}
/// One that Steam knows by its number, or a program by its file name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Game {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) steam: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) program: Option<String>,
    pub(super) name: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Profile {
    pub(super) id: u32,
    pub(super) name: String,
    /// The games that bring it up by themselves.
    pub(super) when: Vec<Game>,
    pages: Vec<Page>,
}

fn word(text: &mut String) {
    text.truncate(text.floor_char_boundary(WORD));
}
/// `usual` where it says nothing.
fn named(name: &str, usual: &str) -> String {
    tidy(name).unwrap_or_else(|| usual.into())
}
impl Profile {
    /// What the dashboard begins with: one page, as the first ready layout is.
    pub(super) fn first() -> Self {
        Self { id: 1, name: "Everyday".into(), when: Vec::new(), pages: vec![Page { id: 1, name: "Home".into(), ..Page::default() }] }
    }
    pub(super) fn within_bounds(mut self) -> Self {
        self.name = named(&self.name, "Profile");
        self.when.truncate(GAMES);
        for game in &mut self.when {
            game.name = named(&game.name, "A game");
            // A file name only: where a program is says who uses this PC.
            game.program = game.program.take().and_then(|program| program.rsplit(['\\', '/', ':']).next().map(|name| name.trim().to_owned())).filter(|name| !name.is_empty());
            game.program.iter_mut().for_each(word);
        }
        self.when.retain(|game| game.steam.is_some_and(|id| id != 0) || game.program.is_some());
        self.pages.truncate(PAGES);
        if self.pages.is_empty() {
            self.pages = Self::first().pages;
        }
        for page in &mut self.pages {
            page.name = named(&page.name, "Page");
            word(&mut page.ready);
            while page.own.len() > GRIDS {
                page.own.pop_last();
            }
            for widget in page.own.values_mut().flat_map(|widgets| {
                widgets.truncate(WIDGETS);
                widgets
            }) {
                word(&mut widget.kind);
                widget.look.iter_mut().chain(&mut widget.colour).for_each(word);
                widget.sensors.truncate(SENSORS);
                widget.hidden.truncate(SENSORS);
                widget.sensors.iter_mut().chain(&mut widget.hidden).filter_map(|sensor| sensor.device.as_mut()).for_each(word);
            }
        }
        self
    }
    fn widgets(&mut self) -> impl Iterator<Item = &mut Widget> {
        self.pages.iter_mut().flat_map(|page| page.own.values_mut()).flatten()
    }
    /// The parts of the PC of which it means a certain device.
    pub(super) fn certain(&self) -> Vec<Kind> {
        let widgets = self.pages.iter().flat_map(|page| page.own.values()).flatten();
        let mut kinds: Vec<_> = widgets.flat_map(|widget| widget.sensors.iter().chain(&widget.hidden)).filter(|sensor| sensor.device.is_some()).map(|sensor| sensor.kind).collect();
        kinds.sort_unstable();
        kinds.dedup();
        kinds
    }
    /// Every certain device by another name. Without one, a reading is of the device that stands for its kind, and a line is not hidden any more.
    fn rename(&mut self, called: impl Fn(Kind, &str) -> Option<String>) {
        for widget in self.widgets() {
            for sensor in &mut widget.sensors {
                sensor.device = sensor.device.take().and_then(|device| called(sensor.kind, &device));
            }
            widget.hidden.retain_mut(|sensor| {
                let certain = sensor.device.is_some();
                sensor.device = sensor.device.take().and_then(|device| called(sensor.kind, &device));
                !certain || sensor.device.is_some()
            });
        }
    }
    /// For a file that may go anywhere: "the second drive" instead of the mark by which MYLE knows it. `devices`: the ones that are there.
    pub(super) fn given_away(mut self, devices: &[(Kind, String)]) -> Self {
        self.rename(|kind, id| devices.iter().filter(|(one, _)| *one == kind).position(|(_, known)| known == id).map(|at| (at + 1).to_string()));
        self
    }
    /// And back, on the PC that it came to.
    pub(super) fn at_home(mut self, devices: &[(Kind, String)]) -> Self {
        self.rename(|kind, number| {
            let at = number.parse::<usize>().ok()?.checked_sub(1)?;
            devices.iter().filter(|(one, _)| *one == kind).nth(at).map(|(_, id)| id.clone())
        });
        self
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// As the page sends one.
    pub(in crate::touch_dashboard) fn profile(id: u32, name: &str) -> Profile {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": name, "when": [{ "steam": 1_145_350, "name": "Hades II" }, { "program": r"C:\Users\Maria\Games\Other.exe", "name": "Other" }],
            "pages": [{ "id": 1, "name": "Home", "ready": "discord", "own": { "8x4": [
                { "id": 1, "kind": "reading", "x": 0, "y": 0, "w": 2, "h": 1, "look": "graph", "minutes": 1, "colour": "blue", "warn": [80, 90],
                  "sensors": [{ "kind": "disk", "device": "disk:b", "metric": "temperature" }, { "kind": "cpu", "metric": "load" }] },
                { "id": 2, "kind": "drives", "x": 2, "y": 0, "w": 2, "h": 2, "hidden": [{ "kind": "disk", "device": "disk:c", "metric": "temperature" }, { "kind": "board", "metric": "fan.3" }] },
            ] } }],
        }))
        .unwrap()
    }
    const DRIVES: [(Kind, &str); 4] = [(Kind::Cpu, "cpu"), (Kind::Disk, "disk:a"), (Kind::Disk, "disk:b"), (Kind::Disk, "disk:c")];
    fn here(devices: &[(Kind, &str)]) -> Vec<(Kind, String)> {
        devices.iter().map(|(kind, id)| (*kind, (*id).into())).collect()
    }

    #[test]
    fn what_the_page_sends_comes_back_as_it_was() {
        let given = profile(3, "Hades").within_bounds();
        let text = serde_json::to_string(&given).unwrap();
        assert_eq!(serde_json::from_str::<Profile>(&text).unwrap(), given);
        assert!(!text.contains("null") && text.contains(r#""metric":"fan.3""#), "{text}");
        assert_eq!((given.certain(), given.when[1].program.as_deref()), (vec![Kind::Disk], Some("Other.exe")), "a program without its folder");
    }
    #[test]
    fn nobody_makes_one_without_end() {
        let many = |count: usize, one: serde_json::Value| vec![one; count];
        let widget = serde_json::json!({ "kind": "λ".repeat(99), "hidden": many(99, serde_json::json!({ "kind": "disk", "device": "x".repeat(99), "metric": "load" })) });
        let given: Profile = serde_json::from_value(serde_json::json!({
            "name": format!("  {}\n", "n".repeat(99)), "when": many(99, serde_json::json!({ "steam": 7 })),
            "pages": many(9, serde_json::json!({ "name": " \t ", "own": (0..20).map(|grid| (grid.to_string(), many(99, widget.clone()))).collect::<BTreeMap<_, _>>() })),
        }))
        .unwrap();
        let kept = given.within_bounds();
        assert_eq!((kept.name.len(), kept.when.len(), kept.pages.len(), kept.pages[0].name.as_str(), kept.pages[0].own.len()), (24, GAMES, PAGES, "Page", GRIDS));
        let widgets = kept.pages[0].own.values().next().unwrap();
        assert_eq!((widgets.len(), widgets[0].kind.len(), widgets[0].hidden.len(), widgets[0].hidden[0].device.as_ref().unwrap().len()), (WIDGETS, WORD, SENSORS, WORD));
        let empty = Profile { when: vec![Game::default(), Game { steam: Some(0), ..Game::default() }, Game { program: Some(r"C:\".into()), ..Game::default() }], ..Profile::default() }.within_bounds();
        assert_eq!((empty.when.len(), empty.pages.len(), empty.name.as_str()), (0, 1, "Profile"), "a game that is none, and there is always a page");
        assert_eq!(Profile::first().within_bounds(), Profile::first());
    }
    #[test]
    fn a_device_is_given_away_by_its_place_and_found_again() {
        let mine = profile(1, "Mine").within_bounds();
        let given = mine.clone().given_away(&here(&DRIVES));
        let text = serde_json::to_string(&given).unwrap();
        assert!(!text.contains("disk:") && text.contains(r#""device":"2""#) && text.contains(r#""device":"3""#), "{text}");
        assert_eq!(given.clone().at_home(&here(&DRIVES)), mine);
        // On a PC with a single drive, the reading is of that one, and nothing that is there gets hidden.
        let mut there = given.at_home(&here(&[(Kind::Disk, "disk:z")]));
        let widgets: Vec<_> = there.widgets().collect();
        assert_eq!((widgets[0].sensors[0].device.as_deref(), widgets[0].sensors.len(), widgets[1].hidden.len()), (None, 2, 1));
    }
}
