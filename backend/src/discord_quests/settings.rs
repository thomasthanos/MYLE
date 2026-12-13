//! The Discord token, sealed with Windows DPAPI, and the page's own settings.
//!
//! A quest belongs to the user's own Discord login, which MYLE's account
//! sign-in (an OAuth session through Supabase) cannot be used for. So the page
//! takes a token the user already has and stores it the way the account
//! session and the GitHub token are stored: sealed by DPAPI, readable only by
//! this Windows user on this PC, and never sent back to the page.
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;
use super::models::DbSettings;
use crate::account::vault;
/// MYLE's own folder for this page, under the local data folder.
pub(crate) const DIR: &str = "discord-quests";
const TOKEN_FILE: &str = "token.bin";
const SETTINGS_FILE: &str = "settings.json";
const NOTIFIED_FILE: &str = "notified.json";
const MAX_NOTIFIED_IDS: usize = 250;
pub fn folder() -> Result<PathBuf, String> {
    Ok(crate::storage::local_dir()?.join(DIR))
}
/// The token, already unsealed, or `None` when there is none this user can open.
pub fn token() -> Option<Zeroizing<String>> {
    let path = folder().ok()?.join(TOKEN_FILE);
    let bytes = Zeroizing::new(vault::load(&path)?);
    let text = std::str::from_utf8(&bytes).ok()?.trim().to_string();
    (!text.is_empty()).then(|| Zeroizing::new(text))
}
pub fn has_token() -> bool {
    folder().is_ok_and(|folder| folder.join(TOKEN_FILE).is_file())
}
pub fn save_token(token: &str) -> Result<(), String> {
    vault::save(&folder()?.join(TOKEN_FILE), token.trim().as_bytes())
}
pub fn remove_token() -> Result<(), String> {
    remove_token_at(&folder()?)
}
fn remove_token_at(folder: &Path) -> Result<(), String> {
    match std::fs::remove_file(folder.join(TOKEN_FILE)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("The stored Discord token could not be removed: {error}")),
    }
}
/// Anything unreadable means the page's own defaults, which run nothing.
pub fn load_settings(folder: &Path) -> DbSettings {
    std::fs::read(folder.join(SETTINGS_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<DbSettings>(&bytes).ok())
        .unwrap_or_default()
        .sane()
}
/// Whether this PC has any of its own, rather than the defaults.
pub fn are_saved(folder: &Path) -> bool {
    folder.join(SETTINGS_FILE).is_file()
}
pub fn save_settings(folder: &Path, settings: &DbSettings) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(&settings.clone().sane()).map_err(|error| error.to_string())?;
    crate::game_saves::atomic::write(&folder.join(SETTINGS_FILE), &bytes)
}

