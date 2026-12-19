use super::inventory::{self, Identity, InstalledApp, Record, Scope, View};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Launcher {
    Steam,
    Riot,
}

impl Launcher {
    pub fn name(self) -> &'static str {
        match self {
            Self::Steam => "Steam",
            Self::Riot => "Riot Client",
        }
    }
}

fn registration(record: &Record) -> Option<&str> {
    let Identity::Desktop { key, .. } = &record.identity else {
        return None;
    };
    key.rsplit('\\').next()
}

pub fn steam_id(record: &Record) -> Option<u32> {
    if let Identity::Steam { app_id, .. } = record.identity {
        return Some(app_id);
    }
    let (prefix, id) = registration(record)?.split_at_checked("Steam App ".len())?;
    if !prefix.eq_ignore_ascii_case("Steam App ") {
        return None;
    }
    decimal_app_id(id)
}

pub(super) fn decimal_app_id(id: &str) -> Option<u32> {
    let app_id: u32 = id.parse().ok()?;
    (app_id != 0 && id == app_id.to_string()).then_some(app_id)
}

fn steam_root() -> Option<PathBuf> {
    [
        (Scope::User, View::Registry64, "SteamPath"),
        (Scope::Machine, View::Registry32, "InstallPath"),
        (Scope::Machine, View::Registry64, "InstallPath"),
    ]
    .into_iter()
    .find_map(|(scope, view, value)| {
        let key = scope
            .key()
            .open_subkey_with_flags(
                r"Software\Valve\Steam",
                winreg::enums::KEY_READ | view.flag(),
            )
            .ok()?;
        // Steam writes it as `c:/program files (x86)/steam`.
        let root: PathBuf = Path::new(&key.get_value::<String, _>(value).ok()?).components().collect();
        inventory::plain_path(&root.join("steam.exe"))
            .ok()?
            .is_file()
            .then_some(root)
    })
}

pub fn steam_command(record: &Record) -> Option<(PathBuf, Vec<OsString>)> {
    let id = steam_id(record)?;
    let uri = format!("steam://uninstall/{id}");
    let client = steam_root()?.join("steam.exe");
    let actual = inventory::plain_path(&client).ok()?;
    if !actual.is_file() {
        return None;
    }
    let command = record.command.as_deref()?.trim();
    if command != uri {
        let (registered, args) = inventory::parse_registered_command(command)?;
        if args != [OsString::from(&uri)]
            || !inventory::same_path(&inventory::plain_path(&registered).ok()?, &actual)
        {
            return None;
        }
    }
    Some((client, vec![uri.into()]))
}

pub(super) fn steam_client_folder(record: &Record) -> Option<PathBuf> {
    if !matches!(record.identity, Identity::Desktop { scope: Scope::Machine, .. })
        || !registration(record)?.eq_ignore_ascii_case("Steam")
        || !record.name.eq_ignore_ascii_case("Steam")
        || !record.publisher.eq_ignore_ascii_case("Valve Corporation")
    {
        return None;
    }
    let (registered, _) = inventory::parse_registered_command(record.command.as_deref()?)?;
    let root = steam_root()?;
    let uninstaller = inventory::plain_path(&registered).ok()?;
    let expected = inventory::plain_path(&root.join("uninstall.exe")).ok()?;
    (expected.is_file() && inventory::same_path(&uninstaller, &expected)).then_some(root)
}

pub fn steam_shader_cache(record: &Record) -> Option<PathBuf> {
    let app_id = steam_id(record)?;
    let location = if super::steam_cleanup::cache_folder(record) {
        // A Steam-cache-only row has no registered command. Its exact app ID
        // and library still have to pass the same local-only checks at cleanup.
        let location = super::steam_cleanup::location(record)?;
        let Identity::Steam { library, .. } = &record.identity else { return None };
        if !inventory::missing_on_local_drive(location) || !inventory::same_path(library, steam_library_for_location(location)?) {
            return None;
        }
        location
    } else {
        steam_command(record)?;
        record.location.as_deref()?
    };
    let library = steam_library_for_location(location)?;
    if !steam_libraries()
        .iter()
        .any(|dir| inventory::same_path(library, dir))
    {
        return None;
    }
    Some(
        library
            .join("steamapps")
            .join("shadercache")
            .join(app_id.to_string()),
    )
}

pub(super) fn steam_library_for_location(location: &Path) -> Option<&Path> {
    let common = location.parent()?;
    let steamapps = common.parent()?;
    if !common.file_name()?.eq_ignore_ascii_case("common")
        || !steamapps.file_name()?.eq_ignore_ascii_case("steamapps")
    {
        return None;
    }
    steamapps.parent()
}

fn small_text(path: &Path) -> Option<String> {
    use std::io::Read;
    const LIMIT: u64 = 1_048_576;
    inventory::plain_path(path).ok()?;
    let mut contents = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(LIMIT + 1)
        .read_to_string(&mut contents)
        .ok()?;
    (contents.len() as u64 <= LIMIT).then_some(contents)
}

fn library_configs(primary: &Path) -> impl Iterator<Item = String> + '_ {
    [r"steamapps\libraryfolders.vdf", r"config\libraryfolders.vdf"]
        .into_iter().filter_map(|path| small_text(&primary.join(path)))
}

pub fn steam_libraries() -> Vec<PathBuf> {
    let Some(primary) = steam_root() else { return Vec::new() };
    let mut libraries = vec![primary.clone()];
    for config in library_configs(&primary) {
        for directory in crate::game_saves::parse_library_paths(&config)
            .into_iter()
            .map(PathBuf::from)
        {
            if inventory::local_path(&directory).is_some()
                && !libraries
                    .iter()
                    .any(|known| inventory::same_path(known, &directory))
            {
                libraries.push(directory);
            }
        }
    }
    libraries
}

