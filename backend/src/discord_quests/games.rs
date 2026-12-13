// ! The names Discord looks for. ! ! A game quest counts only while a process with one of the game's executables ! is running. Discord publishes which executables those are: the application ! endpoints answer with them, and a downloadable list holds them for every ! detectable game. Both are read here, and the list is kept for a day so a ! whole page of quests needs one download.
use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use super::client::DiscordApi;
/// MYLE's own folder for this page, under the local data folder.
pub const DIR: &str = "discord-quests";
const CACHE: &str = "games.json";
/// Discord's answer as it came, which earlier versions kept: 13 MB, read again
/// for every look at the quests.
const OLD_CACHE: &str = "detectable.json";
/// How old the cached list may be before it is asked for again.
const CACHE_AGE_SECONDS: u64 = 24 * 3600;
/// One executable Discord watches for.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameExecutable {
    /// `win32`, `darwin` or `linux`.
    pub os: String,
    /// A path relative to the game's folder, or just its name.
    pub name: String,
    /// A launcher or updater: Discord counts it, but it is not what a quest waits for.
    pub is_launcher: bool,
}
impl GameExecutable {
    pub fn is_windows(&self) -> bool {
        self.os.eq_ignore_ascii_case("win32")
    }
}
/// One game Discord can detect.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectableGame {
    pub id: String,
    pub name: String,
    pub aliases: Vec<String>,
    pub executables: Vec<GameExecutable>,
    /// Discord's own icon for the game, which the cards use when a quest has no artwork.
    pub icon_url: Option<String>,
}
/// The downloadable list, read as loosely as the quest parser reads its own JSON.
pub fn parse_list(json: &str) -> Vec<DetectableGame> {
    let Ok(root) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    let items = root
        .as_array()
        .cloned()
        .or_else(|| root.get("games").and_then(Value::as_array).cloned())
        .unwrap_or_default();
    items.iter().filter_map(from_node).collect()
}
/// One entry of either shape: the downloadable list, or `/applications/public`.
pub fn from_node(node: &Value) -> Option<DetectableGame> {
    let id = text(node.get("id"))?;
    let name = text(node.get("name"))?;
    let executables = node
        .get("executables")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let name = text(item.get("name"))?;
                    Some(GameExecutable {
                        os: text(item.get("os")).unwrap_or_default(),
                        is_launcher: item.get("is_launcher").and_then(Value::as_bool).unwrap_or(false),
                        name,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let aliases = node
        .get("aliases")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(|item| text(Some(item))).collect())
        .unwrap_or_default();
    Some(DetectableGame {
        // The downloadable list names it `icon_hash`; the application endpoint `icon`.
        icon_url: text(node.get("icon_hash"))
            .or_else(|| text(node.get("icon")))
            .map(|hash| icon_url(&id, &hash)),
        id,
        name,
        aliases,
        executables,
    })
}
/// Where Discord keeps an application's icon.
pub fn icon_url(application_id: &str, hash: &str) -> String {
    format!("https://cdn.discordapp.com/app-icons/{application_id}/{hash}.png?size=160")
}
/// The Windows executable Discord likely watches for: a game rather than a
/// launcher or an updater, and the shortest name when there is a choice.
pub fn pick_executable(game: &DetectableGame) -> Option<&GameExecutable> {
    let windows: Vec<&GameExecutable> = game
        .executables
        .iter()
        .filter(|executable| executable.is_windows() && !executable.name.trim().is_empty())
        .collect();
    windows
        .iter()
        .find(|executable| !executable.is_launcher)
        .or_else(|| windows.first())
        .copied()
}

/// The game a quest belongs to, by application id first and name second.
/// Names are compared on their letters and digits alone, so a quest's
/// ``EA SPORTS FC™ 27`` still finds an entry written differently.
pub fn find<'a>(games: &'a [DetectableGame], application_id: &str, game_name: &str) -> Option<&'a DetectableGame> {
    if !application_id.is_empty()
        && let Some(game) = games.iter().find(|game| game.id == application_id)
    {
        return Some(game);
    }
    let wanted = letters_and_digits(game_name);
    if wanted.is_empty() {
        return None;
    }
    games
        .iter()
        .find(|game| {
            letters_and_digits(&game.name) == wanted
                || game.aliases.iter().any(|alias| letters_and_digits(alias) == wanted)
        })
        .or_else(|| {
            // Last resort: one name contains the other, so "Call of Duty:
            // Modern Warfare 4" still finds "Call of Duty: Modern Warfare".
            games.iter().find(|game| {
                let candidate = letters_and_digits(&game.name);
                candidate.len() > 3 && (candidate.contains(&wanted) || wanted.contains(&candidate))
            })
        })
}
/// A name reduced to what a person would recognise as its letters and digits.
fn letters_and_digits(name: &str) -> String {
    name.chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
/// Where this page's files live.
pub fn folder() -> Result<PathBuf, String> {
    Ok(crate::storage::local_dir()?.join(DIR))
}
/// The cached list, when it is younger than a day. An unreadable cache is simply not there.
pub fn load_cached(folder: &Path, now: u64) -> Option<Vec<DetectableGame>> {
    let path = folder.join(CACHE);
    let written = std::fs::metadata(&path)
        .and_then(|metadata| metadata.modified())
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    if now.saturating_sub(written) > CACHE_AGE_SECONDS {
        return None;
    }
    let games: Vec<DetectableGame> = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
    (!games.is_empty()).then_some(games)
}
/// Keeps the list for the next time: the games a Windows PC can run, without
/// the other systems' programs. A failure here only costs a download.
pub fn store_cache(folder: &Path, games: &[DetectableGame]) {
    let kept: Vec<DetectableGame> = games
        .iter()
        .cloned()
        .map(|mut game| {
            game.executables.retain(GameExecutable::is_windows);
            game
        })
        .collect();
    if let Ok(bytes) = serde_json::to_vec(&kept) {
        let _ = crate::game_saves::atomic::write(&folder.join(CACHE), &bytes);
        let _ = std::fs::remove_file(folder.join(OLD_CACHE));
    }
}
/// Removes the cached list, and the one an earlier version kept.
pub fn clear_cache(folder: &Path) -> std::io::Result<u32> {
    let mut removed = 0;
    for name in [CACHE, OLD_CACHE] {
        match std::fs::remove_file(folder.join(name)) {
            Ok(()) => removed += 1,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(removed)
}
/// The list in memory, with the executable names a quest needs.
#[derive(Default)]
pub struct GameList {
    games: Vec<DetectableGame>,
    asked_at: Option<std::time::Instant>,
}
impl GameList {
    pub fn find(&self, application_id: &str, game_name: &str) -> Option<&DetectableGame> {
        find(&self.games, application_id, game_name)
    }
    /// Loads the cached list, then asks Discord for a fresh one at most once a run.
    pub async fn ensure(&mut self, api: &DiscordApi, now: u64) {
        if !self.games.is_empty() {
            return;
        }
        let cached = tauri::async_runtime::spawn_blocking(move || load_cached(&folder().ok()?, now));
        if let Ok(Some(games)) = cached.await {
            self.games = games;
            return;
        }
        if self.asked_at.is_some_and(|asked| asked.elapsed().as_secs() < 60) {
            return;
        }
        self.asked_at = Some(std::time::Instant::now());
        if let Ok(json) = api.detectable().await {
            let parsed = tauri::async_runtime::spawn_blocking(move || {
                let games = parse_list(&json);
                if let (false, Ok(folder)) = (games.is_empty(), folder()) {
                    store_cache(&folder, &games);
                }
                games
            });
            self.games = parsed.await.unwrap_or_default();
        }
    }
    /// A quest's game as the downloadable list knows it.
    pub fn icon_for(&self, application_id: &str, game_name: &str) -> Option<String> {
        self.find(application_id, game_name).and_then(|game| game.icon_url.clone())
    }
}
fn text(value: Option<&Value>) -> Option<String> {
    let value = value?;
    match value {
        Value::String(text) if !text.trim().is_empty() => Some(text.trim().to_string()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord_quests::test_support::now_seconds;
    const LIST: &str = r#"[
        {
            "id": "1200000000000000103",
            "name": "Fortnite",
            "aliases": ["Fortnite Battle Royale"],
            "icon_hash": "a1b2c3d4",
            "executables": [
                { "os": "win32", "name": "FortniteLauncher.exe", "is_launcher": true },
                { "os": "win32", "name": "FortniteClient-Win64-Shipping.exe", "is_launcher": false },
                { "os": "darwin", "name": "Fortnite.app", "is_launcher": false }
            ]
        },
        {
            "id": "1200000000000000104",
            "name": "Baldur's Gate 3",
            "icon": "deadbeef",
            "executables": [{ "os": "win32", "name": "bg3.exe", "is_launcher": false }]
        },
        { "name": "No id at all", "executables": [] }
    ]"#;
    fn games() -> Vec<DetectableGame> {
        parse_list(LIST)
    }
    #[test]
    fn the_list_is_read_loosely() {
        let games = games();
        assert_eq!(games.len(), 2, "an entry without an id is left out");
        assert_eq!(games[0].id, "1200000000000000103");
        assert_eq!(games[0].aliases, vec!["Fortnite Battle Royale".to_string()]);
        assert_eq!(games[0].executables.len(), 3);
        assert_eq!(games[1].aliases, Vec::<String>::new());
        // The list ships `icon_hash`; the application endpoint ships `icon`.
        assert_eq!(
            games[0].icon_url.as_deref(),
            Some("https://cdn.discordapp.com/app-icons/1200000000000000103/a1b2c3d4.png?size=160")
        );
        assert_eq!(
            games[1].icon_url.as_deref(),
            Some("https://cdn.discordapp.com/app-icons/1200000000000000104/deadbeef.png?size=160")
        );
    }
    #[test]
    fn what_a_json_that_is_not_a_list_reads_as() {
        assert!(parse_list("not json").is_empty());
        assert!(parse_list("{}").is_empty());
        assert!(parse_list(r#"{"games": []}"#).is_empty());
    }
    #[test]
    fn the_game_and_not_its_launcher_is_what_a_quest_waits_for() {
        let games = games();
        let fortnite = pick_executable(&games[0]).unwrap();
        assert_eq!(fortnite.name, "FortniteClient-Win64-Shipping.exe");
        assert!(fortnite.is_windows());
        // A game with no launcher still yields its only Windows program.
        assert_eq!(pick_executable(&games[1]).unwrap().name, "bg3.exe");
        // A game with nothing Discord can watch yields nothing.
        let nothing = DetectableGame { id: "3".into(), name: "Nothing".into(), aliases: Vec::new(), executables: Vec::new(), icon_url: None };
        assert!(pick_executable(&nothing).is_none());
        let linux_only = DetectableGame {
            id: "4".into(),
            name: "Linux only".into(),
            aliases: Vec::new(),
            executables: vec![GameExecutable { os: "linux".into(), name: "game".into(), is_launcher: false }],
            icon_url: None,
        };
        assert!(pick_executable(&linux_only).is_none());
    }
    #[test]
    fn a_game_is_found_by_id_or_by_any_of_its_names() {
        let games = games();
        assert_eq!(find(&games, "1200000000000000104", "").unwrap().name, "Baldur's Gate 3");
        assert_eq!(find(&games, "999", "baldur's gate 3").unwrap().id, "1200000000000000104");
        assert_eq!(find(&games, "999", "Fortnite Battle Royale").unwrap().id, "1200000000000000103");
        assert!(find(&games, "999", "Hades II").is_none());
        // A trademark sign, a different word order or a dropped subtitle still finds it.
        assert_eq!(find(&games, "0", "Baldurs Gate 3™").unwrap().id, "1200000000000000104");
        assert_eq!(find(&games, "0", "Fortnite").unwrap().id, "1200000000000000103");
        assert_eq!(find(&games, "0", "Fortnite: Battle Royale Deluxe").unwrap().id, "1200000000000000103");
        assert!(find(&games, "0", "").is_none());
    }
    #[test]
    fn the_cached_list_is_used_for_a_day_and_then_asked_for_again() {
        let folder = crate::test_dirs::temp_dir("discord-quests-games");
        let now = now_seconds();
        assert!(load_cached(&folder, now).is_none(), "nothing cached yet");
        std::fs::write(folder.join(OLD_CACHE), LIST).unwrap();
        store_cache(&folder, &parse_list(LIST));
        assert!(!folder.join(OLD_CACHE).exists(), "the big one an earlier version kept is gone");
        let games = load_cached(&folder, now).expect("the list just saved");
        assert_eq!(games.len(), 2);
        assert!(load_cached(&folder, now + CACHE_AGE_SECONDS + 1).is_none(), "a day old");
        // What a quest is matched with is all there, for this system only.
        for (kept, full) in games.iter().zip(parse_list(LIST)) {
            assert_eq!((&kept.id, &kept.name, &kept.aliases, &kept.icon_url), (&full.id, &full.name, &full.aliases, &full.icon_url));
            assert_eq!(pick_executable(kept), pick_executable(&full));
            assert!(kept.executables.iter().all(GameExecutable::is_windows));
        }
        std::fs::write(folder.join(OLD_CACHE), LIST).unwrap();
        assert_eq!(clear_cache(&folder).unwrap(), 2);
        assert_eq!(clear_cache(&folder).unwrap(), 0);
        let _ = std::fs::remove_dir_all(folder);
    }
    #[test]
    fn a_broken_cache_is_ignored_and_not_read_as_an_empty_list() {
        let folder = crate::test_dirs::temp_dir("discord-quests-games");
        std::fs::write(folder.join(CACHE), "not json").unwrap();
        assert!(load_cached(&folder, now_seconds()).is_none());
        let _ = std::fs::remove_dir_all(folder);
    }
    #[test]
    fn the_application_endpoint_fills_in_the_same_game() {
        let node = serde_json::json!({
            "id": "1200000000000000101",
            "name": "Hades II",
            "icon": "deadbeef",
            "executables": [{ "os": "win32", "name": ">steamapps/common/Hades II/Hades2.exe", "is_launcher": false }]
        });
        let game = from_node(&node).unwrap();
        assert_eq!(game.name, "Hades II");
        assert_eq!(pick_executable(&game).unwrap().name, ">steamapps/common/Hades II/Hades2.exe");
    }
}
