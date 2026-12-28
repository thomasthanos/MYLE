//! What was done with the vault's entries on this device, and when: shown,
//! copied, filled in, changed. Kept beside the vault, sealed with its key and
//! never synced, for three months, or not at all when the user turns it off.
//! It names entries and places (a browser's website, a program), never a
//! value.

use serde::{Deserialize, Serialize};

use crate::kinds::Field;
use crate::vault::{Beside, Entry, Vault, now};

/// How long something stays, and the most there is.
const KEEP: u64 = 90 * 24 * 60 * 60;
const MOST: usize = 1000;
/// The same again within this long is one thing done, not two.
const ONCE: u64 = 60;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum What {
    Shown,
    Copied,
    /// Into a website or a program.
    Filled,
    /// With a passkey.
    SignedIn,
    Added,
    Changed,
    Deleted,
    Restored,
    /// The whole vault, into a file.
    Exported,
    /// To someone, with a link (`share.rs`).
    Sent,
    /// Something only a newer MYLE does.
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Event {
    pub at: u64,
    pub what: What,
    /// The entry; empty for several at once.
    pub id: String,
    /// What it was called then: it may be gone since.
    pub title: String,
    /// `password`, `totp`, `notes`, a kind's own field (`card.number`), or
    /// the user's name for theirs. Empty for the entry itself.
    pub field: String,
    /// The website or program it went to.
    pub place: String,
}

impl Default for Event {
    fn default() -> Self {
        Self { at: 0, what: What::Other, id: String::new(), title: String::new(), field: String::new(), place: String::new() }
    }
}

/// Which part of the entry an edit changed: `None` for its star, its folder
/// or its tags alone, which say nothing about its secrets.
pub(crate) fn part_changed(before: &Entry, after: &Entry) -> Option<&'static str> {
    if before.password != after.password {
        return Some("password");
    }
    if before.totp != after.totp {
        return Some("totp");
    }
    let rest = |entry: &Entry| {
        let same = Entry { favorite: false, folder: String::new(), tags: Vec::new(), updated_at: 0, ..entry.clone() };
        zeroize::Zeroizing::new(serde_json::to_vec(&same).unwrap_or_default())
    };
    (*rest(before) != *rest(after)).then_some("")
}

impl Vault {
    /// Writes down that `what` was done with entry `id`. Best effort: nothing
    /// the user does fails because it could not be written.
    pub fn note(&mut self, what: What, id: &str, field: &str, place: &str) {
        let named = |fields: &[Field]| fields.iter().find(|f| f.id == field && !f.name.is_empty()).map(|f| f.name.clone());
        let Ok(Some((title, field))) = self.about(id, |entry| (entry.title.clone(), named(&entry.fields).unwrap_or_else(|| field.to_string()))) else {
            return;
        };
        self.write_down(Event { at: now(), what, id: id.to_string(), title, field, place: place.to_string() });
    }

    /// The same for what is not one entry: "12 entries", a backup's name.
    pub fn note_many(&mut self, what: What, title: String) {
        self.write_down(Event { at: now(), what, title, ..Event::default() });
    }

    pub(crate) fn write_down(&mut self, event: Event) {
        if !self.prefs().keep_activity {
            return;
        }
        let Ok(mut events) = self.activity() else { return };
        // The latest first. What fills a page's two fields, or is asked for again by a slow browser, is one line.
        let same = |old: &Event| old.what == event.what && old.id == event.id && old.field == event.field && old.place == event.place && old.title == event.title;
        events.retain(|old| !(same(old) && event.at.saturating_sub(old.at) < ONCE));
        events.insert(0, event);
        events.truncate(MOST);
        if let Ok(plain) = serde_json::to_vec(&events) {
            let _ = self.write_beside(Beside::Activity, &plain);
        }
    }

    /// What was done lately, the latest first.
    pub fn activity(&self) -> Result<Vec<Event>, String> {
        let since = now().saturating_sub(KEEP);
        let events: Vec<Event> = self.read_beside(Beside::Activity)?.and_then(|plain| serde_json::from_slice(&plain).ok()).unwrap_or_default();
        Ok(events.into_iter().filter(|event| event.at >= since).collect())
    }

