//! The vault: its file on disk, its entries, and locking.
//!
//! The file holds only what the sync may see: the Argon2id settings, the
//! vault key wrapped twice (master password, recovery code), a seal over
//! those made with the vault key, and each entry sealed on its own. Titles,
//! addresses and user names are sealed too.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use super::crypto::{self, KdfParams, Key};
use super::activity::{Event, What, part_changed};
use super::files::{Attached, FileInfo};
use super::kinds::{self, CardInfo, Field, FieldInfo, FieldInput};
use super::strength::{Strength, strength, strength_near};
use super::{merge, store};

const FORMAT_VERSION: u32 = 1;
const MASTER_AAD: &str = "myle-vault|master";
const RECOVERY_AAD: &str = "myle-vault|recovery";
/// Names the header's seal (`seal_header`) and its layout.
const HEADER_AAD: &str = "myle-vault|header|v1";
/// Old passwords kept per entry.
pub(crate) const HISTORY: usize = 10;
/// How long a deleted entry can be brought back.
const KEEP_DELETED: u64 = 30 * 24 * 60 * 60;
/// The longest sealed entry the account takes: `password_items.ciphertext`
/// is checked `<= 262144` (docs/supabase/password-manager.sql).
const MAX_SYNCED_CIPHERTEXT: usize = 262_144;

/// The websites MYLE never offers to save logins on: one entry of its own,
/// sealed, synced and merged like a login, and never listed as one.
const NEVER_ID: &str = "6e657665-722d-4173-8b00-4d594c450001";
/// What an older MYLE, which does list it, calls it.
const NEVER_TITLE: &str = "Websites MYLE never asks about";
const NEVER_MOST: usize = 2000;
/// In that same entry, as fields: the websites the user said are what they
/// seem (`Vault::trust`).
const TRUSTED: &str = "trusted.";

/// How long `entry` is once sealed (`crypto::seal`: version, base64 nonce,
/// base64 of the text and its 16-byte tag), with a few characters to spare.
fn sealed_length(entry: &Entry) -> Result<usize, String> {
    let plain = Zeroizing::new(serde_json::to_vec(entry).map_err(|e| e.to_string())?);
    Ok(40 + (plain.len() + 16).div_ceil(3) * 4)
}

fn entry_aad(id: &str, revision: u64) -> String {
    format!("myle-entry|{id}|{revision}")
}

/// A deletion is sealed too, with its time, so only someone with the vault
/// key can delete an entry or say when it went: the account (or anyone who
/// reaches it) cannot.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Tombstone {
    deleted_at: u64,
}

fn seal_tombstone(key: &Key, id: &str, revision: u64, at: u64) -> Result<String, String> {
    let body = serde_json::to_vec(&Tombstone { deleted_at: at }).map_err(|e| e.to_string())?;
    crypto::seal(key, &tombstone_aad(id, revision), &body)
}

/// When a genuine deletion was made. An older MYLE sealed no time with it:
/// what the row says then, but never a time still to come.
fn open_tombstone(key: &Key, id: &str, revision: u64, sealed: &str, row: u64) -> Option<u64> {
    let body = crypto::open(key, &tombstone_aad(id, revision), sealed).ok()?;
    let at = serde_json::from_slice::<Tombstone>(&body).map_or(row, |t| t.deleted_at);
    Some(at.min(now()))
}

fn tombstone_aad(id: &str, revision: u64) -> String {
    format!("myle-tombstone|{id}|{revision}")
}

/// The header's seal: the vault key vouches for the vault's id, its key
/// settings and both wraps of the vault key, so a device takes in a header
/// from the account by itself only if someone with the vault key made it.
/// The account (or anyone who reaches it) cannot make one, and cannot hand
/// back an older one: the seal holds how many times the header changed.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
struct HeaderSeal {
    epoch: u64,
    /// How many times the recovery code was replaced. An older MYLE knows
    /// nothing of it and seals none: its header, with the recovery wrap it
    /// has always had, never brings an earlier code back (`VaultFile::take`).
    #[serde(default)]
    recovery: u64,
}

/// What the seal covers, as a JSON array: no field can run into the next.
fn header_aad(header: &RemoteHeader) -> String {
    let kdf = &header.kdf;
    serde_json::to_string(&(
        HEADER_AAD,
        &header.vault_id,
        &kdf.algorithm,
        kdf.memory,
        kdf.iterations,
        kdf.parallelism,
        &kdf.salt,
        &header.wrapped_key,
        &header.recovery_wrapped_key,
    ))
    .expect("strings and numbers always serialize")
}

fn seal_header(key: &Key, header: &RemoteHeader, seal: HeaderSeal) -> Result<String, String> {
    let body = serde_json::to_vec(&seal).map_err(|e| e.to_string())?;
    crypto::seal(key, &header_aad(header), &body)
}

/// What `header`'s seal says, when it was made with `key` over exactly this
/// header; `None` without a seal or with one that does not fit.
fn read_seal(key: &Key, header: &RemoteHeader) -> Option<HeaderSeal> {
    let seal = header.header_seal.as_deref()?;
    let body = crypto::open(key, &header_aad(header), seal).ok()?;
    serde_json::from_slice(&body).ok()
}

/// How a key for `finish_unlock` was found.
#[derive(Clone, Copy, PartialEq, Eq)]
enum KeyFrom {
    /// This device's own wrap opened with the master password or the
    /// recovery code: it is the vault key.
    Wrap,
    /// The wrap of a header held from the account opened with the master
    /// password, and the key does not contradict this vault (`key_fits`).
    HeldWrap,
    /// Handed in (Windows Hello, a phone's biometrics): trusted for sealing
    /// only if it opens the header's seal or an entry.
    Given,
}

/// Wrong master passwords in a row before each try has to wait, and the
/// longest wait.
const FREE_TRIES: u32 = 3;
const LONGEST_WAIT: Duration = Duration::from_secs(60);
pub const MIN_MASTER_LENGTH: usize = 10;

/// Whether `master` may become a master password (or a backup's password).
pub fn check_master(master: &str) -> Result<(), String> {
    if master.chars().count() < MIN_MASTER_LENGTH {
        return Err(format!(
            "Use at least {MIN_MASTER_LENGTH} characters for the master password."
        ));
    }
    if strength(master) == Strength::Weak {
        return Err(
            "That master password is too easy to guess. Try a few words that have nothing to do with each other."
                .into(),
        );
    }
    Ok(())
}

/// What a saved recovery code says about itself.
pub fn recovery_sheet(code: &str) -> Zeroizing<String> {
    Zeroizing::new(format!(
        "MYLE Password Manager: recovery code\r\n\r\n{code}\r\n\r\nIf you forget your master password, this code opens your vault and lets you set a new one.\r\nKeep it away from your devices, printed or on a drive you put away. Anyone who has it and your vault can read your passwords.\r\n"
    ))
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Settings that are not secret, kept with the vault.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prefs {
    /// Minutes without use before the vault locks itself; 0 never.
    pub auto_lock_minutes: u32,
    /// The browser extension may fill in and save logins (on by default).
    #[serde(default = "shown")]
    pub browser_filling: bool,
    /// Browser filling was turned on once for a vault made before it was on
    /// by default; from then on the user's choice stands.
    #[serde(default)]
    pub filling_default_applied: bool,
    /// The list shows each website's icon, fetched from the website.
    #[serde(default = "shown")]
    pub website_icons: bool,
    /// Seconds a copied password stays on the clipboard.
    #[serde(default = "clipboard_seconds")]
    pub clipboard_seconds: u32,
    /// Days after the last backup when the page suggests a new one; 0 never.
    #[serde(default = "backup_reminder_days")]
    pub backup_reminder_days: u32,
    /// When a backup was last saved (seconds since 1970); 0 never.
    #[serde(default)]
    pub last_backup_at: u64,
    /// What is done with the entries here is written down (`activity`).
    #[serde(default = "shown")]
    pub keep_activity: bool,
    /// Every week, while the vault is open, its passwords are looked up in
    /// known leaks (`leaks`). Only when the user turned it on.
    #[serde(default)]
    pub weekly_leak_check: bool,
    /// The vault's SSH keys are offered to `ssh` and `git` on this PC, each
    /// signature asked for. Only when the user turned it on.
    #[serde(default)]
    pub ssh_agent: bool,
    /// How the user likes new passwords made, in the app and in the browser.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generator: Option<super::generator::Options>,
}

fn shown() -> bool {
    true
}

fn clipboard_seconds() -> u32 {
    30
}

fn backup_reminder_days() -> u32 {
    90
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            auto_lock_minutes: 5,
            browser_filling: true,
            filling_default_applied: true,
            website_icons: true,
            clipboard_seconds: clipboard_seconds(),
            backup_reminder_days: backup_reminder_days(),
            last_backup_at: 0,
            keep_activity: true,
            weekly_leak_check: false,
            ssh_agent: false,
            generator: None,
        }
    }
}

/// One sealed entry. A deleted entry keeps its id and revision (with no
/// ciphertext), so the deletion reaches other PCs.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub id: String,
    pub revision: u64,
    #[serde(default)]
    pub deleted: bool,
    pub updated_at: u64,
    #[serde(default)]
    pub ciphertext: String,
    /// Changed here since the last sync.
    #[serde(default)]
    pub dirty: bool,
    /// The revision the account had when this PC last synced this entry;
    /// `None` when it has never been synced. A push only replaces that one.
    #[serde(default)]
    pub base_revision: Option<u64>,
    /// That revision itself, still sealed, while there are changes here to
    /// send: what tells one side's changes from the other's (`merge`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
}

/// An entry deleted here or on another device, sealed as it was. It stays on
/// this device, and only for a while (`KEEP_DELETED`).
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Trashed {
    pub id: String,
    pub revision: u64,
    pub ciphertext: String,
    pub deleted_at: u64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultFile {
    pub version: u32,
    /// Tells vaults apart: two PCs sync only the same vault.
    #[serde(default)]
    pub vault_id: String,
    pub kdf: KdfParams,
    pub wrapped_key: String,
    pub recovery_wrapped_key: String,
    #[serde(default)]
    pub records: Vec<Record>,
    #[serde(default)]
    pub prefs: Prefs,
    /// The master password changed here since the last sync.
    #[serde(default)]
    pub header_dirty: bool,
    /// The header sealed with the vault key (`seal_header`). A vault from
    /// before seals has none until a device with the key next opens it.
    /// Older builds read this file too: every field from here on is optional.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_seal: Option<String>,
    /// A header from the account that differs from this one and is not
    /// trusted yet: it waits for the vault key (while locked) or for the
    /// master password that opens it (not sealed with the key). This
    /// device's own header stays in use until then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_header: Option<RemoteHeader>,
    /// Of the header, only the recovery code changed here since the last sync.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub only_code_dirty: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trash: Vec<Trashed>,
    /// What the account's list of devices calls this one (`devices`): made
    /// here, for this copy of the vault, and gone with it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub device_id: String,
    /// When it last told that list it is here.
    #[serde(default)]
    pub said_here_at: u64,
    /// A note from the account that this device was removed, which only the
    /// vault key can tell from a made-up one: it waits for the next unlock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_removal: Option<String>,
}

impl VaultFile {
    /// The header as the account stores it, with its seal.
    fn header(&self) -> RemoteHeader {
        RemoteHeader {
            vault_id: self.vault_id.clone(),
            kdf: self.kdf.clone(),
            wrapped_key: self.wrapped_key.clone(),
            recovery_wrapped_key: self.recovery_wrapped_key.clone(),
            header_seal: self.header_seal.clone(),
        }
    }

    /// What this header's seal says, when it opens with `key`.
    fn seal_state(&self, key: &Key) -> Option<HeaderSeal> {
        read_seal(key, &self.header())
    }

    /// Seals the header as it is now with `key`.
    fn seal(&mut self, key: &Key, seal: HeaderSeal) -> Result<(), String> {
        self.header_seal = Some(seal_header(key, &self.header(), seal)?);
        Ok(())
    }

    /// Takes what is newer in `header`: the master password's part (its key
    /// settings and wrap), and a recovery code no older than this one's.
    /// `seal`: what its seal says. Without one that opens, its recovery code
    /// proves nothing, and this one's stays.
    fn take(&mut self, key: &Key, header: &RemoteHeader, seal: Option<HeaderSeal>, epoch: u64) -> Result<(), String> {
        let ours = self.seal_state(key).unwrap_or_default();
        self.kdf = header.kdf.clone();
        self.wrapped_key = header.wrapped_key.clone();
        let their_code = seal.map(|s| s.recovery).filter(|code| *code >= ours.recovery);
        if their_code.is_some() {
            self.recovery_wrapped_key = header.recovery_wrapped_key.clone();
        }
        let sealed = HeaderSeal { epoch, recovery: their_code.unwrap_or(ours.recovery) };
        let same_code = header.recovery_wrapped_key == self.recovery_wrapped_key;
        if header.vault_id == self.vault_id && same_code && seal == Some(sealed) {
            // The same header to the letter: the same seal as the account's.
            self.header_seal = header.header_seal.clone();
        } else {
            self.seal(key, sealed)?;
        }
        self.pending_header = None;
        // From an older MYLE, which does not know the recovery code in use
        // now: the account gets it back.
        self.header_dirty = !same_code;
        self.only_code_dirty = !same_code;
        Ok(())
    }

    fn keep_deleted(&mut self, id: &str, revision: u64, ciphertext: String, at: u64) {
        self.trash.retain(|t| t.id != id);
        self.trash.push(Trashed { id: id.to_string(), revision, ciphertext, deleted_at: at });
    }

    /// Whether anything was old enough to go.
    fn drop_old_deleted(&mut self) -> bool {
        let (before, since) = (self.trash.len(), now().saturating_sub(KEEP_DELETED));
        self.trash.retain(|t| t.deleted_at >= since);
        self.trash.len() != before
    }

    /// Whether `key` is this vault's key: it opens the header's seal or one
    /// of the entries. `None`: a vault with neither has nothing to tell by.
    fn key_fits(&self, key: &Key) -> Option<bool> {
        if self.seal_state(key).is_some() {
            return Some(true);
        }
        let mut sealed = self.records.iter().filter(|r| !r.ciphertext.is_empty()).peekable();
        if sealed.peek().is_none() {
            // No entries to tell by, but a seal that does not open with the
            // key: not this vault's key. Otherwise a wrap held from the account
            // could swap an empty vault's key for one of someone else's.
            return self.header_seal.is_some().then_some(false);
        }
        Some(sealed.any(|r| {
            let aad = if r.deleted { tombstone_aad(&r.id, r.revision) } else { entry_aad(&r.id, r.revision) };
            crypto::open(key, &aad, &r.ciphertext).is_ok()
        }))
    }

    /// Whether `header` has the same master password part as this one.
    fn same_master(&self, header: &RemoteHeader) -> bool {
        header.kdf == self.kdf && header.wrapped_key == self.wrapped_key
    }
}

/// A Windows program an entry belongs to, for filling in from that program.
#[derive(Clone, Debug, Default, Deserialize, Serialize, Zeroize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppLink {
    /// Full executable path, or a legacy file-name-only link.
    pub exe: String,
    /// What to call it (`Riot Client`).
    pub name: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, Zeroize)]
#[serde(rename_all = "camelCase")]
pub struct OldPassword {
    pub password: String,
    pub changed_at: u64,
}

/// What "Delete all passwords" did.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeleteAll {
    /// Entries removed everywhere.
    pub deleted: usize,
    /// Entries kept for their passkeys whose password was removed.
    pub stripped: usize,
    /// Entries kept because they hold passkeys.
    pub kept_with_passkeys: usize,
    /// Entries that do not open with this vault's key: left untouched.
    pub damaged: usize,
}

/// A deleted entry, as the page lists it.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeletedInfo {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub username: String,
    pub urls: Vec<String>,
    pub deleted_at: u64,
    /// When it goes for good.
    pub gone_at: u64,
}

/// What an import did.
#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Added {
    pub added: usize,
    /// Logins the vault had already that got something from the file (a 2FA
    /// key, an earlier password).
    pub completed: usize,
    /// The vault had them already, whole.
    pub same: usize,
}

/// Kept in memory as `Zeroizing<Entry>`, which wipes it when dropped.
#[derive(Clone, Debug, Default, Deserialize, Serialize, Zeroize)]
#[serde(rename_all = "camelCase", default)]
pub struct Entry {
    /// What it is (`kinds`): empty for a login, as in every vault from before
    /// there was anything else. A kind only a newer MYLE knows stays as it is.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub kind: String,
    pub title: String,
    pub username: String,
    pub password: String,
    pub urls: Vec<String>,
    pub apps: Vec<AppLink>,
    pub notes: String,
    pub favorite: bool,
    pub folder: String,
    pub history: Vec<OldPassword>,
    /// The 2FA key as an `otpauth://totp/…` link; empty without one.
    pub totp: String,
    /// The site's passkeys for this login.
    pub passkeys: Vec<super::passkeys::Passkey>,
    /// Its kind's own fields and those the user added.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Field>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Its secrets are given only once the user confirms it is them, even
    /// while the vault is open (`Vault::confirm`). An older MYLE keeps this
    /// and does not know to ask.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub guarded: bool,
    /// What the security check is not to suggest for it any more (`2fa`,
    /// `passkey`): the user has it elsewhere, or does not want it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub settled: Vec<String>,
    /// The files on it: their names and keys, not what is in them (`files`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<Attached>,
    pub created_at: u64,
    pub updated_at: u64,
    /// What a newer MYLE keeps in an entry: saved back as it was, so an
    /// edit here never drops it.
    #[serde(flatten)]
    #[zeroize(skip)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

impl Entry {
    pub fn kind(&self) -> &str {
        if self.kind.is_empty() { kinds::LOGIN } else { &self.kind }
    }

    /// Only a login has a password, fills in and counts in the security check.
    pub fn is_login(&self) -> bool {
        self.kind() == kinds::LOGIN
    }
}

/// What the page lists: everything but the password, its history and the
/// values of secret fields.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: String,
    /// `login`, `card`, `note`… (`kinds`).
    pub kind: String,
    pub title: String,
    pub username: String,
    pub urls: Vec<String>,
    pub apps: Vec<AppLink>,
    /// `None`: a guarded entry has some, which `Vault::notes` gives.
    pub notes: Option<String>,
    pub favorite: bool,
    pub folder: String,
    pub updated_at: u64,
    pub has_password: bool,
    pub strength: Strength,
    /// Other entries use the same password.
    pub reused: bool,
    pub history_count: usize,
    /// Since when it has this password.
    pub password_since: u64,
    /// It has a 2FA key: the page can ask for its codes.
    pub has_totp: bool,
    /// Its passkeys (never their keys).
    pub passkeys: Vec<super::passkeys::PasskeyInfo>,
    /// Its fields, the secret ones without their values.
    pub fields: Vec<FieldInfo>,
    pub tags: Vec<String>,
    /// What a card's number says about it.
    pub card: Option<CardInfo>,
    pub guarded: bool,
    pub settled: Vec<String>,
    pub files: Vec<FileInfo>,
}

/// A new or changed entry from the page. `password: None` keeps it.
#[derive(Debug, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(rename_all = "camelCase")]
pub struct EntryInput {
    #[serde(default)]
    pub id: Option<String>,
    /// What a new entry is; one that is there stays what it is.
    #[serde(default)]
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub urls: Vec<String>,
    #[serde(default)]
    pub apps: Vec<AppLink>,
    /// `None` keeps them: the page has a guarded entry's only once asked for.
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub folder: String,
    /// The 2FA key or its `otpauth://` link: `None` keeps the saved one,
    /// empty removes it.
    #[serde(default)]
    pub totp: Option<String>,
    /// Every field it is to have; `None` keeps them as they are.
    #[serde(default)]
    pub fields: Option<Vec<FieldInput>>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub guarded: Option<bool>,
}

struct Unlocked {
    key: Key,
    entries: BTreeMap<String, Zeroizing<Entry>>,
    /// The entry with the websites never asked about (`NEVER_ID`).
    never: Option<Zeroizing<Entry>>,
    /// Entries in the file that did not open with the key (damaged, or not
    /// made with it). They stay in the file untouched and are not shown.
    damaged: usize,
    /// The websites' icons, read from disk the first time they are asked for.
    icons: Option<IconCache>,
    /// How strong each password is, rated once: it takes longer than the
    /// rest of a list together.
    strengths: HashMap<String, Strength>,
    /// A recovery code shown to the user, not in use before they have it.
    new_code: Option<Key>,
    /// Guarded entries the user confirmed it is them for, and when.
    confirmed: HashMap<String, Instant>,
}

impl Unlocked {
    fn new(key: Key) -> Self {
        Self { key, entries: BTreeMap::new(), never: None, damaged: 0, icons: None, strengths: HashMap::new(), new_code: None, confirmed: HashMap::new() }
    }

    /// Shows an entry in the open vault, or takes it out.
    fn set(&mut self, id: &str, entry: Option<Entry>) {
        if id == NEVER_ID {
            self.never = entry.map(Zeroizing::new);
            return;
        }
        self.strengths.remove(id);
        match entry {
            Some(entry) => self.entries.insert(id.to_string(), Zeroizing::new(entry)),
            None => self.entries.remove(id),
        };
    }

    /// An entry of the file, whatever it holds.
    fn get(&self, id: &str) -> Option<&Zeroizing<Entry>> {
        if id == NEVER_ID { self.never.as_ref() } else { self.entries.get(id) }
    }
}

/// What happened to a vault file that could not be read.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", tag = "kind", content = "at")]
pub enum Mishap {
    /// An earlier copy took its place, saved then (seconds since 1970).
    Restored(u64),
    /// There was no copy to go back to. The file is kept beside, and this
    /// device has no vault until it gets one from the account or a backup.
    Lost,
}

fn read_file(bytes: &[u8]) -> Option<VaultFile> {
    serde_json::from_slice(bytes).ok()
}

/// A file only a later MYLE can read is not a damaged one.
fn made_by_newer(bytes: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Versioned {
        version: u32,
    }
    serde_json::from_slice::<Versioned>(bytes).is_ok_and(|file| file.version > FORMAT_VERSION)
}