struct AppState<'a> {
    directory: &'a str,
    name: Option<&'a str>,
    size: Option<u64>,
    build: Option<&'a str>,
    fully_installed: bool,
}

fn app_state(text: &str, app_id: u32, require_installed: bool) -> Option<AppState<'_>> {
    let mut depth = 0usize;
    let mut lines = text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    if lines.next()? != "\"AppState\"" || lines.next()? != "{" {
        return None;
    }
    depth += 1;
    let (mut id, mut bytes, mut directory, mut name, mut flags, mut build) =
        (None, None, None, None, None, None);
    let mut seen = std::collections::HashSet::new();
    for line in lines {
        if depth == 0 {
            return None;
        }
        match line {
            "{" => depth += 1,
            "}" => depth = depth.checked_sub(1)?,
            _ if depth == 1 => {
                let Some(pair) = line.strip_prefix('"').and_then(|line| line.split_once('"'))
                else {
                    continue;
                };
                let (key, raw) = pair;
                let Some(value) = raw
                    .trim()
                    .strip_prefix('"')
                    .and_then(|raw| raw.strip_suffix('"'))
                else {
                    continue;
                };
                if matches!(
                    key,
                    "appid" | "SizeOnDisk" | "installdir" | "name" | "StateFlags" | "buildid"
                ) && !seen.insert(key)
                {
                    return None;
                }
                match key {
                    "appid" => id = value.parse().ok(),
                    "SizeOnDisk" => bytes = value.parse().ok(),
                    "installdir" => directory = Some(value),
                    "name" => name = Some(value),
                    "StateFlags" => flags = value.parse::<u32>().ok(),
                    "buildid" => build = Some(value),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    let directory = directory?;
    const FULLY_INSTALLED: u32 = 4;
    let fully_installed = flags.is_some_and(|flags| flags & FULLY_INSTALLED != 0);
    (depth == 0
        && id == Some(app_id)
        && (!require_installed || fully_installed)
        && !directory.contains(['\\', '/', ':', '\0'])
        && !directory.ends_with(['.', ' '])
        && matches!(
            Path::new(directory).components().next(),
            Some(std::path::Component::Normal(_))
        ))
    .then_some(AppState {
        directory,
        name,
        size: bytes.filter(|&bytes| bytes > 0),
        build,
        fully_installed,
    })
}

struct SteamInstall {
    library: PathBuf,
    location: PathBuf,
    name: String,
    build: String,
    size: Option<u64>,
    rank: u8,
}

impl SteamInstall {
    fn size_source(&self) -> super::sizes::Source {
        if self.rank == 2 { super::sizes::Source::Steam } else { super::sizes::Source::SteamLibrary }
    }
}

fn manifest_path(library: &Path, app_id: u32) -> PathBuf {
    library
        .join("steamapps")
        .join(format!("appmanifest_{app_id}.acf"))
}

fn read_installation(library: &Path, app_id: u32, require_installed: bool) -> Option<SteamInstall> {
    let text = small_text(&manifest_path(library, app_id))?;
    let manifest = app_state(&text, app_id, require_installed)?;
    let location = library
        .join("steamapps")
        .join("common")
        .join(manifest.directory);
    let folder_present = inventory::plain_path(&location).is_ok_and(|path| path.is_dir());
    if require_installed && !folder_present {
        return None;
    }
    Some(SteamInstall {
        library: library.to_path_buf(),
        location,
        name: manifest
            .name
            .filter(|name| !name.is_empty())
            .unwrap_or(manifest.directory)
            .to_owned(),
        build: manifest.build.unwrap_or_default().to_owned(),
        size: manifest.size,
        rank: if folder_present { 1 + u8::from(manifest.fully_installed) } else { 0 },
    })
}

fn unique_installation(app_id: u32, libraries: &[PathBuf]) -> Option<SteamInstall> {
    let mut present = libraries
        .iter()
        .filter(|library| manifest_path(library, app_id).symlink_metadata().is_ok());
    let library = present.next()?;
    present
        .next()
        .is_none()
        .then(|| read_installation(library, app_id, true))
        .flatten()
}

pub fn steam_size(app_id: u32, libraries: &[PathBuf]) -> Option<u64> {
    unique_installation(app_id, libraries)?.size
}

fn matches_installation(record: &Record, install: &SteamInstall) -> bool {
    if let Identity::Steam { library, .. } = &record.identity
        && !inventory::same_path(library, &install.library)
    {
        return false;
    }
    record
        .location
        .as_deref()
        .is_none_or(|root| inventory::same_path(root, &install.location))
}

pub fn verified_steam_installation(record: &Record) -> bool {
    steam_id(record)
        .and_then(|id| unique_installation(id, &steam_libraries()))
        .is_some_and(|install| matches_installation(record, &install))
}

pub fn add_steam_inventory(records: &mut Vec<Record>) {
    let libraries = steam_libraries();
    add_steam_manifests(records, &libraries);
    if let Some(primary) = libraries.first() {
        let mut indexed = HashMap::new();
        for config in library_configs(primary) {
            for (id, bytes) in super::steam_metadata::indexed_apps(&config) {
                indexed.entry(id).or_insert(bytes);
            }
        }
        let cache = super::steam_metadata::cached_apps(primary);
        add_steam_metadata(records, &libraries, &cache,
            super::steam_metadata::installed_markers(), indexed);
        for record in records {
            let Some(id) = steam_id(record) else { continue };
            let Some(metadata) = cache.get(&id) else { continue };
            if record.display.size_bytes.is_none() && let Some(bytes) = metadata.install_estimate {
                record.display.size_bytes = Some(bytes);
                record.display.size_source = Some(super::sizes::Source::SteamEstimate);
            }
            if record.display.icon.is_none() && let Some(hash) = metadata.icon.as_deref() {
                record.display.icon = super::steam_metadata::cached_icon(primary, id, hash);
            }
        }
    }
}

fn add_steam_manifests(records: &mut Vec<Record>, libraries: &[PathBuf]) {
    let mut manifest_ids = std::collections::BTreeSet::new();
    for library in libraries {
        let steamapps = library.join("steamapps");
        if inventory::plain_path(&steamapps).is_err() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(steamapps) else {
            continue;
        };
        manifest_ids.extend(entries.take(8192).flatten().filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?.to_ascii_lowercase();
            decimal_app_id(
                name.strip_prefix("appmanifest_")?
                    .strip_suffix(".acf")?,
            )
        }));
    }
    let installs: HashMap<_, _> = manifest_ids.into_iter().filter_map(|id| {
        // Keep partial manifests and duplicate entries in the inventory. The
        // independent uninstall check still requires an unambiguous install.
        let install = libraries.iter().filter_map(|library| read_installation(library, id, false))
            .max_by_key(|install| install.rank)?;
        Some((id, install))
    }).collect();
    merge_steam_installs(records, installs, |record| steam_command(record).is_some());
}

fn add_steam_metadata(
    records: &mut Vec<Record>,
    libraries: &[PathBuf],
    cache: &HashMap<u32, super::steam_metadata::App>,
    markers: HashMap<u32, String>,
    indexed: HashMap<u32, u64>,
) {
    let Some(primary) = libraries.first() else { return };
    let mut directory_ids = HashMap::new();
    for (&id, app) in cache {
        if let Some(directory) = &app.directory {
            directory_ids.entry(directory.to_lowercase())
                .and_modify(|candidate| *candidate = None)
                .or_insert(Some(id));
        }
    }
    let mut found = HashMap::<u32, Option<SteamFolder>>::new();
    for folder in untracked_steam_folders(records, libraries) {
        if let Some(&Some(id)) = directory_ids.get(&folder.name.to_lowercase()) {
            found.entry(id).and_modify(|candidate| *candidate = None).or_insert(Some(folder));
        }
    }
    // Installed registry flags can outlive a removed game. They supply a
    // display name if another source still has a library entry or local files.
    let mut ids: std::collections::BTreeSet<_> = indexed.keys().copied().collect();
    ids.extend(found.keys().copied());
    for app_id in ids {
        let folder = found.remove(&app_id).flatten();
        if let Some(record) = records.iter_mut().find(|r| steam_id(r) == Some(app_id)) {
            // A cache match may fill in the location of a displaced Windows
            // registration for display, but never changes its uninstall target.
            if !record.location.as_deref().is_some_and(|p| inventory::plain_path(p).is_ok_and(|p| p.is_dir())) {
                if let Some(folder) = folder {
                    record.display.steam_recovered_folder = Some(folder.path);
                    record.display.size_bytes = None;
                    record.display.size_source = None;
                } else if record.display.size_bytes.is_none() {
                    record.display.size_bytes = indexed.get(&app_id).copied().filter(|&bytes| bytes > 0);
                    record.display.size_source = record.display.size_bytes.map(|_| super::sizes::Source::SteamLibrary);
                }
            }
            continue;
        }
        let shared = app_id == 228980;
        let name = cache.get(&app_id).and_then(|app| app.name.clone())
            .or_else(|| markers.get(&app_id).filter(|name| !name.trim().is_empty()).cloned())
            .or_else(|| folder.as_ref().map(|folder| folder.name.clone()))
            .unwrap_or_else(|| format!("Steam App {app_id}"));
        let location = folder.map(|folder| folder.path);
        let library = location.as_deref().and_then(steam_library_for_location).unwrap_or(primary).to_owned();
        let size = location.is_none().then(|| indexed.get(&app_id).copied()).flatten().filter(|&bytes| bytes > 0);
        records.push(Record {
            identity: Identity::Steam { app_id, library }, name, publisher: "Steam".into(),
            version: String::new(), location, icon: None, command: None, msi: None, winget: None,
            protected: shared,
            display: inventory::DisplayDetails {
                component: shared, size_bytes: size,
                size_source: size.map(|_| super::sizes::Source::SteamLibrary),
                ..Default::default()
            },
        });
    }
}

fn merge_steam_installs(
    records: &mut Vec<Record>,
    installs: HashMap<u32, SteamInstall>,
    command_matches: impl Fn(&Record) -> bool,
) {
    const COMMON_REDISTRIBUTABLES: u32 = 228980;
    let components: HashSet<_> = records
        .iter()
        .filter(|record| record.display.component)
        .filter_map(steam_id)
        .collect();
    let protected: HashSet<_> = records
        .iter()
        .filter(|record| record.protected)
        .filter_map(steam_id)
        .collect();
    let mut matched = HashSet::new();
    records.retain_mut(|record| {
        let Some(id) = steam_id(record) else { return true };
        if id == COMMON_REDISTRIBUTABLES {
            record.protected = true;
            record.display.component = true;
        }
        let Some(install) = installs.get(&id) else {
            return true;
        };
        // A stale or broken Windows entry must not hide a matching game in Steam.
        if matched.contains(&id) || !matches_installation(record, install) || !command_matches(record)
        {
            return false;
        }
        matched.insert(id);
        record.protected |= protected.contains(&id);
        record.display.component |= components.contains(&id);
        record.location.get_or_insert_with(|| install.location.clone());
        if install.size.is_some() {
            record.display.size_bytes = install.size;
            record.display.size_source = Some(install.size_source());
        }
        true
    });
    records.extend(
        installs
            .into_iter()
            .filter(|(id, _)| !matched.contains(id))
            .map(|(app_id, install)| {
                let shared = app_id == COMMON_REDISTRIBUTABLES;
                let size_source = install.size_source();
                Record {
                    identity: Identity::Steam {
                        app_id,
                        library: install.library,
                    },
                    name: install.name,
                    publisher: "Steam".into(),
                    version: install.build,
                    location: Some(install.location),
                    icon: None,
                    msi: None,
                    winget: None,
                    command: Some(format!("steam://uninstall/{app_id}")),
                    protected: shared || protected.contains(&app_id),
                    display: inventory::DisplayDetails {
                        size_bytes: install.size,
                        size_source: Some(size_source),
                        component: shared || components.contains(&app_id),
                        ..Default::default()
                    },
                }
            }),
    );
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SteamStatus {
    Installed,
    FilesOnly,
    Unverified,
    NoFiles,
}

pub fn steam_status(record: &Record) -> Option<SteamStatus> {
    steam_id(record)?;
    if verified_steam_installation(record) {
        return Some(SteamStatus::Installed);
    }
    let has_folder = record.display.steam_recovered_folder.as_ref().or(record.location.as_ref()).is_some_and(|path| {
        steam_library_for_location(path).is_some()
            && inventory::plain_path(path).is_ok_and(|folder| folder.is_dir())
            && has_directory_entries(path)
    });
    Some(if has_folder {
        SteamStatus::FilesOnly
    } else {
        SteamStatus::Unverified
    })
}

/// Steam may know about a partial installation before it can be listed as
/// installed. A cached registry marker alone cannot start that uninstall.
pub fn registered_steam_uninstall(record: &Record) -> bool {
    if record.display.steam_recovered_folder.is_some() {
        return false;
    }
    let Identity::Desktop { .. } = record.identity else {
        return false;
    };
    let Some(app_id) = steam_id(record) else {
        return false;
    };
    if record.protected || record.display.component || app_id == 228980 {
        return false;
    }
    let Some(library) = record.location.as_deref().and_then(steam_library_for_location) else {
        return false;
    };
    let Some(text) = small_text(&manifest_path(library, app_id)) else { return false };
    let Some(manifest) = app_state(&text, app_id, false) else { return false };
    if !record.location.as_ref().is_some_and(|location| {
        inventory::same_path(location, &library.join(r"steamapps\common").join(manifest.directory))
    }) {
        return false;
    }
    let marker = Scope::User
        .key()
        .open_subkey_with_flags(
            format!(r"Software\Valve\Steam\Apps\{app_id}"),
            winreg::enums::KEY_READ,
        )
        .ok()
        .and_then(|key| key.get_value::<u32, _>("Installed").ok());
    let libraries = steam_libraries();
    let mut manifests = libraries.iter().filter(|known| manifest_path(known, app_id).symlink_metadata().is_ok());
    marker == Some(1)
        && manifests.next().is_some_and(|known| inventory::same_path(library, known))
        && manifests.next().is_none()
        && steam_command(record).is_some()
}

pub(super) struct SteamFolder {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub created_on: Option<String>,
}

impl SteamFolder {
    pub fn summary(self) -> InstalledApp {
        InstalledApp {
            id: self.id,
            name: self.name,
            publisher: "Steam".into(),
            version: String::new(),
            about_url: None,
            help_url: None,
            scope: Scope::User,
            kind: "win32",
            steam_status: Some(SteamStatus::FilesOnly),
            steam_local_removal: false,
            local_folder_removal: false,
            location: Some(self.path),
            files_location: None,
            registration: "Steam library folder".into(),
            start_menu_only: false,
            protected: false,
            can_uninstall: false,
            quiet_uninstaller: false,
            can_review_stale: false,
            can_force: false,
            component: false,
            size_bytes: None,
            size_source: None,
            size_pending: true,
            date_source: self.created_on.as_ref().map(|_| super::presentation::DateSource::FolderCreated),
            installed_on: self.created_on,
            has_icon: false,
        }
    }
}

fn has_directory_entries(path: &Path) -> bool {
    std::fs::read_dir(path).is_ok_and(|mut children| matches!(children.next(), Some(Ok(_))))
}

pub(super) fn untracked_steam_folders(records: &[Record], libraries: &[PathBuf]) -> Vec<SteamFolder> {
    use sha2::{Digest, Sha256};
    use std::os::windows::ffi::OsStrExt;
    let claimed: Vec<_> = records
        .iter()
        .flat_map(|record| [record.location.as_deref(), record.display.steam_recovered_folder.as_deref()])
        .flatten()
        .map(|path| inventory::plain_path(path).unwrap_or_else(|_| path.to_owned()))
        .collect();
    let mut seen = HashSet::new();
    let mut folders = Vec::new();
    for library in libraries {
        let common = library.join(r"steamapps\common");
        if inventory::plain_path(&common).is_err() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&common) else {
            continue;
        };
        for entry in entries.take(8192).flatten() {
            let name = entry.file_name();
            if !entry.file_type().is_ok_and(|kind| kind.is_dir())
                || ["Steamworks Shared", "Steam Controller Configs"]
                    .iter()
                    .any(|shared| name.eq_ignore_ascii_case(shared))
            {
                continue;
            }
            let path = entry.path();
            let Ok(resolved) = inventory::plain_path(&path) else {
                continue;
            };
            if claimed.iter().any(|known| {
                inventory::within(known, &resolved) || inventory::same_path(&path, known)
            })
                || !has_directory_entries(&path)
                || !seen.insert(resolved.clone())
            {
                continue;
            }
            let mut hash = Sha256::new();
            for value in resolved.as_os_str().encode_wide() {
                hash.update(value.to_le_bytes());
            }
            let id: String = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
            folders.push(SteamFolder {
                id: format!("steam-folder:{id}"),
                name: name.to_string_lossy().into_owned(),
                created_on: super::presentation::creation_day(&path),
                path,
            });
        }
    }
    folders.sort_by_cached_key(|folder| (folder.name.to_lowercase(), folder.path.clone()));
    folders
}

pub fn steam_absent(record: &Record) -> Result<bool, String> {
    let app_id = steam_id(record).ok_or("The Steam App ID could not be verified.")?;
    let cache_folder = super::steam_cleanup::cache_folder(record);
    if !cache_folder && inventory::steam_registered(app_id)? {
        return Ok(false);
    }
    let libraries = steam_libraries();
    if libraries.is_empty() {
        return Err("The Steam libraries could not be verified.".into());
    }
    let original = match &record.identity {
        Identity::Steam { library, .. } => Some(library.as_path()),
        _ => record
            .location
            .as_deref()
            .and_then(steam_library_for_location),
    };
    let without_manifest = steam_manifests_absent(app_id, original, libraries)?;
    Ok(without_manifest && (!cache_folder || record.location.as_deref().is_some_and(inventory::missing_on_local_drive)))
}

pub(super) fn steam_manifests_absent(
    app_id: u32,
    original: Option<&Path>,
    mut libraries: Vec<PathBuf>,
) -> Result<bool, String> {
    if let Some(library) = original {
        if !inventory::plain_path(&library.join("steamapps")).is_ok_and(|path| path.is_dir()) {
            return Err("The game's original Steam library is unavailable.".into());
        }
        if !libraries
            .iter()
            .any(|known| inventory::same_path(known, library))
        {
            libraries.push(library.to_owned());
        }
    }
    let mut checked = false;
    for library in libraries {
        let steamapps = library.join("steamapps");
        if !inventory::plain_path(&steamapps).is_ok_and(|path| path.is_dir()) {
            continue;
        }
        checked = true;
        let path = manifest_path(&library, app_id);
        match path.symlink_metadata() {
            Ok(_) => return Ok(false),
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound
                    && inventory::missing_on_local_drive(&path) => {}
            Err(error) => return Err(format!("Could not verify the Steam manifest: {error}")),
        }
    }
    checked
        .then_some(true)
        .ok_or_else(|| "The Steam libraries could not be read.".into())
}

/// A pending download or update can still own a game folder. Read all
/// manifests in that library, including ones that are not fully installed.
pub(super) fn unclaimed_steam_folder(library: &Path, folder: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(library.join("steamapps")) else { return false };
    let common = library.join(r"steamapps\common");
    for entry in entries {
        let Ok(entry) = entry else { return false };
        let name = entry.file_name();
        let name = name.to_string_lossy().to_ascii_lowercase();
        let Some(id) = name.strip_prefix("appmanifest_").and_then(|name| name.strip_suffix(".acf")) else { continue };
        let Some(state) = decimal_app_id(id).and_then(|id| {
            let text = small_text(&entry.path())?;
            let state = app_state(&text, id, false)?;
            Some(common.join(state.directory))
        }) else { return false };
        if inventory::same_path(&state, folder) { return false; }
    }
    true
}

fn riot_product(record: &Record, args: &[OsString]) -> bool {
    let Some(key) = registration(record).and_then(|key| key.strip_prefix("Riot Game ")) else {
        return false;
    };
    let Some((product, patchline)) = key.split_once('.') else {
        return false;
    };
    let safe = |value: &str| {
        value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    };
    !product.is_empty()
        && safe(product)
        && safe(patchline)
        && args
            == [
                OsString::from(format!("--uninstall-product={product}")),
                OsString::from(format!("--uninstall-patchline={patchline}")),
            ]
}

pub fn riot_command(record: &Record, exe: &Path, args: &[OsString]) -> bool {
    let Some(client_dir) = exe.parent() else {
        return false;
    };
    let Some(riot_root) = client_dir.parent() else {
        return false;
    };
    let Some(install) = record
        .location
        .as_deref()
        .and_then(|path| inventory::plain_path(path).ok())
    else {
        return false;
    };
    record
        .publisher
        .trim_end_matches('.')
        .eq_ignore_ascii_case("Riot Games, Inc")
        && exe
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("RiotClientServices.exe"))
        && client_dir
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("Riot Client"))
        && riot_root
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("Riot Games"))
        && inventory::within(&install, riot_root)
        && !inventory::same_path(&install, riot_root)
        && riot_product(record, args)
}