    pub fn forget_activity(&self) {
        self.forget_beside(Beside::Activity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::KdfParams;
    use crate::vault::EntryInput;

    fn input(json: serde_json::Value) -> EntryInput {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn what_is_done_is_written_down_sealed_and_never_with_a_value() {
        let dir = std::env::temp_dir().join(format!("myle-activity-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut vault = Vault::open(dir.join("passwords.vault")).unwrap();
        vault.create("correct horse battery", KdfParams::cheap_for_tests()).unwrap();
        let entry = serde_json::json!({ "title": "Mail", "username": "me", "password": "s3cret-one", "fields": [{ "id": "", "name": "PIN", "value": "9182", "hidden": true }] });
        let id = vault.save(&input(entry.clone())).unwrap();
        let pin = vault.summary(&id).unwrap().unwrap().fields[0].id.clone();
        vault.note(What::Copied, &id, "password", "");
        vault.note(What::Copied, &id, "password", "");
        vault.note(What::Shown, &id, &pin, "");
        vault.note(What::Filled, &id, "password", "mail.example");
        vault.note(What::Shown, "no such entry", "password", "");
        let with = |more: serde_json::Value| {
            let mut entry = entry.clone();
            entry.as_object_mut().unwrap().remove("fields");
            entry["id"] = id.clone().into();
            entry.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            input(entry)
        };
        vault.save(&with(serde_json::json!({ "favorite": true, "folder": "Work", "tags": ["a"] }))).unwrap();
        vault.save(&with(serde_json::json!({ "password": "s3cret-two" }))).unwrap();
        vault.delete(&id).unwrap();
        vault.restore_deleted(std::slice::from_ref(&id)).unwrap();
        let seen: Vec<_> = vault.activity().unwrap().into_iter().map(|e| (e.what, e.title, e.field, e.place)).collect();
        let line = |what, field: &str, place: &str| (what, "Mail".to_string(), field.to_string(), place.to_string());
        assert_eq!(seen, [
            line(What::Restored, "", ""), line(What::Deleted, "", ""), line(What::Changed, "password", ""),
            line(What::Filled, "password", "mail.example"), line(What::Shown, "PIN", ""), line(What::Copied, "password", ""), line(What::Added, "", ""),
        ], "once each, and nothing for a star or a folder");
        let on_disk = std::fs::read_to_string(dir.join("passwords-activity.bin")).unwrap();
        assert!(!on_disk.contains("Mail") && !on_disk.contains("mail.example"));
        let readable = serde_json::to_string(&vault.activity().unwrap()).unwrap();
        assert!(!readable.contains("s3cret") && !readable.contains("9182"));
        vault.lock();
        assert!(vault.activity().is_err());
        vault.unlock("correct horse battery").unwrap();
        assert_eq!(vault.activity().unwrap().len(), 7);
        // Turned off: what there is goes, and nothing more is kept.
        let prefs = crate::vault::Prefs { keep_activity: false, ..vault.prefs() };
        vault.set_prefs(prefs).unwrap();
        vault.forget_activity();
        vault.note(What::Copied, &id, "password", "");
        assert!(vault.activity().unwrap().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn it_is_kept_for_three_months_and_a_newer_line_does_not_lose_the_rest() {
        let dir = std::env::temp_dir().join(format!("myle-activity-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut vault = Vault::open(dir.join("passwords.vault")).unwrap();
        vault.create("correct horse battery", KdfParams::cheap_for_tests()).unwrap();
        let kept = serde_json::json!([
            { "at": now(), "what": "teleported", "title": "Later" },
            { "at": now() - KEEP + 100, "what": "copied", "title": "Old" },
            { "at": now() - KEEP - 100, "what": "copied", "title": "Too old" },
        ]);
        vault.write_beside(Beside::Activity, kept.to_string().as_bytes()).unwrap();
        let titles: Vec<_> = vault.activity().unwrap().into_iter().map(|e| (e.what, e.title)).collect();
        assert_eq!(titles, [(What::Other, "Later".to_string()), (What::Copied, "Old".to_string())]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
