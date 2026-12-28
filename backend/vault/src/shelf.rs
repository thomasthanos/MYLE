//! The sealed records of one vault, the user's own or a shared one: putting an
//! entry there, deleting one, taking in the account's and sending ours. How
//! they are sealed, and whose are genuine, is `Sealing`'s business.

use std::collections::HashMap;

use zeroize::Zeroizing;

use crate::merge;
use crate::sealing::Sealing;
use crate::vault::{Entry, KEEP_DELETED, Record, RemoteItem, Trashed, now};

pub(crate) struct Shelf<'a> {
    pub records: &'a mut Vec<Record>,
    pub trash: &'a mut Vec<Trashed>,
    pub sealing: Sealing,
}

/// The entries as they lie open, for a merge to read and change.
pub(crate) trait Shown {
    fn get(&self, id: &str) -> Option<Entry>;
    /// `author`: who changed it last, in a shared vault.
    fn set(&mut self, id: &str, entry: Option<Entry>, author: String);
}

/// One side of a change: the entry, or that it was deleted, and when.
struct Side {
    entry: Option<Entry>,
    author: String,
    at: u64,
}

/// Whether anything was old enough to go.
pub(crate) fn drop_old_deleted(trash: &mut Vec<Trashed>) -> bool {
    let (before, since) = (trash.len(), now().saturating_sub(KEEP_DELETED));
    trash.retain(|t| t.deleted_at >= since);
    trash.len() != before
}

fn keep_deleted(trash: &mut Vec<Trashed>, id: &str, revision: u64, ciphertext: String, at: u64) {
    trash.retain(|t| t.id != id);
    trash.push(Trashed { id: id.to_string(), revision, ciphertext, deleted_at: at });
}

/// An entry changed on two devices since they last synced (`base`: what both
/// had then, when it is known). Two edits are merged; between an edit and a
/// deletion, the later one stands.
fn resolve(base: Option<&Entry>, ours: Side, theirs: Side) -> Option<Entry> {
    match (ours.entry, theirs.entry) {
        (Some(ours), Some(theirs)) => Some(merge::entries(base, ours, theirs)),
        (Some(ours), None) => (ours.updated_at >= theirs.at).then_some(ours),
        (None, Some(theirs)) => (theirs.updated_at > ours.at).then_some(theirs),
        (None, None) => None,
    }
}

