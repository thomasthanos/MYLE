//! Shared vaults: entries several people have, each in their own MYLE.
//!
//! A shared vault has a key of its own, which its owner hands to each member
//! (`people`, `sealing`), and a list of members signed by the owner. Which
//! shared vaults the user is in, and whose they are, is kept in the user's own
//! vault, sealed with it (a `Pin`): so the account can neither put them in
//! one nor say that one is somebody else's by now.
//!
//! On this device each lies in a file of its own beside the vault, sealed as
//! in the account, and opens with it. Its entries are among the user's own
//! from there on, under ids that say which vault they are in, so everything
//! that reads an entry needs to know nothing of any of this. What writes one
//! goes to its shelf (`Vault::put`).
//!
//! The account checks who may read and write as well
//! (`docs/supabase/password-spaces.sql`), but nothing here rests on it.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::crypto::{self, Key};
use crate::kinds::Field;
use crate::people::{Card, Person, clean_name, framed};
use crate::sealing::{self, Keys, Member, Role, Roster, Sealing, split_epoch};
use crate::shelf::Shelf;
use crate::store;
use crate::vault::{Among, Entry, Merged, Record, RemoteItem, Summary, Trashed, Unlocked, Vault, home_of, now, shared_id};

/// The most in one, and the most of them.
pub const MOST_ENTRIES: usize = 1000;
pub const MOST_MEMBERS: usize = 10;
pub const MOST_SPACES: usize = 10;

/// What is kept of all this among the vault's own notes (`Vault::own_field`).
const PERSON: &str = "person";
const PIN: &str = "space.";
/// The latest list of members seen of one, by its version. Apart from the pin:
/// every device counts on, and none of that may keep a vault the user has left.
const SEEN: &str = "seen.";
const FAVORITES: &str = "shared.favorites";

/// A shared vault the user is in, as their own vault remembers it.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
struct Pin {
    owner: Card,
}

/// A shared vault's file on this device.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct SpaceFile {
    version: u32,
    id: String,
    roster: String,
    /// Its keys, sealed with the user's own vault key.
    ring: String,
    pub records: Vec<Record>,
    pub trash: Vec<Trashed>,
    /// Made here, and the account does not have it yet.
    unsent: bool,
    /// The account does not give it any more, and nothing its owner signed
    /// says why: what is here stays, and is only looked at.
    gone: bool,
}

/// An open shared vault.
pub(crate) struct Space {
    file: SpaceFile,
    keys: Arc<Keys>,
    /// Who changed an entry last, by the entry's id here.
    authors: BTreeMap<String, String>,
    changed: Cell<bool>,
    /// Why the last sync could not go through with it.
    trouble: Option<String>,
}

/// A shared vault, as the page lists it.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SpaceInfo {
    pub id: String,
    pub name: String,
    pub role: Role,
    pub members: Vec<MemberInfo>,
    pub entries: usize,
    /// Changed here and not in the account yet.
    pub waiting: usize,
    pub gone: bool,
    pub trouble: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MemberInfo {
    pub id: String,
    pub name: String,
    pub role: Role,
    pub since: u64,
    pub you: bool,
}

/// What the owner changes in the list of members.
pub(crate) enum Change {
    Admit(Card, Role),
    Remove(String),
    Role(String, Role),
    Rename(String),
}

/// A changed list of members, ready for the account; in use here only once the
/// account has it (`Vault::space_apply`).
pub(crate) struct Next {
    pub roster: Roster,
    pub sealed: String,
    /// For each member, when there is a new key; else for the new one alone.
    pub grants: BTreeMap<String, String>,
    key: Option<Key>,
}

/// The folder the shared vaults lie in, next to the user's.
pub(crate) fn folder(vault: &Path) -> PathBuf {
    let stem = vault.file_stem().unwrap_or_default().to_string_lossy();
    vault.with_file_name(format!("{stem}-shared"))
}

/// A vault's id is ours: anything else is never put in a path or an address.
fn proper(id: &str) -> bool {
    uuid::Uuid::parse_str(id).is_ok() && id.len() == 36
}

fn ring_about(id: &str) -> String {
    framed(&["myle-space-ring|v1", id])
}

fn seal_ring(key: &Key, id: &str, ring: &BTreeMap<u64, Key>) -> Result<String, String> {
    let kept: BTreeMap<u64, Zeroizing<String>> = ring.iter().map(|(epoch, key)| (*epoch, key.to_text())).collect();
    crypto::seal(key, &ring_about(id), &Zeroizing::new(serde_json::to_vec(&kept).map_err(|e| e.to_string())?))
}

fn open_ring(key: &Key, id: &str, sealed: &str) -> Option<BTreeMap<u64, Key>> {
    let kept: BTreeMap<u64, Zeroizing<String>> = serde_json::from_slice(&crypto::open(key, &ring_about(id), sealed).ok()?).ok()?;
    kept.into_iter().map(|(epoch, text)| Some((epoch, Key::from_text(&text).ok()?))).collect()
}

/// Which of the members `person` is, by their keys.
fn who_am_i(person: &Person, roster: &Roster) -> Option<String> {
    let own = |member: &&Member| person.card(&member.card.id, "").is_ok_and(|card| card.same_keys(&member.card));
    roster.members.iter().find(own).map(|member| member.card.id.clone())
}

impl Space {
    fn new(file: SpaceFile, keys: Keys) -> Self {
        Self { file, keys: Arc::new(keys), authors: BTreeMap::new(), changed: Cell::new(false), trouble: None }
    }

    pub fn sealing(&self) -> Sealing {
        Sealing::Shared(self.keys.clone())
    }

    pub fn trash(&self) -> &[Trashed] {
        &self.file.trash
    }

