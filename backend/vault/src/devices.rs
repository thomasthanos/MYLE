//! The devices that have this vault, and taking it off one of them.
//!
//! Each writes a row of its own in the account (`password_devices`): what it
//! is called and when it was last here, sealed with the vault key, so the
//! account sees only that there is a device. Removing one leaves a note in
//! its row, sealed too: only someone with the vault key can write it, so
//! neither the account nor anyone who reaches it can wipe a vault. The device
//! reads the note the next time it syncs, or when it is next opened if it was
//! locked then, and deletes its copy. One that never comes online again keeps
//! what it has: that is the limit of it, and the page says so.

use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::account::Cloud;
use crate::cell::VaultCell;
use crate::crypto::{self, Key};
use crate::vault::{Vault, now};

/// How often a device says it is still here.
const SAY_EVERY: u64 = 6 * 60 * 60;
/// A removed device that never came back leaves the list after this long.
const FORGET_AFTER: u64 = 180 * 24 * 60 * 60;

/// What this device says of itself.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct About {
    pub name: String,
    /// `Windows`, `Android`, `iPhone`.
    pub system: String,
    /// MYLE's version there.
    pub version: String,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
struct Body {
    #[serde(flatten)]
    about: About,
    seen: u64,
}

#[derive(Deserialize, Serialize)]
struct Removal {
    at: u64,
}

#[derive(Deserialize)]
struct Row {
    device_id: String,
    #[serde(default)]
    sealed: String,
    #[serde(default)]
    removed: Option<String>,
}

/// A device, as the page lists it.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    #[serde(flatten)]
    pub about: About,
    pub seen: u64,
    /// The one the user is looking at.
    pub this: bool,
    /// Since when it is to delete its copy; it has not done so yet.
    pub removed_at: Option<u64>,
}

fn row_aad(vault: &str, device: &str) -> String {
    format!("myle-device|{vault}|{device}")
}
fn removal_aad(vault: &str, device: &str) -> String {
    format!("myle-device-removed|{vault}|{device}")
}

/// When the device was removed, if `note` was written with the vault key for
/// this very device.
pub(crate) fn read_removal(key: &Key, vault: &str, device: &str, note: &str) -> Option<u64> {
    let plain = crypto::open(key, &removal_aad(vault, device), note).ok()?;
    serde_json::from_slice::<Removal>(&plain).ok().map(|removal| removal.at)
}

fn write_removal(key: &Key, vault: &str, device: &str) -> Result<String, String> {
    let plain = serde_json::to_vec(&Removal { at: now() }).map_err(|e| e.to_string())?;
    crypto::seal(key, &removal_aad(vault, device), &plain)
}

/// What the page is told when the account cannot say.
fn explain(status: StatusCode, body: &str) -> String {
    if status == StatusCode::NOT_FOUND || body.contains("PGRST205") || body.contains("does not exist") {
        "The list of devices is not set up in the account's database yet.".into()
    } else if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        "The account refused the request. Sign in again.".into()
    } else {
        format!("The account could not answer ({status}).")
    }
}

async fn send(request: reqwest::RequestBuilder) -> Result<String, String> {
    let response = request.send().await.map_err(|e| e.without_url().to_string())?;
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    if status.is_success() { Ok(body) } else { Err(explain(status, &body)) }
}

fn rows_url(cloud: &Cloud, vault: &str, device: Option<&str>, select: Option<&str>) -> Result<reqwest::Url, String> {
    let mut query = vec![("user_id", format!("eq.{}", cloud.user_id)), ("vault_id", format!("eq.{vault}"))];
    query.extend(device.map(|id| ("device_id", format!("eq.{id}"))));
    query.extend(select.map(|columns| ("select", columns.to_string())));
    cloud.url("password_devices", &query)
}

/// After a sync: says this device is here (now and then, while its vault is
/// open), and learns whether it was removed. `true`: it was, and its copy is
/// to go (`gone` tells the account, and the app then deletes it).
pub async fn check_in(cloud: &Cloud, cell: &VaultCell, about: &About) -> Result<bool, String> {
    let (vault, device) = cell.with_quiet(Vault::device)?;
    let request = cloud.request(Method::GET, rows_url(cloud, &vault, Some(&device), Some("device_id,removed"))?);
    let rows: Vec<Row> = serde_json::from_str(&send(request).await?).map_err(|e| e.to_string())?;
    let known = !rows.is_empty();
    if let Some(note) = rows.into_iter().find_map(|row| row.removed) {
        return cell.with_quiet(|vault| vault.take_removal(note));
    }
    let said = cell.with_quiet(|vault| Ok(if known { vault.said_here_at() } else { 0 }))?;
    if now().saturating_sub(said) < SAY_EVERY {
        return Ok(false);
    }
    let body = serde_json::to_vec(&Body { about: about.clone(), seen: now() }).map_err(|e| e.to_string())?;
    let sealed = cell.with_quiet(|open| crypto::seal(&open.key_copy()?, &row_aad(&vault, &device), &body));
    // Locked: it says so another time.
    let Ok(sealed) = sealed else { return Ok(false) };
    let row = json!({ "user_id": cloud.user_id, "vault_id": vault, "device_id": device, "sealed": sealed });
    let url = cloud.url("password_devices", &[("on_conflict", "user_id,device_id".into())])?;
    // Only these columns: a removal written meanwhile stays.
    send(cloud.request(Method::POST, url).header("Prefer", "resolution=merge-duplicates,return=minimal").json(&row)).await?;
    cell.with_quiet(Vault::said_here)?;
    Ok(false)
}

