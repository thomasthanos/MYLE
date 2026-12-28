//! The vault as an app holds it: opened from its file the first time it is
//! used, and shared by the app's commands, the sync and the website icons.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::Duration;

use crate::vault::{Beside, Status, Vault};

type PathFn = dyn Fn() -> Result<PathBuf, String> + Send + Sync;

/// How long before the vault locks itself the user is told.
const WARN_BEFORE: Duration = Duration::from_secs(30);
/// The longest wait before looking again: the time to lock may be changed.
const LOOK_AGAIN: Duration = Duration::from_secs(10);

/// What the idle clock says now (`VaultCell::idle`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Idle {
    /// Nothing to do; look again after this long.
    Wait(Duration),
    /// It locks after this long, unless the user does something with it.
    Soon(Duration),
    /// It was open, and locked itself now.
    Locked,
}

#[derive(Clone)]
pub struct VaultCell {
    vault: Arc<Mutex<Option<Vault>>>,
    path: Arc<PathFn>,
}

impl VaultCell {
    /// `path`: where the vault's file is (asked once, when it is first used).
    pub fn new(path: impl Fn() -> Result<PathBuf, String> + Send + Sync + 'static) -> Self {
        Self {
            vault: Arc::default(),
            path: Arc::new(path),
        }
    }

