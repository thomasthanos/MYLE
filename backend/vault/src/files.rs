//! Files on an entry: a passport's photo, a recovery sheet, a certificate.
//!
//! Each has a key of its own, kept inside the entry, which is itself sealed
//! and synced as always; so who may open the entry may open its files, and
//! nobody else. The files themselves are too large for the entry: encrypted,
//! they lie in a folder beside the vault and, when the user is signed in, in
//! a private place of the account (`docs/supabase/password-files.sql`). A
//! device has the files that were put in there or opened there; any other is
//! fetched the first time it is wanted.
//!
//! A file goes when nothing in the vault speaks of it any more. Taken off by
//! the user, that is at once; with a deleted entry, only once the entry can no
//! longer be brought back on any device (`GRACE`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use crate::account::Cloud;
use crate::activity::What;
use crate::cell::VaultCell;
use crate::crypto::{self, Key};
use crate::store;
use crate::vault::{Beside, Entry, Vault, home_of, now, shared_id};

/// The largest file, and the most on one entry.
pub const LARGEST: usize = 10 * 1024 * 1024;
const MOST: usize = 20;
/// The most a backup takes along.
const BACKUP_MOST: usize = 300 * 1024 * 1024;
/// The account's places for them: the user's own, and the shared vaults'.
const BUCKET: &str = "password-files";
const SHARED: &str = "password-space-files";
/// Longer than a deleted entry can be brought back.
const GRACE: u64 = 31 * 24 * 60 * 60;

/// A file, as its entry keeps it.
#[derive(Clone, Debug, Default, Deserialize, Serialize, Zeroize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Attached {
    pub id: String,
    pub name: String,
    pub size: u64,
    key: String,
    pub added_at: u64,
}

/// The same as the page lists it.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub added_at: u64,
}

impl From<&Attached> for FileInfo {
    fn from(file: &Attached) -> Self {
        Self { id: file.id.clone(), name: file.name.clone(), size: file.size, added_at: file.added_at }
    }
}

/// Where a file is, for the page: one that is only here is lost with this
/// device.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    pub id: String,
    pub here: bool,
    pub in_account: bool,
}

/// A picture to show in the page.
#[derive(Serialize)]
pub struct Picture {
    pub name: String,
    /// A `data:` address.
    pub source: String,
}

/// The pictures a page shows safely, by their first bytes: never by a name,
/// and none that can hold a script.
fn picture_type(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

pub fn picture(name: String, bytes: &[u8]) -> Result<Picture, String> {
    let kind = picture_type(bytes).ok_or("Only pictures can be shown here. Save the file to open it.")?;
    Ok(Picture { name, source: format!("data:{kind};base64,{}", B64.encode(bytes)) })
}

/// What this device knows of the vault's files, sealed beside it.
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Shelf {
    /// Whose account `sent` is about.
    account: String,
    /// In the account already.
    sent: BTreeSet<String>,
    /// Seen in the vault at some time.
    known: BTreeSet<String>,
    /// Nothing speaks of these any more, since when.
    missing: BTreeMap<String, u64>,
    /// To be deleted in the account.
    gone: BTreeSet<String>,
}

/// The folder the encrypted files lie in, next to the vault.
pub(crate) fn folder(vault: &Path) -> PathBuf {
    let stem = vault.file_stem().unwrap_or_default().to_string_lossy();
    vault.with_file_name(format!("{stem}-files"))
}

fn aad(id: &str) -> String {
    format!("myle-file|{}", home_of(id).1)
}

/// Names a file by what it is called alone: never a path, nor one Windows
/// would not take.
fn clean_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let name: String = last.chars().map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).take(150).collect();
    let name = name.trim().trim_end_matches('.').to_string();
    if name.is_empty() { "File".into() } else { name }
}

/// A file's id is ours: anything else is never put in a path or an address.
/// One of a shared vault's has the vault's id before it, as its entries do.
fn proper(id: &str) -> bool {
    let own = |id: &str| uuid::Uuid::parse_str(id).is_ok() && id.len() == 36;
    let (space, file) = home_of(id);
    space.is_none_or(own) && own(file)
}

/// What a file is called here: in a shared vault, also by which.
pub(crate) fn placed(space: Option<&str>, file: &str) -> String {
    space.map_or_else(|| file.to_string(), |space| shared_id(space, file))
}

/// The same for a file of `entry`'s.
fn of_entry(entry: &str, file: &str) -> String {
    placed(home_of(entry).0, file)
}

impl Vault {
    fn shelf(&self) -> Result<Shelf, String> {
        Ok(self.read_beside(Beside::Files)?.and_then(|plain| serde_json::from_slice(&plain).ok()).unwrap_or_default())
    }

    fn keep_shelf(&self, shelf: &Shelf) -> Result<(), String> {
        self.write_beside(Beside::Files, &serde_json::to_vec(shelf).map_err(|e| e.to_string())?)
    }

