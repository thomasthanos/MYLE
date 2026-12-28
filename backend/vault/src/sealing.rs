//! How an entry is sealed: for the user alone, or for everyone in a shared
//! vault.
//!
//! The user's own are sealed with the vault key, and that they open at all
//! says they are genuine. In a shared vault everyone holds the same key, also
//! those who may only look, so each entry and each deletion is signed as well
//! by who wrote it, over exactly what it is: which vault, which entry, which
//! revision. A device takes one in only if the vault's list of members says
//! that its writer may write.
//!
//! That list (`Roster`) is the owner's word: signed by them, sealed with the
//! vault's key, and counted, so an earlier one never comes back. When someone
//! leaves or may do less, the vault gets a new key (an `epoch`) that only the
//! others are handed, and the owner seals and signs everything again.

use std::collections::BTreeMap;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::crypto::{self, Key};
use crate::people::{Card, Person, framed};
use crate::vault::{self, Entry};

/// What someone may do in a shared vault.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    /// Made it, and decides who is in it.
    Owner,
    Edit,
    /// Also what a newer MYLE calls something else: the least there is.
    #[default]
    #[serde(other)]
    View,
}

impl Role {
    pub fn writes(self) -> bool {
        self != Self::View
    }

    /// As the account's tables have it.
    pub fn text(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Edit => "edit",
            Self::View => "view",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    #[serde(flatten)]
    pub card: Card,
    #[serde(default)]
    pub role: Role,
    #[serde(default)]
    pub since: u64,
}

/// Who is in a shared vault.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Roster {
    pub space: String,
    /// Goes up with every change: an earlier one is never taken back.
    pub version: u64,
    /// Which key the vault is sealed with.
    pub epoch: u64,
    pub name: String,
    pub members: Vec<Member>,
    /// Earlier keys something may still be sealed with, until the owner has
    /// been through all of it.
    pub(crate) older: BTreeMap<u64, Zeroizing<String>>,
}

impl Roster {
    fn about(space: &str, epoch: u64) -> String {
        framed(&["myle-roster|v1", space, &epoch.to_string()])
    }

    fn signed_text(body: &str) -> String {
        framed(&["myle-roster-signature|v1", body])
    }

    /// Signed by the owner and sealed with the vault's key: `epoch.sealed`.
    pub(crate) fn seal(&self, key: &Key, owner: &Person) -> Result<String, String> {
        let body = Zeroizing::new(serde_json::to_string(self).map_err(|e| e.to_string())?);
        let plain = Zeroizing::new(format!("{}\n{}", owner.sign(&Self::signed_text(&body)), *body));
        Ok(format!("{}.{}", self.epoch, crypto::seal(key, &Self::about(&self.space, self.epoch), plain.as_bytes())?))
    }

    /// Read back, if it is `space`'s and `owner` signed it.
    pub(crate) fn open(space: &str, sealed: &str, ring: &BTreeMap<u64, Key>, owner: &Card) -> Result<Self, String> {
        let wrong = || "The list of members was changed by someone other than its owner.".to_string();
        let (epoch, sealed) = split_epoch(sealed).ok_or_else(wrong)?;
        let key = ring.get(&epoch).ok_or("This device does not have the shared vault's new key yet.")?;
        let plain = crypto::open(key, &Self::about(space, epoch), sealed).map_err(|_| wrong())?;
        let (signature, body) = std::str::from_utf8(&plain).ok().and_then(|text| text.split_once('\n')).ok_or_else(wrong)?;
        if !owner.signed(&Self::signed_text(body), signature) {
            return Err(wrong());
        }
        let roster: Self = serde_json::from_str(body).map_err(|_| wrong())?;
        let owners: Vec<&Member> = roster.members.iter().filter(|member| member.role == Role::Owner).collect();
        let [listed] = owners.as_slice() else { return Err(wrong()) };
        if roster.space != space || roster.epoch != epoch || !listed.card.same_keys(owner) {
            return Err(wrong());
        }
        Ok(roster)
    }

    pub(crate) fn member(&self, id: &str) -> Option<&Member> {
        self.members.iter().find(|member| member.card.id == id)
    }
}

pub(crate) fn split_epoch(sealed: &str) -> Option<(u64, &str)> {
    let (epoch, rest) = sealed.split_once('.')?;
    Some((epoch.parse().ok()?, rest))
}

