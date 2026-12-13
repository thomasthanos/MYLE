//! Presentation metadata from Steam's local cache. This is not proof of installation.
use super::inventory::{self, Scope};
use std::{collections::HashMap, io::Read, path::Path};

#[derive(Default)]
pub(super) struct App {
    pub name: Option<String>,
    pub directory: Option<String>,
    pub icon: Option<String>,
    pub install_estimate: Option<u64>,
}

pub(super) fn cached_apps(steam: &Path) -> HashMap<u32, App> {
    const LIMIT: u64 = 64 * 1024 * 1024;
    let path = steam.join(r"appcache\appinfo.vdf");
    let read = || -> Option<Vec<u8>> {
        inventory::plain_path(&path).ok()?;
        let file = std::fs::File::open(&path).ok()?;
        let mut bytes = Vec::new();
        file.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 <= LIMIT).then_some(bytes)
    };
    let language = Scope::User
        .key()
        .open_subkey(r"Software\Valve\Steam")
        .and_then(|key| key.get_value::<String, _>("Language"))
        .unwrap_or_else(|_| "english".into());
    read()
        .and_then(|bytes| parse_app_cache(&bytes, &language))
        .unwrap_or_default()
}

pub(super) fn installed_markers() -> HashMap<u32, String> {
    use winreg::enums::KEY_READ;
    let Ok(root) = Scope::User
        .key()
        .open_subkey_with_flags(r"Software\Valve\Steam\Apps", KEY_READ)
    else {
        return HashMap::new();
    };
    crate::uninstall::readable_keys(&root)
        .take(16384)
        .filter_map(|leaf| {
            let id = super::launchers::decimal_app_id(&leaf)?;
            let key = root.open_subkey_with_flags(&leaf, KEY_READ).ok()?;
            if key.get_value::<u32, _>("Installed").ok()? != 1 {
                return None;
            }
            let name = key.get_value::<String, _>("Name").unwrap_or_default();
            Some((id, name))
        })
        .collect()
}

fn take<'a>(input: &mut &'a [u8], size: usize) -> Option<&'a [u8]> {
    let (value, rest) = input.split_at_checked(size)?;
    *input = rest;
    Some(value)
}

fn number(input: &mut &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(take(input, 4)?.try_into().ok()?))
}

fn string<'a>(input: &mut &'a [u8]) -> Option<&'a [u8]> {
    let end = input.iter().position(|&b| b == 0)?;
    let value = take(input, end)?;
    take(input, 1)?;
    Some(value)
}

// AppInfo v39/v40 have inline names. v41 stores key names in a shared table.
// Each record is length-prefixed, so an unsupported field affects only that app.
fn parse_app_cache(bytes: &[u8], language: &str) -> Option<HashMap<u32, App>> {
    let mut records = bytes;
    let magic = number(&mut records)?;
    number(&mut records)?; // Universe
    let keys = match magic {
        0x07564427 | 0x07564428 => None,
        0x07564429 => {
            let offset =
                usize::try_from(u64::from_le_bytes(take(&mut records, 8)?.try_into().ok()?))
                    .ok()?;
            records = bytes.get(16..offset)?;
            let mut table = bytes.get(offset..)?;
            let count = number(&mut table)? as usize;
            if count > 262_144 || count > table.len() {
                return None;
            }
            Some(
                (0..count)
                    .map(|_| string(&mut table))
                    .collect::<Option<Vec<_>>>()?,
            )
        }
        _ => return None,
    };
    let header = if magic == 0x07564427 { 40 } else { 60 };
    let mut apps = HashMap::new();
    while let Some(id) = number(&mut records) {
        if id == 0 {
            break;
        }
        let size = number(&mut records)? as usize;
        let entry = take(&mut records, size)?;
        if let Some(app) = entry
            .get(header..)
            .and_then(|body| parse_app(body, keys.as_deref(), language))
        {
            apps.entry(id).or_insert(app);
        }
    }
    Some(apps)
}