    fn file_path(&self, id: &str) -> PathBuf {
        folder(self.path()).join(format!("{}.bin", id.replace(':', "_")))
    }

    fn write_file(&self, id: &str, sealed: &[u8]) -> Result<(), String> {
        let path = self.file_path(id);
        std::fs::create_dir_all(folder(self.path())).map_err(|e| e.to_string())?;
        store::replace(&path, sealed)
    }

    /// Puts a file on an entry.
    pub fn file_add(&mut self, entry: &str, name: &str, bytes: &[u8]) -> Result<FileInfo, String> {
        if bytes.is_empty() {
            return Err("That file is empty.".into());
        }
        if bytes.len() > LARGEST {
            return Err("A file can be up to 10 MB.".into());
        }
        self.may_change(entry)?;
        let mut changed = self.entry_copy(entry)?;
        if changed.files.len() >= MOST {
            return Err(format!("An entry has at most {MOST} files."));
        }
        let key = Key::random();
        let file = Attached { id: uuid::Uuid::new_v4().to_string(), name: clean_name(name), size: bytes.len() as u64, key: key.to_text().to_string(), added_at: now() };
        // The file first: an entry never speaks of one that is not there.
        self.write_file(&of_entry(entry, &file.id), &crypto::seal_bytes(&key, &aad(&file.id), bytes)?)?;
        let info = FileInfo::from(&file);
        changed.files.push(file);
        self.put_changed(entry, changed)?;
        self.note(What::Changed, entry, "files", "");
        Ok(info)
    }

    /// The same for a file as the page read it, as base64.
    pub fn file_add_text(&mut self, entry: &str, name: &str, data: &str) -> Result<FileInfo, String> {
        let bytes = Zeroizing::new(B64.decode(data).map_err(|_| "That file could not be read.".to_string())?);
        self.file_add(entry, name, &bytes)
    }

    /// Takes a file off its entry, for good.
    pub fn file_remove(&mut self, entry: &str, file: &str) -> Result<(), String> {
        let mut changed = self.entry_copy(entry)?;
        let before = changed.files.len();
        changed.files.retain(|had| had.id != file);
        if changed.files.len() == before {
            return Err("That file is no longer there.".into());
        }
        self.put_changed(entry, changed)?;
        self.files_forget(&[of_entry(entry, file)])?;
        self.note(What::Changed, entry, "files", "");
        Ok(())
    }

    /// These are gone for good: here now, and in the account with the next
    /// sync. One the vault still speaks of somewhere stays.
    pub(crate) fn files_forget(&mut self, ids: &[String]) -> Result<(), String> {
        let spoken = self.files_spoken()?;
        let mut shelf = self.shelf()?;
        for id in ids.iter().filter(|id| !spoken.contains(*id) && proper(id)) {
            let _ = std::fs::remove_file(self.file_path(id));
            shelf.known.remove(id);
            shelf.missing.remove(id);
            shelf.gone.insert(id.clone());
        }
        self.keep_shelf(&shelf)
    }

    /// Every file the vault speaks of, deleted entries that can come back
    /// among them.
    fn files_spoken(&mut self) -> Result<BTreeSet<String>, String> {
        let mut spoken: BTreeSet<String> = self.each()?.flat_map(|(id, entry)| entry.files.iter().map(move |file| of_entry(id, &file.id))).collect();
        spoken.extend(self.trashed_files()?);
        Ok(spoken.into_iter().filter(|id| proper(id)).collect())
    }

    /// Brings the shelf in line with the vault: what nothing has spoken of
    /// for as long as an entry can come back is over.
    fn files_settle(&mut self, account: Option<&str>, at: u64) -> Result<Shelf, String> {
        let spoken = self.files_spoken()?;
        let mut shelf = self.shelf()?;
        if let Some(account) = account.filter(|account| *account != shelf.account) {
            shelf.account = account.to_string();
            shelf.sent.clear();
            shelf.gone.clear();
        }
        shelf.known.extend(spoken.iter().cloned());
        shelf.missing.retain(|id, _| !spoken.contains(id));
        shelf.gone.retain(|id| !spoken.contains(id));
        for id in shelf.known.difference(&spoken) {
            shelf.missing.entry(id.clone()).or_insert(at);
        }
        let over: Vec<String> = shelf.missing.iter().filter(|(_, since)| at.saturating_sub(**since) > GRACE).map(|(id, _)| id.clone()).collect();
        for id in over {
            let _ = std::fs::remove_file(self.file_path(&id));
            shelf.known.remove(&id);
            shelf.missing.remove(&id);
            shelf.gone.insert(id);
        }
        self.keep_shelf(&shelf)?;
        Ok(shelf)
    }

    /// What a file is called and its key, for giving it out: a guarded entry
    /// asks first.
    fn file_of(&mut self, entry: &str, file: &str) -> Result<(String, Key), String> {
        let found = self.entry_for_secret(entry)?.files.iter().find(|had| had.id == file && proper(file)).ok_or("That file is no longer there.")?;
        // Cleaned again: an entry can come from a backup somebody else made.
        Ok((clean_name(&found.name), Key::from_text(&found.key)?))
    }