/// Loads the list of quest IDs that have already triggered a completion notice.
fn load_notified(folder: &Path) -> Vec<String> {
    std::fs::read(folder.join(NOTIFIED_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<String>>(&bytes).ok())
        .unwrap_or_default()
}

/// Whether MYLE has already shown a completion notice for this quest ID.
pub fn was_notified(folder: &Path, quest_id: &str) -> bool {
    load_notified(folder).iter().any(|id| id == quest_id)
}

/// Records that MYLE has shown a completion notice for this quest ID so it is
/// never shown again on future app launches.
pub fn mark_notified(folder: &Path, quest_id: &str) {
    let mut ids = load_notified(folder);
    if ids.iter().any(|id| id == quest_id) {
        return;
    }
    ids.push(quest_id.to_string());
    if ids.len() > MAX_NOTIFIED_IDS {
        let excess = ids.len() - MAX_NOTIFIED_IDS;
        ids.drain(..excess);
    }
    if let Ok(bytes) = serde_json::to_vec(&ids) {
        let _ = crate::game_saves::atomic::write(&folder.join(NOTIFIED_FILE), &bytes);
    }
}
/// A pasted token: one line of printable ASCII, shaped like a Discord user
/// token. The real check is Discord's own answer, right after this.
pub fn check_token(token: &str) -> Result<String, String> {
    let token = token.trim();
    if token.len() < 40 || token.len() > 300 {
        return Err("That does not look like a Discord token. Copy it again, without any spaces or quotes.".into());
    }
    if !token.chars().all(|c| c.is_ascii_graphic()) {
        return Err("That does not look like a Discord token: it has a space, a line break, or other characters a token never has.".into());
    }
    if !token.contains('.') {
        return Err("That does not look like a Discord token. It should have dots in it.".into());
    }
    if token.starts_with("Bot ") || token.starts_with("Bearer ") {
        return Err("That is not a user token. Paste the token itself, without a \"Bot\" or \"Bearer\" in front.".into());
    }
    Ok(token.to_string())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn temp(name: &str) -> PathBuf {
        crate::test_dirs::temp_dir("discord-quests-settings").join(name)
    }
    #[test]
    fn settings_start_carefully_and_come_back_as_saved() {
        let file = temp("settings.json");
        assert_eq!(load_settings(file.parent().unwrap()), DbSettings::default(), "nothing saved yet");
        let saved = DbSettings {
            auto_pilot: true,
            rich_presence: false,
            notify_on_complete: false,
            auto_enrol: false,
            video_interval_seconds: 20,
            heartbeat_interval_seconds: 30,
        };
        save_settings(file.parent().unwrap(), &saved).unwrap();
        assert_eq!(load_settings(file.parent().unwrap()), saved);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }
    #[test]
    fn a_corrupt_settings_file_means_the_defaults_and_not_a_crash() {
        let file = temp("settings.json");
        std::fs::write(&file, "not json").unwrap();
        assert_eq!(load_settings(file.parent().unwrap()), DbSettings::default());
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }
    #[test]
    fn a_setting_from_an_older_version_is_kept_and_the_rest_default() {
        let file = temp("settings.json");
        std::fs::write(&file, r#"{"autoPilot":true}"#).unwrap();
        let settings = load_settings(file.parent().unwrap());
        assert!(settings.auto_pilot);
        assert_eq!(settings.video_interval_seconds, 10);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }
    #[test]
    fn a_pasted_token_is_checked_before_anything_is_stored() {
        let good = "MTIzNDU2Nzg5MDEyMzQ1Ng.Ga4TcD.aVeryLongSecretThatIsHereOnlyForTheTest";
        assert_eq!(check_token(&format!("  {good}  ")).unwrap(), good);
        assert!(check_token("short").is_err());
        assert!(check_token(&format!("{good} extra")).is_err());
        assert!(check_token("MTIzNDU2Nzg5MDEyMzQ1Njc4OWFiY2RlZmdoaWprbG1ub3A").is_err(), "no dots");
        assert!(check_token(&format!("Bot {good}")).is_err());
        assert!(check_token(&format!("Bearer {good}")).is_err());
    }
    #[test]
    fn the_token_is_never_on_disk_in_plain_text() {
        let folder = crate::test_dirs::temp_dir("discord-quests-token");
        let token = "MTIzNDU2Nzg5MDEyMzQ1Ng.Ga4TcD.aVeryLongSecretThatIsHereOnlyForTheTest";
        vault::save(&folder.join(TOKEN_FILE), token.as_bytes()).unwrap();
        let raw = std::fs::read(folder.join(TOKEN_FILE)).unwrap();
        assert!(!raw.windows(6).any(|window| window == b"Ga4TcD"), "the token is sealed");
        let opened = Zeroizing::new(vault::load(&folder.join(TOKEN_FILE)).unwrap());
        assert_eq!(std::str::from_utf8(&opened).unwrap(), token);
        let _ = std::fs::remove_dir_all(folder);
    }
    #[test]
    fn forgetting_a_token_reports_removal_errors() {
        let folder = crate::test_dirs::temp_dir("discord-quests-forget-token");
        let path = folder.join(TOKEN_FILE);
        assert!(remove_token_at(&folder).is_ok(), "an absent token is already forgotten");
        std::fs::create_dir(&path).unwrap();
        assert!(remove_token_at(&folder).is_err());
        std::fs::remove_dir(&path).unwrap();
        std::fs::write(&path, b"test-only sealed data").unwrap();
        assert!(remove_token_at(&folder).is_ok());
        assert!(!path.exists());
        std::fs::remove_dir(&folder).unwrap();
    }
    #[test]
    fn notified_quest_ids_are_remembered_once() {
        let folder = crate::test_dirs::temp_dir("discord-quests-notified");
        assert!(!was_notified(&folder, "q1"));
        mark_notified(&folder, "q1");
        mark_notified(&folder, "q1");
        assert!(was_notified(&folder, "q1"));
        assert!(!was_notified(&folder, "q2"));
        assert_eq!(load_notified(&folder), vec!["q1".to_string()]);
        let _ = std::fs::remove_dir_all(folder);
    }
}