/// The websites' icons for the list (`icons.rs` fetches them). Which sites
/// the vault holds is private, so the cache is kept only while the vault is
/// open, and on disk sealed with the vault key, next to the vault.
#[derive(Debug, Default, Deserialize, Serialize)]
pub struct IconCache {
    pub icons: BTreeMap<String, CachedIcon>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CachedIcon {
    /// A `data:` URL, or none when the website had no usable icon.
    pub data: Option<String>,
    /// When it was fetched (seconds since 1970).
    pub at: u64,
    /// Discovery version, so previously missed icons can be tried after an upgrade.
    #[serde(default)]
    pub revision: u8,
}

/// The error a guarded entry's secret answers with until the user confirms it
/// is them (`Vault::confirm`): the apps ask, and try again.
pub const CONFIRM_FIRST: &str = "confirmFirst";
/// The error an unlock answers with once this device was taken off the vault
/// (`devices`): the app then deletes this copy.
pub const REMOVED: &str = "deviceRemoved";
/// How long a confirmation lasts, for that entry alone.
const CONFIRMED_FOR: Duration = Duration::from_secs(60);

/// What is kept beside the vault, in files of its own (`passwords-icons.bin`):
/// only this device's, never synced, and sealed with the vault key.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Beside {
    Icons,
    /// The login being written.
    Draft,
    /// What was done with the entries here (`activity`).
    Activity,
    /// What the last check for leaks found (`leaks`).
    Leaks,
    /// Which of the vault's files are here and in the account (`files`).
    Files,
}

impl Beside {
    pub(crate) const ALL: [Self; 5] = [Self::Icons, Self::Draft, Self::Activity, Self::Leaks, Self::Files];

    fn name(self) -> &'static str {
        match self {
            Self::Icons => "icons",
            Self::Draft => "draft",
            Self::Activity => "activity",
            Self::Leaks => "leaks",
            Self::Files => "files",
        }
    }

    /// Its file, next to the vault's.
    pub(crate) fn path(self, vault: &std::path::Path) -> PathBuf {
        let stem = vault.file_stem().unwrap_or_default().to_string_lossy();
        vault.with_file_name(format!("{stem}-{}.bin", self.name()))
    }

    fn aad(self) -> String {
        format!("myle-vault|{}", self.name())
    }
}

pub struct Vault {
    path: PathBuf,
    file: Option<VaultFile>,
    unlocked: Option<Unlocked>,
    /// The last time the user did something with the vault (not the browser
    /// or the sync), for locking it after a while.
    pub last_used: Instant,
    /// The same moment by the wall clock. `Instant` stops while a phone (or
    /// a PC) sleeps, so a vault left open overnight would count only the
    /// minutes the device was awake. See `idle_for`.
    last_used_wall: SystemTime,
    failed_tries: u32,
    retry_at: Option<Instant>,
    mishap: Option<Mishap>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    /// No vault on this device yet.
    New,
    Locked,
    Unlocked,
}

/// The vault as the page shows it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusInfo {
    status: Status,
    auto_lock_minutes: u32,
    website_icons: bool,
    clipboard_seconds: u32,
    backup_reminder_days: u32,
    last_backup_at: u64,
    keep_activity: bool,
    weekly_leak_check: bool,
    /// Entries that did not open with the key; shown as a warning.
    damaged: usize,
    mishap: Option<Mishap>,
}

impl Vault {
    pub fn status_info(&self) -> StatusInfo {
        let prefs = self.prefs();
        StatusInfo {
            status: self.status(),
            auto_lock_minutes: prefs.auto_lock_minutes,
            website_icons: prefs.website_icons,
            clipboard_seconds: prefs.clipboard_seconds,
            backup_reminder_days: prefs.backup_reminder_days,
            last_backup_at: prefs.last_backup_at,
            keep_activity: prefs.keep_activity,
            weekly_leak_check: prefs.weekly_leak_check,
            damaged: self.damaged(),
            mishap: self.mishap,
        }
    }

    pub fn open(path: PathBuf) -> Result<Self, String> {
        let mut mishap = None;
        let read = match std::fs::read(&path) {
            Ok(bytes) if made_by_newer(&bytes) => {
                return Err("This vault was made by a newer version of the app.".into());
            }
            Ok(bytes) => read_file(&bytes).ok_or(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(false),
            Err(error) => return Err(error.to_string()),
        };
        let file = match read {
            Ok(file) => Some(file),
            // Damaged (a failing disk, another program), or gone without
            // MYLE removing it: the newest copy that can be read.
            Err(damaged) => match store::restore(&path, read_file) {
                Some((file, saved)) => {
                    mishap = Some(Mishap::Restored(saved));
                    Some(file)
                }
                None => {
                    if damaged {
                        store::set_aside(&path);
                        mishap = Some(Mishap::Lost);
                    }
                    None
                }
            },
        };
        let mut vault = Self {
            path,
            file,
            unlocked: None,
            last_used: Instant::now(),
            last_used_wall: SystemTime::now(),
            failed_tries: 0,
            retry_at: None,
            mishap,
        };
        if let Some(file) = vault.file.as_mut()
            && file.vault_id.is_empty()
        {
            file.vault_id = uuid::Uuid::new_v4().to_string();
            vault.write()?;
        }
        Ok(vault)
    }

    pub fn status(&self) -> Status {
        match (&self.file, &self.unlocked) {
            (None, _) => Status::New,
            (Some(_), None) => Status::Locked,
            (Some(_), Some(_)) => Status::Unlocked,
        }
    }

    pub fn prefs(&self) -> Prefs {
        self.file
            .as_ref()
            .map(|f| f.prefs.clone())
            .unwrap_or_default()
    }

    pub fn set_prefs(&mut self, prefs: Prefs) -> Result<(), String> {
        let file = self.file.as_mut().ok_or("There is no vault yet.")?;
        file.prefs = prefs;
        self.write()
    }

    /// Browser filling is on by default: a vault made before that has it
    /// turned on once. True when it was turned on now.
    pub fn apply_filling_default(&mut self) -> Result<bool, String> {
        let Some(file) = self.file.as_mut() else {
            return Ok(false);
        };
        if file.prefs.filling_default_applied {
            return Ok(false);
        }
        file.prefs.filling_default_applied = true;
        file.prefs.browser_filling = true;
        self.write()?;
        Ok(true)
    }

    /// A new, empty vault under `master`. Returns the recovery code, which
    /// is shown once and never stored.
    pub fn create(&mut self, master: &str, kdf: KdfParams) -> Result<Zeroizing<String>, String> {
        if self.file.is_some() {
            return Err("There is already a vault on this device.".into());
        }
        let vault_key = Key::random();
        let master_key = crypto::derive(master, &kdf)?;
        let (code, recovery_key) = crypto::new_recovery_code();
        let mut file = VaultFile {
            version: FORMAT_VERSION,
            vault_id: uuid::Uuid::new_v4().to_string(),
            kdf,
            wrapped_key: crypto::wrap(&master_key, MASTER_AAD, &vault_key)?,
            recovery_wrapped_key: crypto::wrap(&recovery_key, RECOVERY_AAD, &vault_key)?,
            records: Vec::new(),
            prefs: Prefs::default(),
            header_dirty: true,
            header_seal: None,
            pending_header: None,
            only_code_dirty: false,
            trash: Vec::new(),
            device_id: String::new(),
            said_here_at: 0,
            pending_removal: None,
        };
        file.seal(&vault_key, HeaderSeal { epoch: 1, recovery: 0 })?;
        self.file = Some(file);
        self.write()?;
        self.mishap = None;
        self.unlocked = Some(Unlocked::new(vault_key));
        Ok(code)
    }

    pub fn unlock(&mut self, master: &str) -> Result<(), String> {
        let (key, from) = self.master_key_check(master, "Wrong master password.")?;
        self.finish_unlock(key, from)
    }

    /// The vault key for `master`, counting wrong tries: after a few, each
    /// try has to wait longer (up to a minute), so guessing through the app
    /// is slow even for a short password.
    ///
    /// The master password may also be one set on another device whose
    /// header this device holds but has not taken in yet (`pending_header`):
    /// its wrap opening with the password, to this vault's key, proves it.
    fn master_key_check(&mut self, master: &str, wrong: &str) -> Result<(Key, KeyFrom), String> {
        if let Some(at) = self.retry_at
            && let Some(left) = at.checked_duration_since(Instant::now())
        {
            return Err(format!(
                "Too many wrong tries. Try again in {} seconds.",
                left.as_secs() + 1
            ));
        }
        let file = self.file.as_ref().ok_or("There is no vault yet.")?;
        let master_key = crypto::derive(master, &file.kdf)?;
        let found = match crypto::unwrap(&master_key, MASTER_AAD, &file.wrapped_key) {
            Ok(key) => Ok((key, KeyFrom::Wrap)),
            Err(error) => file
                .pending_header
                .as_ref()
                .filter(|held| held.vault_id == file.vault_id && !file.same_master(held))
                .and_then(|held| {
                    let master_key = crypto::derive(master, &held.kdf).ok()?;
                    crypto::unwrap(&master_key, MASTER_AAD, &held.wrapped_key).ok()
                })
                // Made under this very password, so by someone who knows it:
                // with nothing to check the key against, that is enough.
                .filter(|key| file.key_fits(key) != Some(false))
                .map(|key| (key, KeyFrom::HeldWrap))
                .ok_or(error),
        };
        match found {
            Ok(found) => {
                self.failed_tries = 0;
                self.retry_at = None;
                Ok(found)
            }
            Err(_) => {
                self.failed_tries += 1;
                if self.failed_tries >= FREE_TRIES {
                    let wait = Duration::from_secs(1 << (self.failed_tries - FREE_TRIES).min(6));
                    self.retry_at = Some(Instant::now() + wait.min(LONGEST_WAIT));
                }
                Err(wrong.to_string())
            }
        }
    }

    /// Asks for the master password again before something sensitive (an
    /// export of every password), even while the vault is open.
    pub fn verify_master(&mut self, master: &str) -> Result<(), String> {
        let (key, from) = self.master_key_check(master, "Wrong master password.")?;
        if from == KeyFrom::HeldWrap {
            self.settle_header(&key, from)?;
        }
        Ok(())
    }

    /// For a forgotten master password: the recovery code opens the vault
    /// and `new_master` replaces the old one.
    pub fn recover(&mut self, code: &str, new_master: &str, kdf: KdfParams) -> Result<(), String> {
        if self.retry_at.is_some_and(|at| at > Instant::now()) {
            return Err("Too many wrong tries. Wait a moment and try again.".into());
        }
        let file = self.file.as_ref().ok_or("There is no vault yet.")?;
        let recovery_key = crypto::parse_recovery_code(code)?;
        let key = match crypto::unwrap(&recovery_key, RECOVERY_AAD, &file.recovery_wrapped_key) {
            Ok(key) => key,
            Err(_) => {
                self.failed_tries += 1;
                if self.failed_tries >= FREE_TRIES {
                    self.retry_at = Some(Instant::now() + LONGEST_WAIT.min(Duration::from_secs(10)));
                }
                return Err("That recovery code does not open this vault.".into());
            }
        };
        self.failed_tries = 0;
        self.retry_at = None;
        self.finish_unlock(key, KeyFrom::Wrap)?;
        self.rewrap(new_master, kdf)
    }

    fn finish_unlock(&mut self, key: Key, from: KeyFrom) -> Result<(), String> {
        if let Some(file) = &self.file
            && let Some(note) = &file.pending_removal
        {
            if super::devices::read_removal(&key, &file.vault_id, &file.device_id, note).is_some() {
                return Err(REMOVED.into());
            }
            // Not written with this vault's key: worth nothing.
            self.file.as_mut().expect("read above").pending_removal = None;
        }
        self.settle_header(&key, from)?;
        let file = self.file.as_mut().ok_or("There is no vault yet.")?;
        let mut open = Unlocked::new(key);
        // Written with the next change: nothing needs it sooner.
        file.drop_old_deleted();
        // One entry that does not open (damaged, or slipped in by someone
        // without the key) must not keep the rest of the vault shut.
        for record in file.records.iter().filter(|r| !r.deleted) {
            match open_entry(&open.key, &record.id, record.revision, &record.ciphertext) {
                Some(entry) => open.set(&record.id, Some(entry)),
                None => open.damaged += 1,
            }
        }
        self.unlocked = Some(open);
        self.touch();
        Ok(())
    }

    /// With the vault key at hand (the vault is being opened, or the master
    /// password was asked again): checks the header held from the account,
    /// and seals this device's header if it has no seal yet.
    ///
    /// A held header is taken in when its seal opens with the key and is not
    /// older than this one's, or when its own wrap opened with the master
    /// password just typed (`KeyFrom::HeldWrap`: a header from a build
    /// without seals). Otherwise it stays held and this device's stays.
    fn settle_header(&mut self, key: &Key, from: KeyFrom) -> Result<(), String> {
        let file = self.file.as_mut().ok_or("There is no vault yet.")?;
        // A key handed in seals nothing unless it shows it is this vault's.
        if from == KeyFrom::Given && file.key_fits(key) != Some(true) {
            return Ok(());
        }
        let ours = file.seal_state(key).unwrap_or_default();
        let mut changed = false;
        if let Some(held) = file.pending_header.clone()
            && held.vault_id == file.vault_id
        {
            let theirs = read_seal(key, &held);
            match theirs {
                Some(seal) if seal.epoch >= ours.epoch => {
                    file.take(key, &held, theirs, seal.epoch)?;
                    changed = true;
                }
                // Proven by the master password: newer than this header.
                _ if from == KeyFrom::HeldWrap => {
                    let epoch = ours.epoch.max(theirs.unwrap_or_default().epoch) + 1;
                    file.take(key, &held, theirs, epoch)?;
                    changed = true;
                }
                _ => {}
            }
        }
        // A header from before seals (or a seal that does not fit it) is
        // sealed now, as the header this device already uses.
        if file.seal_state(key).is_none() {
            file.seal(key, ours)?;
            changed = true;
        }
        if changed {
            self.write()?;
        }
        Ok(())
    }

    /// Entries in the file that did not open with the key.
    pub fn damaged(&self) -> usize {
        self.unlocked.as_ref().map_or(0, |u| u.damaged)
    }

    /// The user did something with the vault: it stays open longer.
    pub fn touch(&mut self) {
        self.last_used = Instant::now();
        self.last_used_wall = SystemTime::now();
    }

    /// How long since the user last did something with the vault: the longer
    /// of the monotonic and the wall-clock measure, so time asleep counts.
    /// A wall clock set back counts as no time (the monotonic one still runs).
    pub fn idle_for(&self) -> Duration {
        let wall = SystemTime::now().duration_since(self.last_used_wall).unwrap_or(Duration::ZERO);
        self.last_used.elapsed().max(wall)
    }

    /// Which vault this is, once there is one.
    pub fn vault_id(&self) -> Option<String> {
        self.file.as_ref().map(|file| file.vault_id.clone())
    }

    /// The vault, and what this device is called in its list of devices.
    pub fn device(&mut self) -> Result<(String, String), String> {
        let file = self.file.as_mut().ok_or("There is no vault yet.")?;
        let new = file.device_id.is_empty();
        if new {
            file.device_id = uuid::Uuid::new_v4().to_string();
        }
        let names = (file.vault_id.clone(), file.device_id.clone());
        if new {
            self.write()?;
        }
        Ok(names)
    }

    pub(crate) fn said_here_at(&self) -> u64 {
        self.file.as_ref().map_or(0, |file| file.said_here_at)
    }

    pub(crate) fn said_here(&mut self) -> Result<(), String> {
        self.file.as_mut().ok_or("There is no vault yet.")?.said_here_at = now();
        self.write()
    }

    /// The account says this device was removed. `true`: it was, and this
    /// copy is to go. While locked nothing can tell, so it is kept for the
    /// next unlock, which answers `REMOVED`.
    pub(crate) fn take_removal(&mut self, note: String) -> Result<bool, String> {
        let file = self.file.as_mut().ok_or("There is no vault yet.")?;
        if let Some(open) = &self.unlocked {
            return Ok(super::devices::read_removal(&open.key, &file.vault_id, &file.device_id, &note).is_some());
        }
        if file.pending_removal.as_ref() != Some(&note) {
            file.pending_removal = Some(note);
            self.write()?;
        }
        Ok(false)
    }

    /// Something about an entry; `None` when there is none.
    pub(crate) fn about<T>(&mut self, id: &str, read: impl FnOnce(&Entry) -> T) -> Result<Option<T>, String> {
        Ok(self.unlocked()?.entries.get(id).map(|entry| read(entry)))
    }

    /// A copy of the open vault's key, to wrap for Windows Hello.
    pub fn key_copy(&mut self) -> Result<Key, String> {
        Ok(self.unlocked()?.key.clone())
    }

    /// Opens the vault with its key (from Windows Hello).
    pub fn unlock_with_key(&mut self, key: Key) -> Result<(), String> {
        if self.file.is_none() {
            return Err("There is no vault yet.".into());
        }
        self.finish_unlock(key, KeyFrom::Given)
    }

    /// Forgets the key and every decrypted entry (wiped as they drop).
    pub fn lock(&mut self) {
        self.unlocked = None;
    }

    /// What a side file holds; `None` without one, or with one that does not
    /// open (another vault's, say).
    pub(crate) fn read_beside(&self, side: Beside) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
        let unlocked = self.unlocked.as_ref().ok_or("The vault is locked.")?;
        let sealed = std::fs::read_to_string(side.path(&self.path)).ok();
        Ok(sealed.and_then(|sealed| crypto::open(&unlocked.key, &side.aad(), sealed.trim()).ok()))
    }

    pub(crate) fn write_beside(&self, side: Beside, plain: &[u8]) -> Result<(), String> {
        let unlocked = self.unlocked.as_ref().ok_or("The vault is locked.")?;
        let sealed = crypto::seal(&unlocked.key, &side.aad(), plain)?;
        store::replace(&side.path(&self.path), sealed.as_bytes())
    }

    pub(crate) fn forget_beside(&self, side: Beside) {
        let _ = std::fs::remove_file(side.path(&self.path));
    }

    /// The icon cache, read (and opened with the vault key) on first use. A
    /// cache that does not open, from another vault say, starts over empty.
    pub fn icons(&mut self) -> Result<&mut IconCache, String> {
        if self.unlocked()?.icons.is_none() {
            let cache = self.read_beside(Beside::Icons)?.and_then(|plain| serde_json::from_slice(&plain).ok());
            self.unlocked()?.icons = Some(cache.unwrap_or_default());
        }
        Ok(self.unlocked()?.icons.as_mut().expect("read above"))
    }

    /// Icons already loaded by the UI. Browser autofill can use them without disk I/O.
    pub fn loaded_icons(&self) -> Option<&IconCache> {
        self.unlocked.as_ref()?.icons.as_ref()
    }

    pub fn save_icons(&self) -> Result<(), String> {
        let unlocked = self.unlocked.as_ref().ok_or("The vault is locked.")?;
        let Some(cache) = &unlocked.icons else { return Ok(()) };
        let plain = Zeroizing::new(serde_json::to_vec(cache).map_err(|e| e.to_string())?);
        self.write_beside(Beside::Icons, &plain)
    }

    /// Keeps a login the user has not saved yet, sealed, in place of the one
    /// kept before (`None`: it was saved, or thrown away). It is still there
    /// when the vault locks in the middle of it, or MYLE closes.
    pub fn keep_draft(&self, draft: Option<&str>) -> Result<(), String> {
        match draft {
            Some(draft) => self.write_beside(Beside::Draft, draft.as_bytes()),
            None if self.unlocked.is_none() => Err("The vault is locked.".into()),
            None => {
                self.forget_beside(Beside::Draft);
                Ok(())
            }
        }
    }

    /// The login kept so, if it is this vault's.
    pub fn draft(&self) -> Result<Option<Zeroizing<String>>, String> {
        let plain = self.read_beside(Beside::Draft)?;
        Ok(plain.and_then(|plain| std::str::from_utf8(&plain).ok().map(|text| Zeroizing::new(text.to_string()))))
    }

    /// Deletes the icon cache (website icons were turned off).
    pub fn forget_icons(&mut self) {
        if let Some(unlocked) = self.unlocked.as_mut() {
            unlocked.icons = None;
        }
        self.forget_beside(Beside::Icons);
    }

    pub fn change_master(
        &mut self,
        current: &str,
        new_master: &str,
        kdf: KdfParams,
    ) -> Result<(), String> {
        let (key, from) = self.master_key_check(current, "The current master password is wrong.")?;
        if from == KeyFrom::HeldWrap {
            self.settle_header(&key, from)?;
        }
        self.rewrap(new_master, kdf)
    }

    /// The vault key under a new master password; the entries stay as they
    /// are. The new header is sealed one epoch on, so every other device
    /// takes it in and none takes an older one back.
    fn rewrap(&mut self, new_master: &str, kdf: KdfParams) -> Result<(), String> {
        let key = &self.unlocked.as_ref().ok_or("The vault is locked.")?.key;
        let master_key = crypto::derive(new_master, &kdf)?;
        let wrapped = crypto::wrap(&master_key, MASTER_AAD, key)?;
        let file = self.file.as_mut().ok_or("There is no vault yet.")?;
        let ours = file.seal_state(key).unwrap_or_default();
        file.kdf = kdf;
        file.wrapped_key = wrapped;
        file.seal(key, HeaderSeal { epoch: ours.epoch + 1, ..ours })?;
        // This header replaces whatever the account held.
        file.pending_header = None;
        file.header_dirty = true;
        file.only_code_dirty = false;
        self.write()?;
        self.copies_start_over();
        Ok(())
    }

    /// A new recovery code, to show to the user. The one they have stays in
    /// use until they say they have this one (`use_new_recovery_code`).
    pub fn new_recovery_code(&mut self, master: &str) -> Result<Zeroizing<String>, String> {
        self.verify_master(master)?;
        let (code, key) = crypto::new_recovery_code();
        self.unlocked()?.new_code = Some(key);
        Ok(code)
    }

    /// From now on the code shown last opens the vault without its master
    /// password, here and on every device the account reaches, and the one
    /// before it no longer does.
    pub fn use_new_recovery_code(&mut self) -> Result<(), String> {
        let unlocked = self.unlocked.as_mut().ok_or("The vault is locked.")?;
        let file = self.file.as_mut().ok_or("There is no vault yet.")?;
        let code = unlocked.new_code.take().ok_or("Make a new recovery code first.")?;
        let ours = file.seal_state(&unlocked.key).unwrap_or_default();
        file.recovery_wrapped_key = crypto::wrap(&code, RECOVERY_AAD, &unlocked.key)?;
        file.seal(&unlocked.key, HeaderSeal { epoch: ours.epoch + 1, recovery: ours.recovery + 1 })?;
        file.pending_header = None;
        file.only_code_dirty |= !file.header_dirty;
        file.header_dirty = true;
        self.write()?;
        self.copies_start_over();
        Ok(())
    }

    /// The copies kept so far open with a master password or a recovery code
    /// that no longer should: they go, and the file as it is now is the first
    /// of the new ones.
    fn copies_start_over(&self) {
        store::forget_copies(&self.path);
        store::keep_today(&self.path, now());
    }