    /// The encrypted file as it lies here, if it does.
    fn file_sealed(&self, id: &str) -> Option<Vec<u8>> {
        proper(id).then(|| std::fs::read(self.file_path(id)).ok())?
    }

    pub fn file_places(&mut self, entry: &str) -> Result<Vec<Place>, String> {
        let shelf = self.shelf()?;
        let files = self.entry_copy(entry)?.files;
        let named = |file: &Attached| of_entry(entry, &file.id);
        Ok(files.iter().map(|file| Place { id: file.id.clone(), here: self.file_path(&named(file)).exists(), in_account: shelf.sent.contains(&named(file)) }).collect())
    }

    /// The encrypted files of these entries that are here, for a backup, and
    /// how many are not.
    pub fn files_for_backup(&mut self) -> Result<(BTreeMap<String, String>, usize), String> {
        // As the entries: only the user's own go in a backup.
        let ids: Vec<String> = self.each()?.filter(|(id, _)| home_of(id).0.is_none()).flat_map(|(_, entry)| entry.files.iter()).map(|file| file.id.clone()).collect();
        let mut here = BTreeMap::new();
        let mut room = BACKUP_MOST;
        for id in &ids {
            if let Some(sealed) = self.file_sealed(id) {
                room = room.checked_sub(sealed.len()).ok_or("Your files are too large for one backup: save it without them, and the files by themselves.")?;
                here.insert(id.clone(), B64.encode(sealed));
            }
        }
        let missing = ids.len() - here.len();
        Ok((here, missing))
    }

    /// Files that came with a backup, for the entries that speak of them.
    pub fn files_from_backup(&mut self, files: &BTreeMap<String, String>) -> Result<usize, String> {
        let spoken = self.files_spoken()?;
        let mut shelf = self.shelf()?;
        let mut added = 0;
        for (id, sealed) in files.iter().filter(|(id, _)| spoken.contains(*id)) {
            if self.file_path(id).exists() {
                continue;
            }
            let Ok(sealed) = B64.decode(sealed) else { continue };
            self.write_file(id, &sealed)?;
            // It may have been deleted in the account since the backup: sent again.
            shelf.sent.remove(id);
            added += 1;
        }
        self.keep_shelf(&shelf)?;
        Ok(added)
    }
}

impl Vault {
    /// Whether the user may change this entry: `Err` says why not.
    pub fn may_change(&mut self, id: &str) -> Result<(), String> {
        match home_of(id).0 {
            Some(space) => self.unlocked()?.space(space)?.may_write(),
            None => Ok(()),
        }
    }

    /// Puts entries in another vault: a shared one, or the user's own for
    /// `None`. Each gets a new id there, and its files new keys, so nobody who
    /// had it where it was has anything of it where it is. `copy`: it stays
    /// where it was as well. A guarded one has to be confirmed first.
    /// `Err` before anything is moved, if one of them cannot be.
    fn move_here(&mut self, ids: &[String], to: Option<&str>, copy: bool) -> Result<usize, String> {
        if let Some(space) = to {
            self.unlocked()?.space(space)?.may_write()?;
        }
        let mut moving = Vec::new();
        for id in ids.iter().filter(|id| home_of(id).0 != to) {
            if !copy {
                self.may_change(id)?;
            }
            let entry = Zeroizing::new(self.entry_for_secret(id)?.clone());
            let mut files = Vec::new();
            let gone = home_of(id).0.is_some_and(|space| self.space_is_gone(space));
            for file in &entry.files {
                let sealed = match self.file_sealed(&of_entry(id, &file.id)) {
                    Some(sealed) => sealed,
                    // Lost with the shared vault it was in.
                    None if gone => continue,
                    None => return Err(AWAY.into()),
                };
                let plain = opened(&Key::from_text(&file.key)?, &file.id, &sealed)?;
                files.push((file.name.clone(), file.added_at, plain));
            }
            moving.push((id, entry, files));
        }
        let count = moving.len();
        for (id, entry, files) in moving {
            let new = placed(to, &uuid::Uuid::new_v4().to_string());
            let mut entry = Entry { files: Vec::new(), ..(*entry).clone() };
            for (name, added_at, plain) in files {
                let key = Key::random();
                let file = Attached { id: uuid::Uuid::new_v4().to_string(), name, size: plain.len() as u64, key: key.to_text().to_string(), added_at };
                self.write_file(&of_entry(&new, &file.id), &crypto::seal_bytes(&key, &aad(&file.id), &plain)?)?;
                entry.files.push(file);
            }
            let favorite = self.summary(id)?.is_some_and(|summary| summary.favorite);
            entry.favorite = favorite && to.is_none();
            self.put_changed(&new, entry)?;
            if to.is_some() && favorite {
                self.set_shared_favorite(&new, true)?;
            }
            // There before it is gone from here.
            if !copy {
                self.delete(id)?;
            }
        }
        Ok(count)
    }
}

