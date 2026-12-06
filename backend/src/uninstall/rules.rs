use super::cleanup::{Candidate, Target, file_identity, scan_directory_observed};
use super::inventory::{self, Record};
use std::path::{Path, PathBuf};

// Rules are versioned with MYLE. Only named cache directories are eligible.
const RULE_VERSION: u32 = 1;
const CODE_USER_X64: &str = "{771FD6B0-FA20-440A-A002-3B3BAC16DC50}_is1";
const CODE_NAMES: &[&str] = &[
    "Microsoft Visual Studio Code",
    "Microsoft Visual Studio Code (User)",
];
pub(super) const CODE_CACHES: &[&str] = &["Cache", "CachedData", "GPUCache", "Code Cache"];

pub(super) fn code_product(record: &Record) -> bool {
    CODE_NAMES.contains(&record.name.as_str()) && record.publisher == "Microsoft Corporation"
}

pub(super) fn code_rule(record: &Record, current: &[Record]) -> bool {
    code_product(record)
        && matches!(&record.identity, inventory::Identity::Desktop { scope: inventory::Scope::User, key, .. }
            if key.rsplit('\\').next().is_some_and(|leaf| leaf.eq_ignore_ascii_case(CODE_USER_X64)))
        && semver::Version::parse(&record.version).is_ok_and(|v| v.major == 1)
        && !current.iter().any(code_product)
}

pub fn permits_file(record: &Record, current: &[Record], path: &Path) -> bool {
    if super::cleanup::root(record).is_some_and(|root| inventory::within(path, &root)) {
        return true;
    }
    if let Some(id) = super::launchers::steam_id(record)
        && !current
            .iter()
            .any(|other| super::launchers::steam_id(other) == Some(id))
        && super::launchers::steam_shader_cache(record)
            .is_some_and(|root| inventory::within(path, &root))
    {
        return true;
    }
    code_rule(record, current)
        && !crate::cleaner::health::sys::running("Code.exe")
        && code_cache_dirs().any(|root| inventory::within(path, &root))
}

fn code_cache_dirs() -> impl Iterator<Item = PathBuf> {
    std::env::var_os("APPDATA")
        .map(|dir| PathBuf::from(dir).join("Code"))
        .into_iter()
        .flat_map(|base| CODE_CACHES.iter().map(move |name| base.join(name)))
}

pub(super) fn steam_cache_candidates(record: &Record, current: &[Record], results: &mut Vec<Candidate>, observe: &dyn Fn(&Candidate)) {
    if let Some(id) = super::launchers::steam_id(record)
        && !current
            .iter()
            .any(|other| super::launchers::steam_id(other) == Some(id))
        && let Some(root) = super::launchers::steam_shader_cache(record)
        && let Ok(identity) = file_identity(&root)
    {
        scan_directory_observed(&root, &identity, true, None, results, |item| {
            if item.target.is_some() {
                item.view.detail =
                    format!("Steam shader cache for App ID {id} in the game's registered library.");
            }
            observe(item);
        });
    }
}

pub fn candidates(record: &Record, current: &[Record], results: &mut Vec<Candidate>, observe: &dyn Fn(&Candidate)) {
    steam_cache_candidates(record, current, results, observe);
    if !code_rule(record, current) || crate::cleaner::health::sys::running("Code.exe") {
        return;
    }
    for candidate in &mut *results {
        if candidate.view.label.starts_with("App Paths:")
            && matches!(candidate.target, Some(Target::Registry(_)))
        {
            candidate.view.detail = format!(
                "The per-user App Paths value points to Visual Studio Code, MYLE rule v{RULE_VERSION}."
            );
        }
    }
    for dir in code_cache_dirs() {
        if inventory::plain_path(&dir).is_ok()
            && let Ok(identity) = file_identity(&dir)
        {
            scan_directory_observed(&dir, &identity, true, None, results, |candidate| {
                if candidate.target.is_some() {
                    candidate.view.detail =
                        format!("Visual Studio Code cache, MYLE rule v{RULE_VERSION}.");
                }
                observe(candidate);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cache_rule_checks_publisher_version_and_other_installations() {
        let mut code = Record {
            identity: inventory::Identity::Desktop {
                scope: inventory::Scope::User,
                view: inventory::View::Registry64,
                key: format!("{}\\{CODE_USER_X64}", inventory::UNINSTALL),
            },
            name: CODE_NAMES[0].into(),
            publisher: "Microsoft Corporation".into(),
            version: "1.95.0".into(),
            location: None,
            icon: None,
            command: None,
            msi: None,
            winget: None,
            protected: false,
            display: inventory::DisplayDetails::default(),
        };
        assert!(code_rule(&code, &[]));
        let mut similar = code.clone();
        similar.identity = inventory::Identity::Store {
            package: "other".into(),
        };
        assert!(!code_rule(&similar, &[]));
        assert!(!code_rule(&code, &[code.clone()]));
        code.version = "2.0.0".into();
        assert!(!code_rule(&code, &[]));
        code.version = "1.95.0".into();
        code.publisher = "Different publisher".into();
        assert!(!code_rule(&code, &[]));
        assert!(!CODE_CACHES.iter().any(|p| p.eq_ignore_ascii_case("User")));
    }
}