    fn shelf(&mut self) -> Shelf<'_> {
        Shelf { sealing: Sealing::Shared(self.keys.clone()), records: &mut self.file.records, trash: &mut self.file.trash }
    }

    pub fn may_write(&self) -> Result<(), String> {
        let name = &self.keys.roster.name;
        if self.file.gone {
            return Err(format!("“{name}” is no longer shared with you: copy what you need to your own vault."));
        }
        if self.keys.role().writes() { Ok(()) } else { Err(format!("You can look at what is in “{name}”, not change it.")) }
    }

    fn live(&self) -> usize {
        self.file.records.iter().filter(|r| !r.deleted).count()
    }

    pub fn put(&mut self, item: &str, entry: &Entry) -> Result<(), String> {
        self.may_write()?;
        if !self.file.records.iter().any(|r| r.id == item && !r.deleted) && self.live() >= MOST_ENTRIES {
            return Err(format!("A shared vault holds up to {MOST_ENTRIES} entries."));
        }
        self.shelf().put(item, entry)?;
        self.authors.remove(item);
        self.changed.set(true);
        Ok(())
    }

    pub fn bury(&mut self, item: &str, at: u64) -> Result<bool, String> {
        self.may_write()?;
        self.changed.set(true);
        self.authors.remove(item);
        self.shelf().bury(item, at)
    }

    /// Forgets the deleted entries `gone` names, on this device. How many.
    pub fn forget_deleted(&mut self, gone: impl Fn(&str) -> bool) -> usize {
        let before = self.file.trash.len();
        self.file.trash.retain(|t| !gone(&t.id));
        self.changed.set(self.changed.get() || self.file.trash.len() != before);
        before - self.file.trash.len()
    }

    /// Writes its file, if anything in it changed.
    pub fn write(&self, vault: &Path) -> Result<(), String> {
        if !self.changed.get() {
            return Ok(());
        }
        store::replace(&folder(vault).join(format!("{}.vault", self.file.id)), &serde_json::to_vec(&self.file).map_err(|e| e.to_string())?)?;
        self.changed.set(false);
        Ok(())
    }

    /// Takes the list of members and the keys it now has.
    fn use_keys(&mut self, own: &Key, sealed: String, roster: Roster, ring: BTreeMap<u64, Key>) -> Result<(), String> {
        self.file.ring = seal_ring(own, &self.file.id, &ring)?;
        self.file.roster = sealed;
        self.keys = Arc::new(Keys { space: self.keys.space.clone(), ring, roster, person: self.keys.person.clone(), me: self.keys.me.clone() });
        self.changed.set(true);
        self.reseal()
    }

    /// Seals with the key in use now what is still sealed with an earlier
    /// one. What this device has not sent yet, whoever the user is; and all
    /// the rest for the owner, who signs it as well: whoever has left no
    /// longer vouches for anything.
    fn reseal(&mut self) -> Result<(), String> {
        let (keys, sealing) = (self.keys.clone(), self.sealing());
        let owner = keys.role() == Role::Owner;
        if !keys.role().writes() {
            return Ok(());
        }
        for record in &mut self.file.records {
            if split_epoch(&record.ciphertext).is_none_or(|(epoch, _)| epoch == keys.roster.epoch) || !(record.dirty || owner) {
                continue;
            }
            let revision = if record.dirty { record.revision } else { record.revision + 1 };
            let sealed = if record.deleted {
                sealing.deletion(&record.id, revision, record.updated_at)?
            } else {
                // Damaged here: left as it is.
                let Some((entry, author)) = sealing.open_with_author(&record.id, record.revision, &record.ciphertext) else { continue };
                let entry = Zeroizing::new(entry);
                sealing.entry(&record.id, revision, &entry, Some(&author))?
            };
            let was = std::mem::replace(&mut record.ciphertext, sealed);
            if !record.dirty {
                record.base = (!record.deleted).then_some(was);
                (record.revision, record.dirty) = (revision, true);
            }
            self.changed.set(true);
        }
        Ok(())
    }
}

impl Unlocked {
    pub(crate) fn space(&mut self, id: &str) -> Result<&mut Space, String> {
        self.spaces.get_mut(id).ok_or_else(|| "That shared vault is no longer here.".into())
    }

    /// Lays a shared vault's entries among the others.
    fn lay_out(&mut self, id: &str, mut space: Space) {
        let sealing = space.sealing();
        let before = space.file.records.len();
        // One that does not open is damaged on this device alone: the account's comes back.
        space.file.records.retain(|record| {
            if record.deleted {
                return true;
            }
            let Some((entry, author)) = sealing.open_with_author(&record.id, record.revision, &record.ciphertext) else { return false };
            space.authors.insert(record.id.clone(), author);
            self.set(&shared_id(id, &record.id), Some(entry));
            true
        });
        space.changed.set(space.changed.get() || space.file.records.len() != before);
        self.spaces.insert(id.to_string(), space);
    }

    /// Takes a shared vault off this device's open vault.
    fn clear_away(&mut self, id: &str) {
        self.spaces.remove(id);
        let ids: Vec<String> = self.entries.keys().filter(|entry| home_of(entry).0 == Some(id)).cloned().collect();
        for entry in ids {
            self.set(&entry, None);
        }
    }
}

/// Opens the shared vaults on this device, when the user's own opens.
pub(crate) fn open_all(vault: &Path, open: &mut Unlocked) {
    let Some(person) = open.own_note(PERSON).and_then(|text| Person::from_text(&text).ok()) else { return };
    for (id, pin) in open.pins() {
        let path = folder(vault).join(format!("{id}.vault"));
        let Some(file) = std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice::<SpaceFile>(&bytes).ok()) else { continue };
        let Some(ring) = open_ring(&open.key, &id, &file.ring) else { continue };
        let Ok(roster) = Roster::open(&id, &file.roster, &ring, &pin.owner) else { continue };
        let Some(me) = who_am_i(&person, &roster) else { continue };
        let mut space = Space::new(file, Keys { space: id.clone(), ring, roster, person: person.clone(), me });
        crate::shelf::drop_old_deleted(&mut space.file.trash);
        open.lay_out(&id, space);
    }
}

/// What a summary says of an entry in a shared vault besides.
pub(crate) fn told(mut summary: Summary, spaces: &BTreeMap<String, Space>, own: Option<&Entry>) -> Summary {
    if let (Some(space), item) = home_of(&summary.id) {
        let author = spaces.get(space).and_then(|space| space.authors.get(item)).filter(|name| !name.is_empty());
        summary.changed_by = author.cloned();
        // Whether it is a favorite is each member's own affair.
        let favorites = own.and_then(|own| own.fields.iter().find(|field| field.id == FAVORITES));
        summary.favorite = favorites.is_some_and(|field| field.value.split(' ').any(|id| id == summary.id));
        summary.vault = Some(space.to_string());
    }
    summary
}

impl Unlocked {
    fn own_note(&self, id: &str) -> Option<Zeroizing<String>> {
        self.own_notes().find(|field| field.id == id).map(|field| Zeroizing::new(field.value.clone()))
    }

    fn pins(&self) -> Vec<(String, Pin)> {
        let named = |field: &Field| Some((field.id.strip_prefix(PIN).filter(|id| proper(id))?.to_string(), serde_json::from_str(&field.value).ok()?));
        self.own_notes().filter_map(named).collect()
    }
}