pub(super) fn creative_cloud_desktop(record: &Record) -> bool {
    matches!(record.identity, Identity::Desktop { scope: Scope::Machine, .. })
        && registration(record).is_some_and(|key| key.eq_ignore_ascii_case("Adobe Creative Cloud"))
        && record.publisher.trim_end_matches('.').eq_ignore_ascii_case("Adobe Inc")
}

pub(super) fn creative_cloud_app_id(id: &str) -> bool {
    id.rsplit_once(':').is_some_and(|(identity, _)| {
        ["Registry32", "Registry64"].iter().any(|view| {
            identity.eq_ignore_ascii_case(&format!("desktop:Machine:{view}:{}\\Adobe Creative Cloud", inventory::UNINSTALL))
        })
    })
}

pub(super) fn adobe_desktop_command(record: &Record, exe: &Path, args: &[OsString]) -> bool {
    use windows_sys::Win32::UI::Shell::{FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86};
    creative_cloud_desktop(record) && args.is_empty() && [&FOLDERID_ProgramFiles, &FOLDERID_ProgramFilesX86]
        .iter().any(|root| installed_tool(root, Path::new(r"Adobe\Adobe Creative Cloud\ACC\Creative Cloud Uninstaller.exe"), exe))
}

/// Products recognized by their registered HDBox command, excluding shared components.
pub(super) fn creative_cloud_products(records: &[Record]) -> Vec<String> {
    records.iter().filter(|record| !record.display.component)
        .filter_map(|record| {
            let (exe, args) = inventory::parse_registered_command(record.command.as_deref()?)?;
            let resolved = inventory::plain_path(&exe).ok()?;
            adobe_command(record, &resolved, &args).then(|| record.name.clone())
        }).collect()
}

