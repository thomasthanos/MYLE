//! One login changed on two devices since they last agreed. Each field goes
//! on its own: what only one side changed is that side's, whichever was
//! saved last. Both sides' passwords, notes, websites, programs and passkeys
//! are kept.

use zeroize::Zeroize;

use crate::passkeys::same_credential;
use crate::vault::{Entry, HISTORY, OldPassword};

/// `ours` and `theirs` as one entry. `base`: what both had before, when it is
/// known; without it nothing tells a field emptied on one side from one
/// filled in on the other, so what is there stays.
pub fn entries(base: Option<&Entry>, ours: Entry, theirs: Entry) -> Entry {
    let (new, old) = if ours.updated_at >= theirs.updated_at { (ours, theirs) } else { (theirs, ours) };
    let text = |of: fn(&Entry) -> &String| -> String {
        let (newer, older) = (of(&new), of(&old));
        let taken = match base.map(of) {
            Some(before) if newer == before => older,
            None if newer.is_empty() => older,
            _ => newer,
        };
        taken.clone()
    };
    let password = text(|e| &e.password);
    let mut extra = old.extra.clone();
    for (name, value) in &new.extra {
        let unchanged = base.is_some_and(|b| b.extra.get(name) == Some(value));
        if !unchanged || !extra.contains_key(name) {
            extra.insert(name.clone(), value.clone());
        }
    }
    Entry {
        title: text(|e| &e.title),
        username: text(|e| &e.username),
        history: history(base, &new, &old, &password),
        password,
        urls: list(base.map(|b| &b.urls), &new.urls, &old.urls, |a, b| a == b),
        apps: list(base.map(|b| &b.apps), &new.apps, &old.apps, |a, b| a.exe.eq_ignore_ascii_case(&b.exe)),
        notes: notes(base, &new, &old),
        favorite: if base.is_some_and(|b| b.favorite == new.favorite) { old.favorite } else { new.favorite },
        folder: text(|e| &e.folder),
        totp: text(|e| &e.totp),
        passkeys: list(base.map(|b| &b.passkeys), &new.passkeys, &old.passkeys, |a, b| {
            same_credential(&a.credential_id, &b.credential_id)
        }),
        created_at: match (new.created_at, old.created_at) {
            (0, at) | (at, 0) => at,
            (a, b) => a.min(b),
        },
        updated_at: new.updated_at.max(old.updated_at),
        extra,
    }
}

/// What either side added, without what either side removed (told apart only when `base` is known).
fn list<T: Clone>(base: Option<&Vec<T>>, new: &[T], old: &[T], same: impl Fn(&T, &T) -> bool) -> Vec<T> {
    let had = |item: &T| base.is_some_and(|b| b.iter().any(|x| same(x, item)));
    let mut out: Vec<T> = new.iter().filter(|item| old.iter().any(|x| same(x, item)) || !had(item)).cloned().collect();
    out.extend(old.iter().filter(|item| !new.iter().any(|x| same(x, item)) && !had(item)).cloned());
    out
}

/// Both texts when both were written, the newer first.
fn notes(base: Option<&Entry>, new: &Entry, old: &Entry) -> String {
    let (newer, older) = (new.notes.trim(), old.notes.trim());
    match base.map(|b| b.notes.trim()) {
        Some(before) if newer == before => old.notes.clone(),
        Some(before) if older == before => new.notes.clone(),
        _ if older.is_empty() || newer.contains(older) => new.notes.clone(),
        _ if newer.is_empty() || older.contains(newer) => old.notes.clone(),
        _ => format!("{newer}\n\n{older}"),
    }
}