impl Vault {
    /// The user's keys for sharing, once there are any.
    pub(crate) fn person(&mut self) -> Result<Option<Person>, String> {
        self.own_field(PERSON)?.map(|text| Person::from_text(&text)).transpose()
    }

    pub(crate) fn make_person(&mut self) -> Result<Person, String> {
        if let Some(person) = self.person()? {
            return Ok(person);
        }
        let person = Person::new()?;
        self.set_own_fields(&[Field { id: PERSON.into(), value: person.to_text()?.to_string(), hidden: true, ..Field::default() }])?;
        Ok(person)
    }

    fn keep_pin(&mut self, id: &str, owner: Card) -> Result<(), String> {
        self.keep_note(PIN, id, Some(&serde_json::to_string(&Pin { owner }).map_err(|e| e.to_string())?))
    }

    /// The latest list of members any of the user's devices has seen.
    fn seen(&mut self, id: &str) -> Result<u64, String> {
        Ok(self.own_field(&format!("{SEEN}{id}"))?.and_then(|seen| seen.parse().ok()).unwrap_or(0))
    }

    fn keep_seen(&mut self, id: &str, version: u64) -> Result<(), String> {
        if version > self.seen(id)? { self.keep_note(SEEN, id, Some(&version.to_string())) } else { Ok(()) }
    }

    /// The shared vaults the user is in, by name.
    pub fn spaces(&mut self) -> Result<Vec<SpaceInfo>, String> {
        let open = self.unlocked()?;
        let mut all: Vec<SpaceInfo> = open
            .spaces
            .iter()
            .map(|(id, space)| {
                let roster = &space.keys.roster;
                let member = |member: &Member| MemberInfo { id: member.card.id.clone(), name: member.card.name.clone(), role: member.role, since: member.since, you: member.card.id == space.keys.me };
                SpaceInfo {
                    id: id.clone(),
                    name: roster.name.clone(),
                    role: if space.file.gone { Role::View } else { space.keys.role() },
                    members: roster.members.iter().map(member).collect(),
                    entries: space.live(),
                    waiting: space.file.records.iter().filter(|r| r.dirty).count(),
                    gone: space.file.gone,
                    trouble: space.trouble.clone(),
                }
            })
            .collect();
        all.sort_by_key(|space| (space.name.to_lowercase(), space.id.clone()));
        Ok(all)
    }

    /// A new, empty shared vault of the user's (`me`: their account's id).
    /// The next sync tells the account.
    pub(crate) fn space_make(&mut self, name: &str, me: &str, my_name: &str) -> Result<String, String> {
        if name.trim().is_empty() {
            return Err("Give the shared vault a name.".into());
        }
        if self.unlocked()?.spaces.values().filter(|space| space.keys.role() == Role::Owner).count() >= MOST_SPACES {
            return Err(format!("You can have up to {MOST_SPACES} shared vaults of your own."));
        }
        let person = self.make_person()?;
        let owner = person.card(me, my_name)?;
        let (id, key) = (uuid::Uuid::new_v4().to_string(), Key::random());
        let member = Member { card: owner.clone(), role: Role::Owner, since: now() };
        let roster = Roster { space: id.clone(), version: 1, epoch: 1, name: clean_name(name), members: vec![member], older: BTreeMap::new() };
        let sealed = roster.seal(&key, &person)?;
        let open = self.unlocked()?;
        let ring = BTreeMap::from([(1, key)]);
        let file = SpaceFile { version: 1, id: id.clone(), ring: seal_ring(&open.key, &id, &ring)?, roster: sealed, unsent: true, ..SpaceFile::default() };
        let space = Space::new(file, Keys { space: id.clone(), ring, roster, person, me: me.into() });
        space.changed.set(true);
        open.lay_out(&id, space);
        self.keep_pin(&id, owner)?;
        Ok(id)
    }

    /// What the account is told of one made here: its list, and the key for
    /// the owner's other devices.
    pub(crate) fn space_unsent(&mut self, id: &str) -> Result<Option<(String, String)>, String> {
        let space = self.unlocked()?.space(id)?;
        if !space.file.unsent {
            return Ok(None);
        }
        let keys = &space.keys;
        let me = keys.roster.member(&keys.me).ok_or("The list of members is damaged.")?;
        let key = keys.ring.get(&keys.roster.epoch).ok_or("The shared vault's key is not here.")?;
        Ok(Some((space.file.roster.clone(), sealing::grant(id, &me.card, keys.roster.epoch, key, &keys.person)?)))
    }

    pub(crate) fn space_sent(&mut self, id: &str) -> Result<(), String> {
        let space = self.unlocked()?.space(id)?;
        space.file.unsent = false;
        space.changed.set(true);
        self.write_spaces()
    }

    pub(crate) fn space_name(&self, id: &str) -> Option<String> {
        self.unlocked.as_ref()?.spaces.get(id).map(|space| space.keys.roster.name.clone())
    }

    /// Whether what is on its entries can be changed in the account now.
    pub(crate) fn space_writes(&self, id: &str) -> bool {
        self.unlocked.as_ref().and_then(|open| open.spaces.get(id)).is_some_and(|space| space.may_write().is_ok() && !space.file.unsent)
    }

    pub(crate) fn space_is_gone(&self, id: &str) -> bool {
        self.unlocked.as_ref().and_then(|open| open.spaces.get(id)).is_some_and(|space| space.file.gone)
    }

    pub(crate) fn space_is_mine(&mut self, id: &str) -> Result<bool, String> {
        Ok(self.unlocked()?.space(id)?.keys.role() == Role::Owner)
    }

    fn write_spaces(&self) -> Result<(), String> {
        let mut spaces = self.unlocked.iter().flat_map(|open| open.spaces.values());
        spaces.try_for_each(|space| space.write(self.path()))
    }

    /// The shared vaults the user's own vault speaks of, on this device or not.
    pub(crate) fn space_ids(&mut self) -> Result<Vec<String>, String> {
        Ok(self.unlocked()?.pins().into_iter().map(|(id, _)| id).collect())
    }

    /// The user was let into this one, by `owner`: from here on nobody else
    /// can say who is in it.
    pub(crate) fn space_joined(&mut self, id: &str, owner: Card) -> Result<(), String> {
        if !proper(id) || self.space_ids()?.iter().any(|known| known == id) {
            return Ok(());
        }
        self.keep_pin(id, owner)
    }

    fn pin(&mut self, id: &str) -> Result<Pin, String> {
        self.unlocked()?.pins().into_iter().find(|(known, _)| known == id).map(|(_, pin)| pin).ok_or_else(|| "That shared vault is no longer here.".into())
    }