pub fn adobe_command(record: &Record, exe: &Path, args: &[OsString]) -> bool {
    use windows_sys::Win32::UI::Shell::{
        FOLDERID_ProgramFilesCommon, FOLDERID_ProgramFilesCommonX86,
    };
    if !matches!(
        record.identity,
        Identity::Desktop {
            scope: Scope::Machine,
            ..
        }
    ) || !record
        .publisher
        .trim_end_matches('.')
        .eq_ignore_ascii_case("Adobe Inc")
    {
        return false;
    }
    let Some(key) = registration(record) else {
        return false;
    };
    let Some(sap) = args
        .iter()
        .find_map(|arg| arg.to_str()?.strip_prefix("--sapCode="))
    else {
        return false;
    };
    let Some(version) = args
        .iter()
        .find_map(|arg| arg.to_str()?.strip_prefix("--productVersion="))
    else {
        return false;
    };
    if sap.is_empty()
        || !sap.bytes().all(|b| b.is_ascii_alphanumeric())
        || semver_part(version).is_none()
        || !key.eq_ignore_ascii_case(&format!("{sap}_{}", version.replace('.', "_")))
    {
        return false;
    }
    // Adobe's HDBox accepts these switches for the individual registered product.
    const SWITCHES: &[&str] = &[
        "--uninstall",
        "--sapCode",
        "--productVersion",
        "--productPlatform",
        "--productAdobeCode",
        "--productName",
        "--mode",
    ];
    let mut seen = std::collections::HashSet::new();
    if !args.iter().all(|arg| {
        arg.to_str()
            .and_then(|s| s.split_once('='))
            .is_some_and(|(key, value)| {
                SWITCHES.contains(&key) && !value.is_empty() && seen.insert(key)
            })
    }) || !args.iter().any(|arg| arg == "--uninstall=1")
    {
        return false;
    }
    [
        &FOLDERID_ProgramFilesCommon,
        &FOLDERID_ProgramFilesCommonX86,
    ]
    .iter()
    .any(|id| {
        crate::storage::known_folder(id)
            .and_then(|dir| {
                inventory::plain_path(
                    &dir.join(r"Adobe\Adobe Desktop Common\HDBox\Uninstaller.exe"),
                )
                .ok()
            })
            .is_some_and(|registered| inventory::same_path(&registered, exe))
    })
}