#[derive(Clone, Copy)]
enum Field<'a> {
    Text(&'a [u8]),
    Unsigned(u64),
    Other,
}

impl<'a> Field<'a> {
    fn text(self) -> Option<&'a str> {
        let Self::Text(bytes) = self else { return None };
        std::str::from_utf8(bytes).ok().map(str::trim)
    }

    fn unsigned(self) -> Option<u64> {
        match self {
            Self::Unsigned(value) => Some(value),
            _ => self.text()?.parse().ok(),
        }
    }

    fn enabled(self) -> bool {
        self.unsigned().map_or_else(
            || self.text().is_some_and(|s| s.eq_ignore_ascii_case("true")),
            |n| n != 0,
        )
    }
}

#[derive(Default)]
struct Depot<'a> {
    size: Option<u64>,
    os: Option<&'a str>,
    language: Option<&'a str>,
    compatible_arch: Option<bool>,
    excluded: bool,
}

impl Depot<'_> {
    fn windows_base_size(&self, language: &str) -> Option<u64> {
        let matches = |list: &str, value: &str| {
            list.is_empty()
                || list
                    .split(',')
                    .any(|entry| entry.trim().eq_ignore_ascii_case(value))
        };
        (!self.excluded
            && self.compatible_arch != Some(false)
            && self.os.is_none_or(|os| matches(os, "windows"))
            && self
                .language
                .is_none_or(|languages| matches(languages, language)))
        .then_some(self.size)
        .flatten()
    }
}

fn depot_field<'a>(depot: &mut Depot<'a>, section: &[&[u8]], key: &[u8], value: Field<'a>) {
    match (section, key) {
        ([b"manifests", b"public"], b"size") => depot.size = value.unsigned(),
        ([b"config"], b"oslist") => depot.os = value.text(),
        ([b"config"], b"language") => depot.language = value.text(),
        ([b"config"], b"osarch") => {
            let width = if cfg!(target_pointer_width = "64") {
                64
            } else {
                32
            };
            depot.compatible_arch = Some(value.unsigned().map_or_else(
                || {
                    value.text().is_some_and(|arch| {
                        arch.is_empty()
                            || (width == 64 && matches!(arch, "x64" | "x86_64" | "amd64"))
                            || (width == 32 && matches!(arch, "x86" | "i386"))
                    })
                },
                |arch| arch == 0 || arch == width,
            ));
        }
        (
            [] | [b"config"],
            b"dlcappid" | b"depotfromapp" | b"sharedinstall" | b"optional" | b"lowviolence",
        ) => {
            depot.excluded |= value.enabled();
        }
        _ => {}
    }
}

fn parse_app(mut body: &[u8], keys: Option<&[&[u8]]>, language: &str) -> Option<App> {
    let mut parents: Vec<&[u8]> = Vec::new();
    let mut result = App::default();
    let mut depots = HashMap::<u32, Depot>::new();
    while let Some(tag) = take(&mut body, 1).map(|bytes| bytes[0]) {
        if tag == 8 || tag == 11 {
            if parents.pop().is_none() {
                result.install_estimate = depots
                    .values()
                    .filter_map(|depot| depot.windows_base_size(language))
                    .try_fold(0u64, u64::checked_add)
                    .filter(|&size| size > 0);
                return (result.name.is_some()
                    || result.directory.is_some()
                    || result.install_estimate.is_some())
                .then_some(result);
            }
            continue;
        }
        let key = match keys {
            Some(table) => *table.get(number(&mut body)? as usize)?,
            None => string(&mut body)?,
        };
        let value = match tag {
            0 if parents.len() < 32 => {
                parents.push(key);
                continue;
            }
            1 => Field::Text(string(&mut body)?),
            2 => Field::Unsigned(u64::from(number(&mut body)?)),
            3 | 4 | 6 => {
                take(&mut body, 4)?;
                Field::Other
            }
            7 => Field::Unsigned(u64::from_le_bytes(take(&mut body, 8)?.try_into().ok()?)),
            10 => {
                let signed = i64::from_le_bytes(take(&mut body, 8)?.try_into().ok()?);
                u64::try_from(signed)
                    .ok()
                    .map_or(Field::Other, Field::Unsigned)
            }
            _ => return None,
        };
        match (parents.as_slice(), key) {
            ([b"appinfo", b"common"], b"name") => result.name = app_string(value),
            ([b"appinfo", b"config"], b"installdir") => result.directory = app_string(value),
            ([b"appinfo", b"common"], b"icon") => result.icon = app_string(value),
            ([b"appinfo", b"depots", id, section @ ..], _) => {
                if let Some(id) = std::str::from_utf8(id)
                    .ok()
                    .and_then(super::launchers::decimal_app_id)
                {
                    depot_field(depots.entry(id).or_default(), section, key, value);
                }
            }
            _ => {}
        }
    }
    None
}