    /// Takes in what the account holds of a shared vault: the key it was
    /// handed to the user with, and its list of members. An earlier list than
    /// one seen before, on any of the user's devices, is refused.
    pub(crate) fn space_take(&mut self, id: &str, me: &str, grant: &str, sealed: &str) -> Result<(), String> {
        let (pin, known) = (self.pin(id)?, self.seen(id)?);
        let person = self.person()?.ok_or("Your sharing keys are not here yet.")?;
        let open = self.unlocked()?;
        if let Some(space) = open.spaces.get_mut(id) {
            space.changed.set(space.changed.get() || space.file.gone);
            space.file.gone = false;
            if space.file.roster == sealed {
                return self.write_spaces();
            }
        }
        let (epoch, key) = sealing::open_grant(id, me, &person, &pin.owner, grant)?;
        let mut ring = open.spaces.get(id).map(|space| space.keys.ring.clone()).unwrap_or_default();
        ring.insert(epoch, key);
        let roster = Roster::open(id, sealed, &ring, &pin.owner)?;
        if roster.version < known || open.spaces.get(id).is_some_and(|space| roster.version < space.keys.roster.version) {
            return Err("The account gave an earlier list of members than before. Nothing was changed.".into());
        }
        if who_am_i(&person, &roster).as_deref() != Some(me) {
            return Err("The list of members does not have you in it.".into());
        }
        for (epoch, text) in &roster.older {
            if !ring.contains_key(epoch) {
                ring.insert(*epoch, Key::from_text(text)?);
            }
        }
        let (seen, own) = (roster.version, open.key.clone());
        if let Some(space) = open.spaces.get_mut(id) {
            space.use_keys(&own, sealed.into(), roster, ring)?;
        } else {
            let file = SpaceFile { version: 1, id: id.into(), ..SpaceFile::default() };
            let mut space = Space::new(file, Keys { space: id.into(), ring: BTreeMap::new(), roster: Roster::default(), person, me: me.into() });
            space.use_keys(&own, sealed.into(), roster, ring)?;
            open.lay_out(id, space);
        }
        self.write_spaces()?;
        self.keep_seen(id, seen)
    }

    /// Takes in the account's entries of a shared vault and returns the ones
    /// to send (`Vault::merge`).
    pub(crate) fn space_merge(&mut self, id: &str, remote: Vec<RemoteItem>) -> Result<Merged, String> {
        let open = self.unlocked()?;
        let mut space = open.spaces.remove(id).ok_or("That shared vault is no longer here.")?;
        let mut authors = std::mem::take(&mut space.authors);
        let merged = space.shelf().merge(remote, &mut Among { open, space: id, authors: &mut authors });
        space.authors = authors;
        let outgoing = if space.may_write().is_ok() { space.shelf().outgoing() } else { Vec::new() };
        let merged = merged.map(|(changed, rejected)| {
            space.changed.set(space.changed.get() || changed);
            Merged { outgoing, rejected }
        });
        open.spaces.insert(id.into(), space);
        self.write_spaces()?;
        merged
    }

    pub(crate) fn space_pushed(&mut self, id: &str, pushed: &[&Record]) -> Result<(), String> {
        if pushed.is_empty() {
            return Ok(());
        }
        let space = self.unlocked()?.space(id)?;
        space.shelf().mark_pushed(pushed);
        space.changed.set(true);
        self.write_spaces()
    }

    /// The account does not give it any more.
    pub(crate) fn space_gone(&mut self, id: &str) -> Result<(), String> {
        let Some(space) = self.unlocked()?.spaces.get_mut(id).filter(|space| !space.file.unsent && !space.file.gone) else { return Ok(()) };
        space.file.gone = true;
        space.changed.set(true);
        self.write_spaces()
    }

    pub(crate) fn space_trouble(&mut self, id: &str, trouble: Option<String>) -> Result<(), String> {
        if let Some(space) = self.unlocked()?.spaces.get_mut(id) {
            space.trouble = trouble;
        }
        Ok(())
    }

    /// Notes of the vault's own under `kind`, by what follows it in their name.
    pub(crate) fn notes_of(&mut self, kind: &str) -> Result<Vec<(String, Zeroizing<String>)>, String> {
        Ok(self.unlocked()?.own_notes().filter_map(|field| Some((field.id.strip_prefix(kind)?.to_string(), Zeroizing::new(field.value.clone())))).collect())
    }

    /// Keeps one of them; `None` forgets it.
    pub(crate) fn keep_note(&mut self, kind: &str, id: &str, value: Option<&str>) -> Result<(), String> {
        self.set_own_fields(&[Field { id: format!("{kind}{id}"), value: value.unwrap_or_default().into(), hidden: true, ..Field::default() }])
    }

    /// Whether `note` is its owner's word that the user is out.
    pub(crate) fn space_removed(&mut self, id: &str, me: &str, note: &str) -> Result<bool, String> {
        let owner = self.pin(id)?.owner;
        Ok(sealing::is_removal(id, me, &owner, note))
    }

    /// Takes a shared vault off this device, and out of the user's own vault:
    /// they left it, or its owner took them out.
    pub(crate) fn space_forget(&mut self, id: &str) -> Result<(), String> {
        self.unlocked()?.clear_away(id);
        if proper(id) {
            let _ = std::fs::remove_file(folder(self.path()).join(format!("{id}.vault")));
        }
        self.keep_note(PIN, id, None)?;
        self.keep_note(SEEN, id, None)
    }

    /// What the user left on another of their devices goes here too.
    pub(crate) fn spaces_tidy(&mut self) -> Result<(), String> {
        let pinned = self.space_ids()?;
        let left: Vec<String> = self.unlocked()?.spaces.keys().filter(|id| !pinned.contains(id)).cloned().collect();
        for id in left {
            self.unlocked()?.clear_away(&id);
            let _ = std::fs::remove_file(folder(self.path()).join(format!("{id}.vault")));
        }
        for (id, _) in self.notes_of(SEEN)?.into_iter().filter(|(id, _)| !pinned.contains(id)) {
            self.keep_note(SEEN, &id, None)?;
        }
        Ok(())
    }