/// The vault's key, handed to one member by its owner.
#[derive(Deserialize, Serialize)]
struct Grant {
    epoch: u64,
    key: String,
    signature: String,
}

fn grant_about(space: &str, member: &str, epoch: u64) -> String {
    framed(&["myle-space-key|v1", space, member, &epoch.to_string()])
}

pub(crate) fn grant(space: &str, member: &Card, epoch: u64, key: &Key, owner: &Person) -> Result<String, String> {
    let about = grant_about(space, &member.id, epoch);
    let handed = member.hand(&about, key.as_slice())?;
    let signature = owner.sign(&framed(&["myle-space-key-signature|v1", &about, &handed]));
    serde_json::to_string(&Grant { epoch, key: handed, signature }).map_err(|e| e.to_string())
}

/// The key in a grant made for `me` (an id) by `owner`, and its epoch.
pub(crate) fn open_grant(space: &str, me: &str, person: &Person, owner: &Card, text: &str) -> Result<(u64, Key), String> {
    let wrong = || "The key to this shared vault did not come from its owner.".to_string();
    let grant: Grant = serde_json::from_str(text).map_err(|_| wrong())?;
    let about = grant_about(space, me, grant.epoch);
    if !owner.signed(&framed(&["myle-space-key-signature|v1", &about, &grant.key]), &grant.signature) {
        return Err(wrong());
    }
    Ok((grant.epoch, Key::from_slice(&person.take(&about, &grant.key)?)?))
}

/// The owner's word that `member` is out: what lets their device delete its
/// copy. The account alone cannot make one.
#[derive(Deserialize, Serialize)]
struct Removal {
    removed: u64,
    signature: String,
}

fn removal_text(space: &str, member: &str, at: u64) -> String {
    framed(&["myle-space-removed|v1", space, member, &at.to_string()])
}

pub(crate) fn removal(space: &str, member: &str, at: u64, owner: &Person) -> Result<String, String> {
    serde_json::to_string(&Removal { removed: at, signature: owner.sign(&removal_text(space, member, at)) }).map_err(|e| e.to_string())
}

pub(crate) fn is_removal(space: &str, member: &str, owner: &Card, text: &str) -> bool {
    serde_json::from_str::<Removal>(text).is_ok_and(|note| owner.signed(&removal_text(space, member, note.removed), &note.signature))
}

/// All that reading and writing in a shared vault takes.
pub(crate) struct Keys {
    pub space: String,
    /// Every key this device has had, by its epoch.
    pub ring: BTreeMap<u64, Key>,
    pub roster: Roster,
    pub person: Person,
    /// The user among the members.
    pub me: String,
}

impl Keys {
    pub fn role(&self) -> Role {
        self.roster.member(&self.me).map_or(Role::View, |member| member.role)
    }

    fn name(&self) -> &str {
        self.roster.member(&self.me).map_or("", |member| &member.card.name)
    }

    fn about(&self, id: &str, revision: u64, epoch: u64, what: &str) -> String {
        framed(&["myle-shared|v1", &self.space, id, &revision.to_string(), &epoch.to_string(), what])
    }

    /// What a signature is over: the same, and the content itself.
    fn signed_text(about: &str, author: &str, body: &[u8]) -> String {
        framed(&["myle-shared-signature|v1", about, author, &B64.encode(Sha256::digest(body))])
    }

    fn seal(&self, id: &str, revision: u64, what: &str, author: Option<&str>, body: &[u8]) -> Result<String, String> {
        let epoch = self.roster.epoch;
        let key = self.ring.get(&epoch).ok_or("This device does not have the shared vault's key.")?;
        let about = self.about(id, revision, epoch, what);
        let author = author.unwrap_or(self.name()).to_string();
        let sheet = Sheet { by: self.me.clone(), signature: self.person.sign(&Self::signed_text(&about, &author, body)), author };
        let mut plain = Zeroizing::new(serde_json::to_vec(&sheet).map_err(|e| e.to_string())?);
        plain.push(b'\n');
        plain.extend_from_slice(body);
        Ok(format!("{epoch}.{}", crypto::seal(key, &about, &plain)?))
    }