fn app_string(value: Field<'_>) -> Option<String> {
    value
        .text()
        .filter(|value| !value.is_empty() && value.len() <= 512)
        .map(str::to_owned)
}

/// AppID-to-byte entries nested inside a modern libraryfolders.vdf. Read
/// only the apps block of a numbered library, never unrelated numeric values.
pub(super) fn indexed_apps(text: &str) -> HashMap<u32, u64> {
    let mut apps = HashMap::new();
    let mut sections = Vec::new();
    let mut label = None;
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        match line {
            "{" => sections.push(label.take().unwrap_or("")),
            "}" => {
                sections.pop();
                label = None;
            }
            _ => {
                let Some((key, value)) =
                    line.strip_prefix('"').and_then(|line| line.split_once('"'))
                else {
                    continue;
                };
                label = Some(key);
                if let [root, library, child] = sections.as_slice()
                    && root.eq_ignore_ascii_case("libraryfolders")
                    && !library.is_empty()
                    && library.bytes().all(|byte| byte.is_ascii_digit())
                    && child.eq_ignore_ascii_case("apps")
                    && let Some(id) = super::launchers::decimal_app_id(key)
                    && let Some(bytes) = value
                        .trim()
                        .strip_prefix('"')
                        .and_then(|s| s.strip_suffix('"'))
                        .and_then(|s| s.parse().ok())
                {
                    apps.entry(id)
                        .and_modify(|previous| {
                            if *previous != bytes {
                                *previous = 0;
                            }
                        })
                        .or_insert(bytes);
                }
            }
        }
    }
    apps
}