    /// The list of members with `change`, sealed and with its keys. Someone
    /// leaving, or who may no longer change things, means a new key: the
    /// account then gives them nothing, and what they had opens nothing new.
    pub(crate) fn space_next(&mut self, id: &str, change: Change) -> Result<Next, String> {
        let keys = self.unlocked()?.space(id)?.keys.clone();
        if keys.role() != Role::Owner {
            return Err("Only its owner decides who is in a shared vault.".into());
        }
        let mut roster = Roster { version: keys.roster.version + 1, older: BTreeMap::new(), ..keys.roster.clone() };
        let position = |roster: &Roster, member: &str| roster.members.iter().position(|m| m.card.id == member && m.role != Role::Owner).ok_or("They are not in this vault.");
        let (mut admitted, mut new_key) = (None, false);
        match change {
            Change::Admit(card, role) => {
                card.check()?;
                if role == Role::Owner || roster.member(&card.id).is_some() {
                    return Err(format!("{} is in this vault already.", card.name));
                }
                if roster.members.len() >= MOST_MEMBERS {
                    return Err(format!("A shared vault has up to {MOST_MEMBERS} members."));
                }
                admitted = Some(card.clone());
                roster.members.push(Member { card, role, since: now() });
            }
            Change::Remove(member) => {
                let at = position(&roster, &member)?;
                roster.members.remove(at);
                new_key = true;
            }
            Change::Role(member, role) => {
                let at = position(&roster, &member)?;
                if role == Role::Owner {
                    return Err("A shared vault has one owner.".into());
                }
                // What they wrote stands, but no longer on their word.
                new_key = roster.members[at].role.writes() && !role.writes();
                roster.members[at].role = role;
            }
            Change::Rename(name) => {
                if name.trim().is_empty() {
                    return Err("Give the shared vault a name.".into());
                }
                roster.name = clean_name(&name);
            }
        }
        let key = new_key.then(Key::random);
        if key.is_some() {
            roster.epoch += 1;
        }
        // The earlier keys go along until everything has been sealed again.
        let in_use = self.unlocked()?.space(id)?.epochs();
        roster.older = keys.ring.iter().filter(|(epoch, _)| **epoch != roster.epoch && (in_use.contains(epoch) || key.is_some())).map(|(epoch, key)| (*epoch, key.to_text())).collect();
        let used = key.as_ref().or_else(|| keys.ring.get(&roster.epoch)).ok_or("The shared vault's key is not here.")?;
        let to: Vec<&Card> = if key.is_some() { roster.members.iter().map(|m| &m.card).collect() } else { admitted.iter().collect() };
        let grants = to.into_iter().map(|card| Ok((card.id.clone(), sealing::grant(id, card, roster.epoch, used, &keys.person)?))).collect::<Result<_, String>>()?;
        Ok(Next { sealed: roster.seal(used, &keys.person)?, roster, grants, key })
    }

    /// The account has it: used here from now on, and everything is sealed
    /// again if there is a new key.
    pub(crate) fn space_apply(&mut self, id: &str, next: Next) -> Result<(), String> {
        let open = self.unlocked()?;
        let own = open.key.clone();
        let space = open.space(id)?;
        let mut ring = space.keys.ring.clone();
        ring.extend(next.key.map(|key| (next.roster.epoch, key)));
        let seen = next.roster.version;
        space.use_keys(&own, next.sealed, next.roster, ring)?;
        self.write_spaces()?;
        self.keep_seen(id, seen)
    }

    /// The owner's word that `member` is out, for their devices.
    pub(crate) fn space_removal(&mut self, id: &str, member: &str) -> Result<String, String> {
        sealing::removal(id, member, now(), &self.unlocked()?.space(id)?.keys.person)
    }

    /// Whether the user marks an entry of a shared vault as a favorite: kept
    /// in their own vault, as the others have theirs.
    pub(crate) fn set_shared_favorite(&mut self, id: &str, favorite: bool) -> Result<(), String> {
        let kept = self.own_field(FAVORITES)?.unwrap_or_default();
        let mut ids: Vec<&str> = kept.split(' ').filter(|had| !had.is_empty() && *had != id).collect();
        if favorite {
            ids.push(id);
        }
        let value = ids.join(" ");
        if value == *kept || ids.len() == kept.split(' ').filter(|had| !had.is_empty()).count() {
            return Ok(());
        }
        self.set_own_fields(&[Field { id: FAVORITES.into(), value, ..Field::default() }])
    }
}