/// Every device with this vault, this one first, then the ones seen last.
pub async fn list(cloud: &Cloud, cell: &VaultCell) -> Result<Vec<Device>, String> {
    let (vault, this) = cell.with_quiet(Vault::device)?;
    let request = cloud.request(Method::GET, rows_url(cloud, &vault, None, Some("device_id,sealed,removed"))?);
    let rows: Vec<Row> = serde_json::from_str(&send(request).await?).map_err(|e| e.to_string())?;
    let key = cell.with_quiet(Vault::key_copy)?;
    let mut devices = read_rows(&key, &vault, &this, rows);
    let (stale, kept): (Vec<_>, Vec<_>) = devices.drain(..).partition(|d| d.removed_at.is_some_and(|at| now().saturating_sub(at) > FORGET_AFTER));
    for device in stale {
        // Best effort: it is only left out of the list.
        let _ = send(cloud.request(Method::DELETE, rows_url(cloud, &vault, Some(&device.id), None)?)).await;
    }
    Ok(kept)
}

/// A row that does not open was not written by a device of this vault.
fn read_rows(key: &Key, vault: &str, this: &str, rows: Vec<Row>) -> Vec<Device> {
    let mut devices: Vec<Device> = rows
        .into_iter()
        .filter_map(|row| {
            let plain = crypto::open(key, &row_aad(vault, &row.device_id), &row.sealed).ok()?;
            let body: Body = serde_json::from_slice(&plain).ok()?;
            let removed_at = row.removed.and_then(|note| read_removal(key, vault, &row.device_id, &note));
            Some(Device { this: row.device_id == this, id: row.device_id, about: body.about, seen: body.seen, removed_at })
        })
        .collect();
    devices.sort_by_key(|d| (!d.this, std::cmp::Reverse(d.seen)));
    devices
}

/// Has the device delete its copy of the vault, once it is next here.
pub async fn remove(cloud: &Cloud, cell: &VaultCell, device: &str) -> Result<(), String> {
    let (vault, this) = cell.with_quiet(Vault::device)?;
    if device == this {
        return Err("This is the device you are using. Sign out here instead.".into());
    }
    let note = cell.with_quiet(|open| write_removal(&open.key_copy()?, &vault, device))?;
    let request = cloud.request(Method::PATCH, rows_url(cloud, &vault, Some(device), None)?);
    let answer = send(request.header("Prefer", "return=representation").json(&json!({ "removed": note }))).await?;
    if answer.trim() == "[]" { Err("That device is no longer in the list.".into()) } else { Ok(()) }
}

/// This device's copy is going: its row goes first, which tells the others.
pub async fn gone(cloud: &Cloud, vault: &str, device: &str) {
    if let Ok(url) = rows_url(cloud, vault, Some(device), None) {
        let _ = send(cloud.request(Method::DELETE, url)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::KdfParams;
    use crate::vault::REMOVED;

    #[test]
    fn a_device_is_listed_only_when_the_vaults_key_wrote_its_row() {
        let (key, other) = (Key::random(), Key::random());
        let row = |key: &Key, id: &str, name: &str, seen: u64, removed: Option<String>| Row {
            device_id: id.into(),
            sealed: crypto::seal(key, &row_aad("v", id), &serde_json::to_vec(&Body { about: About { name: name.into(), ..About::default() }, seen }).unwrap()).unwrap(),
            removed,
        };
        let mut moved = row(&key, "d", "Moved", 9, None);
        moved.device_id = "e".into();
        let rows = vec![
            row(&key, "a", "Laptop", 5, Some(write_removal(&key, "v", "a").unwrap())),
            row(&key, "b", "This", 1, None),
            row(&key, "c", "Phone", 7, Some(write_removal(&other, "v", "c").unwrap())),
            row(&other, "x", "Slipped in", 9, None),
            moved,
        ];
        let listed = read_rows(&key, "v", "b", rows);
        let names: Vec<_> = listed.iter().map(|d| (d.about.name.as_str(), d.this, d.removed_at.is_some())).collect();
        assert_eq!(names, [("This", true, false), ("Phone", false, false), ("Laptop", false, true)]);
    }

    #[test]
    fn only_the_vaults_key_takes_a_vault_off_a_device_and_a_locked_one_learns_when_opened() {
        let path = std::env::temp_dir().join(format!("myle-devices-{}.vault", uuid::Uuid::new_v4()));
        let mut vault = Vault::open(path.clone()).unwrap();
        vault.create("correct horse battery", KdfParams::cheap_for_tests()).unwrap();
        let (id, device) = vault.device().unwrap();
        assert_eq!(vault.device().unwrap().1, device, "it keeps its name");
        let key = vault.key_copy().unwrap();
        // The account's own idea of a removal, and one meant for another device, do nothing: open or locked.
        for note in [write_removal(&Key::random(), &id, &device).unwrap(), write_removal(&key, &id, "another").unwrap(), "nonsense".into()] {
            assert!(!vault.take_removal(note.clone()).unwrap());
            vault.lock();
            assert!(!vault.take_removal(note).unwrap());
            vault.unlock("correct horse battery").unwrap();
        }
        let note = write_removal(&key, &id, &device).unwrap();
        assert!(vault.take_removal(note.clone()).unwrap(), "open: at once");
        vault.lock();
        assert!(!vault.take_removal(note).unwrap(), "locked: it cannot tell yet");
        drop(vault);
        // Even after MYLE was closed, and whichever way it is opened.
        let mut vault = Vault::open(path.clone()).unwrap();
        assert_eq!(vault.unlock("correct horse battery").unwrap_err(), REMOVED);
        assert_eq!(vault.unlock_with_key(key).unwrap_err(), REMOVED);
        assert!(vault.summaries().is_err());
        assert_eq!(vault.unlock("wrong one entirely").unwrap_err(), "Wrong master password.");
        std::fs::remove_file(path).unwrap();
    }
}