/// A file of an entry that is to move is not on this device.
const AWAY: &str = "One of its files is not on this device. Open the file first, so it comes from your account.";

/// `Vault::move_here`, after fetching the files that are not on this device.
pub async fn move_entries(cloud: Option<&Cloud>, cell: &VaultCell, ids: &[String], to: Option<&str>, copy: bool) -> Result<usize, String> {
    let away = cell.with(|vault| {
        let mut away = Vec::new();
        for id in ids {
            let files: Vec<(String, Zeroizing<String>)> = vault.entry_for_secret(id)?.files.iter().map(|file| (of_entry(id, &file.id), Zeroizing::new(file.key.clone()))).collect();
            away.extend(files.into_iter().filter(|(file, _)| proper(file) && !vault.file_path(file).exists()));
        }
        Ok(away)
    })?;
    for (file, key) in away {
        let gone = cell.with(|vault| Ok(home_of(&file).0.is_some_and(|space| vault.space_is_gone(space))))?;
        let got = match cloud {
            Some(cloud) => fetch(cloud, cell, &file, &Key::from_text(&key)?).await.map(drop),
            None => Err(AWAY.into()),
        };
        if !gone {
            got?;
        }
    }
    cell.with(|vault| vault.move_here(ids, to, copy))
}

/// What the page is told when the account cannot.
fn explain(status: StatusCode, body: &str) -> String {
    if body.contains("Bucket not found") || body.contains("bucket_not_found") {
        "Files are not set up in your account yet: this one is only on the device it was added on.".into()
    } else if status == StatusCode::NOT_FOUND || body.contains("not_found") || body.contains("NoSuchKey") {
        "The file is not in your account yet. Open MYLE where you added it, so it can send it.".into()
    } else if status == StatusCode::PAYLOAD_TOO_LARGE || body.contains("EntityTooLarge") {
        "Your account has no room for this file.".into()
    } else if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN || body.contains("row-level security") {
        "Your account refused the file: it holds up to 100. Remove some you no longer need.".into()
    } else {
        format!("The account could not answer ({status}).")
    }
}

/// The most the account may answer with: a file, and what encrypting adds.
const ANSWER_MOST: usize = LARGEST + 1024;

/// `Ok(None)`: the account says it already is as asked (there, or gone).
async fn ask(request: reqwest::RequestBuilder, already: impl Fn(StatusCode, &str) -> bool) -> Result<Option<Vec<u8>>, String> {
    let mut response = request.timeout(std::time::Duration::from_secs(120)).send().await.map_err(|e| e.without_url().to_string())?;
    let status = response.status();
    let mut body = Vec::new();
    while let Some(part) = response.chunk().await.map_err(|e| e.without_url().to_string())? {
        if body.len() + part.len() > ANSWER_MOST {
            return Err("The account answered with something that is not one of your files.".into());
        }
        body.extend_from_slice(&part);
    }
    if status.is_success() {
        return Ok(Some(body));
    }
    let text = String::from_utf8_lossy(&body);
    if already(status, &text) { Ok(None) } else { Err(explain(status, &text)) }
}

fn address(cloud: &Cloud, id: &str) -> Result<reqwest::Url, String> {
    match home_of(id) {
        (None, file) => cloud.storage_url(&format!("object/{BUCKET}/{}/{file}", cloud.user_id)),
        (Some(space), file) => cloud.storage_url(&format!("object/{SHARED}/{space}/{file}")),
    }
}

/// After a sync: sends the files that are only here, and deletes in the
/// account what is over. `Err`: some could not go; they wait for the next.
pub async fn sync(cloud: &Cloud, cell: &VaultCell) -> Result<(), String> {
    // Locked: another time.
    let Ok(shelf) = cell.with_quiet(|vault| vault.files_settle(Some(&cloud.user_id), now())) else { return Ok(()) };
    let mut failed = None;
    // In a shared vault, only what the user may change there; the rest is for the others to do.
    let ours = |id: &&String| home_of(id).0.is_none_or(|space| cell.with_quiet(|vault| Ok(vault.space_writes(space))).unwrap_or(false));
    for id in shelf.gone.iter().filter(ours) {
        let over = |status: StatusCode, body: &str| status == StatusCode::NOT_FOUND || body.contains("not_found") || body.contains("Bucket not found");
        match ask(cloud.request(Method::DELETE, address(cloud, id)?), over).await {
            Ok(_) => note(cell, |shelf| {
                shelf.gone.remove(id);
                shelf.sent.remove(id);
            })?,
            Err(error) => failed = Some(error),
        }
    }
    for id in shelf.known.iter().filter(|id| !shelf.sent.contains(*id) && !shelf.missing.contains_key(*id)).filter(ours) {
        let Some(sealed) = cell.with_quiet(|vault| Ok(vault.file_sealed(id)))? else { continue };
        let there = |status: StatusCode, body: &str| status == StatusCode::CONFLICT || body.contains("Duplicate") || body.contains("already exists");
        let request = cloud.request(Method::POST, address(cloud, id)?).header("Content-Type", "application/octet-stream").body(sealed);
        match ask(request, there).await {
            Ok(_) => note(cell, |shelf| {
                shelf.sent.insert(id.clone());
            })?,
            Err(error) => {
                failed = Some(error);
                // Nowhere to put them, or no connection: the rest would fare no better.
                break;
            }
        }
    }
    failed.map_or(Ok(()), Err)
}