    fn unlocked(&mut self) -> Result<&mut Unlocked, String> {
        self.unlocked
            .as_mut()
            .ok_or_else(|| "The vault is locked.".to_string())
    }

    pub fn summaries(&mut self) -> Result<Vec<Summary>, String> {
        let Unlocked { entries, strengths, .. } = self.unlocked()?;
        let mut uses: HashMap<&str, usize> = HashMap::new();
        for entry in entries.values().filter(|e| !e.password.is_empty()) {
            *uses.entry(entry.password.as_str()).or_default() += 1;
        }
        Ok(entries
            .iter()
            .map(|(id, e)| {
                let reused = uses.get(e.password.as_str()).is_some_and(|n| *n > 1);
                summary_of(id, e, reused, rated(strengths, id, e))
            })
            .collect())
    }

    /// The logins that share a password, by their ids: one list for each such
    /// password, the longest first.
    pub fn shared_passwords(&mut self) -> Result<Vec<Vec<String>>, String> {
        let mut by_password: HashMap<&str, Vec<String>> = HashMap::new();
        for (id, entry) in self.unlocked()?.entries.iter().filter(|(_, entry)| !entry.password.is_empty()) {
            by_password.entry(&entry.password).or_default().push(id.clone());
        }
        let mut shared: Vec<Vec<String>> = by_password.into_values().filter(|ids| ids.len() > 1).collect();
        shared.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        Ok(shared)
    }

    /// One login's summary, as `summaries` gives it, without copying every
    /// other login (a browser's request names one by its id). `None` when
    /// there is no such login.
    pub fn summary(&mut self, id: &str) -> Result<Option<Summary>, String> {
        let Unlocked { entries, strengths, .. } = self.unlocked()?;
        let Some(entry) = entries.get(id) else {
            return Ok(None);
        };
        let reused = !entry.password.is_empty()
            && entries.iter().any(|(other, e)| other != id && e.password == entry.password);
        Ok(Some(summary_of(id, entry, reused, rated(strengths, id, entry))))
    }

    /// The logins themselves, for looking through them without copying any.
    /// Only logins: a website is never offered a card or a note as one.
    pub fn logins(&mut self) -> Result<impl Iterator<Item = (&str, &Entry)>, String> {
        let entries = self.unlocked()?.entries.iter();
        Ok(entries.filter(|(_, entry)| entry.is_login()).map(|(id, entry)| (id.as_str(), &**entry)))
    }

    /// Every entry, whatever it is, for looking through them.
    pub fn each(&mut self) -> Result<impl Iterator<Item = (&str, &Entry)>, String> {
        Ok(self.unlocked()?.entries.iter().map(|(id, entry)| (id.as_str(), &**entry)))
    }

    /// Whether the user said `site` is what it seems (`trust`).
    pub fn trusts(&mut self, site: &str) -> Result<bool, String> {
        let id = format!("{TRUSTED}{site}");
        Ok(self.unlocked()?.never.as_ref().is_some_and(|entry| entry.fields.iter().any(|field| field.id == id)))
    }

    /// The user says `site` is what it seems, though its name is like another
    /// one's or a password of another was typed there. Kept with the websites
    /// never asked about, sealed and synced like them.
    pub fn trust(&mut self, site: &str) -> Result<(), String> {
        let site = site.trim().to_lowercase();
        if site.is_empty() || self.trusts(&site)? {
            return Ok(());
        }
        let mut entry = self.own_list()?;
        if entry.fields.len() >= NEVER_MOST {
            return Err("The list of websites is full.".into());
        }
        entry.fields.push(Field { id: format!("{TRUSTED}{site}"), value: "1".into(), ..Field::default() });
        entry.updated_at = now();
        self.put(NEVER_ID, entry)
    }

    /// One of the things MYLE keeps for itself in the vault, sealed and synced
    /// with it (`aliases.rs`), beside the websites it never asks about.
    pub(crate) fn own_field(&mut self, id: &str) -> Result<Option<Zeroizing<String>>, String> {
        let own = self.unlocked()?.never.as_ref();
        Ok(own.and_then(|entry| entry.fields.iter().find(|field| field.id == id)).map(|field| Zeroizing::new(field.value.clone())))
    }

    /// Keeps these; one with nothing in it is forgotten.
    pub(crate) fn set_own_fields(&mut self, fields: &[Field]) -> Result<(), String> {
        let mut entry = self.own_list()?;
        entry.fields.retain(|had| !fields.iter().any(|field| field.id == had.id));
        entry.fields.extend(fields.iter().filter(|field| !field.value.is_empty()).cloned());
        entry.updated_at = now();
        self.put(NEVER_ID, entry)
    }

    /// The entry MYLE keeps its lists of websites in, or a new one.
    fn own_list(&mut self) -> Result<Entry, String> {
        Ok(match &self.unlocked()?.never {
            Some(entry) => (**entry).clone(),
            None => Entry { title: NEVER_TITLE.into(), created_at: now(), ..Entry::default() },
        })
    }

    /// The websites (by the part one owner controls) MYLE never offers to
    /// save logins on.
    pub fn never_sites(&mut self) -> Result<Vec<String>, String> {
        Ok(self.unlocked()?.never.as_ref().map(|entry| entry.urls.clone()).unwrap_or_default())
    }

    /// Adds `site` to them, or takes it out.
    pub fn set_never(&mut self, site: &str, never: bool) -> Result<(), String> {
        let site = site.trim().to_lowercase();
        let mut entry = self.own_list()?;
        if site.is_empty() || entry.urls.contains(&site) == never {
            return Ok(());
        }
        if never {
            if entry.urls.len() >= NEVER_MOST {
                return Err("The list of websites is full.".into());
            }
            entry.urls.push(site);
            entry.urls.sort();
        } else {
            entry.urls.retain(|had| *had != site);
        }
        entry.updated_at = now();
        self.put(NEVER_ID, entry)
    }

    /// The entry, for giving out one of its secrets: every way to one goes
    /// through here, so none can forget to ask. A guarded entry answers
    /// `CONFIRM_FIRST` unless the user confirmed it is them just now.
    pub(crate) fn entry_for_secret(&mut self, id: &str) -> Result<&Entry, String> {
        let unlocked = self.unlocked()?;
        let entry = unlocked.entries.get(id).ok_or("That entry no longer exists.")?;
        let confirmed = unlocked.confirmed.get(id).is_some_and(|at| at.elapsed() < CONFIRMED_FOR);
        if entry.guarded && !confirmed {
            return Err(CONFIRM_FIRST.into());
        }
        Ok(entry)
    }

    /// The user confirmed it is them (Windows Hello, a face or finger, the
    /// master password), for this entry and for a minute.
    pub fn confirm(&mut self, id: &str) -> Result<(), String> {
        let unlocked = self.unlocked()?;
        unlocked.confirmed.retain(|_, at| at.elapsed() < CONFIRMED_FOR);
        if unlocked.entries.contains_key(id) {
            unlocked.confirmed.insert(id.to_string(), Instant::now());
        }
        Ok(())
    }

    /// Whether the user has to confirm it is them before this entry gives
    /// anything secret.
    pub fn needs_confirming(&mut self, id: &str) -> Result<bool, String> {
        Ok(matches!(self.entry_for_secret(id), Err(error) if error == CONFIRM_FIRST))
    }

    pub fn password(&mut self, id: &str) -> Result<Zeroizing<String>, String> {
        Ok(Zeroizing::new(self.entry_for_secret(id)?.password.clone()))
    }

    /// Whether `password` is this entry's: a yes or no gives nothing away to
    /// someone who has typed it already, so it is never asked about.
    pub fn password_is(&mut self, id: &str, password: &str) -> Result<bool, String> {
        Ok(self.unlocked()?.entries.get(id).is_some_and(|entry| entry.password == password))
    }

    pub fn notes(&mut self, id: &str) -> Result<Zeroizing<String>, String> {
        Ok(Zeroizing::new(self.entry_for_secret(id)?.notes.clone()))
    }

    pub fn username(&mut self, id: &str) -> Result<String, String> {
        let unlocked = self.unlocked()?;
        let entry = unlocked
            .entries
            .get(id)
            .ok_or("That entry no longer exists.")?;
        Ok(entry.username.clone())
    }

    /// The value of one of the entry's fields, by the field's id.
    pub fn field(&mut self, id: &str, field: &str) -> Result<Zeroizing<String>, String> {
        let find = |entry: &Entry| entry.fields.iter().find(|f| f.id == field).cloned();
        let entry = self.unlocked()?.entries.get(id).ok_or("That entry no longer exists.")?;
        let mut found = find(entry).ok_or("That field is no longer there.")?;
        // One the list shows anyway is not asked about.
        if found.secret() {
            found.value.zeroize();
            found = find(self.entry_for_secret(id)?).ok_or("That field is no longer there.")?;
        }
        Ok(Zeroizing::new(found.value))
    }

    /// The QR code that joins the entry's Wi-Fi network.
    pub fn wifi_qr(&mut self, id: &str) -> Result<super::qr::Drawn, String> {
        super::qr::drawn(&kinds::wifi_text(&self.entry_for_secret(id)?.fields)?)
    }

    /// The passkeys for the relying party `rp_id`, only those in `allow`
    /// (credential ids) when it names any: (entry id, entry title, passkey).
    pub fn passkeys_for(
        &mut self,
        rp_id: &str,
        allow: &[String],
    ) -> Result<Vec<(String, String, super::passkeys::Passkey)>, String> {
        let unlocked = self.unlocked()?;
        let mut found: Vec<_> = unlocked
            .entries
            .iter()
            .flat_map(|(id, entry)| {
                entry
                    .passkeys
                    .iter()
                    .filter(|key| {
                        super::passkeys::same_rp(&key.rp_id, rp_id)
                            && (allow.is_empty()
                                || allow.iter().any(|id| super::passkeys::same_credential(id, &key.credential_id)))
                    })
                    .map(|key| (id.clone(), entry.title.clone(), key.clone()))
            })
            .collect();
        found.sort_by(|a, b| a.2.user_name.cmp(&b.2.user_name));
        Ok(found)
    }

    /// The same, without the private keys: what listing them, or checking
    /// whether one exists, needs. A copy of a key left in memory is a copy
    /// nobody wipes.
    pub fn passkey_infos_for(
        &mut self,
        rp_id: &str,
        allow: &[String],
    ) -> Result<Vec<(String, String, super::passkeys::PasskeyInfo)>, String> {
        let mut found = self.passkeys_for(rp_id, allow)?;
        let infos = found.iter().map(|(id, title, key)| (id.clone(), title.clone(), key.info())).collect();
        for (_, _, key) in &mut found {
            key.zeroize();
        }
        Ok(infos)
    }

    /// Signs `challenge` with the passkey `credential_id` of `rp_id`, inside
    /// the vault: the key never leaves it, and a vault that locked meanwhile
    /// (a Windows Hello prompt can take two minutes) signs nothing.
    pub fn passkey_sign_in(
        &mut self,
        rp_id: &str,
        credential_id: &str,
        challenge: &str,
        origin: &str,
        user_verified: bool,
    ) -> Result<serde_json::Value, String> {
        let mut found = self.passkeys_for(rp_id, &[credential_id.to_string()])?;
        // Signing is what a passkey's secret is for: a guarded one asks too, unless the site had it asked just now.
        let allowed = |vault: &mut Self, id: &str| if user_verified { Ok(()) } else { vault.entry_for_secret(id).map(drop) };
        let signed = match found.first() {
            Some((id, _, key)) => allowed(self, id).and_then(|()| super::passkeys::sign_in(key, challenge, origin, user_verified)),
            None => Err("notFound".into()),
        };
        for (_, _, key) in &mut found {
            key.zeroize();
        }
        signed
    }

    /// Keeps a new passkey in the login `target`, or in a new login named
    /// `title` for `url`. A passkey of the same account on the same site goes
    /// (a site that makes a new one replaces the old). Returns the entry's id.
    pub fn add_passkey(
        &mut self,
        target: Option<&str>,
        passkey: super::passkeys::Passkey,
        title: &str,
        url: &str,
    ) -> Result<String, String> {
        let now = now();
        let unlocked = self.unlocked()?;
        let replaced: Vec<(String, Entry)> = unlocked
            .entries
            .iter()
            .filter(|(id, entry)| {
                Some(id.as_str()) != target
                    && entry.passkeys.iter().any(|k| k.rp_id == passkey.rp_id && k.user_handle == passkey.user_handle)
            })
            .map(|(id, entry)| {
                let mut entry = (**entry).clone();
                entry.passkeys.retain(|k| !(k.rp_id == passkey.rp_id && k.user_handle == passkey.user_handle));
                entry.updated_at = now;
                (id.clone(), entry)
            })
            .collect();
        let existing = target.and_then(|id| unlocked.entries.get(id).map(|e| (id.to_string(), (**e).clone())));
        let (id, mut entry) = existing.unwrap_or_else(|| {
            (
                uuid::Uuid::new_v4().to_string(),
                Entry {
                    title: title.trim().to_string(),
                    username: passkey.user_name.clone(),
                    urls: vec![url.to_string()],
                    created_at: now,
                    ..Entry::default()
                },
            )
        });
        entry.passkeys.retain(|k| !(k.rp_id == passkey.rp_id && k.user_handle == passkey.user_handle));
        entry.passkeys.push(passkey);
        entry.updated_at = now;
        for (other, changed) in replaced {
            self.put_unwritten(&other, changed)?;
        }
        self.put(&id, entry)?;
        Ok(id)
    }

    pub fn delete_passkey(&mut self, id: &str, credential_id: &str) -> Result<(), String> {
        let unlocked = self.unlocked()?;
        let mut entry = unlocked
            .entries
            .get(id)
            .map(|e| (**e).clone())
            .ok_or("That entry no longer exists.")?;
        let before = entry.passkeys.len();
        // The same rule as finding one: an id in either base64 form.
        entry.passkeys.retain(|k| !super::passkeys::same_credential(&k.credential_id, credential_id));
        if entry.passkeys.len() == before {
            return Err("That passkey is no longer in the vault.".into());
        }
        entry.updated_at = now();
        self.put(id, entry)
    }

    /// Gives login `id` the 2FA key `key`, in place of any it has.
    pub fn set_totp(&mut self, id: &str, key: &super::totp::Totp) -> Result<(), String> {
        let unlocked = self.unlocked()?;
        let mut entry = unlocked
            .entries
            .get(id)
            .map(|e| (**e).clone())
            .ok_or("That entry no longer exists.")?;
        let mut key = key.clone();
        key.name_if_unnamed(&entry.title, &entry.username);
        entry.totp = key.to_link().to_string();
        entry.updated_at = now();
        self.put(id, entry)
    }

    /// A new login that holds only a site's 2FA key.
    pub fn add_totp_login(&mut self, title: &str, url: &str, key: &super::totp::Totp) -> Result<String, String> {
        let id = uuid::Uuid::new_v4().to_string();
        let now = now();
        let mut key = key.clone();
        key.name_if_unnamed(title, "");
        let entry = Entry {
            title: title.to_string(),
            username: key.account.clone(),
            urls: vec![url.to_string()],
            totp: key.to_link().to_string(),
            created_at: now,
            updated_at: now,
            ..Entry::default()
        };
        self.unlocked()?;
        self.put(&id, entry)?;
        Ok(id)
    }

    /// Links login `id` to the program at `exe` (a full path), in place of
    /// links to the same file name (by name only, or another copy).
    pub fn link_program(&mut self, id: &str, exe: &str, name: &str) -> Result<(), String> {
        let unlocked = self.unlocked()?;
        let mut entry = unlocked
            .entries
            .get(id)
            .map(|e| (**e).clone())
            .ok_or("That entry no longer exists.")?;
        let file = |path: &str| path.rsplit(['\\', '/']).next().unwrap_or(path).trim_matches('"').to_lowercase();
        let wanted = file(exe);
        entry.apps.retain(|app| file(&app.exe) != wanted);
        entry.apps.push(AppLink { exe: exe.to_string(), name: name.to_string() });
        entry.updated_at = now();
        self.put(id, entry)
    }

    /// The entry's 2FA key.
    pub fn totp(&mut self, id: &str) -> Result<super::totp::Totp, String> {
        let entry = self.entry_for_secret(id)?;
        if entry.totp.is_empty() {
            return Err("This login has no 2FA key.".into());
        }
        super::totp::Totp::parse(&entry.totp)
    }

    pub fn history(&mut self, id: &str) -> Result<Vec<OldPassword>, String> {
        Ok(self.entry_for_secret(id)?.history.clone())
    }

    /// Whether anything about the entry `what` (`2fa`, `passkey`) is settled:
    /// the security check no longer suggests it.
    pub fn settle(&mut self, id: &str, what: &str, settled: bool) -> Result<(), String> {
        let mut entry = self.unlocked()?.entries.get(id).map(|e| (**e).clone()).ok_or("That entry no longer exists.")?;
        if entry.settled.iter().any(|known| known == what) == settled {
            return Ok(());
        }
        entry.settled.retain(|known| known != what);
        if settled {
            entry.settled.push(what.to_string());
        }
        entry.updated_at = now();
        self.put(id, entry)
    }

    /// Adds or changes an entry and returns its id.
    pub fn save(&mut self, input: &EntryInput) -> Result<String, String> {
        let title = input.title.trim();
        if title.is_empty() {
            return Err("Give the entry a name.".into());
        }
        let now = now();
        let unlocked = self.unlocked()?;
        let id = input
            .id
            .clone()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let mut entry = unlocked
            .entries
            .get(&id)
            .map(|e| (**e).clone())
            .unwrap_or_else(|| Entry {
                kind: kinds::kept(&input.kind),
                created_at: now,
                ..Entry::default()
            });
        let login = entry.is_login();
        let before = entry.clone();
        if let Some(password) = input.password.as_ref().filter(|_| login)
            && *password != entry.password
        {
            if !entry.password.is_empty() {
                entry.history.insert(
                    0,
                    OldPassword {
                        password: std::mem::take(&mut entry.password),
                        changed_at: now,
                    },
                );
                // The oldest go: wiped first, since truncating only drops them.
                entry.history.iter_mut().skip(HISTORY).for_each(Zeroize::zeroize);
                entry.history.truncate(HISTORY);
            }
            entry.password = password.clone();
        }
        entry.title = title.to_string();
        if login {
            entry.username = input.username.trim().to_string();
            entry.apps = input.apps.clone();
        }
        if let Some(totp) = input.totp.as_ref().filter(|_| login) {
            entry.totp = if totp.trim().is_empty() {
                String::new()
            } else {
                let mut key = super::totp::Totp::parse(totp)?;
                key.name_if_unnamed(&entry.title, &entry.username);
                key.to_link().to_string()
            };
        }
        if let Some(fields) = &input.fields {
            entry.fields = kinds::saved(&entry.fields, fields)?;
            // A key's two halves and its fingerprint belong together: none of them is edited.
            if entry.kind() == kinds::SSH {
                let own = |field: &&Field| field.id.starts_with("sshKey.");
                entry.fields.retain(|field| !own(&field));
                entry.fields.splice(0..0, before.fields.iter().filter(own).cloned());
            }
        }
        if let Some(tags) = &input.tags {
            entry.tags = clean_tags(tags);
        }
        entry.urls = clean_list(&input.urls);
        if let Some(notes) = &input.notes {
            entry.notes.clone_from(notes);
        }
        if let Some(guarded) = input.guarded {
            entry.guarded = guarded;
        }
        // Taking the guard off, or making a secret field a plain one, shows what it guards.
        let opened = |field: &Field| !field.secret() && before.fields.iter().any(|had| had.id == field.id && had.secret() && had.value == field.value && !had.value.is_empty());
        if before.guarded && (!entry.guarded || entry.fields.iter().any(opened)) {
            self.entry_for_secret(&id)?;
        }
        entry.favorite = input.favorite;
        entry.folder = input.folder.trim().to_string();
        entry.updated_at = now;
        if sealed_length(&entry)? > MAX_SYNCED_CIPHERTEXT {
            return Err("This entry is too large to sync: shorten its notes.".into());
        }
        let part = if input.id.is_some() { part_changed(&before, &entry) } else { None };
        self.put(&id, entry)?;
        match part {
            Some(part) => self.note(What::Changed, &id, part, ""),
            None if input.id.is_none() => self.note(What::Added, &id, "", ""),
            None => {}
        }
        Ok(id)
    }

    /// Where the vault's file is; what lies beside it goes by its name.
    pub(crate) fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// An entry to change something in that the page does not send (`files`).
    pub(crate) fn entry_copy(&mut self, id: &str) -> Result<Entry, String> {
        self.unlocked()?.entries.get(id).map(|entry| (**entry).clone()).ok_or_else(|| "That entry no longer exists.".into())
    }

    pub(crate) fn put_changed(&mut self, id: &str, mut entry: Entry) -> Result<(), String> {
        entry.updated_at = now();
        if sealed_length(&entry)? > MAX_SYNCED_CIPHERTEXT {
            return Err("This entry is too large to sync: shorten its notes.".into());
        }
        self.put(id, entry)
    }

    /// The files of the deleted entries that can still be brought back.
    pub(crate) fn trashed_files(&self) -> Result<Vec<String>, String> {
        let unlocked = self.unlocked.as_ref().ok_or("The vault is locked.")?;
        let file = self.file.as_ref().ok_or("There is no vault yet.")?;
        let entries = file.trash.iter().filter_map(|t| open_entry(&unlocked.key, &t.id, t.revision, &t.ciphertext)).map(Zeroizing::new);
        Ok(entries.flat_map(|entry| entry.files.iter().map(|file| file.id.clone()).collect::<Vec<_>>()).collect())
    }

    /// Seals `entry` as the next revision of `id` and writes the vault.
    fn put(&mut self, id: &str, entry: Entry) -> Result<(), String> {
        self.put_unwritten(id, entry)?;
        self.write()
    }

    /// The same, leaving the file to be written once after a batch.
    fn put_unwritten(&mut self, id: &str, entry: Entry) -> Result<(), String> {
        let unlocked = self.unlocked.as_mut().ok_or("The vault is locked.")?;
        let file = self.file.as_mut().ok_or("There is no vault yet.")?;
        let existing = file.records.iter().find(|r| r.id == id);
        let revision = existing.map_or(1, |r| r.revision + 1);
        let base_revision = existing.and_then(|r| r.base_revision);
        let base = existing.and_then(|r| match (r.dirty, r.deleted) {
            (true, _) => r.base.clone(),
            (false, true) => None,
            (false, false) => Some(r.ciphertext.clone()),
        });
        let plain = Zeroizing::new(serde_json::to_vec(&entry).map_err(|e| e.to_string())?);
        let ciphertext = crypto::seal(&unlocked.key, &entry_aad(id, revision), &plain)?;
        let record = Record {
            id: id.to_string(),
            revision,
            deleted: false,
            updated_at: entry.updated_at,
            ciphertext,
            dirty: true,
            base_revision,
            base,
        };
        match file.records.iter_mut().find(|r| r.id == id) {
            Some(existing) => *existing = record,
            None => file.records.push(record),
        }
        // Back in use, if it was among the deleted.
        file.trash.retain(|t| t.id != id);
        unlocked.set(id, Some(entry));
        Ok(())
    }