impl Space {
    /// The keys something here is sealed with.
    fn epochs(&self) -> Vec<u64> {
        self.file.records.iter().filter_map(|record| split_epoch(&record.ciphertext)).map(|(epoch, _)| epoch).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::KdfParams;
    use serde_json::json;

    const ANA: &str = "11111111-1111-4111-8111-111111111111";
    const BEN: &str = "22222222-2222-4222-8222-222222222222";
    const EVA: &str = "33333333-3333-4333-8333-333333333333";

    /// The account's side: it keeps what it is given, and checks nothing.
    #[derive(Default, Clone)]
    struct Server {
        roster: String,
        grants: BTreeMap<String, String>,
        items: BTreeMap<String, RemoteItem>,
    }

    impl Server {
        fn take(&mut self, next: &Next) {
            self.roster.clone_from(&next.sealed);
            self.grants.extend(next.grants.clone());
        }
    }

    struct User {
        id: &'static str,
        dir: PathBuf,
        vault: Vault,
    }

    impl Drop for User {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    impl User {
        fn new(id: &'static str) -> Self {
            let dir = std::env::temp_dir().join(format!("myle-spaces-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            let mut vault = Vault::open(dir.join("passwords.vault")).unwrap();
            vault.create("correct horse battery", KdfParams::cheap_for_tests()).unwrap();
            Self { id, dir, vault }
        }
        fn card(&mut self) -> Card {
            let name = match self.id { ANA => "Ana", BEN => "Ben", _ => "Eva" };
            self.vault.make_person().unwrap().card(self.id, name).unwrap()
        }
        /// One pass, as `sync` does it: what the account has comes in, ours goes up.
        fn sync(&mut self, space: &str, server: &mut Server) -> Result<usize, String> {
            let items = server.items.values().cloned().collect();
            self.vault.space_take(space, self.id, &server.grants[self.id].clone(), &server.roster.clone())?;
            let merged = self.vault.space_merge(space, items)?;
            for record in &merged.outgoing {
                if server.items.get(&record.id).map(|had| had.revision) == record.base_revision {
                    server.items.insert(record.id.clone(), RemoteItem::from_record(record));
                    self.vault.space_pushed(space, &[record]).unwrap();
                }
            }
            Ok(merged.rejected)
        }
        fn save(&mut self, more: serde_json::Value) -> Result<String, String> {
            let mut entry = json!({ "title": "Router" });
            entry.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            self.vault.save(&serde_json::from_value(entry).unwrap())
        }
        fn titles(&mut self) -> Vec<String> {
            let mut all: Vec<String> = self.vault.summaries().unwrap().into_iter().map(|s| s.title).collect();
            all.sort();
            all
        }
        fn reopen(&mut self) {
            self.vault.lock();
            self.vault.unlock("correct horse battery").unwrap();
        }
    }

    /// Ana's shared vault, with Ben who may change it and Eva who may look.
    fn family() -> (User, User, User, String, Server) {
        let (mut ana, mut ben, mut eva) = (User::new(ANA), User::new(BEN), User::new(EVA));
        let id = ana.vault.space_make("Family", ANA, "Ana").unwrap();
        let mut server = Server::default();
        let (roster, grant) = ana.vault.space_unsent(&id).unwrap().unwrap();
        server.roster = roster;
        server.grants.insert(ANA.into(), grant);
        ana.vault.space_sent(&id).unwrap();
        let owner = ana.card();
        for (user, role) in [(&mut ben, Role::Edit), (&mut eva, Role::View)] {
            let next = ana.vault.space_next(&id, Change::Admit(user.card(), role)).unwrap();
            assert_eq!(next.grants.len(), 1, "the others have the key already");
            server.take(&next);
            ana.vault.space_apply(&id, next).unwrap();
            user.vault.space_joined(&id, owner.clone()).unwrap();
        }
        (ana, ben, eva, id, server)
    }

    #[test]
    fn what_one_puts_in_a_shared_vault_the_others_have() {
        let (mut ana, mut ben, mut eva, id, mut server) = family();
        ana.save(json!({ "title": "Mine", "password": "own" })).unwrap();
        let wifi = ana.save(json!({ "password": "s3cret", "vault": id, "favorite": true })).unwrap();
        assert_eq!(home_of(&wifi).0, Some(id.as_str()));
        ana.sync(&id, &mut server).unwrap();
        assert!(!server.items.values().any(|item| item.ciphertext.contains("Router")) && !server.roster.contains("Family"), "the account reads nothing");
        for user in [&mut ben, &mut eva] {
            assert_eq!(user.sync(&id, &mut server).unwrap(), 0);
            assert_eq!(user.titles(), ["Router"], "and nothing of Ana's own");
            assert_eq!(user.vault.password(&wifi).unwrap().as_str(), "s3cret");
            let seen = user.vault.summary(&wifi).unwrap().unwrap();
            assert_eq!((seen.vault.as_deref(), seen.changed_by.as_deref(), seen.favorite), (Some(id.as_str()), Some("Ana"), false));
        }
        // Ben changes it, also with his vault closed and opened in between.
        ben.reopen();
        assert_eq!(ben.titles(), ["Router"]);
        ben.save(json!({ "id": wifi, "password": "new one", "favorite": true })).unwrap();
        ben.reopen();
        ben.sync(&id, &mut server).unwrap();
        for user in [&mut ana, &mut eva] {
            assert_eq!(user.sync(&id, &mut server).unwrap(), 0);
            assert_eq!(user.vault.password(&wifi).unwrap().as_str(), "new one");
            assert_eq!(user.vault.summary(&wifi).unwrap().unwrap().changed_by.as_deref(), Some("Ben"));
        }
        // Everyone has favorites of their own.
        assert!(ana.vault.summary(&wifi).unwrap().unwrap().favorite && ben.vault.summary(&wifi).unwrap().unwrap().favorite && !eva.vault.summary(&wifi).unwrap().unwrap().favorite);
        // Deleted by one, gone for all; and it can be brought back by who deleted it.
        ben.vault.delete(&wifi).unwrap();
        ben.sync(&id, &mut server).unwrap();
        ana.sync(&id, &mut server).unwrap();
        assert_eq!(ana.titles(), ["Mine"]);
        let bin = ana.vault.deleted().unwrap();
        assert_eq!(bin.iter().map(|d| &d.id).collect::<Vec<_>>(), [&wifi]);
        assert_eq!(ana.vault.restore_deleted(std::slice::from_ref(&wifi)).unwrap(), 1);
        ana.sync(&id, &mut server).unwrap();
        ben.sync(&id, &mut server).unwrap();
        assert_eq!(ben.titles(), ["Router"]);
    }

    #[test]
    fn an_export_an_import_and_delete_all_are_the_users_own() {
        let (mut ana, _, _, id, _) = family();
        let own = ana.save(json!({ "title": "Mine", "username": "ana", "password": "x", "urls": ["https://a.example"] })).unwrap();
        ana.save(json!({ "username": "ana", "password": "y", "urls": ["https://b.example"], "vault": id })).unwrap();
        assert_eq!(ana.vault.all_entries().unwrap().iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["Mine"]);
        let same = Entry { title: "Router".into(), username: "ana".into(), password: "y".into(), urls: vec!["https://b.example".into()], ..Entry::default() };
        assert_eq!(ana.vault.add_all(vec![same]).unwrap().added, 1, "it is not in the user's own vault");
        assert_eq!(ana.vault.delete_all(true).unwrap().deleted, 2);
        assert_eq!(ana.titles(), ["Router"]);
        assert!(ana.vault.password(&own).is_err());
    }

    #[test]
    fn who_may_only_look_changes_nothing_here_and_is_believed_nowhere() {
        let (mut ana, mut ben, mut eva, id, mut server) = family();
        let wifi = ana.save(json!({ "password": "s3cret", "vault": id })).unwrap();
        ana.sync(&id, &mut server).unwrap();
        eva.sync(&id, &mut server).unwrap();
        for refused in [eva.save(json!({ "id": wifi, "password": "hers" })).err(), eva.save(json!({ "vault": id })).err(), eva.vault.delete(&wifi).err()] {
            assert!(refused.unwrap().contains("look at"));
        }
        assert_eq!(eva.vault.password(&wifi).unwrap().as_str(), "s3cret");
        eva.save(json!({ "id": wifi, "favorite": true })).unwrap();
        assert!(eva.vault.summary(&wifi).unwrap().unwrap().favorite, "a favorite is her own affair");
        // With a MYLE of her own making: she has the key, and signs as herself, or says she is Ben.
        let item = home_of(&wifi).1.to_string();
        let keys = eva.vault.unlocked().unwrap().space(&id).unwrap().keys.clone();
        let entry = Entry { title: "Router".into(), password: "hers".into(), updated_at: now() + 5, ..Entry::default() };
        for me in [EVA, BEN, ANA] {
            let forged = Sealing::Shared(Arc::new(Keys { space: id.clone(), ring: keys.ring.clone(), roster: keys.roster.clone(), person: keys.person.clone(), me: me.into() }));
            for (deleted, ciphertext) in [(false, forged.entry(&item, 9, &entry, Some("Ben")).unwrap()), (true, forged.deletion(&item, 9, now()).unwrap())] {
                let mut evil = server.clone();
                evil.items.insert(item.clone(), RemoteItem { id: item.clone(), revision: 9, deleted, ciphertext, updated_at: now() + 5 });
                assert_eq!(ben.sync(&id, &mut evil).unwrap(), 1, "{me}");
                assert_eq!(ben.vault.password(&wifi).map(|p| p.to_string()), if ben.titles().is_empty() { Err("That entry no longer exists.".into()) } else { Ok("s3cret".into()) });
            }
        }
        // Ben has seen none of it; Ana, whose word it is, puts the real one back.
        ben.sync(&id, &mut server).unwrap();
        assert_eq!(ben.vault.password(&wifi).unwrap().as_str(), "s3cret");
        let forged = Sealing::Shared(keys).entry(&item, 9, &entry, None).unwrap();
        server.items.insert(item.clone(), RemoteItem { id: item.clone(), revision: 9, deleted: false, ciphertext: forged, updated_at: now() });
        assert_eq!(ana.sync(&id, &mut server).unwrap(), 1);
        ben.sync(&id, &mut server).unwrap();
        assert_eq!((server.items[&item].revision, ben.vault.password(&wifi).unwrap().as_str()), (10, "s3cret"));
    }

    #[test]
    fn the_account_cannot_change_who_is_in_it_nor_bring_an_earlier_list_back() {
        let (mut ana, mut ben, mut eva, id, mut server) = family();
        ana.sync(&id, &mut server).unwrap();
        ben.sync(&id, &mut server).unwrap();
        let before = server.clone();
        // Eva may change things from now on, and then only look again.
        for role in [Role::Edit, Role::View] {
            let next = ana.vault.space_next(&id, Change::Role(EVA.into(), role)).unwrap();
            assert_eq!(next.grants.len(), if role == Role::View { 3 } else { 0 }, "less for someone is a new key for everyone");
            server.take(&next);
            ana.vault.space_apply(&id, next).unwrap();
        }
        ben.sync(&id, &mut server).unwrap();
        for list in [&before.roster, &server.roster] {
            let mut old = Server { roster: list.clone(), ..before.clone() };
            let told = ben.sync(&id, &mut old);
            assert!(told.is_err() || *list == server.roster, "{told:?}");
        }
        // Not on another device of Ben's either, which has seen nothing yet but Ben's own vault.
        std::fs::remove_dir_all(folder(ben.vault.path())).unwrap();
        ben.reopen();
        assert!(ben.titles().is_empty());
        let mut old = before.clone();
        assert!(ben.sync(&id, &mut old).unwrap_err().contains("earlier list"));
        ben.sync(&id, &mut server).unwrap();
        // A list by someone else, also one who has the key; a key from someone else; another vault's.
        let keys = eva_keys(&mut eva, &id, &mut server);
        let mut list = keys.roster.clone();
        list.version += 1;
        list.members.iter_mut().for_each(|member| member.role = if member.card.id == EVA { Role::Owner } else { Role::View });
        let key = &keys.ring[&list.epoch];
        for (roster, grant) in [
            (list.seal(key, &keys.person).unwrap(), server.grants[BEN].clone()),
            (server.roster.clone(), sealing::grant(&id, &ben.card(), list.epoch, &Key::random(), &keys.person).unwrap()),
            (server.roster.clone(), server.grants[EVA].clone()),
        ] {
            let mut evil = Server { roster, ..server.clone() };
            evil.grants.insert(BEN.into(), grant);
            // The list he has already is not asked about again: as another device of his.
            let _ = std::fs::remove_dir_all(folder(ben.vault.path()));
            ben.reopen();
            assert!(ben.sync(&id, &mut evil).is_err());
        }
        assert_eq!(ben.vault.spaces().unwrap().len(), 0);
        ben.sync(&id, &mut server).unwrap();
        assert_eq!(ben.vault.spaces().unwrap()[0].members.len(), 3);
        // The account saying nothing at all deletes nothing.
        ben.vault.space_gone(&id).unwrap();
        assert!(ben.vault.spaces().unwrap()[0].gone && ben.save(json!({ "vault": id })).unwrap_err().contains("no longer shared"));
        assert!(!ben.vault.space_removed(&id, BEN, "{}").unwrap());
        let forged = sealing::removal(&id, BEN, now(), &keys.person).unwrap();
        assert!(!ben.vault.space_removed(&id, BEN, &forged).unwrap());
        let real = ana.vault.space_removal(&id, EVA).unwrap();
        assert!(!ben.vault.space_removed(&id, BEN, &real).unwrap(), "somebody else's");
        let real = ana.vault.space_removal(&id, BEN).unwrap();
        assert!(ben.vault.space_removed(&id, BEN, &real).unwrap());
        ben.sync(&id, &mut server).unwrap();
        assert!(!ben.vault.spaces().unwrap()[0].gone, "it is there again");
    }

    fn eva_keys(eva: &mut User, id: &str, server: &mut Server) -> Arc<Keys> {
        eva.sync(id, server).unwrap();
        eva.vault.unlocked().unwrap().space(id).unwrap().keys.clone()
    }

    #[test]
    fn someone_taken_out_opens_nothing_new_and_no_change_of_the_others_is_lost() {
        let (mut ana, mut ben, mut eva, id, mut server) = family();
        let next = ana.vault.space_next(&id, Change::Role(EVA.into(), Role::Edit)).unwrap();
        server.take(&next);
        ana.vault.space_apply(&id, next).unwrap();
        for title in ["One", "Two", "Three"] {
            ana.save(json!({ "title": title, "password": "p", "vault": id })).unwrap();
        }
        for user in [&mut ana, &mut ben, &mut eva] {
            user.sync(&id, &mut server).unwrap();
        }
        let of = |user: &mut User, title: &str| user.vault.summaries().unwrap().into_iter().find(|s| s.title == title).unwrap().id;
        let (one, two) = (of(&mut ana, "One"), of(&mut ana, "Two"));
        // Eva's last change is in the account; Ben, offline, changes one of the same.
        eva.save(json!({ "id": one, "title": "One", "username": "by eva" })).unwrap();
        eva.sync(&id, &mut server).unwrap();
        ben.save(json!({ "id": one, "title": "One", "password": "by ben" })).unwrap();
        ben.vault.delete(&two).unwrap();
        ben.save(json!({ "title": "Four", "vault": id })).unwrap();
        // Ana takes in all there is, and only then takes Eva out.
        ana.sync(&id, &mut server).unwrap();
        let next = ana.vault.space_next(&id, Change::Remove(EVA.into())).unwrap();
        assert_eq!(next.grants.keys().collect::<Vec<_>>(), [ANA, BEN]);
        server.take(&next);
        ana.vault.space_apply(&id, next).unwrap();
        let old_items = server.items.clone();
        ana.sync(&id, &mut server).unwrap();
        assert!(server.items.values().all(|item| item.ciphertext.starts_with("2.")), "all sealed with the new key");
        assert_eq!(ana.vault.summary(&one).unwrap().unwrap().changed_by.as_deref(), Some("Eva"), "it is still said who that was");
        // Ben comes back: his changes and hers are all there.
        for _ in 0..2 {
            assert_eq!(ben.sync(&id, &mut server).unwrap(), 0);
            assert_eq!(ana.sync(&id, &mut server).unwrap(), 0);
        }
        for user in [&mut ana, &mut ben] {
            assert_eq!(user.titles(), ["Four", "One", "Three"]);
            let one = user.vault.summary(&one).unwrap().unwrap();
            assert_eq!(one.username, "by eva");
        }
        assert_eq!(ana.vault.password(&one).unwrap().as_str(), "by ben");
        // Eva still has her old grant, and even the new list and entries.
        server.grants.insert(EVA.into(), server.grants[BEN].clone());
        assert!(eva.sync(&id, &mut server).is_err());
        let keys = eva.vault.unlocked().unwrap().space(&id).unwrap().keys.clone();
        let sealed = &server.items[home_of(&one).1];
        assert!(keys.ring.keys().all(|epoch| *epoch == 1) && Sealing::Shared(keys.clone()).open_entry(&sealed.id, sealed.revision, &sealed.ciphertext).is_none());
        // What she writes now, with the old key, nobody believes.
        let item = home_of(&one).1;
        let entry = Entry { title: "One".into(), updated_at: now() + 9, ..Entry::default() };
        let late = Sealing::Shared(keys).entry(item, 50, &entry, None).unwrap();
        server.items.insert(item.into(), RemoteItem { id: item.into(), revision: 50, deleted: false, ciphertext: late, updated_at: now() + 9 });
        assert_eq!(ben.sync(&id, &mut server).unwrap(), 1);
        assert_eq!(ben.vault.password(&one).unwrap().as_str(), "by ben");
        assert!(!old_items.is_empty());
    }

    #[test]
    fn an_entry_belongs_to_one_vault_and_one_place_in_it() {
        let (mut ana, mut ben, _, id, mut server) = family();
        let other = ana.vault.space_make("Work", ANA, "Ana").unwrap();
        let own = ana.save(json!({ "title": "Mine", "password": "own" })).unwrap();
        let one = ana.save(json!({ "title": "One", "password": "1", "vault": id })).unwrap();
        ana.save(json!({ "title": "Two", "password": "2", "vault": id })).unwrap();
        ana.save(json!({ "title": "Work", "password": "w", "vault": other })).unwrap();
        ana.sync(&id, &mut server).unwrap();
        ben.sync(&id, &mut server).unwrap();
        // Ben sends one with the id of an entry in Ana's own vault: it is another one.
        let clash = shared_id(&id, &own);
        ben.vault.put_changed(&clash, Entry { title: "Not mine".into(), ..Entry::default() }).unwrap();
        ben.sync(&id, &mut server).unwrap();
        ana.sync(&id, &mut server).unwrap();
        assert_eq!((ana.vault.password(&own).unwrap().as_str(), ana.titles().len()), ("own", 5));
        // The account puts one entry in another's place, or in another vault, or an old one back.
        let ids: Vec<String> = server.items.keys().cloned().collect();
        let mut swapped = server.clone();
        let item = RemoteItem { id: ids[0].clone(), revision: 7, ..server.items[&ids[1]].clone() };
        swapped.items.insert(ids[0].clone(), item);
        assert_eq!(ben.sync(&id, &mut swapped).unwrap(), 1);
        let foreign: Vec<RemoteItem> = server.items.values().cloned().collect();
        assert_eq!(ana.vault.space_merge(&other, foreign).unwrap().rejected, 3);
        assert_eq!(ana.vault.password(&one).unwrap().as_str(), "1");
        // One's own vault and a shared one never open with each other's.
        assert!(ana.vault.merge(server.items.values().cloned().collect()).unwrap().rejected == 3);
        assert_eq!(ana.titles().len(), 5);
    }

    #[test]
    fn leaving_takes_it_off_the_device_and_the_limits_hold() {
        let (mut ana, mut ben, _, id, mut server) = family();
        ana.save(json!({ "vault": id })).unwrap();
        ana.sync(&id, &mut server).unwrap();
        ben.sync(&id, &mut server).unwrap();
        let file = folder(ben.vault.path()).join(format!("{id}.vault"));
        assert!(file.exists());
        assert!(ben.vault.space_next(&id, Change::Rename("Mine".into())).err().unwrap().contains("Only its owner"));
        ben.vault.space_forget(&id).unwrap();
        assert!(!file.exists() && ben.titles().is_empty() && ben.vault.spaces().unwrap().is_empty() && ben.vault.space_ids().unwrap().is_empty());
        ben.reopen();
        assert!(ben.vault.spaces().unwrap().is_empty());
        for bad in [Change::Admit(ana.card(), Role::View), Change::Remove(ANA.into()), Change::Role(BEN.into(), Role::Owner), Change::Rename(" ".into())] {
            assert!(ana.vault.space_next(&id, bad).is_err());
        }
        for n in 0..MOST_MEMBERS - 3 {
            let card = Person::new().unwrap().card(&uuid::Uuid::new_v4().to_string(), &n.to_string()).unwrap();
            let next = ana.vault.space_next(&id, Change::Admit(card, Role::View)).unwrap();
            ana.vault.space_apply(&id, next).unwrap();
        }
        let card = Person::new().unwrap().card(&uuid::Uuid::new_v4().to_string(), "one more").unwrap();
        assert!(ana.vault.space_next(&id, Change::Admit(card, Role::View)).err().unwrap().contains("up to 10"));
        for n in 1..MOST_SPACES {
            ana.vault.space_make(&n.to_string(), ANA, "Ana").unwrap();
        }
        assert!(ana.vault.space_make("one more", ANA, "Ana").is_err());
        let huge = "x".repeat(196_300);
        assert!(ana.save(json!({ "notes": huge, "vault": id })).unwrap_err().contains("too large"));
        ana.save(json!({ "notes": huge })).unwrap();
    }
}