/// Every earlier password of either side, and one that lost now. The newest first.
fn history(base: Option<&Entry>, new: &Entry, old: &Entry, password: &str) -> Vec<OldPassword> {
    let mut all: Vec<OldPassword> = Vec::new();
    for side in [new, old] {
        let before = base.is_some_and(|b| b.password == side.password);
        if !side.password.is_empty() && side.password != password && !before {
            all.push(OldPassword { password: side.password.clone(), changed_at: new.updated_at });
        }
    }
    all.extend(new.history.iter().chain(&old.history).cloned());
    all.sort_by_key(|p| std::cmp::Reverse(p.changed_at));
    let mut seen: Vec<String> = Vec::new();
    all.retain(|p| {
        let first = !seen.contains(&p.password);
        if first {
            seen.push(p.password.clone());
        }
        first
    });
    seen.zeroize();
    // The oldest go: wiped first, since truncating only drops them.
    all.iter_mut().skip(HISTORY).for_each(Zeroize::zeroize);
    all.truncate(HISTORY);
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::passkeys::Passkey;
    use crate::vault::AppLink;

    fn before() -> Entry {
        Entry {
            title: "Mail".into(),
            username: "me".into(),
            password: "first".into(),
            urls: vec!["https://mail.example".into(), "https://old.example".into()],
            notes: "from the start".into(),
            created_at: 5,
            updated_at: 10,
            ..Entry::default()
        }
    }
    fn passkey(id: &str) -> Passkey {
        Passkey { credential_id: id.into(), rp_id: "mail.example".into(), ..Passkey::default() }
    }

    #[test]
    fn what_each_side_changed_is_kept_whoever_was_last() {
        let base = before();
        // Here: a passkey, a 2FA key and a website. There, later: only a new password.
        let ours = Entry {
            passkeys: vec![passkey("Y3JlZA")],
            totp: "otpauth://totp/x?secret=ABC".into(),
            urls: vec!["https://mail.example".into(), "https://old.example".into(), "https://new.example".into()],
            favorite: true,
            updated_at: 20,
            ..base.clone()
        };
        let theirs = Entry {
            password: "second".into(),
            history: vec![OldPassword { password: "first".into(), changed_at: 30 }],
            updated_at: 30,
            ..base.clone()
        };
        for merged in [
            entries(Some(&base), ours.clone(), theirs.clone()),
            entries(Some(&base), theirs.clone(), ours.clone()),
        ] {
            assert_eq!(merged.password, "second");
            assert_eq!(merged.passkeys.len(), 1);
            assert_eq!(merged.totp, "otpauth://totp/x?secret=ABC");
            assert_eq!(merged.urls.len(), 3);
            assert!(merged.favorite);
            assert_eq!(merged.notes, "from the start");
            assert_eq!(merged.updated_at, 30);
            let old: Vec<_> = merged.history.iter().map(|p| p.password.as_str()).collect();
            assert_eq!(old, ["first"], "each earlier password once");
        }
    }

    #[test]
    fn what_one_side_removed_stays_removed() {
        let base = Entry { passkeys: vec![passkey("YQ"), passkey("Yg")], totp: "otpauth://totp/x?secret=A".into(), ..before() };
        let ours = Entry {
            urls: vec!["https://mail.example".into()],
            passkeys: vec![passkey("Yg")],
            totp: String::new(),
            updated_at: 20,
            ..base.clone()
        };
        let theirs = Entry { title: "Mail, renamed".into(), updated_at: 30, ..base.clone() };
        let merged = entries(Some(&base), ours, theirs);
        assert_eq!(merged.urls, ["https://mail.example"]);
        assert_eq!(merged.passkeys.len(), 1);
        assert!(merged.totp.is_empty());
        assert_eq!(merged.title, "Mail, renamed");
    }

    #[test]
    fn both_passwords_and_both_notes_survive_when_both_changed() {
        let base = before();
        let ours = Entry { password: "ours".into(), notes: "written here".into(), updated_at: 20, ..base.clone() };
        let theirs = Entry { password: "theirs".into(), notes: "written there".into(), updated_at: 30, ..base.clone() };
        let merged = entries(Some(&base), ours, theirs);
        assert_eq!(merged.password, "theirs");
        assert_eq!(merged.history[0].password, "ours");
        assert_eq!(merged.notes, "written there\n\nwritten here");
    }

    #[test]
    fn without_a_common_version_nothing_is_dropped() {
        let ours = Entry {
            totp: "otpauth://totp/x?secret=A".into(),
            passkeys: vec![passkey("YQ")],
            apps: vec![AppLink { exe: r"C:\Mail\Mail.exe".into(), name: "Mail".into() }],
            updated_at: 20,
            ..before()
        };
        let theirs = Entry { password: "second".into(), notes: String::new(), urls: vec!["https://b.example".into()], updated_at: 30, ..before() };
        let merged = entries(None, ours, theirs);
        assert!(!merged.totp.is_empty() && merged.passkeys.len() == 1 && merged.apps.len() == 1);
        assert_eq!(merged.urls.len(), 3);
        assert_eq!(merged.notes, "from the start");
        assert_eq!((merged.password.as_str(), merged.history[0].password.as_str()), ("second", "first"));
        assert_eq!(merged.created_at, 5);
    }

    #[test]
    fn fields_a_newer_myle_keeps_are_joined_too() {
        let with = |name: &str, value: i32, at: u64| {
            let mut entry = Entry { updated_at: at, ..before() };
            entry.extra.insert("shared".into(), 1.into());
            entry.extra.insert(name.into(), value.into());
            entry
        };
        let mut base = before();
        base.extra.insert("shared".into(), 1.into());
        let mut ours = with("here", 2, 20);
        ours.extra.insert("shared".into(), 9.into());
        let merged = entries(Some(&base), ours, with("there", 3, 30));
        assert_eq!(merged.extra["shared"], 9, "only this side changed it");
        assert_eq!((merged.extra["here"].clone(), merged.extra["there"].clone()), (2.into(), 3.into()));
    }
}