fn semver_part(version: &str) -> Option<()> {
    (!version.is_empty()
        && version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())))
    .then_some(())
}

fn installed_tool(folder: &windows_sys::core::GUID, relative: &Path, actual: &Path) -> bool {
    crate::storage::known_folder(folder)
        .and_then(|root| inventory::plain_path(&root.join(relative)).ok())
        .is_some_and(|expected| inventory::same_path(&expected, actual))
}

pub fn visual_studio_command(record: &Record, exe: &Path, args: &[OsString]) -> bool {
    use windows_sys::Win32::UI::Shell::FOLDERID_ProgramFilesX86;
    let [verb, selector, target] = args else {
        return false;
    };
    let Some(id) = registration(record) else {
        return false;
    };
    if !matches!(
        record.identity,
        Identity::Desktop {
            scope: Scope::Machine,
            ..
        }
    ) || !record
        .publisher
        .eq_ignore_ascii_case("Microsoft Corporation")
        || id.len() != 8
        || !id.bytes().all(|byte| byte.is_ascii_hexdigit())
        || verb != "uninstall"
        || selector != "--installPath"
        || !installed_tool(
            &FOLDERID_ProgramFilesX86,
            Path::new(r"Microsoft Visual Studio\Installer\setup.exe"),
            exe,
        )
    {
        return false;
    }
    let Some(location) = record
        .location
        .as_deref()
        .and_then(|path| inventory::plain_path(path).ok())
    else {
        return false;
    };
    location.is_dir()
        && inventory::is_launch_root(&location, true)
        && !exe.parent().is_some_and(|installer| {
            inventory::within(&location, installer) || inventory::within(installer, &location)
        })
        && inventory::plain_path(Path::new(target))
            .is_ok_and(|target| inventory::same_path(&target, &location))
}