/// A shared vault the user ends: its files go from the account. Best effort.
pub(crate) async fn erase_shared(cloud: &Cloud, cell: &VaultCell, space: &str) {
    let Ok(shelf) = cell.with_quiet(|vault| vault.files_settle(Some(&cloud.user_id), now())) else { return };
    for id in shelf.sent.iter().chain(&shelf.known).filter(|id| home_of(id).0 == Some(space)).collect::<BTreeSet<_>>() {
        if let Ok(url) = address(cloud, id) {
            let _ = ask(cloud.request(Method::DELETE, url), |_, _| true).await;
        }
    }
}

/// Writes one more thing down, on the shelf as it is by now. A vault that
/// locked meanwhile learns it with the next sync.
fn note(cell: &VaultCell, change: impl FnOnce(&mut Shelf)) -> Result<(), String> {
    let _ = cell.with_quiet(|vault| {
        let mut shelf = vault.shelf()?;
        change(&mut shelf);
        vault.keep_shelf(&shelf)
    });
    Ok(())
}

/// A file's name and what is in it. One that is not on this device is
/// fetched from the account, and stays.
pub async fn read(cloud: Option<&Cloud>, cell: &VaultCell, entry: &str, file: &str) -> Result<(String, Zeroizing<Vec<u8>>), String> {
    let (name, key) = cell.with(|vault| vault.file_of(entry, file))?;
    let file = &of_entry(entry, file);
    let here = cell.with_quiet(|vault| Ok(vault.file_sealed(file)))?;
    let plain = match (here.as_deref().map(|sealed| opened(&key, file, sealed)), cloud) {
        (Some(Ok(plain)), _) => plain,
        // Not here, or damaged here: the account's, when there is one.
        (_, Some(cloud)) => fetch(cloud, cell, file, &key).await?,
        (Some(Err(damaged)), None) => return Err(damaged),
        (None, None) => return Err("This file is not on this device. Sign in to get it from your account.".into()),
    };
    cell.with_quiet(|vault| {
        vault.note(What::Shown, entry, "files", "");
        Ok(())
    })?;
    Ok((name, plain))
}

fn opened(key: &Key, id: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
    crypto::open_bytes(key, &aad(id), sealed).map_err(|_| "The file is damaged, or not the one your vault speaks of.".to_string())
}

/// Gets a file from the account. It is kept here only once it has opened: a
/// damaged one would be in the way of the good one for ever.
async fn fetch(cloud: &Cloud, cell: &VaultCell, id: &str, key: &Key) -> Result<Zeroizing<Vec<u8>>, String> {
    let sealed = ask(cloud.request(Method::GET, address(cloud, id)?), |_, _| false).await?.unwrap_or_default();
    let plain = opened(key, id, &sealed)?;
    cell.with_quiet(|vault| {
        vault.write_file(id, &sealed)?;
        let mut shelf = vault.shelf()?;
        shelf.sent.insert(id.to_string());
        vault.keep_shelf(&shelf)
    })?;
    Ok(plain)
}