    /// What is in it and who it says wrote it. `strict`: only from someone who
    /// may write, by the list of members as it is now; for what this device
    /// has already taken in, it is enough that it opens.
    fn open(&self, id: &str, revision: u64, what: &str, sealed: &str, strict: bool) -> Option<(Zeroizing<Vec<u8>>, String)> {
        let (epoch, sealed) = split_epoch(sealed)?;
        let about = self.about(id, revision, epoch, what);
        let plain = crypto::open(self.ring.get(&epoch)?, &about, sealed).ok()?;
        let end = plain.iter().position(|b| *b == b'\n')?;
        let sheet: Sheet = serde_json::from_slice(&plain[..end]).ok()?;
        let body = &plain[end + 1..];
        if strict {
            let writer = self.roster.member(&sheet.by).filter(|member| member.role.writes())?;
            if !writer.card.signed(&Self::signed_text(&about, &sheet.author, body), &sheet.signature) {
                return None;
            }
        }
        Some((Zeroizing::new(body.to_vec()), sheet.author))
    }
}

/// Goes before the content of a shared entry, on a line of its own.
#[derive(Deserialize, Serialize)]
struct Sheet {
    /// The member who sealed it, and their signature.
    by: String,
    signature: String,
    /// Who changed it last, by name: the owner seals it again after someone
    /// leaves, and it is still said who that was.
    author: String,
}

/// How the entries of one place are sealed.
#[derive(Clone)]
pub(crate) enum Sealing {
    Own(Key),
    Shared(Arc<Keys>),
}

const ENTRY: &str = "entry";
const DELETED: &str = "deleted";

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Deletion {
    deleted_at: u64,
}

impl Sealing {
    /// `author`: who changed it, when that is not the user.
    pub fn entry(&self, id: &str, revision: u64, entry: &Entry, author: Option<&str>) -> Result<String, String> {
        let plain = Zeroizing::new(serde_json::to_vec(entry).map_err(|e| e.to_string())?);
        match self {
            Self::Own(key) => crypto::seal(key, &vault::entry_aad(id, revision), &plain),
            Self::Shared(keys) => keys.seal(id, revision, ENTRY, author, &plain),
        }
    }

    pub fn deletion(&self, id: &str, revision: u64, at: u64) -> Result<String, String> {
        match self {
            Self::Own(key) => vault::seal_tombstone(key, id, revision, at),
            Self::Shared(keys) => keys.seal(id, revision, DELETED, None, &serde_json::to_vec(&Deletion { deleted_at: at }).map_err(|e| e.to_string())?),
        }
    }

    /// One this device has taken in before.
    pub fn open_entry(&self, id: &str, revision: u64, sealed: &str) -> Option<Entry> {
        self.entry_from(id, revision, sealed, false).map(|(entry, _)| entry)
    }

    /// The same, and who changed it last (in a shared vault).
    pub fn open_with_author(&self, id: &str, revision: u64, sealed: &str) -> Option<(Entry, String)> {
        self.entry_from(id, revision, sealed, false)
    }

    /// One from the account, if someone who may write made it.
    pub fn accept_entry(&self, id: &str, revision: u64, sealed: &str) -> Option<(Entry, String)> {
        self.entry_from(id, revision, sealed, true)
    }

    fn entry_from(&self, id: &str, revision: u64, sealed: &str, strict: bool) -> Option<(Entry, String)> {
        match self {
            Self::Own(key) => vault::open_entry(key, id, revision, sealed).map(|entry| (entry, String::new())),
            Self::Shared(keys) => {
                let (body, author) = keys.open(id, revision, ENTRY, sealed, strict)?;
                Some((serde_json::from_slice(&body).ok()?, author))
            }
        }
    }

    /// When a deletion from the account was made, if it is a genuine one.
    pub fn accept_deletion(&self, id: &str, revision: u64, sealed: &str, row: u64) -> Option<u64> {
        match self {
            Self::Own(key) => vault::open_tombstone(key, id, revision, sealed, row),
            Self::Shared(keys) => {
                let (body, _) = keys.open(id, revision, DELETED, sealed, true)?;
                Some(serde_json::from_slice::<Deletion>(&body).ok()?.deleted_at.min(vault::now()))
            }
        }
    }

    /// Whether this device puts its own version back over one that is not
    /// genuine. In a shared vault only the owner's does: they alone know for
    /// sure who may write.
    pub fn repairs(&self) -> bool {
        match self {
            Self::Own(_) => true,
            Self::Shared(keys) => keys.role() == Role::Owner,
        }
    }
}