pub fn overwolf_command(record: &Record, exe: &Path, args: &[OsString]) -> bool {
    use windows_sys::Win32::UI::Shell::{FOLDERID_LocalAppData, FOLDERID_ProgramFilesX86};
    let Some(id) = registration(record).and_then(|key| key.strip_prefix("Overwolf_")) else {
        return false;
    };
    if !matches!(
        record.identity,
        Identity::Desktop {
            scope: Scope::User,
            ..
        }
    ) || id.len() != 40
        || !id.bytes().all(|byte| byte.is_ascii_lowercase())
        || args != [OsString::from(format!("--uninstall-app={id}"))]
        || !installed_tool(
            &FOLDERID_ProgramFilesX86,
            Path::new(r"Overwolf\OWUninstaller.exe"),
            exe,
        )
    {
        return false;
    }
    let Some(root) = crate::storage::known_folder(&FOLDERID_LocalAppData)
        .and_then(|dir| inventory::plain_path(&dir.join(r"Overwolf\Extensions").join(id)).ok())
    else {
        return false;
    };
    root.is_dir()
        && record
            .icon
            .as_deref()
            .and_then(|icon| inventory::plain_path(icon).ok())
            .is_some_and(|icon| icon.is_file() && inventory::within(&icon, &root))
}

pub fn installshield_command(record: &Record, exe: &Path, args: &[OsString]) -> bool {
    use windows_sys::Win32::UI::Shell::{FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86};
    let Some(id) = registration(record).and_then(inventory::product_code) else {
        return false;
    };
    if !matches!(
        record.identity,
        Identity::Desktop {
            scope: Scope::Machine,
            ..
        }
    ) || record.publisher.is_empty()
        || !args
            .iter()
            .any(|arg| arg == "-remove" || arg == "-removeonly")
        || !args
            .iter()
            .all(|arg| arg == "-remove" || arg == "-removeonly" || arg == "-runfromtemp")
    {
        return false;
    }
    let Some(name) = exe.file_name() else {
        return false;
    };
    let relative = Path::new("InstallShield Installation Information")
        .join(id)
        .join(name);
    [&FOLDERID_ProgramFiles, &FOLDERID_ProgramFilesX86]
        .into_iter()
        .any(|folder| installed_tool(folder, &relative, exe))
}