/// Brings every file of the vault here, before a backup that takes them along.
/// Best effort: the backup says how many are missing.
pub async fn fetch_all(cloud: &Cloud, cell: &VaultCell) -> Result<(), String> {
    let away = cell.with_quiet(|vault| {
        let own = vault.each()?.filter(|(id, _)| home_of(id).0.is_none());
        let all: Vec<(String, Zeroizing<String>)> = own.flat_map(|(_, entry)| entry.files.iter()).map(|file| (file.id.clone(), Zeroizing::new(file.key.clone()))).collect();
        Ok(all.into_iter().filter(|(id, _)| proper(id) && !vault.file_path(id).exists()).collect::<Vec<_>>())
    })?;
    for (id, key) in away {
        if let Ok(key) = Key::from_text(&key) {
            let _ = fetch(cloud, cell, &id, &key).await;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::KdfParams;
    use serde_json::json;

    fn vault() -> (PathBuf, Vault) {
        let dir = std::env::temp_dir().join(format!("myle-files-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut vault = Vault::open(dir.join("passwords.vault")).unwrap();
        vault.create("correct horse battery", KdfParams::cheap_for_tests()).unwrap();
        (dir, vault)
    }
    fn entry(vault: &mut Vault, more: serde_json::Value) -> String {
        let mut entry = json!({ "title": "Passport", "kind": "identity" });
        entry.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        vault.save(&serde_json::from_value(entry).unwrap()).unwrap()
    }
    fn on_disk(vault: &Vault) -> usize {
        std::fs::read_dir(folder(vault.path())).map_or(0, |all| all.count())
    }
    fn plain(vault: &mut Vault, entry: &str, file: &str) -> Vec<u8> {
        let (_, key) = vault.file_of(entry, file).unwrap();
        crypto::open_bytes(&key, &aad(file), &vault.file_sealed(file).unwrap()).unwrap().to_vec()
    }

    #[test]
    fn a_file_is_kept_encrypted_with_its_entry_and_survives_an_edit() {
        let (dir, mut vault) = vault();
        let id = entry(&mut vault, json!({}));
        let file = vault.file_add(&id, r"C:\Users\Ana\pass:port.jpg", b"a photo of mine").unwrap();
        assert_eq!((file.name.as_str(), file.size), ("pass_port.jpg", 15));
        let sealed = vault.file_sealed(&file.id).unwrap();
        assert!(!sealed.windows(5).any(|part| part == b"photo"));
        entry(&mut vault, json!({ "id": id, "title": "Passport 2" }));
        vault.lock();
        assert!(vault.file_of(&id, &file.id).is_err(), "locked");
        vault.unlock("correct horse battery").unwrap();
        let shown = vault.summary(&id).unwrap().unwrap();
        assert_eq!((shown.title.as_str(), &shown.files), ("Passport 2", &vec![file.clone()]));
        assert!(!serde_json::to_string(&shown).unwrap().contains("key\":\""), "its key stays");
        assert_eq!(plain(&mut vault, &id, &file.id), b"a photo of mine");
        // Not another's, not a changed one, not by a made-up name.
        let other = vault.file_add(&id, "b.txt", b"b").unwrap();
        std::fs::copy(vault.file_path(&other.id), vault.file_path(&file.id)).unwrap();
        let (_, key) = vault.file_of(&id, &file.id).unwrap();
        assert!(crypto::open_bytes(&key, &aad(&file.id), &vault.file_sealed(&file.id).unwrap()).is_err());
        assert!(vault.file_of(&id, "../passwords").is_err() && vault.file_sealed("../passwords").is_none());
        assert!(vault.file_add(&id, "x", b"").is_err() && vault.file_add(&id, "x", &vec![0; LARGEST + 1]).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A backup somebody else made can call a file anything.
    #[test]
    fn a_name_from_elsewhere_never_leads_out_of_its_folder() {
        let (dir, mut vault) = vault();
        let id = entry(&mut vault, json!({}));
        let file = vault.file_add(&id, "a.txt", b"a").unwrap();
        for (name, given) in [("../../passwords.vault", "passwords.vault"), (r"C:\Windows\x.dll", "x.dll"), ("..", "File"), ("", "File")] {
            let mut changed = vault.entry_copy(&id).unwrap();
            changed.files[0].name = name.into();
            vault.put_changed(&id, changed).unwrap();
            assert_eq!(vault.file_of(&id, &file.id).unwrap().0, given);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_guarded_entrys_file_asks_first() {
        let (dir, mut vault) = vault();
        let id = entry(&mut vault, json!({ "guarded": true }));
        let file = vault.file_add(&id, "a.txt", b"a").unwrap();
        assert_eq!(vault.file_of(&id, &file.id).err().unwrap(), crate::vault::CONFIRM_FIRST);
        vault.confirm(&id).unwrap();
        assert!(vault.file_of(&id, &file.id).is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_goes_at_once_when_taken_off_and_with_a_deleted_entry_only_when_it_cannot_come_back() {
        let (dir, mut vault) = vault();
        let id = entry(&mut vault, json!({}));
        let (first, second) = (vault.file_add(&id, "a", b"a").unwrap(), vault.file_add(&id, "b", b"b").unwrap());
        vault.file_remove(&id, &first.id).unwrap();
        assert_eq!(on_disk(&vault), 1);
        assert!(vault.file_remove(&id, &first.id).is_err());
        assert!(vault.shelf().unwrap().gone.contains(&first.id), "the account hears of it");
        let at = now();
        vault.files_settle(Some("me"), at).unwrap();
        vault.delete(&id).unwrap();
        let shelf = vault.files_settle(Some("me"), at + GRACE * 2).unwrap();
        assert!(shelf.missing.is_empty(), "it can come back: its file stays, however long");
        assert_eq!(on_disk(&vault), 1);
        vault.restore_deleted(std::slice::from_ref(&id)).unwrap();
        assert_eq!(plain(&mut vault, &id, &second.id), b"b");
        // Deleted for good before its time: at once.
        vault.delete(&id).unwrap();
        vault.forget_deleted(None).unwrap();
        assert_eq!(on_disk(&vault), 0);
        assert!(vault.shelf().unwrap().gone.contains(&second.id));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_nothing_speaks_of_waits_as_long_as_an_entry_on_another_device_could_come_back() {
        let (dir, mut vault) = vault();
        let id = entry(&mut vault, json!({}));
        let file = vault.file_add(&id, "a", b"a").unwrap();
        vault.files_settle(Some("me"), 1000).unwrap();
        // As when another device took the entry's file off and the change came here.
        let mut changed = vault.entry_copy(&id).unwrap();
        let had = std::mem::take(&mut changed.files);
        vault.put_changed(&id, changed.clone()).unwrap();
        assert_eq!(vault.files_settle(Some("me"), 2000).unwrap().missing.get(&file.id), Some(&2000));
        assert_eq!(on_disk(&vault), 1);
        // It comes back: nothing was lost.
        changed.files = had;
        vault.put_changed(&id, changed.clone()).unwrap();
        assert!(vault.files_settle(Some("me"), 3000).unwrap().missing.is_empty());
        changed.files.clear();
        vault.put_changed(&id, changed).unwrap();
        vault.files_settle(Some("me"), 4000).unwrap();
        let shelf = vault.files_settle(Some("me"), 4001 + GRACE).unwrap();
        assert!(shelf.gone.contains(&file.id) && on_disk(&vault) == 0);
        // Another account knows nothing of it, and is asked to delete nothing.
        assert!(vault.files_settle(Some("someone else"), 4002 + GRACE).unwrap().gone.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_backup_takes_the_files_along_and_gives_them_back() {
        let (dir, mut vault) = vault();
        let id = entry(&mut vault, json!({}));
        let file = vault.file_add(&id, "a.txt", b"in a backup").unwrap();
        let away = vault.file_add(&id, "b.txt", b"elsewhere").unwrap();
        std::fs::remove_file(vault.file_path(&away.id)).unwrap();
        let (files, missing) = vault.files_for_backup().unwrap();
        assert_eq!((files.len(), missing), (1, 1));
        let bytes = crate::import::backup(&vault.all_entries().unwrap(), &files, "backup pass", KdfParams::cheap_for_tests()).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(!text.contains("in a backup"));
        let (other_dir, mut other) = self::vault();
        let (entries, files) = crate::import::restore(&text, "backup pass").unwrap();
        other.add_all(entries).unwrap();
        assert_eq!(other.files_from_backup(&files).unwrap(), 1);
        let theirs = other.summaries().unwrap().remove(0).id;
        assert_eq!(plain(&mut other, &theirs, &file.id), b"in a backup");
        assert_eq!(other.files_from_backup(&files).unwrap(), 0, "once is enough");
        let stranger = BTreeMap::from([(uuid::Uuid::new_v4().to_string(), "AAAA".to_string()), ("../../x".into(), "AAAA".into())]);
        assert_eq!(other.files_from_backup(&stranger).unwrap(), 0, "only what the vault speaks of");
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(other_dir).unwrap();
    }

    #[test]
    fn only_a_picture_is_shown_whatever_a_file_is_called() {
        assert_eq!(picture_type(b"\x89PNG\r\n"), Some("image/png"));
        assert_eq!(picture_type(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        for other in [b"<svg xmlns=".as_slice(), b"<html>", b"%PDF-1.7", b"RIFF\0\0\0\0WAVE", b""] {
            assert_eq!(picture_type(other), None);
        }
    }

    /// Against an account of its own with `docs/supabase/password-files.sql` in it: `MYLE_TEST_ACCOUNT=http://…,<user id>`.
    #[tokio::test]
    #[ignore = "needs a test account"]
    async fn files_go_through_an_account() {
        let account = std::env::var("MYLE_TEST_ACCOUNT").unwrap();
        let (base, user) = account.split_once(',').unwrap();
        let cloud = Cloud::at(base, user);
        let (dir, mut one) = vault();
        let id = entry(&mut one, json!({}));
        let file = one.file_add(&id, "a.txt", b"over there").unwrap();
        let (path, sealed) = (one.path().to_path_buf(), one.file_path(&file.id));
        drop(one);
        let cell = VaultCell::new(move || Ok(path.clone()));
        cell.with_quiet(|vault| vault.unlock("correct horse battery")).unwrap();
        sync(&cloud, &cell).await.unwrap();
        sync(&cloud, &cell).await.unwrap();
        assert!(cell.with_quiet(|vault| vault.shelf()).unwrap().sent.contains(&file.id));
        // Another device, as it were: the file is not here until it is wanted.
        std::fs::remove_file(&sealed).unwrap();
        assert!(read(None, &cell, &id, &file.id).await.unwrap_err().contains("Sign in"));
        let (name, bytes) = read(Some(&cloud), &cell, &id, &file.id).await.unwrap();
        assert_eq!((name.as_str(), bytes.as_slice()), ("a.txt", b"over there".as_slice()));
        assert!(sealed.exists(), "and stays");
        // Damaged here: the account's takes its place. Damaged there, or no file at all: never kept.
        std::fs::write(&sealed, b"junk").unwrap();
        assert!(read(None, &cell, &id, &file.id).await.unwrap_err().contains("damaged"));
        assert_eq!(read(Some(&cloud), &cell, &id, &file.id).await.unwrap().1.as_slice(), b"over there");
        assert_eq!(read(None, &cell, &id, &file.id).await.unwrap().1.as_slice(), b"over there");
        std::fs::remove_file(&sealed).unwrap();
        for (mode, said) in [("junk", "damaged"), ("huge", "not one of your files")] {
            reqwest::get(format!("{base}/mode/{mode}")).await.unwrap();
            assert!(read(Some(&cloud), &cell, &id, &file.id).await.unwrap_err().contains(said), "{mode}");
            assert!(!sealed.exists(), "{mode}");
        }
        reqwest::get(format!("{base}/mode/good")).await.unwrap();
        fetch_all(&cloud, &cell).await.unwrap();
        assert!(sealed.exists(), "for a backup");
        let key = cell.with_quiet(|vault| vault.file_of(&id, &file.id)).unwrap().1;
        cell.with_quiet(|vault| vault.file_remove(&id, &file.id)).unwrap();
        sync(&cloud, &cell).await.unwrap();
        assert!(cell.with_quiet(|vault| vault.shelf()).unwrap().gone.is_empty());
        assert!(fetch(&cloud, &cell, &file.id, &key).await.unwrap_err().contains("not in your account"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_entry_moves_to_a_shared_vault_and_back_with_its_files_under_new_keys() {
        let (dir, mut vault) = vault();
        let me = "11111111-1111-4111-8111-111111111111";
        let space = vault.space_make("Family", me, "Ana").unwrap();
        let id = entry(&mut vault, json!({ "password": "p", "favorite": true, "kind": "login" }));
        let file = vault.file_add(&id, "a.txt", b"a file").unwrap();
        let old = vault.entry_copy(&id).unwrap().files[0].clone();
        assert_eq!(vault.move_here(std::slice::from_ref(&id), Some(&space), false).unwrap(), 1);
        let all = vault.summaries().unwrap();
        let [moved] = all.as_slice() else { panic!("{}", all.len()) };
        assert_eq!((moved.vault.as_deref(), moved.favorite, moved.files.len()), (Some(space.as_str()), true, 1));
        let new = vault.entry_copy(&moved.id).unwrap().files[0].clone();
        assert!(new.id != old.id && new.key != old.key && !moved.id.ends_with(&id));
        let read = |vault: &mut Vault, entry: &str, file: &Attached| {
            let (name, key) = vault.file_of(entry, &file.id).unwrap();
            (name, opened(&key, &file.id, &vault.file_sealed(&of_entry(entry, &file.id)).unwrap()).unwrap().to_vec())
        };
        assert_eq!(read(&mut vault, &moved.id, &new), ("a.txt".into(), b"a file".to_vec()));
        assert!(vault.file_places(&moved.id).unwrap()[0].here);
        // The old one can still be brought back, so its file stays; both are known, each in its place.
        let shelf = vault.files_settle(Some("me"), now()).unwrap();
        assert_eq!(shelf.known, BTreeSet::from([file.id.clone(), placed(Some(&space), &new.id)]));
        let cloud = Cloud::at("http://x", "me");
        assert!(address(&cloud, &file.id).unwrap().path().ends_with(&format!("/password-files/me/{}", file.id)));
        assert!(address(&cloud, &placed(Some(&space), &new.id)).unwrap().path().ends_with(&format!("/password-space-files/{space}/{}", new.id)));
        // A backup has only the user's own; a copy leaves the shared one there.
        assert_eq!(vault.files_for_backup().unwrap().0.len(), 0);
        assert_eq!(vault.move_here(std::slice::from_ref(&moved.id), None, true).unwrap(), 1);
        assert_eq!(vault.summaries().unwrap().len(), 2);
        assert_eq!(vault.files_for_backup().unwrap().0.len(), 1);
        assert_eq!(vault.move_here(std::slice::from_ref(&moved.id), Some(&space), false).unwrap(), 0, "it is there already");
        // A guarded one asks first, and nothing moves before all of them can.
        let guarded = entry(&mut vault, json!({ "guarded": true }));
        let plain = entry(&mut vault, json!({ "title": "Plain" }));
        assert_eq!(vault.move_here(&[plain, guarded.clone()], Some(&space), false).unwrap_err(), crate::vault::CONFIRM_FIRST);
        assert_eq!(vault.summaries().unwrap().len(), 4);
        vault.confirm(&guarded).unwrap();
        assert_eq!(vault.move_here(&[guarded], Some(&space), false).unwrap(), 1);
        assert!(!proper("../x") && !proper(&format!("{space}:../x")) && !proper(&format!("..:{}", file.id)) && proper(&placed(Some(&space), &file.id)));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