pub(super) fn cached_icon(steam: &Path, id: u32, hash: &str) -> Option<super::icons::Source> {
    if hash.len() != 40 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let cache = steam.join(r"appcache\librarycache");
    let folder = cache.join(id.to_string());
    let file = format!("{hash}.jpg");
    std::iter::once(folder.join(&file))
        .chain(
            std::fs::read_dir(&folder)
                .into_iter()
                .flatten()
                .take(64)
                .flatten()
                .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
                .map(|entry| entry.path().join(&file)),
        )
        .find(|path| inventory::plain_path(path).is_ok_and(|path| path.is_file()))
        .map(super::icons::Source::SteamJpeg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexed_sizes_only_come_from_library_apps() {
        let source = r#""libraryfolders"
{
    "0"
    {
        "path" "C:\\Steam"
        "321" "22222"
        "apps"
        {
            "42" "700"
            "64" "123"
        }
    }
    "1"
    {
        "path" "D:\\SteamLibrary"
        "apps"
        {
            "42" "800"
        }
    }
}"#;
        assert_eq!(indexed_apps(source), HashMap::from([(42, 0), (64, 123)]));
    }

    #[test]
    fn app_cache_reads_names_and_directories_without_using_other_sections() {
        let keys = [
            b"appinfo".as_slice(),
            b"common",
            b"name",
            b"config",
            b"installdir",
            b"other",
        ];
        let mut body = Vec::new();
        for (tag, key, value) in [
            (0u8, 0u32, None),
            (0, 1, None),
            (1, 2, Some("Example Game")),
            (8, 0, None),
            (0, 3, None),
            (1, 4, Some("GameDir")),
            (8, 0, None),
            (0, 5, None),
            (1, 4, Some("Wrong")),
            (8, 0, None),
            (8, 0, None),
            (8, 0, None),
        ] {
            body.push(tag);
            if tag != 8 {
                body.extend_from_slice(&key.to_le_bytes());
            }
            if let Some(value) = value {
                body.extend_from_slice(value.as_bytes());
                body.push(0);
            }
        }
        let mut fixture = Vec::new();
        fixture.extend_from_slice(&0x07564429u32.to_le_bytes());
        fixture.extend_from_slice(&1u32.to_le_bytes());
        fixture.extend_from_slice(&((16 + 8 + 60 + body.len() + 4) as u64).to_le_bytes());
        fixture.extend_from_slice(&42u32.to_le_bytes());
        fixture.extend_from_slice(&((60 + body.len()) as u32).to_le_bytes());
        fixture.extend_from_slice(&[0; 60]);
        fixture.extend_from_slice(&body);
        fixture.extend_from_slice(&0u32.to_le_bytes());
        fixture.extend_from_slice(&(keys.len() as u32).to_le_bytes());
        for key in keys {
            fixture.extend_from_slice(key);
            fixture.push(0);
        }

        let apps = parse_app_cache(&fixture, "english").unwrap();
        assert_eq!(apps[&42].name.as_deref(), Some("Example Game"));
        assert_eq!(apps[&42].directory.as_deref(), Some("GameDir"));
        assert!(parse_app_cache(&fixture[..fixture.len() - 2], "english").is_none());
    }

    #[test]
    fn steam_estimate_counts_matching_public_base_depots() {
        fn header(bytes: &mut Vec<u8>, tag: u8, key: &str) {
            bytes.push(tag);
            bytes.extend_from_slice(key.as_bytes());
            bytes.push(0);
        }
        fn text(bytes: &mut Vec<u8>, key: &str, value: &str) {
            header(bytes, 1, key);
            bytes.extend_from_slice(value.as_bytes());
            bytes.push(0);
        }

        let mut body = Vec::new();
        header(&mut body, 0, "appinfo");
        header(&mut body, 0, "depots");
        let compatible = if cfg!(target_pointer_width = "64") {
            "64"
        } else {
            "32"
        };
        let incompatible = if compatible == "64" { "32" } else { "64" };
        for (id, os, arch, language, excluded, branch, size) in [
            (
                101,
                "windows",
                compatible,
                "",
                "",
                "public",
                1_706_158_457u64,
            ),
            (102, "", "", "english", "", "public", 300),
            (103, "macos,linux", "", "", "", "public", 99_000),
            (104, "windows", incompatible, "", "", "public", 99_000),
            (105, "windows", "", "french", "", "public", 99_000),
            (106, "windows", "", "", "dlcappid", "public", 99_000),
            (107, "windows", "", "", "depotfromapp", "public", 99_000),
            (108, "windows", "", "", "optional", "public", 99_000),
            (109, "windows", "", "", "", "beta", 99_000),
        ] {
            header(&mut body, 0, &id.to_string());
            header(&mut body, 0, "config");
            text(&mut body, "oslist", os);
            text(&mut body, "osarch", arch);
            text(&mut body, "language", language);
            body.push(8);
            if !excluded.is_empty() {
                header(&mut body, 2, excluded);
                body.extend_from_slice(&1u32.to_le_bytes());
            }
            header(&mut body, 0, "manifests");
            header(&mut body, 0, branch);
            header(&mut body, 7, "size");
            body.extend_from_slice(&size.to_le_bytes());
            text(&mut body, "download", "500000");
            body.extend_from_slice(&[8, 8, 8]);
        }
        body.extend_from_slice(&[8, 8, 8]);
        let app = parse_app(&body, None, "english").unwrap();
        assert_eq!(app.install_estimate, Some(1_706_158_757));
    }
}