    pub fn delete(&mut self, id: &str) -> Result<(), String> {
        self.delete_many(&[id.to_string()]).map(drop)
    }

    /// Deletes these. Returns how many there were.
    pub fn delete_many(&mut self, ids: &[String]) -> Result<usize, String> {
        let titles: Vec<(String, String)> =
            self.unlocked()?.entries.iter().filter(|(id, _)| ids.contains(id)).map(|(id, e)| (id.clone(), e.title.clone())).collect();
        let count = self.bury(ids)?;
        self.write()?;
        self.note_these(What::Deleted, titles);
        Ok(count)
    }

    /// A line for each of a few, one for many together.
    fn note_these(&mut self, what: What, titles: Vec<(String, String)>) {
        if titles.len() > 5 {
            return self.note_many(what, format!("{} entries", titles.len()));
        }
        for (id, title) in titles {
            self.write_down(Event { at: now(), what, id, title, ..Event::default() });
        }
    }

    /// Puts these in `folder`, or in none for an empty name. Returns how many moved.
    pub fn move_to_folder(&mut self, ids: &[String], folder: &str) -> Result<usize, String> {
        let folder = folder.trim();
        let unlocked = self.unlocked()?;
        let moving: Vec<(String, Entry)> = unlocked
            .entries
            .iter()
            .filter(|(id, entry)| ids.contains(id) && entry.folder != folder)
            .map(|(id, entry)| (id.clone(), Entry { folder: folder.to_string(), updated_at: now(), ..(**entry).clone() }))
            .collect();
        let count = moving.len();
        for (id, entry) in moving {
            self.put_unwritten(&id, entry)?;
        }
        if count > 0 {
            self.write()?;
        }
        Ok(count)
    }

    /// Every login's password, by its id, for the leak check (`leaks`).
    pub fn passwords(&mut self) -> Result<Vec<(String, Zeroizing<String>)>, String> {
        let entries = self.unlocked()?.entries.iter();
        Ok(entries.map(|(id, entry)| (id.clone(), Zeroizing::new(entry.password.clone()))).collect())
    }

    /// Since when each has the password it has.
    pub fn password_times(&mut self) -> Result<HashMap<String, u64>, String> {
        Ok(self.unlocked()?.entries.iter().map(|(id, entry)| (id.clone(), password_since(entry))).collect())
    }

    /// "Delete all passwords". Entries with passkeys stay, with their
    /// password and its history removed (and resealed, so other devices get
    /// the change), unless `with_passkeys`; every other entry becomes a
    /// sealed tombstone that the next sync sends up, so every device deletes
    /// it too and nothing comes back. Entries that did not open are left.
    pub fn delete_all(&mut self, with_passkeys: bool) -> Result<DeleteAll, String> {
        let unlocked = self.unlocked()?;
        let mut bury = Vec::new();
        let mut strip = Vec::new();
        for (id, entry) in &unlocked.entries {
            if entry.passkeys.is_empty() || with_passkeys {
                bury.push(id.clone());
            } else if !entry.password.is_empty() || !entry.history.is_empty() {
                strip.push((id.clone(), (**entry).clone()));
            }
        }
        let kept = unlocked.entries.values().filter(|e| !e.passkeys.is_empty()).count();
        let damaged = self.damaged();
        let deleted = self.bury(&bury)?;
        self.note_many(What::Deleted, format!("{deleted} entries"));
        let stripped = strip.len();
        for (id, mut entry) in strip {
            entry.password.zeroize();
            entry.history.clear();
            entry.updated_at = now();
            self.put_unwritten(&id, entry)?;
        }
        self.write()?;
        Ok(DeleteAll {
            deleted,
            stripped,
            kept_with_passkeys: if with_passkeys { 0 } else { kept },
            damaged,
        })
    }

    /// Turns `ids` into tombstones (not yet written). Returns how many.
    fn bury(&mut self, ids: &[String]) -> Result<usize, String> {
        let unlocked = self.unlocked.as_mut().ok_or("The vault is locked.")?;
        let file = self.file.as_mut().ok_or("There is no vault yet.")?;
        let (mut count, at) = (0, now());
        for id in ids {
            if unlocked.entries.contains_key(id)
                && let Some(record) = file.records.iter_mut().find(|r| &r.id == id)
            {
                // Sealed: proof for the other PCs that the deletion is real.
                let proof = seal_tombstone(&unlocked.key, id, record.revision + 1, at)?;
                let (was, sealed) = (record.revision, std::mem::replace(&mut record.ciphertext, proof));
                record.revision += 1;
                record.deleted = true;
                record.updated_at = at;
                record.dirty = true;
                record.base = None;
                file.keep_deleted(id, was, sealed, at);
                count += 1;
            }
            unlocked.set(id, None);
        }
        file.drop_old_deleted();
        Ok(count)
    }

    /// What was deleted lately and can be brought back, the latest first.
    pub fn deleted(&mut self) -> Result<Vec<DeletedInfo>, String> {
        let unlocked = self.unlocked.as_ref().ok_or("The vault is locked.")?;
        let file = self.file.as_ref().ok_or("There is no vault yet.")?;
        let since = now().saturating_sub(KEEP_DELETED);
        let mut all: Vec<DeletedInfo> = file
            .trash
            .iter()
            .filter(|t| t.deleted_at >= since && t.id != NEVER_ID)
            .filter_map(|t| {
                let entry = Zeroizing::new(open_entry(&unlocked.key, &t.id, t.revision, &t.ciphertext)?);
                Some(DeletedInfo {
                    id: t.id.clone(),
                    kind: entry.kind().to_string(),
                    title: entry.title.clone(),
                    username: entry.username.clone(),
                    urls: entry.urls.clone(),
                    deleted_at: t.deleted_at,
                    gone_at: t.deleted_at + KEEP_DELETED,
                })
            })
            .collect();
        all.sort_by_key(|t| std::cmp::Reverse(t.deleted_at));
        Ok(all)
    }

    /// Brings deleted entries back, here and on every device. Returns how many.
    pub fn restore_deleted(&mut self, ids: &[String]) -> Result<usize, String> {
        let unlocked = self.unlocked.as_ref().ok_or("The vault is locked.")?;
        let file = self.file.as_ref().ok_or("There is no vault yet.")?;
        let back: Vec<(String, Entry)> = file
            .trash
            .iter()
            .filter(|t| ids.contains(&t.id))
            .filter_map(|t| Some((t.id.clone(), open_entry(&unlocked.key, &t.id, t.revision, &t.ciphertext)?)))
            .collect();
        let count = back.len();
        let titles = back.iter().map(|(id, entry)| (id.clone(), entry.title.clone())).collect();
        for (id, mut entry) in back {
            entry.updated_at = now();
            self.put_unwritten(&id, entry)?;
        }
        if count > 0 {
            self.write()?;
            self.note_these(What::Restored, titles);
        }
        Ok(count)
    }

    /// Deletes these for good before their time (all of them, for `None`).
    pub fn forget_deleted(&mut self, ids: Option<&[String]>) -> Result<usize, String> {
        let before_files = self.trashed_files()?;
        let file = self.file.as_mut().ok_or("There is no vault yet.")?;
        let before = file.trash.len();
        file.trash.retain(|t| ids.is_some_and(|ids| !ids.contains(&t.id)));
        let gone = before - file.trash.len();
        if gone > 0 {
            self.write()?;
            // They are in the copies too.
            self.copies_start_over();
            // And their files, but one another entry has as well.
            if !before_files.is_empty() {
                self.files_forget(&before_files)?;
            }
        }
        Ok(gone)
    }

    /// Adds imported entries. A login the vault has already is not added
    /// again: it gets what the file has and it lacks, so an import can be
    /// repeated, and a backup put back into its own vault makes no copies.
    pub fn add_all(&mut self, entries: Vec<Entry>) -> Result<Added, String> {
        let unlocked = self.unlocked()?;
        let mut done = Added::default();
        let mut completed: BTreeMap<String, Entry> = BTreeMap::new();
        let mut new: Vec<Entry> = Vec::new();
        for entry in entries {
            let known = |wanted: &dyn Fn(&Entry) -> bool| {
                let current = unlocked.entries.iter().map(|(id, had)| (id, completed.get(id).unwrap_or(had)));
                current.into_iter().find(|(_, had)| wanted(had)).map(|(id, had)| (id.clone(), had.clone()))
            };
            // An entry kept for its passkey (no password) takes the imported
            // password back, instead of a second one for the same login.
            let home = known(&|had| same_entry(had, &entry))
                .or_else(|| known(&|had| had.password.is_empty() && same_login(had, &entry)));
            if let Some((id, mut had)) = home {
                if complete(&mut had, &entry) {
                    completed.insert(id, had);
                } else {
                    done.same += 1;
                }
            } else if let Some(had) = new.iter_mut().find(|had| same_entry(had, &entry)) {
                complete(had, &entry);
                done.same += 1;
            } else {
                new.push(entry);
            }
        }
        (done.added, done.completed) = (new.len(), completed.len());
        if done.added + done.completed == 0 {
            return Ok(done);
        }
        let now = now();
        for (id, mut entry) in completed {
            entry.updated_at = now;
            self.put_unwritten(&id, entry)?;
        }
        for mut entry in new {
            entry.urls = clean_list(&entry.urls);
            entry.tags = clean_tags(&entry.tags);
            if entry.created_at == 0 {
                entry.created_at = now;
            }
            entry.updated_at = now;
            self.put_unwritten(&uuid::Uuid::new_v4().to_string(), entry)?;
        }
        // One write for the whole import, not one per entry.
        self.write()?;
        self.note_many(What::Added, format!("{} entries from a file", done.added + done.completed));
        Ok(done)
    }

    /// Every entry, decrypted, for an export.
    pub fn all_entries(&mut self) -> Result<Zeroizing<Vec<Entry>>, String> {
        Ok(Zeroizing::new(self.unlocked()?.entries.values().map(|e| (**e).clone()).collect()))
    }

    // -------------------------------------------------------------------
    // Sync (see sync.rs): the account holds the same header and records.

    /// This vault's header as the account stores it, and whether it changed
    /// here since the last sync. `None` before there is a vault.
    pub fn sync_header(&self) -> Option<(RemoteHeader, bool)> {
        let file = self.file.as_ref()?;
        Some((file.header(), file.header_dirty))
    }

    /// The account now holds `sent`. A master password changed (or the vault
    /// recovered) while it was on its way is still to be sent: marking that
    /// newer header as sent would let the next pass take the account's older
    /// one back, and with it the password the user had just replaced.
    pub fn header_synced(&mut self, sent: &RemoteHeader) -> Result<(), String> {
        let file = self.file.as_mut().ok_or("There is no vault yet.")?;
        if file.header() != *sent {
            return Ok(());
        }
        file.header_dirty = false;
        file.only_code_dirty = false;
        file.pending_header = None;
        self.write()
    }

    /// This device's changed header is about to replace `remote` in the
    /// account. What another device changed there meanwhile goes into it
    /// first: a recovery code made later, or a new master password when only
    /// the recovery code changed here.
    pub fn join_header(&mut self, remote: &RemoteHeader) -> Result<(), String> {
        let (Some(file), Some(unlocked)) = (self.file.as_mut(), self.unlocked.as_ref()) else {
            return Ok(());
        };
        let key = &unlocked.key;
        let Some(theirs) = read_seal(key, remote) else { return Ok(()) };
        crypto::check_kdf(&remote.kdf)?;
        let ours = file.seal_state(key).unwrap_or_default();
        let their_code = theirs.recovery > ours.recovery;
        let their_master = file.only_code_dirty && theirs.epoch >= ours.epoch && !file.same_master(remote);
        if their_code {
            file.recovery_wrapped_key = remote.recovery_wrapped_key.clone();
        }
        if their_master {
            file.kdf = remote.kdf.clone();
            file.wrapped_key = remote.wrapped_key.clone();
        }
        if their_code || their_master {
            let epoch = ours.epoch.max(theirs.epoch) + 1;
            file.seal(key, HeaderSeal { epoch, recovery: ours.recovery.max(theirs.recovery) })?;
            self.write()?;
        }
        Ok(())
    }

    /// The account's header, when this device has no change of its own to
    /// send. Nothing in it is trusted:
    ///
    /// - Open, a header with another master password or recovery code is
    ///   taken in only if its seal opens with the vault key and it is not
    ///   older than this one's (it was changed on another device). Any other
    ///   master password is held, and this device's stays in use.
    /// - Locked, a different header is only held, never taken: it is checked
    ///   when the vault is next opened (`settle_header`).
    /// - A held header is also taken in when the master password typed here
    ///   opens its wrap, to this vault's key: how a change made by a build
    ///   without seals arrives.
    ///
    /// The vault key itself is the same, so an unlocked vault stays unlocked.
    /// This device may have something to send back afterwards (`sync_header`).
    pub fn take_header(&mut self, header: RemoteHeader) -> Result<HeaderStep, String> {
        // Checked before anything is held: out-of-range settings from the
        // account would otherwise leave this PC's vault impossible to open.
        crypto::check_kdf(&header.kdf)?;
        let file = self.file.as_mut().ok_or("There is no vault yet.")?;
        if header.vault_id != file.vault_id {
            return Err("The account holds another vault.".into());
        }
        let same_code = header.recovery_wrapped_key == file.recovery_wrapped_key;
        if file.same_master(&header) && same_code {
            let mut changed = file.pending_header.take().is_some();
            let mut step = HeaderStep::Nothing;
            // Only the seals can differ.
            if let Some(unlocked) = &self.unlocked
                && header.header_seal != file.header_seal
            {
                let key = &unlocked.key;
                let ours = file.seal_state(key);
                match read_seal(key, &header) {
                    // Another device sealed the same header: keep its seal.
                    Some(theirs)
                        if theirs.epoch >= ours.unwrap_or_default().epoch
                            && theirs.recovery >= ours.unwrap_or_default().recovery =>
                    {
                        file.header_seal = header.header_seal;
                        changed = true;
                    }
                    // The account has it with no seal (from before seals),
                    // one that does not fit, or an older one: send this one.
                    _ if ours.is_some() => step = HeaderStep::SendSeal,
                    _ => {}
                }
            }
            if changed {
                self.write()?;
            }
            return Ok(step);
        }
        if let Some(unlocked) = &self.unlocked {
            let key = &unlocked.key;
            let theirs = read_seal(key, &header);
            match theirs {
                Some(seal) if seal.epoch >= file.seal_state(key).unwrap_or_default().epoch => {
                    let before = file.header();
                    file.take(key, &header, theirs, seal.epoch)?;
                    let taken = file.header() != before;
                    self.write()?;
                    return Ok(if taken { HeaderStep::Taken } else { HeaderStep::Nothing });
                }
                // A recovery code nobody with the vault key made.
                _ if file.same_master(&header) => {
                    if file.pending_header.take().is_some() {
                        self.write()?;
                    }
                    return Ok(HeaderStep::Nothing);
                }
                _ => {}
            }
        }
        if file.pending_header.as_ref() != Some(&header) {
            file.pending_header = Some(header);
            self.write()?;
        }
        Ok(HeaderStep::Held)
    }

    /// Entries that are not deleted.
    pub fn live_count(&self) -> usize {
        self.file
            .as_ref()
            .map_or(0, |f| f.records.iter().filter(|r| !r.deleted && r.id != NEVER_ID).count())
    }

    /// This PC takes the account's vault as it is (a second PC, or the
    /// user chose the account's vault over this one). Locked afterwards:
    /// it opens with the master password set where it was made.
    pub fn adopt(&mut self, header: RemoteHeader, items: Vec<RemoteItem>) -> Result<(), String> {
        // Settings no unlock could use would leave a vault that never opens.
        crypto::check_kdf(&header.kdf)?;
        let prefs = self.prefs();
        self.unlocked = None;
        // Nothing to check the header against yet: its master password wrap
        // proves itself at the first unlock, and its seal is checked then.
        self.file = Some(VaultFile {
            version: FORMAT_VERSION,
            vault_id: header.vault_id,
            kdf: header.kdf,
            wrapped_key: header.wrapped_key,
            recovery_wrapped_key: header.recovery_wrapped_key,
            records: items.into_iter().map(RemoteItem::into_record).collect(),
            prefs,
            header_dirty: false,
            header_seal: header.header_seal,
            pending_header: None,
            only_code_dirty: false,
            trash: Vec::new(),
            device_id: String::new(),
            said_here_at: 0,
            pending_removal: None,
        });
        self.write()?;
        self.mishap = None;
        self.copies_start_over();
        Ok(())
    }

    /// Takes in the account's entries and returns the ones to send.
    ///
    /// Nothing from the account is trusted: an entry or a deletion is taken
    /// in only if it opens with the vault key, so only while the vault is
    /// open (locked, this PC just sends its own changes). One that does not
    /// open (damaged, or made without the key) is left out and counted, and
    /// this PC's own version is sent over it. An entry changed both here and
    /// elsewhere since the last sync is merged field by field (`merge`).
    pub fn merge(&mut self, remote: Vec<RemoteItem>) -> Result<Merged, String> {
        let file = self.file.as_mut().ok_or("There is no vault yet.")?;
        let Some(unlocked) = self.unlocked.as_mut() else {
            return Ok(Merged {
                outgoing: file.records.iter().filter(|r| r.dirty).cloned().collect(),
                rejected: 0,
            });
        };
        let mut changed = false;
        let mut rejected = 0;
        // Match the old first-record lookup even if an imported file contains
        // duplicate IDs, without scanning the whole vault for every item.
        let mut indices = HashMap::with_capacity(file.records.len());
        for (index, record) in file.records.iter().enumerate() {
            indices.entry(record.id.clone()).or_insert(index);
        }
        for item in remote {
            let theirs = open_remote(&unlocked.key, &item);
            let Some(index) = indices.get(&item.id).copied() else {
                // New from elsewhere.
                match theirs {
                    Ok(side) => {
                        changed = true;
                        unlocked.set(&item.id, side.entry);
                        indices.insert(item.id.clone(), file.records.len());
                        file.records.push(item.into_record());
                    }
                    Err(()) => rejected += 1,
                }
                continue;
            };
            let local = &file.records[index];
            let their_revision = item.revision;
            if !local.dirty {
                if their_revision > local.revision {
                    changed = true;
                    match theirs {
                        Ok(side) => {
                            if side.entry.is_none() && !local.deleted {
                                let (was, sealed) = (local.revision, local.ciphertext.clone());
                                file.keep_deleted(&item.id, was, sealed, side.at);
                            }
                            unlocked.set(&item.id, side.entry);
                            file.records[index] = item.into_record();
                        }
                        // Not a real change: put this PC's version back over it.
                        Err(()) => {
                            rejected += 1;
                            let ours = unlocked.get(&item.id).map(|e| (**e).clone());
                            // Damaged here as well: nothing to send; leave it be.
                            if ours.is_none() && !local.deleted {
                                continue;
                            }
                            let updated = local.updated_at;
                            file.records[index] =
                                sealed(&unlocked.key, &item.id, ours.as_ref(), updated, their_revision)?;
                        }
                    }
                }
                continue;
            }
            // Changed here, and not there since the last sync: ours goes up.
            if Some(their_revision) == local.base_revision {
                continue;
            }
            // Changed in both places.
            changed = true;
            let key = &unlocked.key;
            let ours = Side { entry: unlocked.get(&item.id).map(|e| (**e).clone()), at: local.updated_at };
            // Sealed as it was in the account: the revision this PC last synced.
            let base = local.base.as_deref().zip(local.base_revision);
            let base = base.and_then(|(sealed, revision)| open_entry(key, &item.id, revision, sealed)).map(Zeroizing::new);
            let genuine = theirs.is_ok();
            let winner = match theirs {
                Ok(theirs) => resolve(base.as_deref(), ours, theirs),
                Err(()) => {
                    rejected += 1;
                    ours.entry
                }
            };
            // Deleted on one side after an edit on the other: the edit can
            // still be brought back.
            if winner.is_none() {
                let edit = if local.deleted { (&item.ciphertext, item.revision, item.deleted) } else { (&local.ciphertext, local.revision, false) };
                if let (sealed, revision, false) = edit {
                    let sealed = sealed.clone();
                    file.keep_deleted(&item.id, revision, sealed, now());
                }
            }
            let updated = winner
                .as_ref()
                .map_or_else(now, |entry| entry.updated_at.max(item.updated_at));
            let mut record = sealed(key, &item.id, winner.as_ref(), updated, their_revision)?;
            // What both sides have from here on is the account's version.
            record.base = (genuine && !item.deleted).then(|| item.ciphertext.clone());
            file.records[index] = record;
            unlocked.set(&item.id, winner);
        }
        let outgoing = file.records.iter().filter(|r| r.dirty).cloned().collect();
        if changed {
            self.write()?;
        }
        Ok(Merged { outgoing, rejected })
    }

    /// The account now has these, as they were sent. One write for all.
    pub fn mark_pushed_many(&mut self, pushed: &[&Record]) -> Result<(), String> {
        if pushed.is_empty() {
            return Ok(());
        }
        let file = self.file.as_mut().ok_or("There is no vault yet.")?;
        for sent in pushed {
            if let Some(record) = file.records.iter_mut().find(|r| r.id == sent.id) {
                record.base_revision = Some(sent.revision);
                if record.revision == sent.revision {
                    record.dirty = false;
                    record.base = None;
                } else {
                    // An edit made while it was sending stays to be sent.
                    record.base = (!sent.deleted).then(|| sent.ciphertext.clone());
                }
            }
        }
        self.write()
    }

    fn write(&self) -> Result<(), String> {
        let file = self.file.as_ref().ok_or("There is no vault yet.")?;
        store::write(
            &self.path,
            // Compact: the file is read by MYLE only, and a large vault is written on every save.
            &serde_json::to_vec(file).map_err(|e| e.to_string())?,
            now(),
        )
    }
}