pub(super) fn is_msys2(record: &Record) -> bool {
    matches!(
        record.identity,
        Identity::Desktop {
            scope: Scope::User,
            ..
        }
    ) && record.name == "MSYS2"
        && record.publisher == "The MSYS2 Developers"
        && registration(record)
            .and_then(inventory::product_code)
            .is_some()
}

pub(super) fn msys2_command(record: &Record, exe: &Path, args: &[OsString]) -> bool {
    if !is_msys2(record) || args != ["--start-uninstaller"] {
        return false;
    }
    let Some(root) = inventory::registered_folder(record) else {
        return false;
    };
    if !root
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("msys64"))
    {
        return false;
    }
    inventory::plain_path(&root.join("uninstall.exe"))
        .is_ok_and(|path| inventory::same_path(&path, exe))
        && record
            .icon
            .as_deref()
            .and_then(|path| inventory::plain_path(path).ok())
            .is_some_and(|icon| inventory::same_path(&icon, exe))
        && ["msys2_shell.cmd", r"usr\bin\pacman.exe"]
            .iter()
            .all(|file| inventory::plain_path(&root.join(file)).is_ok_and(|path| path.is_file()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steam_registration(id: u32, location: PathBuf) -> Record {
        Record {
            identity: Identity::Desktop {
                key: format!("{}\\Steam App {id}", inventory::UNINSTALL),
                scope: Scope::Machine,
                view: View::Registry32,
            },
            name: "Old registration".into(),
            publisher: String::new(),
            version: "1".into(),
            location: Some(location),
            icon: None,
            command: Some(format!("steam://uninstall/{id}")),
            msi: None,
            winget: None,
            protected: false,
            display: inventory::DisplayDetails::default(),
        }
    }

    #[test]
    fn stale_or_broken_steam_registrations_do_not_hide_a_verified_manifest() {
        let library = PathBuf::from(r"D:\SteamLibrary");
        let location = library.join(r"steamapps\common\Verified");
        for (arp_path, command_matches) in [
            (PathBuf::from(r"E:\SteamLibrary\steamapps\common\Verified"), true),
            (location.clone(), false),
        ] {
            let mut records = vec![steam_registration(42, arp_path)];
            let verified = SteamInstall {
                library: library.clone(),
                location: location.clone(),
                name: "Verified game".into(),
                build: "7".into(),
                size: Some(123),
                rank: 2,
            };
            merge_steam_installs(&mut records, HashMap::from([(42, verified)]), |_| command_matches);
            assert!(matches!(records.as_slice(), [game]
                if matches!(game.identity, Identity::Steam { app_id: 42, .. })
                    && game.location.as_ref() == Some(&location)
                    && game.command.as_deref() == Some("steam://uninstall/42")));
        }
    }

    #[test]
    fn untracked_steam_folders_exclude_claimed_empty_and_shared_directories() {
        let library = std::env::temp_dir().join(format!("myle-steam-folders-{}", uuid::Uuid::new_v4()));
        let steamapps = library.join("steamapps");
        let common = steamapps.join("common");
        let dirs = ["Known", "Untracked", "Empty", "Steamworks Shared"];
        for name in dirs {
            let folder = common.join(name);
            std::fs::create_dir_all(&folder).unwrap();
            if name != "Empty" {
                std::fs::write(folder.join("contents.bin"), [42]).unwrap();
            }
        }
        let records = [steam_registration(42, common.join("Known"))];
        let folders = untracked_steam_folders(&records, std::slice::from_ref(&library));
        for name in dirs {
            let folder = common.join(name);
            if name != "Empty" {
                std::fs::remove_file(folder.join("contents.bin")).unwrap();
            }
            std::fs::remove_dir(folder).unwrap();
        }
        std::fs::remove_dir(common).unwrap();
        std::fs::remove_dir(steamapps).unwrap();
        std::fs::remove_dir(library).unwrap();
        assert!(matches!(folders.as_slice(), [folder] if folder.name == "Untracked"));
    }

    #[test]
    fn steam_size_uses_the_top_level_manifest_for_the_selected_app_id() {
        let text = "\"AppState\"\n{\n\"appid\" \"42\"\n\"installdir\" \"Game\"\n\"StateFlags\" \"4\"\n\"SizeOnDisk\" \"103265684584\"\n\"InstalledDepots\"\n{\n\"SizeOnDisk\" \"9\"\n}\n}";
        let state = app_state(text, 42, true).unwrap();
        assert_eq!(
            (state.size, state.directory),
            (Some(103_265_684_584), "Game")
        );
        assert!(app_state(text, 43, true).is_none());
        assert!(app_state(&text.replace("\"Game\"", "\"..\""), 42, true).is_none());
        assert!(app_state(&text.replace("\"4\"", "\"2\""), 42, true).is_none());
    }

    #[test]
    fn steam_manifest_supplies_a_missing_registration_and_prevents_early_cleanup() {
        let tmp = std::env::temp_dir().join(format!("myle-steam-{}", uuid::Uuid::new_v4()));
        let first = tmp.join("library1");
        let second = tmp.join("library2");
        for library in [&first, &second] {
            std::fs::create_dir_all(library.join(r"steamapps\common\Fixture")).unwrap();
        }
        let manifest = |library: &Path| manifest_path(library, 42);
        let text = "\"AppState\"\n{\n\"appid\" \"42\"\n\"installdir\" \"Fixture\"\n\"name\" \"Fixture Name\"\n\"StateFlags\" \"4\"\n\"SizeOnDisk\" \"450\"\n\"buildid\" \"23\"\n}";
        let libraries = vec![first.clone(), second.clone()];
        std::fs::write(manifest(&first), text).unwrap();
        assert!(!unclaimed_steam_folder(&first, &first.join(r"steamapps\common\Fixture")));
        assert!(unclaimed_steam_folder(&first, &first.join(r"steamapps\common\Other")));
        std::fs::write(manifest(&first), text.replace("\"4\"", "\"2\"")).unwrap();
        assert!(!unclaimed_steam_folder(&first, &first.join(r"steamapps\common\Fixture")));
        std::fs::write(manifest(&first), text).unwrap();
        let mut records = Vec::new();
        add_steam_manifests(&mut records, &libraries);
        assert!(
            matches!(records.as_slice(), [game] if steam_id(game) == Some(42) && game.name == "Fixture Name")
        );
        assert_eq!(
            steam_manifests_absent(42, Some(&first), libraries.clone()),
            Ok(false)
        );
        std::fs::write(manifest(&second), text).unwrap();
        assert!(unique_installation(42, &libraries).is_none());
        std::fs::remove_file(manifest(&first)).unwrap();
        assert_eq!(
            steam_manifests_absent(42, Some(&first), libraries.clone()),
            Ok(false)
        );
        std::fs::remove_file(manifest(&second)).unwrap();
        assert_eq!(
            steam_manifests_absent(42, Some(&first), libraries.clone()),
            Ok(true)
        );
        std::fs::rename(first.join("steamapps"), first.join("offline")).unwrap();
        assert!(steam_manifests_absent(42, Some(&first), libraries).is_err());
        std::fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    #[ignore = "reads this PC's Steam inventory and registry without starting Steam"]
    fn steam_inventory_uses_the_local_manifest_for_a_registration_without_location() {
        let records = inventory::desktop().unwrap();
        let folders = untracked_steam_folders(&records, &steam_libraries());
        eprintln!(
            "Steam folders without verified registrations: {:?}",
            folders.iter().map(|folder| &folder.name).collect::<Vec<_>>()
        );
        let gta = records
            .iter()
            .find(|record| steam_id(record) == Some(3240220))
            .unwrap();
        assert!(gta.location.as_deref().is_some_and(|path| path.is_dir()));
        assert!(verified_steam_installation(gta));
        assert_eq!(steam_absent(gta), Ok(false));
        let shared = records
            .iter()
            .find(|record| steam_id(record) == Some(228980))
            .unwrap();
        assert!(shared.protected && !shared.summary().can_uninstall);
    }

    #[test]
    fn riot_arguments_must_match_the_exact_registered_product() {
        let record = Record {
            identity: Identity::Desktop {
                key: format!("{}\\Riot Game league_of_legends.live", inventory::UNINSTALL),
                scope: Scope::Machine,
                view: View::Registry32,
            },
            name: "League".into(),
            publisher: "Riot Games, Inc".into(),
            version: "1".into(),
            location: None,
            icon: None,
            command: None,
            msi: None,
            winget: None,
            protected: false,
            display: inventory::DisplayDetails::default(),
        };
        let mut args = vec![
            "--uninstall-product=league_of_legends".into(),
            "--uninstall-patchline=live".into(),
        ];
        assert!(riot_product(&record, &args));
        args[0] = "--uninstall-product=teamfighttactics".into();
        assert!(!riot_product(&record, &args));
    }

    #[test]
    #[ignore = "reads this PC's installed program registrations without starting them"]
    fn verified_launcher_and_shared_uninstallers_resolve_on_this_pc() {
        let records = inventory::desktop().unwrap();
        for name in [
            "DSX",
            "League of Legends",
            "Teamfight Tactics",
            "Adobe Photoshop 2026",
            "Ubisoft Connect",
            "Google Drive",
            "Visual Studio Professional 2026",
            "Visual Studio Build Tools 2022",
            "Mobalytics",
            "Realtek USB Audio",
            "Alienware Command Center Package Manager",
        ] {
            let records: Vec<_> = records
                .iter()
                .filter(|row| row.name.trim() == name && !row.protected)
                .collect();
            assert!(!records.is_empty(), "missing local example {name}");
            assert!(
                records
                    .iter()
                    .any(|record| inventory::desktop_command(record).is_some()),
                "{name} has no verified uninstaller"
            );
        }
    }
}