impl Shelf<'_> {
    /// Seals `entry` as the next revision of `id`.
    pub fn put(&mut self, id: &str, entry: &Entry) -> Result<(), String> {
        let existing = self.records.iter().find(|r| r.id == id);
        let revision = existing.map_or(1, |r| r.revision + 1);
        let base_revision = existing.and_then(|r| r.base_revision);
        let base = existing.and_then(|r| match (r.dirty, r.deleted) {
            (true, _) => r.base.clone(),
            (false, true) => None,
            (false, false) => Some(r.ciphertext.clone()),
        });
        let ciphertext = self.sealing.entry(id, revision, entry, None)?;
        let record = Record { id: id.to_string(), revision, deleted: false, updated_at: entry.updated_at, ciphertext, dirty: true, base_revision, base };
        match self.records.iter_mut().find(|r| r.id == id) {
            Some(existing) => *existing = record,
            None => self.records.push(record),
        }
        // Back in use, if it was among the deleted.
        self.trash.retain(|t| t.id != id);
        Ok(())
    }

    /// Turns `id` into a tombstone. Whether there was such a record.
    pub fn bury(&mut self, id: &str, at: u64) -> Result<bool, String> {
        let Some(record) = self.records.iter_mut().find(|r| r.id == id) else { return Ok(false) };
        // Sealed: proof for the other devices that the deletion is real.
        let proof = self.sealing.deletion(id, record.revision + 1, at)?;
        let (was, sealed) = (record.revision, std::mem::replace(&mut record.ciphertext, proof));
        record.revision += 1;
        record.deleted = true;
        record.updated_at = at;
        record.dirty = true;
        record.base = None;
        keep_deleted(self.trash, id, was, sealed, at);
        Ok(true)
    }

    /// `entry` (or a deletion, for `None`) sealed as the revision after the
    /// account's `their_revision`, to send over it.
    pub fn over(&self, id: &str, entry: Option<&Entry>, updated_at: u64, their_revision: u64) -> Result<Record, String> {
        let revision = their_revision + 1;
        let (deleted, ciphertext) = match entry {
            Some(entry) => (false, self.sealing.entry(id, revision, entry, None)?),
            None => (true, self.sealing.deletion(id, revision, updated_at)?),
        };
        Ok(Record { id: id.to_string(), revision, deleted, updated_at, ciphertext, dirty: true, base_revision: Some(their_revision), base: None })
    }

    /// What an entry from the account holds, if it is genuine.
    fn accept(&self, item: &RemoteItem) -> Result<Side, ()> {
        if item.deleted {
            let at = self.sealing.accept_deletion(&item.id, item.revision, &item.ciphertext, item.updated_at).ok_or(())?;
            Ok(Side { entry: None, author: String::new(), at })
        } else {
            let (entry, author) = self.sealing.accept_entry(&item.id, item.revision, &item.ciphertext).ok_or(())?;
            // The time sealed inside, not the row's plain one: the server cannot choose which edit is the later.
            Ok(Side { at: entry.updated_at, entry: Some(entry), author })
        }
    }

    /// Takes in the account's entries. Whether anything changed here, and how
    /// many were not genuine and were left out.
    pub fn merge(&mut self, remote: Vec<RemoteItem>, shown: &mut impl Shown) -> Result<(bool, usize), String> {
        let mut changed = false;
        let mut rejected = 0;
        // Match the old first-record lookup even if an imported file contains
        // duplicate IDs, without scanning the whole vault for every item.
        let mut indices = HashMap::with_capacity(self.records.len());
        for (index, record) in self.records.iter().enumerate() {
            indices.entry(record.id.clone()).or_insert(index);
        }
        for item in remote {
            let theirs = self.accept(&item);
            let Some(index) = indices.get(&item.id).copied() else {
                // New from elsewhere.
                match theirs {
                    Ok(side) => {
                        changed = true;
                        shown.set(&item.id, side.entry, side.author);
                        indices.insert(item.id.clone(), self.records.len());
                        self.records.push(item.into_record());
                    }
                    Err(()) => rejected += 1,
                }
                continue;
            };
            let local = &self.records[index];
            let their_revision = item.revision;
            if !local.dirty {
                if their_revision > local.revision {
                    match theirs {
                        Ok(side) => {
                            changed = true;
                            if side.entry.is_none() && !local.deleted {
                                keep_deleted(self.trash, &item.id, local.revision, local.ciphertext.clone(), side.at);
                            }
                            shown.set(&item.id, side.entry, side.author);
                            self.records[index] = item.into_record();
                        }
                        // Not a real change: put this device's version back over it.
                        Err(()) => {
                            rejected += 1;
                            let ours = shown.get(&item.id).map(Zeroizing::new);
                            // Damaged here as well: nothing to send; leave it be.
                            if !self.sealing.repairs() || ours.is_none() && !local.deleted {
                                continue;
                            }
                            changed = true;
                            self.records[index] = self.over(&item.id, ours.as_deref(), local.updated_at, their_revision)?;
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
            if theirs.is_err() && !self.sealing.repairs() {
                rejected += 1;
                continue;
            }
            changed = true;
            let ours = Side { entry: shown.get(&item.id), author: String::new(), at: local.updated_at };
            // Sealed as it was in the account: the revision this device last synced.
            let base = local.base.as_deref().zip(local.base_revision);
            let base = base.and_then(|(sealed, revision)| self.sealing.open_entry(&item.id, revision, sealed)).map(Zeroizing::new);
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
                    keep_deleted(self.trash, &item.id, revision, sealed.clone(), now());
                }
            }
            let updated = winner.as_ref().map_or_else(now, |entry| entry.updated_at.max(item.updated_at));
            let mut record = self.over(&item.id, winner.as_ref(), updated, their_revision)?;
            // What both sides have from here on is the account's version.
            record.base = (genuine && !item.deleted).then(|| item.ciphertext.clone());
            self.records[index] = record;
            shown.set(&item.id, winner, String::new());
        }
        Ok((changed, rejected))
    }

    pub fn outgoing(&self) -> Vec<Record> {
        self.records.iter().filter(|r| r.dirty).cloned().collect()
    }

    /// The account now has these, as they were sent.
    pub fn mark_pushed(&mut self, pushed: &[&Record]) {
        for sent in pushed {
            if let Some(record) = self.records.iter_mut().find(|r| r.id == sent.id) {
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::{self, Key};

    #[test]
    fn the_sealed_time_decides_a_conflict_not_the_rows_plain_one() {
        let older = Entry { password: "older".into(), updated_at: 100, ..Entry::default() };
        let newer = Entry { password: "newer".into(), updated_at: 200, ..Entry::default() };
        let side = |entry: &Entry| Side { at: entry.updated_at, entry: Some(entry.clone()), author: String::new() };
        for won in [resolve(None, side(&newer), side(&older)), resolve(None, side(&older), side(&newer))] {
            let won = won.unwrap();
            assert_eq!(won.password, "newer");
            assert_eq!(won.history[0].password, "older", "the losing password is kept in the history");
        }
        // The account's row claims a far later time for an older edit, or a deletion: the sealed one counts.
        let key = Key::random();
        let (mut records, mut trash) = (Vec::new(), Vec::new());
        let shelf = Shelf { records: &mut records, trash: &mut trash, sealing: Sealing::Own(key.clone()) };
        let sealed_edit = shelf.over("id", Some(&older), 100, 1).unwrap();
        let edit = RemoteItem { updated_at: u64::MAX, ..RemoteItem::from_record(&sealed_edit) };
        assert_eq!(shelf.accept(&edit).ok().unwrap().at, 100);
        let deletion = RemoteItem { updated_at: u64::MAX, ..RemoteItem::from_record(&shelf.over("id", None, 100, 1).unwrap()) };
        assert_eq!(shelf.accept(&deletion).ok().unwrap().at, 100);
        assert!(resolve(None, side(&newer), shelf.accept(&deletion).ok().unwrap()).is_some());
        // One by an older MYLE sealed no time: the row's, but none still to come.
        let bare = crypto::seal(&key, "myle-tombstone|id|2", b"deleted").unwrap();
        let from_older = RemoteItem { ciphertext: bare, ..deletion };
        assert!(shelf.accept(&from_older).ok().unwrap().at <= now());
        assert_eq!(shelf.accept(&RemoteItem { updated_at: 7, ..from_older }).ok().unwrap().at, 7);
    }
}