/// A login's strength, worked out the first time it is asked for.
fn rated(strengths: &mut HashMap<String, Strength>, id: &str, entry: &Entry) -> Strength {
    if let Some(known) = strengths.get(id) {
        return *known;
    }
    // Its own names are what a guesser tries first.
    let sites: Vec<String> = entry.urls.iter().filter_map(|url| site_of(url)).collect();
    let mut near = vec![entry.title.as_str(), entry.username.as_str()];
    near.extend(entry.username.split(['@', '.', '_', '-']));
    near.extend(sites.iter().filter_map(|site| site.split('.').next()));
    let strength = strength_near(&entry.password, &near);
    strengths.insert(id.to_string(), strength);
    strength
}

fn password_since(entry: &Entry) -> u64 {
    entry.history.first().map_or(entry.created_at, |old| old.changed_at)
}

/// What the page and the browsers see of a login: everything but its secrets.
fn summary_of(id: &str, e: &Entry, reused: bool, strength: Strength) -> Summary {
    Summary {
        id: id.to_string(),
        kind: e.kind().to_string(),
        title: e.title.clone(),
        username: e.username.clone(),
        urls: e.urls.clone(),
        apps: e.apps.clone(),
        notes: (!e.guarded || e.notes.is_empty()).then(|| e.notes.clone()),
        favorite: e.favorite,
        folder: e.folder.clone(),
        updated_at: e.updated_at,
        has_password: !e.password.is_empty(),
        strength,
        reused,
        history_count: e.history.len(),
        password_since: password_since(e),
        has_totp: !e.totp.is_empty(),
        passkeys: e.passkeys.iter().map(super::passkeys::Passkey::info).collect(),
        fields: e.fields.iter().map(FieldInfo::from).collect(),
        tags: e.tags.clone(),
        card: (e.kind == kinds::CARD).then(|| kinds::card_info(&e.fields)).flatten(),
        guarded: e.guarded,
        settled: e.settled.clone(),
        files: e.files.iter().map(FileInfo::from).collect(),
    }
}

/// The vault's header as the account's `password_vault` row holds it.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct RemoteHeader {
    pub vault_id: String,
    pub kdf: KdfParams,
    pub wrapped_key: String,
    pub recovery_wrapped_key: String,
    /// `seal_header`: none from builds before seals, or from an account
    /// whose table has no `header_seal` column yet.
    #[serde(default)]
    pub header_seal: Option<String>,
}

/// What became of the account's header (`Vault::take_header`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderStep {
    /// Nothing to take in or to send.
    Nothing,
    /// Sealed with the vault key: it replaced this device's.
    Taken,
    /// Kept aside, unchecked (locked) or not proven; this device's stays.
    Held,
    /// The account has this device's header without its seal: send it.
    SendSeal,
}

/// One entry as the account's `password_items` row holds it.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct RemoteItem {
    pub id: String,
    pub revision: u64,
    pub deleted: bool,
    pub ciphertext: String,
    pub updated_at: u64,
}

impl RemoteItem {
    fn into_record(self) -> Record {
        Record {
            id: self.id,
            revision: self.revision,
            deleted: self.deleted,
            updated_at: self.updated_at,
            ciphertext: self.ciphertext,
            dirty: false,
            base_revision: Some(self.revision),
            base: None,
        }
    }

    pub fn from_record(record: &Record) -> Self {
        Self {
            id: record.id.clone(),
            revision: record.revision,
            deleted: record.deleted,
            ciphertext: record.ciphertext.clone(),
            updated_at: record.updated_at,
        }
    }
}

/// What a sync brought: the records to send, and how many from the account
/// did not open with the vault key and were left out.
pub struct Merged {
    pub outgoing: Vec<Record>,
    pub rejected: usize,
}

fn open_entry(key: &Key, id: &str, revision: u64, ciphertext: &str) -> Option<Entry> {
    let plain = crypto::open(key, &entry_aad(id, revision), ciphertext).ok()?;
    serde_json::from_slice(&plain).ok()
}

/// One side of a change: the entry, or that it was deleted, and when.
struct Side {
    entry: Option<Entry>,
    at: u64,
}

/// What an entry from the account holds, if it opens with the vault key.
fn open_remote(key: &Key, item: &RemoteItem) -> Result<Side, ()> {
    if item.deleted {
        let at = open_tombstone(key, &item.id, item.revision, &item.ciphertext, item.updated_at).ok_or(())?;
        Ok(Side { entry: None, at })
    } else {
        let entry = open_entry(key, &item.id, item.revision, &item.ciphertext).ok_or(())?;
        // The time sealed inside, not the row's plain one: the server cannot choose which edit is the later.
        Ok(Side { at: entry.updated_at, entry: Some(entry) })
    }
}

/// `entry` (or a deletion, for `None`) sealed as the revision after the
/// account's `their_revision`, to send over it.
fn sealed(
    key: &Key,
    id: &str,
    entry: Option<&Entry>,
    updated_at: u64,
    their_revision: u64,
) -> Result<Record, String> {
    let revision = their_revision + 1;
    let (deleted, ciphertext) = match entry {
        Some(entry) => {
            let plain = Zeroizing::new(serde_json::to_vec(entry).map_err(|e| e.to_string())?);
            (false, crypto::seal(key, &entry_aad(id, revision), &plain)?)
        }
        None => (true, seal_tombstone(key, id, revision, updated_at)?),
    };
    Ok(Record {
        id: id.to_string(),
        revision,
        deleted,
        updated_at,
        ciphertext,
        dirty: true,
        base_revision: Some(their_revision),
        base: None,
    })
}

/// An entry changed on two PCs since they last synced (`base`: what both had
/// then, when it is known). Two edits are merged; between an edit and a
/// deletion, the later one stands.
fn resolve(base: Option<&Entry>, ours: Side, theirs: Side) -> Option<Entry> {
    match (ours.entry, theirs.entry) {
        (Some(ours), Some(theirs)) => Some(merge::entries(base, ours, theirs)),
        (Some(ours), None) => (ours.updated_at >= theirs.at).then_some(ours),
        (None, Some(theirs)) => (theirs.updated_at > ours.at).then_some(theirs),
        (None, None) => None,
    }
}

/// Trimmed, without empty values, each value once (first one kept). The same
/// website twice crashed the page that lists them, which keys rows by value.
fn clean_list(values: &[String]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    values
        .iter()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty() && seen.insert(v.clone()))
        .collect()
}

/// The same for tags, where only the letters' case does not make another one.
fn clean_tags(tags: &[String]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    clean_list(tags).into_iter().filter(|tag| seen.insert(tag.to_lowercase())).collect()
}

/// The site of an address or passkey relying party, as its registrable
/// domain: `https://accounts.google.com/x` and `google.com` are one site.
fn site_of(text: &str) -> Option<String> {
    let host = super::import::host_of(text)?;
    Some(psl::domain_str(&host).unwrap_or(&host).to_string())
}

/// The same login, whatever each program calls it: the same user name and
/// password on the same website, or under the same name without one. For
/// anything but a login: `same_item`.
fn same_entry(a: &Entry, b: &Entry) -> bool {
    if !a.is_login() || !b.is_login() {
        return same_item(a, b);
    }
    let hosts = |entry: &Entry| entry.urls.iter().filter_map(|url| super::import::host_of(url)).collect::<Vec<_>>();
    let (ours, theirs) = (hosts(a), hosts(b));
    a.username.trim().eq_ignore_ascii_case(b.username.trim())
        && a.password == b.password
        && (ours.iter().any(|host| theirs.contains(host))
            || a.title.trim() == b.title.trim() && (a.urls == b.urls || ours.is_empty() || theirs.is_empty()))
}

/// The same card, note or identity: one name, and nothing that says otherwise
/// (another number, another text). One may know more than the other.
fn same_item(a: &Entry, b: &Entry) -> bool {
    let in_both: Vec<bool> = a
        .fields
        .iter()
        .filter_map(|field| Some(b.fields.iter().find(|other| other.same_as(field))?.value == field.value))
        .collect();
    let (ours, theirs) = (a.notes.trim(), b.notes.trim());
    a.kind == b.kind
        && a.title.trim() == b.title.trim()
        && in_both.iter().all(|same| *same)
        && (!in_both.is_empty() || a.fields.is_empty() || b.fields.is_empty())
        && (ours == theirs || a.kind != kinds::NOTE && (ours.is_empty() || theirs.is_empty()))
}

/// Gives `had` what only `from` has. Whether there was anything.
fn complete(had: &mut Entry, from: &Entry) -> bool {
    let mut changed = false;
    let mut fill = |ours: &mut String, theirs: &String| {
        if ours.trim().is_empty() && !theirs.trim().is_empty() {
            ours.clone_from(theirs);
            changed = true;
        }
    };
    fill(&mut had.password, &from.password);
    fill(&mut had.username, &from.username);
    fill(&mut had.notes, &from.notes);
    fill(&mut had.totp, &from.totp);
    fill(&mut had.folder, &from.folder);
    for url in &from.urls {
        let host = super::import::host_of(url);
        if !had.urls.iter().any(|known| super::import::host_of(known) == host) {
            had.urls.push(url.clone());
            changed = true;
        }
    }
    for key in &from.passkeys {
        if !had.passkeys.iter().any(|k| super::passkeys::same_credential(&k.credential_id, &key.credential_id)) {
            had.passkeys.push(key.clone());
            changed = true;
        }
    }
    for field in &from.fields {
        if !had.fields.iter().any(|known| known.same_as(field)) {
            had.fields.push(field.clone());
            changed = true;
        }
    }
    for file in &from.files {
        if !had.files.iter().any(|known| known.id == file.id) {
            had.files.push(file.clone());
            changed = true;
        }
    }
    for tag in &from.tags {
        if !had.tags.iter().any(|known| known.to_lowercase() == tag.to_lowercase()) {
            had.tags.push(tag.clone());
            changed = true;
        }
    }
    for old in &from.history {
        if had.history.len() < HISTORY && old.password != had.password && !had.history.iter().any(|h| h.password == old.password) {
            had.history.push(old.clone());
            changed = true;
        }
    }
    had.history.sort_by_key(|old| std::cmp::Reverse(old.changed_at));
    changed
}