    /// The vault as it is now, `None` until first used.
    pub fn lock(&self) -> MutexGuard<'_, Option<Vault>> {
        self.vault.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The vault when nobody holds it now; `None` while an unlock (Argon2,
    /// half a second or more) or a save has it. For background checks that
    /// can wait for their next turn without holding up a thread.
    pub fn try_lock(&self) -> Option<MutexGuard<'_, Option<Vault>>> {
        match self.vault.try_lock() {
            Ok(guard) => Some(guard),
            Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }

    /// Runs `f` on the vault, opening its file the first time. It does not
    /// count as using the vault: background work (the sync, the icons, a
    /// browser's look-ups) never keeps an unattended vault open.
    pub fn with_quiet<T>(&self, f: impl FnOnce(&mut Vault) -> Result<T, String>) -> Result<T, String> {
        let mut slot = self.lock();
        if slot.is_none() {
            *slot = Some(Vault::open((self.path)()?)?);
        }
        f(slot.as_mut().expect("opened above"))
    }

    /// The same, for something the user did: the vault stays open longer.
    pub fn with<T>(&self, f: impl FnOnce(&mut Vault) -> Result<T, String>) -> Result<T, String> {
        self.with_quiet(|vault| {
            let result = f(vault);
            vault.touch();
            result
        })
    }

    /// The user is at the vault's page: it stays open longer, if it is open.
    pub fn touch(&self) {
        if let Some(vault) = self.lock().as_mut()
            && vault.status() == Status::Unlocked
        {
            vault.touch();
        }
    }

    /// Locks the vault if it has not been used for as long as the user chose,
    /// or `now` whatever the time. Never waits for one that is busy (an
    /// unlock, a save): that is looked at again.
    pub fn idle(&self, now: bool) -> Idle {
        let Some(mut slot) = self.try_lock() else { return Idle::Wait(Duration::from_secs(1)) };
        let Some(vault) = slot.as_mut().filter(|vault| vault.status() == Status::Unlocked) else {
            return Idle::Wait(LOOK_AGAIN);
        };
        let limit = Duration::from_secs(u64::from(vault.prefs().auto_lock_minutes) * 60);
        let left = limit.saturating_sub(vault.idle_for());
        if now || (!limit.is_zero() && left.is_zero()) {
            vault.lock();
            return Idle::Locked;
        }
        if limit.is_zero() {
            return Idle::Wait(LOOK_AGAIN);
        }
        if left <= WARN_BEFORE {
            return Idle::Soon(left);
        }
        Idle::Wait((left - WARN_BEFORE).min(LOOK_AGAIN))
    }

    /// Whether this device has a vault (made here or taken from the account).
    pub fn has_vault(&self) -> bool {
        self.with_quiet(|vault| Ok(vault.status() != Status::New))
            .unwrap_or(false)
    }

    /// Removes this device's copy only. No tombstones or cloud writes are
    /// produced. Hold the cell lock so background icon writers cannot race it.
    pub fn clear_local(&self) -> Result<(), String> {
        let mut slot = self.lock();
        *slot = None; // Dropping the vault zeroizes its decrypted entries/key.
        let path = (self.path)()?;
        let mut failure = None;
        let mut files = crate::store::copies(&path);
        for side in Beside::ALL {
            let beside = side.path(&path);
            files.extend([beside.with_extension("tmp"), beside]);
        }
        files.extend([path.with_extension("tmp"), path]);
        for file in files {
            if let Err(error) = std::fs::remove_file(&file)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                failure.get_or_insert_with(|| format!("Could not clear {}: {error}", file.display()));
            }
        }
        // The files on entries, in a folder of their own.
        if let Err(error) = std::fs::remove_dir_all(crate::files::folder(&(self.path)()?))
            && error.kind() != std::io::ErrorKind::NotFound
        {
            failure.get_or_insert_with(|| format!("Could not clear the vault's files: {error}"));
        }
        // The shared vaults' copies.
        if let Err(error) = std::fs::remove_dir_all(crate::spaces::folder(&(self.path)()?))
            && error.kind() != std::io::ErrorKind::NotFound
        {
            failure.get_or_insert_with(|| format!("Could not clear the shared vaults: {error}"));
        }
        failure.map_or(Ok(()), Err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::KdfParams;

    #[test]
    fn an_open_vault_warns_then_locks_and_only_the_user_puts_it_off() {
        let path = std::env::temp_dir().join(format!("myle-idle-{}.vault", uuid::Uuid::new_v4()));
        let cell_path = path.clone();
        let cell = VaultCell::new(move || Ok(cell_path.clone()));
        assert_eq!(cell.idle(true), Idle::Wait(LOOK_AGAIN), "nothing to lock, and no file opened for it");
        assert!(cell.lock().is_none());
        cell.with(|vault| {
            vault.create("fixture", KdfParams::cheap_for_tests())?;
            let mut prefs = vault.prefs();
            prefs.auto_lock_minutes = 1;
            vault.set_prefs(prefs)
        })
        .unwrap();
        let unused_for = |seconds: u64| {
            cell.lock().as_mut().unwrap().last_used = std::time::Instant::now() - Duration::from_secs(seconds);
        };
        assert_eq!(cell.idle(false), Idle::Wait(LOOK_AGAIN));
        unused_for(25);
        assert!(matches!(cell.idle(false), Idle::Wait(wait) if wait <= Duration::from_secs(5)), "in time for the warning");
        unused_for(40);
        // Reading the list, the sync, a browser: none of them is the user.
        cell.with_quiet(Vault::summaries).unwrap();
        assert!(matches!(cell.idle(false), Idle::Soon(left) if left <= Duration::from_secs(20)));
        cell.touch();
        assert_eq!(cell.idle(false), Idle::Wait(LOOK_AGAIN));
        unused_for(60);
        assert_eq!(cell.idle(false), Idle::Locked);
        assert!(cell.with_quiet(Vault::summaries).is_err());
        // Never by itself, but still at once when Windows locks.
        cell.with(|vault| {
            vault.unlock("fixture")?;
            let mut prefs = vault.prefs();
            prefs.auto_lock_minutes = 0;
            vault.set_prefs(prefs)
        })
        .unwrap();
        unused_for(3600);
        assert_eq!(cell.idle(false), Idle::Wait(LOOK_AGAIN));
        assert_eq!(cell.idle(true), Idle::Locked);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn clearing_a_device_removes_its_vault_cache_and_temporary_files() {
        let dir = std::env::temp_dir().join(format!("myle-clear-local-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("passwords.vault");
        let cell_path = path.clone();
        let state = VaultCell::new(move || Ok(cell_path.clone()));
        state.with(|vault| {
            vault.create("fixture", KdfParams::cheap_for_tests())?;
            let entry = serde_json::from_str(r#"{"title":"Fixture","password":"local secret"}"#).unwrap();
            vault.save(&entry)?;
            vault.save(&entry)?;
            vault.keep_draft(Some("{}"))?;
            vault.icons()?;
            vault.save_icons()
        }).unwrap();
        for name in ["passwords.tmp", "passwords-icons.tmp", "unrelated.txt"] {
            std::fs::write(dir.join(name), b"fixture").unwrap();
        }
        state.clear_local().unwrap();
        assert!(state.lock().is_none(), "decrypted entries and keys are dropped");
        assert!(!state.has_vault());
        assert_eq!(state.with_quiet(|vault| Ok(vault.status())).unwrap(), Status::New);
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        assert_eq!(left, ["unrelated.txt"], "no copy, icon or draft stays");
        state.clear_local().unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