/// The same account on the same site: a kept passkey entry and an imported
/// login with its password.
fn same_login(had: &Entry, imported: &Entry) -> bool {
    if !had.is_login() || !imported.is_login() {
        return false;
    }
    let theirs: Vec<String> = imported.urls.iter().filter_map(|u| site_of(u)).collect();
    if theirs.is_empty() {
        return false;
    }
    let ours: Vec<String> = had
        .urls
        .iter()
        .filter_map(|u| site_of(u))
        .chain(had.passkeys.iter().filter_map(|k| site_of(&k.rp_id)))
        .collect();
    if !theirs.iter().any(|t| ours.contains(t)) {
        return false;
    }
    let user = imported.username.trim();
    if user.is_empty() {
        return false;
    }
    had.username.trim().eq_ignore_ascii_case(user)
        || had.passkeys.iter().any(|k| k.user_name.trim().eq_ignore_ascii_case(user))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_vault() -> (PathBuf, Vault) {
        let path =
            std::env::temp_dir().join(format!("myle-vault-test-{}.json", uuid::Uuid::new_v4()));
        let vault = Vault::open(path.clone()).unwrap();
        (path, vault)
    }

    fn input(title: &str, password: &str) -> EntryInput {
        EntryInput {
            id: None,
            title: title.into(),
            username: "me@example.com".into(),
            password: Some(password.into()),
            urls: vec!["https://example.com".into()],
            apps: Vec::new(),
            notes: None,
            favorite: false,
            folder: String::new(),
            totp: None,
            guarded: None,
            kind: String::new(),
            fields: None,
            tags: None,
        }
    }

    #[test]
    fn an_account_header_with_out_of_range_key_settings_changes_nothing() {
        let (path, mut vault) = temp_vault();
        vault.create("master one", KdfParams::cheap_for_tests()).unwrap();
        let (mut header, _) = vault.sync_header().unwrap();
        let before = header.clone();
        header.kdf.iterations = u32::MAX;
        header.wrapped_key = "garbage".into();
        assert!(vault.take_header(header.clone()).is_err());
        assert!(vault.adopt(header, Vec::new()).is_err());
        assert_eq!(vault.sync_header().unwrap().0, before);
        vault.lock();
        assert!(vault.unlock("master one").is_ok());
        let _ = std::fs::remove_file(path);
    }

    /// Device A made the vault and sent it; device B took it from the
    /// account and opened it once.
    struct TwoDevices {
        path_a: PathBuf,
        a: Vault,
        path_b: PathBuf,
        b: Vault,
        /// A's recovery code.
        code: Zeroizing<String>,
        /// The account's header then.
        first: RemoteHeader,
        /// The entry A saved.
        id: String,
    }

    fn two_devices(master: &str) -> TwoDevices {
        let (path_a, mut a) = temp_vault();
        let code = a.create(master, KdfParams::cheap_for_tests()).unwrap();
        let id = a.save(&input("Mail", "p1")).unwrap();
        send_all(&mut a);
        let sent = a.sync_header().unwrap().0;
        a.header_synced(&sent).unwrap();
        let (first, items) = account_copy(&a);
        let (path_b, mut b) = temp_vault();
        b.adopt(first.clone(), items).unwrap();
        b.unlock(master).unwrap();
        TwoDevices { path_a, a, path_b, b, code, first, id }
    }

    fn on_disk(path: &std::path::Path) -> VaultFile {
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }

    #[test]
    fn a_tampered_account_header_is_refused_open_or_locked() {
        let TwoDevices { path_a, path_b, mut b, code, first: header, id, .. } = two_devices("shared master");
        let before = b.sync_header().unwrap().0;
        assert_eq!(before, header, "the seal checked out at the first unlock and stays");

        // Someone with the account but not the vault key: a wrap of a key of
        // their own under a password they chose, with the seal left as it
        // was, removed, or made with their key; or plain garbage.
        let stranger = Key::random();
        let kdf = KdfParams::cheap_for_tests();
        let their_wrap = crypto::wrap(&crypto::derive("attacker master", &kdf).unwrap(), MASTER_AAD, &stranger).unwrap();
        let stale_seal = RemoteHeader { kdf, wrapped_key: their_wrap, ..header.clone() };
        let no_seal = RemoteHeader { header_seal: None, ..stale_seal.clone() };
        let mut their_seal = stale_seal.clone();
        their_seal.header_seal = Some(seal_header(&stranger, &their_seal, HeaderSeal { epoch: 99, recovery: 9 }).unwrap());
        let garbage = RemoteHeader {
            wrapped_key: "garbage".into(),
            recovery_wrapped_key: "garbage".into(),
            ..header.clone()
        };
        for forged in [&stale_seal, &no_seal, &their_seal, &garbage] {
            assert_eq!(b.take_header(forged.clone()).unwrap(), HeaderStep::Held, "{forged:?}");
            assert_eq!(b.sync_header().unwrap().0, before, "this device's header stays");
        }
        // Only the recovery wrap changed, sealed or not: never taken in.
        let recovery_only = RemoteHeader { recovery_wrapped_key: "garbage".into(), ..header.clone() };
        assert_eq!(b.take_header(recovery_only).unwrap(), HeaderStep::Nothing);
        assert_eq!(b.sync_header().unwrap().0, before);

        // Locked: only held. The next unlock refuses it, and the vault opens
        // as before; their password opens nothing.
        b.lock();
        assert_eq!(b.take_header(their_seal.clone()).unwrap(), HeaderStep::Held);
        assert_eq!(on_disk(&path_b).header(), before, "not replaced while locked");
        assert_eq!(b.unlock("attacker master").unwrap_err(), "Wrong master password.");
        b.unlock("shared master").unwrap();
        assert_eq!(b.sync_header().unwrap().0, before);
        assert_eq!(b.password(&id).unwrap().as_str(), "p1");
        assert_eq!(on_disk(&path_b).pending_header, Some(their_seal), "still held, unproven");

        // The recovery code still opens it: its wrap was never replaced.
        b.lock();
        b.recover(&code, "new shared master", KdfParams::cheap_for_tests()).unwrap();
        assert_eq!(on_disk(&path_b).pending_header, None, "the new header replaces the held one");
        let _ = std::fs::remove_file(path_a);
        let _ = std::fs::remove_file(path_b);
    }

    #[test]
    fn a_master_password_changed_while_the_old_header_was_sent_is_still_sent() {
        let (path, mut vault) = temp_vault();
        vault.create("first master", KdfParams::cheap_for_tests()).unwrap();
        // The sync takes the header to send, and the user changes the master
        // password while it is on its way.
        let (sent, dirty) = vault.sync_header().unwrap();
        assert!(dirty);
        vault.change_master("first master", "second master", KdfParams::cheap_for_tests()).unwrap();
        vault.header_synced(&sent).unwrap();
        let (now, dirty) = vault.sync_header().unwrap();
        assert!(dirty && now != sent, "the new header is still to be sent");
        // Once that one has gone, it is clean.
        vault.header_synced(&now).unwrap();
        assert!(!vault.sync_header().unwrap().1);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_held_wrap_of_another_key_never_takes_over_an_empty_sealed_vault() {
        let (path, mut vault) = temp_vault();
        vault.create("real master", KdfParams::cheap_for_tests()).unwrap();
        let header = vault.sync_header().unwrap().0;
        assert!(header.header_seal.is_some(), "a new vault is sealed");
        // Someone with the account wraps a key of their own under a password
        // the user might type. The vault has no entries to check a key by.
        let kdf = KdfParams::cheap_for_tests();
        let stranger = Key::random();
        let their_wrap = crypto::wrap(&crypto::derive("guessable", &kdf).unwrap(), MASTER_AAD, &stranger).unwrap();
        let forged = RemoteHeader { kdf, wrapped_key: their_wrap, header_seal: None, ..header.clone() };
        assert_eq!(vault.take_header(forged).unwrap(), HeaderStep::Held);
        vault.lock();
        assert_eq!(vault.unlock("guessable").unwrap_err(), "Wrong master password.");
        assert_eq!(vault.sync_header().unwrap().0, header, "the vault keeps its own key and header");
        vault.unlock("real master").unwrap();
        assert_eq!(vault.sync_header().unwrap().0, header);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_master_password_changed_on_another_device_is_taken_in_but_never_an_older_one() {
        let TwoDevices { path_a, mut a, path_b, mut b, first, id, .. } = two_devices("first master");
        a.change_master("first master", "second master", KdfParams::cheap_for_tests()).unwrap();
        let (changed, dirty) = a.sync_header().unwrap();
        assert!(dirty && changed.header_seal.is_some() && changed.header_seal != first.header_seal);

        assert_eq!(b.take_header(changed.clone()).unwrap(), HeaderStep::Taken);
        assert_eq!(b.sync_header().unwrap(), (changed.clone(), false), "the account's header and seal");
        assert_eq!(b.take_header(changed.clone()).unwrap(), HeaderStep::Nothing);
        b.lock();
        assert!(b.unlock("first master").is_err());
        b.unlock("second master").unwrap();
        assert_eq!(b.password(&id).unwrap().as_str(), "p1");

        // The first header, handed back by the account: sealed with the
        // vault key, but older than this one. It is not taken in, open or at
        // the next unlock.
        assert_eq!(b.take_header(first.clone()).unwrap(), HeaderStep::Held);
        assert_eq!(b.sync_header().unwrap().0, changed);
        b.lock();
        b.unlock("second master").unwrap();
        assert_eq!(b.sync_header().unwrap().0, changed);
        let _ = std::fs::remove_file(path_a);
        let _ = std::fs::remove_file(path_b);
    }

    #[test]
    fn a_locked_device_holds_a_new_header_and_checks_it_when_next_opened() {
        let TwoDevices { path_a, mut a, path_b, mut b, first, id, .. } = two_devices("first master");
        let (_, items) = account_copy(&a);
        a.change_master("first master", "second master", KdfParams::cheap_for_tests()).unwrap();
        let (changed, _) = a.sync_header().unwrap();

        // Locked: held, unchecked; the header in use stays, on disk too.
        b.lock();
        assert_eq!(b.take_header(changed.clone()).unwrap(), HeaderStep::Held);
        assert_eq!(b.take_header(changed.clone()).unwrap(), HeaderStep::Held, "held once");
        assert_eq!(b.sync_header().unwrap().0, first);
        let file = on_disk(&path_b);
        assert_eq!((file.header(), file.pending_header.as_ref()), (first.clone(), Some(&changed)));

        // Older builds still read the file: what they know is all there.
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        #[allow(dead_code)]
        struct OlderBuild {
            version: u32,
            vault_id: String,
            kdf: KdfParams,
            wrapped_key: String,
            recovery_wrapped_key: String,
            records: Vec<Record>,
            prefs: Prefs,
            header_dirty: bool,
        }
        let older: OlderBuild = serde_json::from_slice(&std::fs::read(&path_b).unwrap()).unwrap();
        assert_eq!(older.wrapped_key, first.wrapped_key);

        // The new master password opens it: the held header's wrap gives the
        // vault key, and its seal checks out with it.
        b.unlock("second master").unwrap();
        assert_eq!(b.sync_header().unwrap().0, changed);
        assert_eq!(b.password(&id).unwrap().as_str(), "p1");
        assert_eq!(on_disk(&path_b).pending_header, None);

        // Another device, locked since it took the vault: opened with the old
        // password, it checks the held header with the key and takes it in.
        let (path_c, mut c) = temp_vault();
        c.adopt(first, items).unwrap();
        assert_eq!(c.take_header(changed.clone()).unwrap(), HeaderStep::Held);
        c.unlock("first master").unwrap();
        assert_eq!(c.sync_header().unwrap().0, changed);
        c.lock();
        c.unlock("second master").unwrap();
        let _ = std::fs::remove_file(path_a);
        let _ = std::fs::remove_file(path_b);
        let _ = std::fs::remove_file(path_c);
    }

    #[test]
    fn a_new_master_password_from_a_build_without_seals_waits_for_that_password() {
        let TwoDevices { path_a, mut a, path_b, mut b, first, id, .. } = two_devices("first master");
        // An older build changes the master password: its header goes up
        // without a seal, and the account keeps the old one beside it.
        a.change_master("first master", "second master", KdfParams::cheap_for_tests()).unwrap();
        let older = RemoteHeader { header_seal: first.header_seal.clone(), ..a.sync_header().unwrap().0 };

        assert_eq!(b.take_header(older.clone()).unwrap(), HeaderStep::Held, "the seal does not fit");
        assert_eq!(b.sync_header().unwrap().0, first);
        b.lock();
        b.unlock("first master").unwrap();
        assert_eq!(b.sync_header().unwrap().0, first, "the old password still opens it, unchanged");
        b.lock();
        // The new password opens the held header's wrap to this vault's key:
        // it is taken in, and sealed here.
        b.unlock("second master").unwrap();
        assert_eq!(b.password(&id).unwrap().as_str(), "p1");
        let (sealed, dirty) = b.sync_header().unwrap();
        assert!(!dirty);
        assert_eq!(RemoteHeader { header_seal: older.header_seal.clone(), ..sealed.clone() }, older);
        assert!(sealed.header_seal.is_some() && sealed.header_seal != older.header_seal);
        // The account has it with the old seal: this device sends its own.
        assert_eq!(b.take_header(older).unwrap(), HeaderStep::SendSeal);
        assert_eq!(b.take_header(sealed.clone()).unwrap(), HeaderStep::Nothing);
        // Device A, now on this build, takes the seal and keeps its header.
        assert_eq!(a.take_header(sealed.clone()).unwrap(), HeaderStep::Nothing);
        assert_eq!(a.sync_header().unwrap().0, sealed);
        let _ = std::fs::remove_file(path_a);
        let _ = std::fs::remove_file(path_b);
    }

    #[test]
    fn a_vault_from_before_seals_is_sealed_when_next_opened() {
        let (path, mut vault) = temp_vault();
        vault.create("master one", KdfParams::cheap_for_tests()).unwrap();
        vault.save(&input("Mail", "p1")).unwrap();
        let sent = vault.sync_header().unwrap().0;
        vault.header_synced(&sent).unwrap();
        drop(vault);
        // The file as an older build writes it.
        let mut text: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(text.as_object_mut().unwrap().remove("headerSeal").is_some());
        std::fs::write(&path, serde_json::to_vec(&text).unwrap()).unwrap();

        let mut vault = Vault::open(path.clone()).unwrap();
        let (legacy, _) = vault.sync_header().unwrap();
        assert!(legacy.header_seal.is_none());
        // Locked, nothing can be sealed or sent.
        assert_eq!(vault.take_header(legacy.clone()).unwrap(), HeaderStep::Nothing);
        // A key handed in that is not this vault's seals nothing.
        vault.unlock_with_key(Key::random()).unwrap();
        assert!(vault.sync_header().unwrap().0.header_seal.is_none());
        vault.lock();

        vault.unlock("master one").unwrap();
        let (sealed, dirty) = vault.sync_header().unwrap();
        assert!(!dirty, "only the seal is new: nothing to send over the account's header");
        assert_eq!(RemoteHeader { header_seal: None, ..sealed.clone() }, legacy);
        assert_eq!(Vault::open(path.clone()).unwrap().sync_header().unwrap().0, sealed, "saved");
        // The account has it without a seal: this device sends its own.
        assert_eq!(vault.take_header(legacy).unwrap(), HeaderStep::SendSeal);
        assert_eq!(vault.take_header(sealed).unwrap(), HeaderStep::Nothing);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn an_entry_too_large_for_the_account_is_refused_with_a_reason() {
        let (path, mut vault) = temp_vault();
        vault.create("master one", KdfParams::cheap_for_tests()).unwrap();
        let mut big = input("Notes", "p1");
        big.notes = Some("x".repeat(200 * 1024));
        assert!(vault.save(&big).unwrap_err().contains("too large to sync"));
        big.notes = Some("x".repeat(150 * 1024));
        vault.save(&big).unwrap();
        // The estimate never undercounts what the account is sent.
        let sealed = vault.file.as_ref().unwrap().records.iter().map(|r| r.ciphertext.len()).max().unwrap();
        let entry = vault.all_entries().unwrap().iter().find(|e| e.title == "Notes").unwrap().clone();
        assert!(sealed_length(&entry).unwrap() >= sealed);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_website_typed_twice_is_saved_once() {
        let (path, mut vault) = temp_vault();
        vault.create("master one", KdfParams::cheap_for_tests()).unwrap();
        let mut twice = input("GitHub", "p1");
        twice.urls = vec![" github.com ".into(), "".into(), "github.com".into(), "gist.github.com".into()];
        vault.save(&twice).unwrap();
        let saved = vault.all_entries().unwrap().iter().find(|e| e.title == "GitHub").unwrap().clone();
        assert_eq!(saved.urls, ["github.com", "gist.github.com"]);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn delete_all_keeps_passkey_logins_and_a_reimport_fills_them_back_in() {
        let (path, mut vault) = temp_vault();
        vault.create("master one", KdfParams::cheap_for_tests()).unwrap();
        let plain = vault.save(&input("Example", "p1")).unwrap();
        let mut google = input("Google", "g1");
        google.urls = vec!["https://accounts.google.com".into()];
        let google = vault.save(&google).unwrap();
        let key = crate::passkeys::Passkey {
            credential_id: "cred".into(),
            rp_id: "google.com".into(),
            user_name: "me@example.com".into(),
            ..Default::default()
        };
        vault.add_passkey(Some(&google), key, "Google", "https://accounts.google.com").unwrap();

        let done = vault.delete_all(false).unwrap();
        assert_eq!((done.deleted, done.stripped, done.kept_with_passkeys), (1, 1, 1));
        let list = vault.all_entries().unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].password.is_empty() && list[0].history.is_empty());
        assert_eq!(list[0].passkeys.len(), 1);
        let file = vault.file.as_ref().unwrap();
        assert!(file.records.iter().find(|r| r.id == plain).unwrap().deleted, "tombstone for sync");
        assert!(file.records.iter().all(|r| r.dirty), "both changes go up");

        // A CSV from another manager: same site and account, so it joins.
        let imported = Entry {
            title: "google.com".into(),
            username: "ME@example.com".into(),
            password: "g2".into(),
            urls: vec!["https://www.google.com/".into()],
            ..Default::default()
        };
        assert_eq!(vault.add_all(vec![imported]).unwrap(), Added { completed: 1, ..Added::default() });
        let list = vault.all_entries().unwrap();
        assert_eq!(list.len(), 1, "no duplicate");
        assert_eq!(list[0].password, "g2");
        assert_eq!(list[0].passkeys.len(), 1);

        assert_eq!(vault.delete_all(true).unwrap().deleted, 1);
        assert!(vault.all_entries().unwrap().is_empty());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn browser_filling_is_on_by_default_and_turned_on_once_for_older_vaults() {
        let (path, mut vault) = temp_vault();
        assert!(vault.prefs().browser_filling, "on before there is a vault");
        vault.create("master one", KdfParams::cheap_for_tests()).unwrap();
        assert!(vault.prefs().browser_filling);
        assert!(!vault.apply_filling_default().unwrap(), "a new vault needs nothing");

        // A vault from before: filling off, and no sign it was ever turned on.
        let mut text: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        text["prefs"] = serde_json::json!({ "autoLockMinutes": 5, "browserFilling": false, "websiteIcons": true });
        std::fs::write(&path, serde_json::to_vec(&text).unwrap()).unwrap();
        let mut older = Vault::open(path.clone()).unwrap();
        assert!(!older.prefs().browser_filling);
        assert!(older.apply_filling_default().unwrap());
        assert!(Vault::open(path.clone()).unwrap().prefs().browser_filling, "saved");

        // Turned off afterwards: it stays off.
        let mut prefs = older.prefs();
        prefs.browser_filling = false;
        older.set_prefs(prefs).unwrap();
        let mut again = Vault::open(path.clone()).unwrap();
        assert!(!again.apply_filling_default().unwrap());
        assert!(!again.prefs().browser_filling);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_2fa_key_is_kept_changed_or_removed_and_newer_fields_survive_an_edit() {
        let (path, mut vault) = temp_vault();
        vault.create("master one", KdfParams::cheap_for_tests()).unwrap();
        let mut with_key = input("GitHub", "p1");
        with_key.totp = Some("HXDM VJEC JJWS RB3H WIZR 4IFU GFTM XBOZ".into());
        let id = vault.save(&with_key).unwrap();
        let key = vault.totp(&id).unwrap();
        assert_eq!((key.issuer.as_str(), key.account.as_str()), ("GitHub", "me@example.com"), "named after the login");
        assert!(vault.summaries().unwrap()[0].has_totp);

        // An edit that leaves the key alone keeps it.
        let mut edit = input("GitHub", "p2");
        edit.id = Some(id.clone());
        vault.save(&edit).unwrap();
        assert_eq!(vault.totp(&id).unwrap(), key);
        // A key that is not one is refused, and nothing changes.
        edit.totp = Some("not a key".into());
        assert!(vault.save(&edit).is_err());
        assert_eq!(vault.totp(&id).unwrap(), key);
        // Emptied: removed.
        edit.totp = Some(String::new());
        vault.save(&edit).unwrap();
        assert!(vault.totp(&id).is_err());
        assert!(!vault.summaries().unwrap()[0].has_totp);

        // A field from a newer MYLE comes through an edit here unchanged.
        let mut entry: Entry = serde_json::from_value(serde_json::json!({
            "title": "Newer", "password": "x", "fromLater": [{ "site": "example.com" }]
        }))
        .unwrap();
        assert!(entry.extra.contains_key("fromLater"));
        vault.add_all(vec![std::mem::take(&mut entry)]).unwrap();
        let newer = vault.summaries().unwrap().into_iter().find(|s| s.title == "Newer").unwrap().id;
        let mut rename = input("Newer, renamed", "x");
        rename.id = Some(newer.clone());
        vault.save(&rename).unwrap();
        let stored = &vault.unlocked().unwrap().entries[&newer];
        assert_eq!(stored.extra["fromLater"][0]["site"], "example.com");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn the_sealed_time_decides_a_conflict_not_the_rows_plain_one() {
        let older = Entry { password: "older".into(), updated_at: 100, ..Entry::default() };
        let newer = Entry { password: "newer".into(), updated_at: 200, ..Entry::default() };
        let side = |entry: &Entry| Side { at: entry.updated_at, entry: Some(entry.clone()) };
        for won in [resolve(None, side(&newer), side(&older)), resolve(None, side(&older), side(&newer))] {
            let won = won.unwrap();
            assert_eq!(won.password, "newer");
            assert_eq!(won.history[0].password, "older", "the losing password is kept in the history");
        }
        // The account's row claims a far later time for an older edit, or a deletion: the sealed one counts.
        let key = Key::random();
        let sealed_edit = sealed(&key, "id", Some(&older), 100, 1).unwrap();
        let edit = RemoteItem { updated_at: u64::MAX, ..RemoteItem::from_record(&sealed_edit) };
        assert_eq!(open_remote(&key, &edit).ok().unwrap().at, 100);
        let deletion = RemoteItem { updated_at: u64::MAX, ..RemoteItem::from_record(&sealed(&key, "id", None, 100, 1).unwrap()) };
        assert_eq!(open_remote(&key, &deletion).ok().unwrap().at, 100);
        assert!(resolve(None, side(&newer), open_remote(&key, &deletion).ok().unwrap()).is_some());
        // One by an older MYLE sealed no time: the row's, but none still to come.
        let bare = crypto::seal(&key, &tombstone_aad("id", 2), b"deleted").unwrap();
        let from_older = RemoteItem { ciphertext: bare, ..deletion };
        assert!(open_remote(&key, &from_older).ok().unwrap().at <= now());
        assert_eq!(open_remote(&key, &RemoteItem { updated_at: 7, ..from_older }).ok().unwrap().at, 7);
    }

    #[test]
    fn a_passkey_signs_inside_the_vault_and_never_once_it_is_locked() {
        use super::super::passkeys;
        let (path, mut vault) = temp_vault();
        vault.create("master one", KdfParams::cheap_for_tests()).unwrap();
        let user = passkeys::User { handle: "aGFuZGxl".into(), name: "me@example.com".into(), display_name: "Me".into() };
        let challenge = "Y2hhbGxlbmdlLWNoYWxsZW5nZS0zMi1ieXRlcy0wMA";
        let (passkey, _) = passkeys::create("example.com", "Example", &user, challenge, "https://example.com", true, 1).unwrap();
        let credential_id = passkey.credential_id.clone();
        vault.add_passkey(None, passkey, "Example", "https://example.com").unwrap();
        // Listing gives what the page may see, never the key.
        let listed = vault.passkey_infos_for("example.com", &[]).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].2.credential_id, credential_id);
        assert!(vault.passkey_sign_in("example.com", &credential_id, challenge, "https://example.com", true).is_ok());
        assert_eq!(
            vault.passkey_sign_in("example.com", "unknown", challenge, "https://example.com", true).unwrap_err(),
            "notFound"
        );
        // Locked while the user was being asked: nothing is signed.
        vault.lock();
        assert!(vault.passkey_sign_in("example.com", &credential_id, challenge, "https://example.com", true).is_err());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_passkey_joins_its_login_and_replaces_one_of_the_same_account() {
        use super::super::passkeys::Passkey;
        let (path, mut vault) = temp_vault();
        vault.create("master one", KdfParams::cheap_for_tests()).unwrap();
        let login = vault.save(&input("Example", "p1")).unwrap();
        let key = |credential: &str, handle: &str| Passkey {
            credential_id: credential.into(),
            rp_id: "example.com".into(),
            user_handle: handle.into(),
            user_name: "me@example.com".into(),
            key: "sealed with the entry".into(),
            ..Passkey::default()
        };
        assert_eq!(vault.add_passkey(Some(&login), key("c1", "h1"), "Example", "https://example.com").unwrap(), login);
        // The site made a new one for the same account: it replaces the old.
        vault.add_passkey(Some(&login), key("c2", "h1"), "Example", "https://example.com").unwrap();
        let found = vault.passkeys_for("example.com", &[]).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].2.credential_id, "c2");

        // Another account with no login yet: a login of its own.
        let other = vault.add_passkey(None, key("c3", "h2"), "Example", "https://example.com").unwrap();
        assert_ne!(other, login);
        assert_eq!(vault.passkeys_for("example.com", &[]).unwrap().len(), 2);
        assert_eq!(vault.passkeys_for("example.com", &["c3".to_string()]).unwrap().len(), 1, "only those allowed");
        assert!(vault.passkeys_for("other.com", &[]).unwrap().is_empty());

        // The page sees them, never their keys.
        let summaries = vault.summaries().unwrap();
        let shown = summaries.iter().find(|s| s.id == other).unwrap();
        assert_eq!(shown.username, "me@example.com");
        assert!(!shown.has_password);
        assert_eq!(shown.passkeys[0].credential_id, "c3");
        assert!(!serde_json::to_string(&summaries).unwrap().contains("sealed with the entry"));

        // Kept through locking, and deleted one by one.
        vault.lock();
        vault.unlock("master one").unwrap();
        vault.delete_passkey(&login, "c2").unwrap();
        assert!(vault.delete_passkey(&login, "c2").is_err());
        assert_eq!(vault.passkeys_for("example.com", &[]).unwrap().len(), 1);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_2fa_key_from_a_site_joins_its_login_or_makes_one() {
        use super::super::totp::Totp;
        let (path, mut vault) = temp_vault();
        vault.create("master one", KdfParams::cheap_for_tests()).unwrap();
        let login = vault.save(&input("Example", "p1")).unwrap();
        let key = Totp::parse("otpauth://totp/Example:me@example.com?secret=HXDMVJECJJWSRB3HWIZR4IFUGFTMXBOZ").unwrap();
        vault.set_totp(&login, &key).unwrap();
        assert_eq!(vault.totp(&login).unwrap().code_at(59), key.code_at(59));
        assert_eq!(vault.password(&login).unwrap().as_str(), "p1", "nothing else changes");

        // A key alone, for a site with no login yet: named after the site.
        let bare = Totp::parse("JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP").unwrap();
        let id = vault.add_totp_login("shop.example.org", "https://shop.example.org", &bare).unwrap();
        let entry = vault.summaries().unwrap().into_iter().find(|e| e.id == id).unwrap();
        assert!(entry.has_totp && !entry.has_password);
        assert_eq!(entry.urls, ["https://shop.example.org"]);
        assert_eq!(vault.totp(&id).unwrap().issuer, "shop.example.org");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn entries_survive_locking_and_reopening_but_only_with_the_master_password() {
        let (path, mut vault) = temp_vault();
        assert_eq!(vault.status(), Status::New);
        let code = vault
            .create("master one", KdfParams::cheap_for_tests())
            .unwrap();
        let id = vault.save(&input("Example", "hunter2")).unwrap();
        vault.lock();
        assert_eq!(vault.status(), Status::Locked);
        assert!(vault.summaries().is_err());

        let mut reopened = Vault::open(path.clone()).unwrap();
        assert!(reopened.unlock("master two").is_err());
        reopened.unlock("master one").unwrap();
        assert_eq!(reopened.password(&id).unwrap().as_str(), "hunter2");

        // The file on disk never holds the password or the title in clear.
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("hunter2") && !raw.contains("Example"));

        // A forgotten master password: the recovery code sets a new one.
        reopened.lock();
        reopened
            .recover(&code, "master three", KdfParams::cheap_for_tests())
            .unwrap();
        reopened.lock();
        reopened.unlock("master three").unwrap();
        assert!(reopened.clone_status_is_unlocked());
        let _ = std::fs::remove_file(path);
    }

    impl Vault {
        fn clone_status_is_unlocked(&self) -> bool {
            self.status() == Status::Unlocked
        }
    }

    #[test]
    fn changing_a_password_keeps_the_old_one_and_the_master_change_keeps_the_entries() {
        let (path, mut vault) = temp_vault();
        vault.create("first", KdfParams::cheap_for_tests()).unwrap();
        let id = vault.save(&input("Site", "old-pass")).unwrap();
        let mut change = input("Site", "new-pass");
        change.id = Some(id.clone());
        vault.save(&change).unwrap();
        assert_eq!(vault.history(&id).unwrap()[0].password, "old-pass");

        vault
            .change_master("first", "second", KdfParams::cheap_for_tests())
            .unwrap();
        vault.lock();
        assert!(vault.unlock("first").is_err());
        vault.unlock("second").unwrap();
        assert_eq!(vault.password(&id).unwrap().as_str(), "new-pass");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn importing_what_the_vault_already_has_adds_no_copies() {
        let (path, mut vault) = temp_vault();
        vault.create("m", KdfParams::cheap_for_tests()).unwrap();
        vault.save(&input("Mail", "p1")).unwrap();
        let imported = |title: &str, password: &str| Entry {
            title: title.into(),
            username: "Me@Example.com ".into(),
            password: password.into(),
            urls: vec!["https://example.com".into()],
            apps: Vec::new(),
            notes: String::new(),
            favorite: false,
            folder: String::new(),
            history: Vec::new(),
            created_at: 0,
            updated_at: 0,
            ..Entry::default()
        };
        // The same login again, twice in the file, and one really new.
        let file = vec![imported("Mail", "p1"), imported("Bank", "p2"), imported("Bank", "p2")];
        assert_eq!(vault.add_all(file).unwrap(), Added { added: 1, completed: 0, same: 2 });
        assert_eq!(vault.summaries().unwrap().len(), 2);
        // A changed password is a different login: it is added.
        assert_eq!(vault.add_all(vec![imported("Mail", "p3")]).unwrap().added, 1);
        let _ = std::fs::remove_file(path);
    }

    fn card(title: &str, number: &str) -> EntryInput {
        let field = |id: &str, name: &str, value: &str| FieldInput { id: id.into(), name: name.into(), value: Some(value.into()), hidden: false };
        let mut card = input(title, "nor this");
        card.kind = "card".into();
        card.username = "not for a card".into();
        card.urls = Vec::new();
        card.fields = Some(vec![field("card.holder", "", "Ana"), field("card.number", "", number), field("", "Branch", "Athens")]);
        card.tags = Some(vec!["Bank".into(), "bank".into(), " Trips ".into()]);
        card
    }

    /// `card` again as the page sends an edit: `fields` and nothing about tags.
    fn card_edit(id: &str, title: &str, fields: Vec<FieldInput>) -> EntryInput {
        let mut edit = card(title, "");
        (edit.id, edit.kind, edit.fields, edit.tags) = (Some(id.into()), "login".into(), Some(fields), None);
        edit
    }

    #[test]
    fn a_card_is_kept_whole_and_listed_without_its_number() {
        let (path, mut vault) = temp_vault();
        vault.create("correct horse battery", KdfParams::cheap_for_tests()).unwrap();
        let id = vault.save(&card("Visa", "4111 1111 1111 1111")).unwrap();
        let login = vault.save(&input("GitHub", "s3cret")).unwrap();
        vault.lock();
        vault.unlock("correct horse battery").unwrap();

        let listed = vault.summary(&id).unwrap().unwrap();
        assert_eq!((listed.kind.as_str(), listed.username.as_str(), listed.has_password), ("card", "", false));
        assert_eq!(listed.tags, ["Bank", "Trips"]);
        assert_eq!(listed.card, Some(CardInfo { brand: "visa", last4: "1111".into() }));
        let shown = serde_json::to_string(&vault.summaries().unwrap()).unwrap();
        assert!(!shown.contains("4111111111111111") && shown.contains("Athens"), "{shown}");
        assert_eq!(vault.field(&id, "card.number").unwrap().as_str(), "4111111111111111");
        assert!(vault.field(&id, "card.pin").is_err() && vault.field("gone", "card.number").is_err());

        // The page edits it without ever having had the number.
        let fields = listed.fields.iter().map(|f| FieldInput { id: f.id.clone(), name: f.name.clone(), value: f.value.clone(), hidden: f.hidden });
        let edit = card_edit(&id, "Visa, new name", fields.collect());
        vault.save(&edit).unwrap();
        let after = vault.summary(&id).unwrap().unwrap();
        assert_eq!((after.kind.as_str(), after.title.as_str(), after.tags.len()), ("card", "Visa, new name", 2), "it stays a card");
        assert_eq!(vault.field(&id, "card.number").unwrap().as_str(), "4111111111111111");

        // The page's star sends back the whole entry as it was listed: nothing it never had is lost.
        let whole = serde_json::to_value(vault.summary(&id).unwrap().unwrap()).unwrap();
        vault.save(&serde_json::from_value::<EntryInput>(whole).unwrap()).unwrap();
        assert_eq!(vault.field(&id, "card.number").unwrap().as_str(), "4111111111111111");

        // A login is kept as it always was, and the websites see only logins.
        assert_eq!(vault.logins().unwrap().map(|(id, _)| id.to_string()).collect::<Vec<_>>(), std::slice::from_ref(&login));
        let plain = serde_json::to_value(&**vault.unlocked().unwrap().entries.get(&login).unwrap()).unwrap();
        for new in ["kind", "fields", "tags"] {
            assert!(plain.get(new).is_none(), "{new}");
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_guarded_entry_gives_no_secret_before_the_user_confirms_it_is_them() {
        let (path, mut vault) = temp_vault();
        vault.create("correct horse battery", KdfParams::cheap_for_tests()).unwrap();
        let mut bank = input("Bank", "s3cret-password");
        bank.notes = Some("the safe word".into());
        bank.totp = Some("JBSWY3DPEHPK3PXP".into());
        bank.guarded = Some(true);
        bank.fields = Some(vec![
            FieldInput { name: "PIN".into(), value: Some("9182".into()), hidden: true, ..FieldInput::default() },
            FieldInput { name: "Branch".into(), value: Some("Athens".into()), ..FieldInput::default() },
        ]);
        let id = vault.save(&bank).unwrap();
        let other = vault.save(&input("Mail", "another one")).unwrap();
        let (key, _) = crate::passkeys::create("example.com", "Bank", &crate::passkeys::User { handle: "aGk".into(), name: "me@example.com".into(), display_name: String::new() }, "Y2hhbGxlbmdlLWNoYWxsZW5nZQ", "https://example.com", true, 1).unwrap();
        let credential = key.credential_id.clone();
        vault.add_passkey(Some(&id), key, "Bank", "https://example.com").unwrap();
        let listed = vault.summary(&id).unwrap().unwrap();
        let field = |name: &str| listed.fields.iter().find(|f| f.name == name).unwrap().id.clone();
        let (pin, branch) = (field("PIN"), field("Branch"));
        assert_eq!((listed.guarded, listed.notes.is_none(), listed.username.as_str()), (true, true, "me@example.com"));
        assert!(!serde_json::to_string(&vault.summaries().unwrap()).unwrap().contains("safe word"));

        // Every way to a secret, before and after.
        let sign = |vault: &mut Vault, verified| vault.passkey_sign_in("example.com", &credential, "Y2hhbGxlbmdlLWNoYWxsZW5nZQ", "https://example.com", verified).map(drop);
        type Way<'a> = Box<dyn FnMut(&mut Vault) -> Result<(), String> + 'a>;
        let mut ways: Vec<(&str, Way)> = vec![
            ("password", Box::new(|v| v.password(&id).map(drop))),
            ("notes", Box::new(|v| v.notes(&id).map(drop))),
            ("history", Box::new(|v| v.history(&id).map(drop))),
            ("2FA code", Box::new(|v| v.totp(&id).map(drop))),
            ("secret field", Box::new(|v| v.field(&id, &pin).map(drop))),
            ("passkey", Box::new(|v| sign(v, false))),
        ];
        for (what, way) in &mut ways {
            assert_eq!(way(&mut vault).unwrap_err(), CONFIRM_FIRST, "{what}");
        }
        assert_eq!(vault.wifi_qr(&id).unwrap_err(), CONFIRM_FIRST);
        // What gives nothing away is not asked about.
        assert_eq!(vault.field(&id, &branch).unwrap().as_str(), "Athens");
        assert_eq!(vault.username(&id).unwrap(), "me@example.com");
        assert!(vault.password_is(&id, "s3cret-password").unwrap() && !vault.password_is(&id, "x").unwrap());
        assert!(sign(&mut vault, true).is_ok(), "the site had it asked just now");
        // Confirming another entry opens that one alone.
        vault.confirm(&other).unwrap();
        assert!(vault.needs_confirming(&id).unwrap());

        // Nor can the guard be taken off, or a secret made plain, without it. Its name and its star can change.
        let whole = |change: serde_json::Value| {
            let mut all = serde_json::to_value(&listed).unwrap();
            all.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
            serde_json::from_value::<EntryInput>(all).unwrap()
        };
        assert_eq!(vault.save(&whole(serde_json::json!({ "guarded": false }))).unwrap_err(), CONFIRM_FIRST);
        assert_eq!(vault.save(&whole(serde_json::json!({ "fields": [{ "id": pin, "name": "PIN", "value": null, "hidden": false }] }))).unwrap_err(), CONFIRM_FIRST);
        vault.save(&whole(serde_json::json!({ "favorite": true, "title": "My bank" }))).unwrap();

        vault.confirm(&id).unwrap();
        for (what, way) in &mut ways {
            assert!(way(&mut vault).is_ok(), "{what}");
        }
        drop(ways);
        assert_eq!(vault.notes(&id).unwrap().as_str(), "the safe word", "a save that did not have them kept them");
        assert_eq!(vault.field(&id, &pin).unwrap().as_str(), "9182");
        // For a minute, and never past a lock.
        vault.unlocked().unwrap().confirmed.insert(id.clone(), Instant::now() - CONFIRMED_FOR);
        assert!(vault.needs_confirming(&id).unwrap());
        vault.confirm(&id).unwrap();
        vault.lock();
        vault.unlock("correct horse battery").unwrap();
        assert!(vault.needs_confirming(&id).unwrap());
        vault.confirm(&id).unwrap();
        vault.save(&whole(serde_json::json!({ "guarded": false }))).unwrap();
        assert!(!vault.needs_confirming(&id).unwrap());
        assert_eq!(vault.summary(&id).unwrap().unwrap().notes.as_deref(), Some("the safe word"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_card_changed_on_two_devices_keeps_both_changes() {
        let (path_a, mut a) = temp_vault();
        a.create("correct horse battery", KdfParams::cheap_for_tests()).unwrap();
        let id = a.save(&card("Visa", "4111111111111111")).unwrap();
        send_all(&mut a);
        let (header, items) = account_copy(&a);
        let (path_b, mut b) = temp_vault();
        b.adopt(header, items).unwrap();
        b.unlock("correct horse battery").unwrap();

        let with = |vault: &mut Vault, field: &str, value: &str| {
            let listed = vault.summary(&id).unwrap().unwrap();
            let mut fields: Vec<FieldInput> = listed.fields.iter().map(|f| FieldInput { id: f.id.clone(), name: f.name.clone(), value: None, hidden: f.hidden }).collect();
            fields.retain(|f| f.id != field);
            fields.push(FieldInput { id: field.into(), name: String::new(), value: Some(value.into()), hidden: false });
            vault.save(&card_edit(&id, "Visa", fields)).unwrap();
        };
        with(&mut a, "card.expiry", "03/2029");
        with(&mut b, "card.number", "5555 5555 5555 4444");
        let (_, theirs) = account_copy(&a);
        b.merge(theirs).unwrap();
        assert_eq!(b.field(&id, "card.expiry").unwrap().as_str(), "03/2029");
        assert_eq!(b.field(&id, "card.number").unwrap().as_str(), "5555555555554444");
        assert_eq!(b.field(&id, "card.holder").unwrap().as_str(), "Ana");
        let _ = (std::fs::remove_file(path_a), std::fs::remove_file(path_b));
    }

    #[test]
    fn an_import_never_takes_a_card_or_a_note_for_a_login_or_for_another() {
        let (path, mut vault) = temp_vault();
        vault.create("correct horse battery", KdfParams::cheap_for_tests()).unwrap();
        let item = |kind: &str, title: &str, notes: &str, fields: Vec<Field>| Entry {
            kind: kind.into(),
            title: title.into(),
            notes: notes.into(),
            fields,
            ..Entry::default()
        };
        let file = || {
            vec![
                Entry { title: "Bank".into(), username: "me".into(), ..Entry::default() },
                item("card", "Bank", "", vec![Field::own("card.number", "4111111111111111"), Field::named("PIN", "1", true)]),
                item("card", "Bank", "", vec![Field::own("card.number", "5555555555554444")]),
                item("note", "Bank", "one", Vec::new()),
                item("note", "Bank", "two", Vec::new()),
            ]
        };
        assert_eq!(vault.add_all(file()).unwrap(), Added { added: 5, completed: 0, same: 0 });
        assert_eq!(vault.add_all(file()).unwrap(), Added { added: 0, completed: 0, same: 5 }, "again adds nothing");
        // What a card lacks is filled in, as for a login.
        let more = item("card", "Bank", "", vec![Field::own("card.number", "5555555555554444"), Field::own("card.cvv", "123")]);
        assert_eq!(vault.add_all(vec![more]).unwrap(), Added { added: 0, completed: 1, same: 0 });
        assert_eq!(vault.logins().unwrap().count(), 1);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn reused_passwords_are_flagged_and_deletions_are_kept_for_the_sync() {
        let (path, mut vault) = temp_vault();
        vault.create("m", KdfParams::cheap_for_tests()).unwrap();
        let a = vault.save(&input("A", "same")).unwrap();
        vault.save(&input("B", "same")).unwrap();
        assert!(vault.summaries().unwrap().iter().all(|s| s.reused));
        vault.save(&input("C", "other")).unwrap();
        let shared = vault.shared_passwords().unwrap();
        assert_eq!((shared.len(), shared[0].len()), (1, 2));
        vault.delete(&a).unwrap();
        let record = vault
            .file
            .as_ref()
            .unwrap()
            .records
            .iter()
            .find(|r| r.id == a)
            .unwrap();
        assert!(record.deleted && !record.ciphertext.is_empty() && record.revision == 2, "a sealed deletion");
        assert_eq!(vault.summaries().unwrap().len(), 2);
        assert!(vault.shared_passwords().unwrap().is_empty());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn one_logins_summary_is_the_same_as_in_the_whole_list() {
        let (path, mut vault) = temp_vault();
        vault.create("m", KdfParams::cheap_for_tests()).unwrap();
        let a = vault.save(&input("A", "same")).unwrap();
        vault.save(&input("B", "same")).unwrap();
        let c = vault.save(&input("C", "only")).unwrap();
        for summary in vault.summaries().unwrap() {
            // As the page receives it.
            let one = vault.summary(&summary.id).unwrap().unwrap();
            assert_eq!(serde_json::to_value(one).unwrap(), serde_json::to_value(&summary).unwrap());
        }
        assert!(vault.summary(&a).unwrap().unwrap().reused);
        assert!(!vault.summary(&c).unwrap().unwrap().reused);
        assert!(vault.summary("missing").unwrap().is_none());
        let _ = std::fs::remove_file(path);
    }

    /// What the account would hold after `vault` sent everything.
    fn account_copy(vault: &Vault) -> (RemoteHeader, Vec<RemoteItem>) {
        let (header, _) = vault.sync_header().unwrap();
        let items = vault.file.as_ref().unwrap().records.iter().map(RemoteItem::from_record).collect();
        (header, items)
    }

    /// An edit of the entry `id`.
    fn changed(id: &str, title: &str, password: &str) -> EntryInput {
        let mut edit = input(title, password);
        edit.id = Some(id.into());
        edit
    }

    /// The account takes everything `vault` has to send.
    fn send_all(vault: &mut Vault) {
        let sent: Vec<Record> = vault.file.as_ref().unwrap().records.iter().filter(|r| r.dirty).cloned().collect();
        vault.mark_pushed_many(&sent.iter().collect::<Vec<_>>()).unwrap();
    }

    fn record(vault: &Vault, id: &str) -> Record {
        vault.file.as_ref().unwrap().records.iter().find(|r| r.id == id).unwrap().clone()
    }

    #[test]
    fn a_passkey_added_here_and_a_password_changed_there_both_stay() {
        let TwoDevices { path_a, mut a, path_b, mut b, id, .. } = two_devices("shared master");
        assert!(record(&a, &id).base.is_none(), "nothing to tell apart while both have the same");
        let key = crate::passkeys::Passkey { credential_id: "Y3JlZA".into(), rp_id: "example.com".into(), ..Default::default() };
        a.add_passkey(Some(&id), key, "Mail", "https://example.com").unwrap();
        let bare = super::super::totp::Totp::parse("JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP").unwrap();
        a.set_totp(&id, &bare).unwrap();
        assert!(record(&a, &id).base.is_some());
        // Later, and sent first: a new password, and the website taken out.
        let mut on_b = input("Mail", "from-b");
        on_b.id = Some(id.clone());
        on_b.urls = Vec::new();
        b.save(&on_b).unwrap();
        b.unlocked.as_mut().unwrap().entries.get_mut(&id).unwrap().updated_at += 60;
        let later = (*b.unlocked.as_ref().unwrap().entries[&id]).clone();
        b.put(&id, later).unwrap();
        send_all(&mut b);
        let (_, items) = account_copy(&b);

        let out = a.merge(items).unwrap().outgoing;
        assert_eq!(a.password(&id).unwrap().as_str(), "from-b");
        let summary = a.summary(&id).unwrap().unwrap();
        assert!(summary.has_totp && summary.passkeys.len() == 1, "what was added here is still there");
        assert!(summary.urls.is_empty(), "what was removed there stays removed");
        assert_eq!(a.history(&id).unwrap()[0].password, "p1");
        // B gets the joined entry back as it is.
        b.merge(out.iter().map(RemoteItem::from_record).collect()).unwrap();
        assert_eq!(b.summary(&id).unwrap().unwrap().passkeys.len(), 1);
        send_all(&mut a);
        assert!(record(&a, &id).base.is_none());
        let _ = (std::fs::remove_file(path_a), std::fs::remove_file(path_b));
    }

    #[test]
    fn an_edit_made_while_the_one_before_it_was_sent_is_compared_with_that_one() {
        let TwoDevices { path_a, mut a, path_b, id, .. } = two_devices("shared master");
        let change = |password: &str| changed(&id, "Mail", password);
        a.save(&change("p2")).unwrap();
        let sent = record(&a, &id);
        a.save(&change("p3")).unwrap();
        a.mark_pushed_many(&[&sent]).unwrap();
        let waiting = record(&a, &id);
        assert!(waiting.dirty);
        assert_eq!((waiting.base_revision, waiting.base.as_ref()), (Some(sent.revision), Some(&sent.ciphertext)));
        let _ = (std::fs::remove_file(path_a), std::fs::remove_file(path_b));
    }

    #[test]
    fn a_deleted_login_can_be_brought_back_on_the_device_that_had_it() {
        let TwoDevices { path_a, mut a, path_b, mut b, id, .. } = two_devices("shared master");
        a.delete(&id).unwrap();
        let listed = a.deleted().unwrap();
        assert_eq!((listed.len(), listed[0].title.as_str(), listed[0].id.as_str()), (1, "Mail", id.as_str()));
        assert!(!std::fs::read_to_string(&path_a).unwrap().contains("Mail"), "still sealed");
        send_all(&mut a);
        // The other device deletes it too, and keeps it for a while as well.
        let (_, items) = account_copy(&a);
        b.merge(items).unwrap();
        assert!(b.password(&id).is_err());
        assert_eq!(b.deleted().unwrap().len(), 1);

        assert_eq!(b.restore_deleted(std::slice::from_ref(&id)).unwrap(), 1);
        assert_eq!(b.password(&id).unwrap().as_str(), "p1");
        assert!(b.deleted().unwrap().is_empty());
        let (_, items) = account_copy(&b);
        send_all(&mut b);
        a.merge(items).unwrap();
        assert_eq!(a.password(&id).unwrap().as_str(), "p1", "back everywhere");

        // After its time it is gone, and before it when the user says so.
        a.delete(&id).unwrap();
        a.file.as_mut().unwrap().trash[0].deleted_at -= KEEP_DELETED + 1;
        assert!(a.deleted().unwrap().is_empty());
        a.lock();
        a.unlock("shared master").unwrap();
        assert!(a.file.as_ref().unwrap().trash.is_empty());
        b.delete(&id).unwrap();
        assert_eq!(b.forget_deleted(None).unwrap(), 1);
        assert!(b.deleted().unwrap().is_empty() && b.restore_deleted(&[id]).unwrap() == 0);
        let _ = (std::fs::remove_file(path_a), std::fs::remove_file(path_b));
    }

    #[test]
    fn an_edit_that_loses_to_a_later_deletion_is_kept_with_the_deleted() {
        let TwoDevices { path_a, mut a, path_b, mut b, id, .. } = two_devices("shared master");
        a.save(&changed(&id, "Mail", "edited here")).unwrap();
        a.unlocked.as_mut().unwrap().entries.get_mut(&id).unwrap().updated_at -= 100;
        b.delete(&id).unwrap();
        send_all(&mut b);
        let (_, items) = account_copy(&b);
        a.merge(items).unwrap();
        assert!(a.password(&id).is_err(), "the later deletion stands");
        a.restore_deleted(std::slice::from_ref(&id)).unwrap();
        assert_eq!(a.password(&id).unwrap().as_str(), "edited here");
        let _ = (std::fs::remove_file(path_a), std::fs::remove_file(path_b));
    }

    #[test]
    fn a_new_recovery_code_replaces_the_old_one_everywhere() {
        let TwoDevices { path_a, mut a, path_b, mut b, code: old, .. } = two_devices("shared master");
        assert!(a.new_recovery_code("guess").is_err());
        let first = a.new_recovery_code("shared master").unwrap();
        let before = a.sync_header().unwrap();
        // Shown and not taken: nothing changes, and the one shown last counts.
        let new = a.new_recovery_code("shared master").unwrap();
        assert_eq!(a.sync_header().unwrap(), before);
        a.use_new_recovery_code().unwrap();
        assert!(a.use_new_recovery_code().is_err(), "once");
        let (sent, dirty) = a.sync_header().unwrap();
        assert!(dirty);
        a.header_synced(&sent).unwrap();

        assert_eq!(b.take_header(sent.clone()).unwrap(), HeaderStep::Taken);
        assert_eq!(b.sync_header().unwrap(), (sent.clone(), false));
        for vault in [&mut a, &mut b] {
            vault.lock();
            for wrong in [&old, &first] {
                assert!(vault.recover(wrong, "another master", KdfParams::cheap_for_tests()).is_err());
            }
            vault.retry_at = None;
        }
        b.recover(&new, "third master", KdfParams::cheap_for_tests()).unwrap();
        // The account hands the earlier header back: neither its password nor its code returns.
        assert_eq!(b.take_header(before.0).unwrap(), HeaderStep::Held);
        b.lock();
        assert!(b.recover(&old, "another master", KdfParams::cheap_for_tests()).is_err());
        let _ = (std::fs::remove_file(path_a), std::fs::remove_file(path_b));
    }

    #[test]
    fn an_older_myle_that_changes_the_master_password_does_not_bring_the_old_code_back() {
        let TwoDevices { path_a, mut a, path_b, mut b, code: old, first, id } = two_devices("shared master");
        let new = a.new_recovery_code("shared master").unwrap();
        a.use_new_recovery_code().unwrap();
        let sent = a.sync_header().unwrap().0;
        a.header_synced(&sent).unwrap();

        // B runs an older MYLE. It keeps the recovery wrap it has, and seals no count of codes. Its new master password goes up.
        let key = b.key_copy().unwrap();
        let kdf = KdfParams::cheap_for_tests();
        let wrapped_key = crypto::wrap(&crypto::derive("second master", &kdf).unwrap(), MASTER_AAD, &key).unwrap();
        let mut older = RemoteHeader { kdf, wrapped_key, ..first.clone() };
        older.header_seal = Some(crypto::seal(&key, &header_aad(&older), br#"{"epoch":2}"#).unwrap());

        // A takes the password, keeps its code, and has the account corrected.
        assert_eq!(a.take_header(older.clone()).unwrap(), HeaderStep::Taken);
        let (corrected, to_send) = a.sync_header().unwrap();
        assert!(to_send);
        assert_eq!((&corrected.wrapped_key, &corrected.recovery_wrapped_key), (&older.wrapped_key, &sent.recovery_wrapped_key));
        a.header_synced(&corrected).unwrap();
        a.lock();
        a.unlock("second master").unwrap();

        // The older MYLE leaves the corrected header as it is, so nothing goes back and forth; a device new to the account gets both.
        assert_eq!(a.take_header(corrected.clone()).unwrap(), HeaderStep::Nothing);
        assert!(!a.sync_header().unwrap().1);
        let (path_c, mut c) = temp_vault();
        c.adopt(corrected, account_copy(&a).1).unwrap();
        assert!(c.recover(&old, "third master", KdfParams::cheap_for_tests()).is_err());
        c.recover(&new, "third master", KdfParams::cheap_for_tests()).unwrap();
        assert_eq!(c.password(&id).unwrap().as_str(), "p1");
        let _ = (std::fs::remove_file(path_a), std::fs::remove_file(path_b), std::fs::remove_file(path_c));
    }

    #[test]
    fn a_locked_device_takes_a_new_recovery_code_when_next_opened() {
        let TwoDevices { path_a, mut a, path_b, mut b, .. } = two_devices("shared master");
        a.new_recovery_code("shared master").unwrap();
        a.use_new_recovery_code().unwrap();
        let sent = a.sync_header().unwrap().0;
        b.lock();
        assert_eq!(b.take_header(sent.clone()).unwrap(), HeaderStep::Held);
        b.unlock("shared master").unwrap();
        assert_eq!(b.sync_header().unwrap(), (sent.clone(), false));
        // One made without the vault key is dropped then, not used.
        b.lock();
        let forged = RemoteHeader { recovery_wrapped_key: "garbage".into(), ..sent.clone() };
        assert_eq!(b.take_header(forged.clone()).unwrap(), HeaderStep::Held);
        b.unlock("shared master").unwrap();
        assert_eq!(b.sync_header().unwrap().0, sent);
        assert_eq!(b.take_header(forged).unwrap(), HeaderStep::Nothing);
        assert_eq!(on_disk(&path_b).pending_header, None);
        let _ = (std::fs::remove_file(path_a), std::fs::remove_file(path_b));
    }

    #[test]
    fn a_new_code_here_and_a_new_master_password_there_are_joined_before_sending() {
        let TwoDevices { path_a, mut a, path_b, mut b, id, .. } = two_devices("first master");
        b.change_master("first master", "second master", KdfParams::cheap_for_tests()).unwrap();
        let in_account = b.sync_header().unwrap().0;
        let code = a.new_recovery_code("first master").unwrap();
        a.use_new_recovery_code().unwrap();
        a.join_header(&in_account).unwrap();
        let joined = a.sync_header().unwrap().0;
        assert_eq!(joined.wrapped_key, in_account.wrapped_key);
        assert_ne!(joined.recovery_wrapped_key, in_account.recovery_wrapped_key);
        b.header_synced(&in_account).unwrap();
        assert_eq!(b.take_header(joined).unwrap(), HeaderStep::Taken);
        for vault in [&mut a, &mut b] {
            vault.lock();
            assert!(vault.unlock("first master").is_err());
            vault.unlock("second master").unwrap();
            vault.lock();
            vault.recover(&code, "third master", KdfParams::cheap_for_tests()).unwrap();
            assert_eq!(vault.password(&id).unwrap().as_str(), "p1");
        }
        // A master password changed here is this device's to send, whatever the account got meanwhile.
        let before = a.sync_header().unwrap().0.wrapped_key;
        a.join_header(&in_account).unwrap();
        assert_eq!(a.sync_header().unwrap().0.wrapped_key, before);
        let _ = (std::fs::remove_file(path_a), std::fs::remove_file(path_b));
    }

    /// A vault in a folder of its own, so its copies can be told apart.
    fn vault_in_a_folder() -> (PathBuf, PathBuf, Vault) {
        let dir = std::env::temp_dir().join(format!("myle-vault-test-{}", uuid::Uuid::new_v4()));
        let path = dir.join("passwords.vault");
        let vault = Vault::open(path.clone()).unwrap();
        (dir, path, vault)
    }

    #[test]
    fn a_damaged_vault_file_opens_from_its_last_copy() {
        let (dir, path, mut vault) = vault_in_a_folder();
        vault.create("master one", KdfParams::cheap_for_tests()).unwrap();
        let id = vault.save(&input("Mail", "p1")).unwrap();
        vault.save(&changed(&id, "Mail", "p2")).unwrap();
        drop(vault);
        std::fs::write(&path, vec![0u8; 512]).unwrap();
        let mut vault = Vault::open(path.clone()).unwrap();
        assert_eq!(vault.status(), Status::Locked);
        assert!(matches!(vault.status_info().mishap, Some(Mishap::Restored(at)) if at > 0));
        vault.unlock("master one").unwrap();
        assert_eq!(vault.password(&id).unwrap().as_str(), "p1", "as it was before the last change");
        assert!(Vault::open(path.clone()).unwrap().status_info().mishap.is_none(), "put right on disk");

        // A file from a newer MYLE is not damaged: it is left alone.
        std::fs::write(&path, br#"{"version":99,"something":"else"}"#).unwrap();
        assert!(Vault::open(path.clone()).err().unwrap().contains("newer version"));
        assert!(std::fs::read_to_string(&path).unwrap().contains("99"));

        // Nothing to go back to: it says so, keeps the file, and a vault can come from the account.
        store::forget_copies(&path);
        std::fs::write(&path, b"garbage").unwrap();
        let vault = Vault::open(path.clone()).unwrap();
        assert_eq!((vault.status(), vault.status_info().mishap), (Status::New, Some(Mishap::Lost)));
        assert!(store::copies(&path).iter().any(|copy| std::fs::read(copy).is_ok_and(|bytes| bytes == b"garbage")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn earlier_copies_do_not_open_with_a_master_password_that_was_changed() {
        let (dir, path, mut vault) = vault_in_a_folder();
        vault.create("first master", KdfParams::cheap_for_tests()).unwrap();
        vault.save(&input("Mail", "p1")).unwrap();
        vault.save(&input("Bank", "p2")).unwrap();
        vault.change_master("first master", "second master", KdfParams::cheap_for_tests()).unwrap();
        let kept: Vec<_> = store::copies(&path).into_iter().filter(|copy| copy.exists()).collect();
        assert_eq!(kept.len(), 1, "one to go back to");
        std::fs::remove_file(&path).unwrap();
        let mut back = Vault::open(path.clone()).unwrap();
        assert!(back.unlock("first master").is_err());
        back.unlock("second master").unwrap();
        assert_eq!(back.summaries().unwrap().len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_import_gives_a_login_the_vault_has_only_what_it_lacks() {
        let (path, mut vault) = temp_vault();
        vault.create("m", KdfParams::cheap_for_tests()).unwrap();
        let mut mine = input("My mail", "p1");
        mine.notes = Some("mine".into());
        let id = vault.save(&mine).unwrap();
        // The same login under the name another program gave it.
        let from_file = Entry {
            title: "example.com".into(),
            username: "ME@example.com".into(),
            password: "p1".into(),
            urls: vec!["https://www.example.com/login?next=%2F".into()],
            notes: "theirs".into(),
            totp: "otpauth://totp/x?secret=HXDMVJECJJWSRB3HWIZR4IFUGFTMXBOZ".into(),
            history: vec![OldPassword { password: "p0".into(), changed_at: 5 }],
            ..Entry::default()
        };
        assert_eq!(vault.add_all(vec![from_file.clone()]).unwrap(), Added { added: 0, completed: 1, same: 0 });
        let entry = (*vault.unlocked().unwrap().entries[&id]).clone();
        assert_eq!((entry.title.as_str(), entry.notes.as_str(), entry.urls.len()), ("My mail", "mine", 1));
        assert!(!entry.totp.is_empty() && entry.history[0].password == "p0");
        assert_eq!(vault.add_all(vec![from_file]).unwrap(), Added { added: 0, completed: 0, same: 1 }, "again changes nothing");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_login_not_saved_yet_outlives_a_lock_and_only_this_vault_reads_it() {
        let (dir, path, mut vault) = vault_in_a_folder();
        vault.create("master one", KdfParams::cheap_for_tests()).unwrap();
        assert!(vault.draft().unwrap().is_none());
        vault.keep_draft(Some(r#"{"password":"half typed"}"#)).unwrap();
        vault.lock();
        assert!(vault.draft().is_err() && vault.keep_draft(None).is_err());
        assert!(!std::fs::read_to_string(Beside::Draft.path(&vault.path)).unwrap().contains("half typed"));
        let mut vault = Vault::open(path).unwrap();
        vault.unlock("master one").unwrap();
        assert_eq!(vault.draft().unwrap().unwrap().as_str(), r#"{"password":"half typed"}"#);
        vault.unlocked.as_mut().unwrap().key = Key::random();
        assert!(vault.draft().unwrap().is_none(), "another vault's");
        vault.keep_draft(None).unwrap();
        assert!(!Beside::Draft.path(&vault.path).exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn many_logins_move_or_go_together() {
        let (path, mut vault) = temp_vault();
        vault.create("m", KdfParams::cheap_for_tests()).unwrap();
        let ids: Vec<String> = ["A", "B", "C"].iter().map(|title| vault.save(&input(title, "p")).unwrap()).collect();
        assert_eq!(vault.move_to_folder(&ids[..2], " Work ").unwrap(), 2);
        assert_eq!(vault.move_to_folder(&ids, "Work").unwrap(), 1, "two are there already");
        assert!(vault.summaries().unwrap().iter().all(|s| s.folder == "Work"));
        assert_eq!(vault.move_to_folder(&ids[..1], "").unwrap(), 1);
        assert_eq!(vault.delete_many(&ids[1..]).unwrap(), 2);
        assert_eq!(vault.summaries().unwrap().len(), 1);
        assert_eq!(vault.deleted().unwrap().len(), 2);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_password_is_as_old_as_its_last_change() {
        let (path, mut vault) = temp_vault();
        vault.create("m", KdfParams::cheap_for_tests()).unwrap();
        let id = vault.save(&input("Mail", "p1")).unwrap();
        let entry = vault.unlocked.as_mut().unwrap().entries.get_mut(&id).unwrap();
        entry.created_at = 100;
        assert_eq!(vault.summary(&id).unwrap().unwrap().password_since, 100);
        vault.save(&changed(&id, "Mail, renamed", "p1")).unwrap();
        assert_eq!(vault.summary(&id).unwrap().unwrap().password_since, 100, "a new name is not a new password");
        vault.save(&changed(&id, "Mail", "p2")).unwrap();
        assert!(vault.summary(&id).unwrap().unwrap().password_since > 100);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn each_password_is_rated_once_until_it_changes() {
        let (path, mut vault) = temp_vault();
        vault.create("m", KdfParams::cheap_for_tests()).unwrap();
        let id = vault.save(&input("Mail", "kX9$vQ2#mL7p")).unwrap();
        assert_eq!(vault.summaries().unwrap()[0].strength, Strength::Strong);
        assert_eq!(vault.unlocked().unwrap().strengths.len(), 1);
        vault.save(&changed(&id, "Mail", "example2024")).unwrap();
        assert!(vault.unlocked().unwrap().strengths.is_empty());
        assert_eq!(vault.summaries().unwrap()[0].strength, Strength::Weak, "made of its own site's name");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_reordered_snapshot_updates_first_matching_records_and_new_repeated_ids() {
        let (path, mut vault) = temp_vault();
        vault.create("fixture master", KdfParams::cheap_for_tests()).unwrap();
        let key = vault.unlocked.as_ref().unwrap().key.clone();
        let mut entry = Entry { title: "Fixture".into(), password: "original fixture".into(), ..Entry::default() };
        for i in 0..4096 {
            let id = format!("fixture-{i}");
            let mut record = sealed(&key, &id, Some(&entry), 1, 0).unwrap();
            record.dirty = false;
            record.base_revision = Some(1);
            vault.unlocked.as_mut().unwrap().set(&id, Some(entry.clone()));
            vault.file.as_mut().unwrap().records.push(record);
        }
        // Preserve the old first-match behavior even for a duplicate local ID.
        let duplicate = vault.file.as_ref().unwrap().records[0].clone();
        vault.file.as_mut().unwrap().records.push(duplicate);
        let mut remote: Vec<RemoteItem> = vault.file.as_ref().unwrap().records[..4096].iter().rev().map(RemoteItem::from_record).collect();
        entry.password = "updated fixture".into();
        let changed = sealed(&key, "fixture-0", Some(&entry), 2, 1).unwrap();
        *remote.last_mut().unwrap() = RemoteItem::from_record(&changed);
        // A new ID appearing twice must resolve to the one newly added record.
        let first = sealed(&key, "new-fixture", Some(&entry), 1, 0).unwrap();
        entry.password = "newer fixture".into();
        let second = sealed(&key, "new-fixture", Some(&entry), 2, 1).unwrap();
        remote.extend([RemoteItem::from_record(&first), RemoteItem::from_record(&second)]);
        let started = Instant::now();
        let merged = vault.merge(remote).unwrap();
        eprintln!("4096-record reordered merge: {:?}", started.elapsed());
        assert!(merged.outgoing.is_empty());
        assert_eq!(merged.rejected, 0);
        let records = &vault.file.as_ref().unwrap().records;
        assert_eq!(records.len(), 4098);
        assert_eq!(records[0].revision, 2);
        assert_eq!(records[4096].revision, 1, "the duplicate after the first match stays untouched");
        assert_eq!(records[4097].revision, 2);
        assert_eq!(vault.password("fixture-0").unwrap().as_str(), "updated fixture");
        assert_eq!(vault.password("new-fixture").unwrap().as_str(), "newer fixture");
        drop(vault);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_second_pc_takes_the_account_vault_and_opens_it_with_the_same_master_password() {
        let (path_a, mut a) = temp_vault();
        a.create("shared master", KdfParams::cheap_for_tests()).unwrap();
        let id = a.save(&input("Mail", "p1")).unwrap();
        send_all(&mut a);
        let (header, items) = account_copy(&a);

        let (path_b, mut b) = temp_vault();
        b.adopt(header, items).unwrap();
        assert_eq!(b.status(), Status::Locked);
        b.unlock("shared master").unwrap();
        assert_eq!(b.password(&id).unwrap().as_str(), "p1");
        let _ = std::fs::remove_file(path_a);
        let _ = std::fs::remove_file(path_b);
    }

    #[test]
    fn an_entry_changed_on_two_pcs_keeps_the_newer_and_both_passwords() {
        let (path_a, mut a) = temp_vault();
        a.create("m", KdfParams::cheap_for_tests()).unwrap();
        let id = a.save(&input("Mail", "first")).unwrap();
        send_all(&mut a);
        let (header, items) = account_copy(&a);
        let (path_b, mut b) = temp_vault();
        b.adopt(header, items).unwrap();
        b.unlock("m").unwrap();

        // B changes it and sends it first; A changes it too, a little later.
        let mut on_b = input("Mail", "from-b");
        on_b.id = Some(id.clone());
        b.save(&on_b).unwrap();
        send_all(&mut b);
        let (_, b_items) = account_copy(&b);
        let mut on_a = input("Mail", "from-a");
        on_a.id = Some(id.clone());
        a.save(&on_a).unwrap();
        // Make A's edit clearly the newer one.
        a.file.as_mut().unwrap().records[0].updated_at += 10;

        // Locked, A cannot merge: it waits, still to be sent.
        a.lock();
        let waiting = a.merge(b_items.clone()).unwrap().outgoing;
        assert!(waiting.iter().any(|r| r.id == id && r.revision == 2 && r.base_revision == Some(1)));

        a.unlock("m").unwrap();
        let out = a.merge(b_items).unwrap().outgoing;
        let merged = out.iter().find(|r| r.id == id).unwrap();
        assert_eq!((merged.revision, merged.base_revision), (3, Some(2)));
        assert_eq!(a.password(&id).unwrap().as_str(), "from-a");
        let history: Vec<String> = a.history(&id).unwrap().into_iter().map(|h| h.password).collect();
        assert!(history.contains(&"from-b".to_string()), "{history:?}");
        let _ = std::fs::remove_file(path_a);
        let _ = std::fs::remove_file(path_b);
    }

    #[test]
    fn a_deletion_and_a_new_entry_from_the_account_arrive() {
        let (path_a, mut a) = temp_vault();
        a.create("m", KdfParams::cheap_for_tests()).unwrap();
        let keep = a.save(&input("Keep", "1")).unwrap();
        let gone = a.save(&input("Gone", "2")).unwrap();
        send_all(&mut a);
        let (header, items) = account_copy(&a);
        let (path_b, mut b) = temp_vault();
        b.adopt(header, items).unwrap();
        b.unlock("m").unwrap();

        a.delete(&gone).unwrap();
        let added = a.save(&input("Added", "3")).unwrap();
        send_all(&mut a);
        let (_, items) = account_copy(&a);
        assert!(b.merge(items).unwrap().outgoing.is_empty(), "nothing of B's to send");
        let titles: Vec<String> = b.summaries().unwrap().into_iter().map(|s| s.title).collect();
        assert_eq!(titles.len(), 2);
        assert!(b.password(&keep).is_ok() && b.password(&added).is_ok() && b.password(&gone).is_err());
        let _ = std::fs::remove_file(path_a);
        let _ = std::fs::remove_file(path_b);
    }

    #[test]
    fn wrong_master_passwords_slow_down_and_the_export_asks_again() {
        let (path, mut vault) = temp_vault();
        vault.create("right master!", KdfParams::cheap_for_tests()).unwrap();
        vault.lock();
        for _ in 0..FREE_TRIES {
            assert_eq!(vault.unlock("wrong").unwrap_err(), "Wrong master password.");
        }
        // Now even the right one has to wait.
        assert!(vault.unlock("right master!").unwrap_err().starts_with("Too many wrong tries"));
        vault.retry_at = None;
        vault.unlock("right master!").unwrap();
        assert_eq!(vault.failed_tries, 0);
        // Open, but an export still needs the master password.
        assert!(vault.verify_master("guess").is_err());
        assert!(vault.verify_master("right master!").is_ok());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn nothing_from_the_account_is_taken_in_while_locked() {
        let (path_a, mut a) = temp_vault();
        a.create("m", KdfParams::cheap_for_tests()).unwrap();
        a.save(&input("Mail", "p")).unwrap();
        send_all(&mut a);
        let (header, items) = account_copy(&a);
        let (path_b, mut b) = temp_vault();
        b.adopt(header, items).unwrap();
        b.unlock("m").unwrap();
        let added = b.save(&input("New", "x")).unwrap();
        send_all(&mut b);
        let (_, from_b) = account_copy(&b);

        a.lock();
        let merged = a.merge(from_b.clone()).unwrap();
        assert!(merged.outgoing.is_empty() && merged.rejected == 0);
        a.unlock("m").unwrap();
        assert!(a.password(&added).is_err(), "not taken in while locked");
        a.merge(from_b).unwrap();
        assert_eq!(a.password(&added).unwrap().as_str(), "x");
        let _ = std::fs::remove_file(path_a);
        let _ = std::fs::remove_file(path_b);
    }

    #[test]
    fn forged_entries_and_deletions_from_the_account_are_refused() {
        let (path, mut vault) = temp_vault();
        vault.create("m", KdfParams::cheap_for_tests()).unwrap();
        let id = vault.save(&input("Bank", "secret")).unwrap();
        send_all(&mut vault);

        // Someone with the account but not the key: a "deletion" and a new
        // entry of their own.
        let forged_delete = RemoteItem {
            id: id.clone(),
            revision: 5,
            deleted: true,
            ciphertext: String::new(),
            updated_at: now(),
        };
        let forged_new = RemoteItem {
            id: uuid::Uuid::new_v4().to_string(),
            revision: 1,
            deleted: false,
            ciphertext: crypto::seal(&Key::random(), &entry_aad("x", 1), b"{}").unwrap(),
            updated_at: now(),
        };
        let merged = vault.merge(vec![forged_delete, forged_new]).unwrap();
        assert_eq!(merged.rejected, 2);
        assert_eq!(vault.password(&id).unwrap().as_str(), "secret", "still there");
        assert_eq!(vault.summaries().unwrap().len(), 1, "the forged entry is not shown");
        // This PC's version goes back over the forged row, one revision up.
        let resend = merged.outgoing.iter().find(|r| r.id == id).unwrap();
        assert_eq!((resend.revision, resend.base_revision, resend.deleted), (6, Some(5), false));

        // A real deletion (sealed with the key) is taken in.
        let (_, before) = account_copy(&vault);
        vault.delete(&id).unwrap();
        let deletion = vault.file.as_ref().unwrap().records.iter().find(|r| r.id == id).unwrap().clone();
        assert!(deletion.deleted && !deletion.ciphertext.is_empty(), "sealed");
        let (path_b, mut other) = temp_vault();
        let (header, _) = vault.sync_header().unwrap();
        other.adopt(header, before).unwrap();
        other.unlock("m").unwrap();
        assert!(other.password(&id).is_ok());
        let merged = other.merge(vec![RemoteItem::from_record(&deletion)]).unwrap();
        assert_eq!(merged.rejected, 0);
        assert!(other.password(&id).is_err(), "deleted there too");
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(path_b);
    }

    #[test]
    fn a_damaged_entry_does_not_keep_the_vault_shut() {
        let (path, mut vault) = temp_vault();
        vault.create("m", KdfParams::cheap_for_tests()).unwrap();
        let good = vault.save(&input("Good", "1")).unwrap();
        let bad = vault.save(&input("Bad", "2")).unwrap();
        vault.lock();
        let record = vault.file.as_mut().unwrap().records.iter_mut().find(|r| r.id == bad).unwrap();
        record.ciphertext = crypto::seal(&Key::random(), &entry_aad(&bad, record.revision), b"{}").unwrap();
        vault.unlock("m").unwrap();
        assert_eq!(vault.damaged(), 1);
        assert_eq!(vault.password(&good).unwrap().as_str(), "1");
        assert!(vault.password(&bad).is_err());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn the_websites_never_asked_about_are_kept_apart_from_the_logins_and_joined_across_devices() {
        let (path, mut a) = temp_vault();
        a.create("m", KdfParams::cheap_for_tests()).unwrap();
        a.save(&input("Site", "p")).unwrap();
        a.set_never("Shop.example", true).unwrap();
        a.set_never("shop.example", true).unwrap();
        assert_eq!(a.never_sites().unwrap(), ["shop.example"]);
        assert_eq!((a.summaries().unwrap().len(), a.live_count(), a.all_entries().unwrap().len()), (1, 1, 1));
        assert!(!std::fs::read_to_string(&path).unwrap().contains("shop.example"), "sealed like everything else");

        // A second device takes the account's vault; then each adds one of its own.
        let (header, _) = a.sync_header().unwrap();
        let items: Vec<RemoteItem> = a.merge(Vec::new()).unwrap().outgoing.iter().map(RemoteItem::from_record).collect();
        let sent = a.merge(Vec::new()).unwrap().outgoing;
        a.mark_pushed_many(&sent.iter().collect::<Vec<_>>()).unwrap();
        let (other, mut b) = temp_vault();
        b.adopt(header, items).unwrap();
        b.unlock("m").unwrap();
        assert_eq!(b.never_sites().unwrap(), ["shop.example"]);
        a.set_never("news.example", true).unwrap();
        b.set_never("forum.example", true).unwrap();
        let from_a: Vec<RemoteItem> = a.merge(Vec::new()).unwrap().outgoing.iter().map(RemoteItem::from_record).collect();
        b.merge(from_a).unwrap();
        let mut both = b.never_sites().unwrap();
        both.sort();
        assert_eq!(both, ["forum.example", "news.example", "shop.example"]);

        // It outlives "Delete all passwords", and is never among the deleted.
        a.delete_all(true).unwrap();
        assert_eq!(a.never_sites().unwrap().len(), 2);
        assert_eq!(a.deleted().unwrap().len(), 1);
        for file in [path, other] {
            let _ = std::fs::remove_file(file);
        }
    }

    #[test]
    fn only_the_user_keeps_the_vault_open() {
        let (path, mut vault) = temp_vault();
        vault.create("m", KdfParams::cheap_for_tests()).unwrap();
        let id = vault.save(&input("Site", "p")).unwrap();
        let before = Instant::now() - Duration::from_secs(600);
        vault.last_used = before;
        // What the browser or the sync does leaves the idle clock alone.
        vault.summaries().unwrap();
        vault.password(&id).unwrap();
        assert_eq!(vault.last_used, before);
        vault.touch();
        assert!(vault.last_used > before);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn time_asleep_counts_toward_the_idle_lock() {
        let (path, mut vault) = temp_vault();
        vault.create("m", KdfParams::cheap_for_tests()).unwrap();
        vault.touch();
        assert!(vault.idle_for() < Duration::from_secs(5));
        // Asleep all night: the monotonic clock barely moved, the wall clock did.
        vault.last_used_wall = SystemTime::now() - Duration::from_secs(8 * 3600);
        assert!(vault.idle_for() >= Duration::from_secs(8 * 3600 - 5));
        // A wall clock set back does not reset the monotonic measure.
        vault.last_used = Instant::now() - Duration::from_secs(600);
        vault.last_used_wall = SystemTime::now() + Duration::from_secs(3600);
        assert!(vault.idle_for() >= Duration::from_secs(600));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn website_icons_are_kept_sealed_and_only_while_open() {
        let (path, mut vault) = temp_vault();
        vault.create("m", KdfParams::cheap_for_tests()).unwrap();
        vault.icons().unwrap().icons.insert(
            "github.com".into(),
            CachedIcon { data: Some("data:image/png;base64,AAAA".into()), at: 1, revision: 0 },
        );
        vault.save_icons().unwrap();
        let on_disk = std::fs::read_to_string(Beside::Icons.path(&vault.path)).unwrap();
        assert!(!on_disk.contains("github"), "the sites are not readable on disk");

        vault.lock();
        assert!(vault.icons().is_err(), "nothing while locked");
        vault.unlock("m").unwrap();
        assert!(vault.icons().unwrap().icons.contains_key("github.com"), "read back with the key");

        vault.forget_icons();
        assert!(!Beside::Icons.path(&vault.path).exists());
        assert!(vault.icons().unwrap().icons.is_empty());
        let _ = std::fs::remove_file(path);
    }

}

