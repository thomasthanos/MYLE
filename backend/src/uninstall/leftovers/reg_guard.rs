//! The Registry half of the hard deny list (re-exported by `guard`): which keys
//! may be deleted whole, and which values may be deleted one by one.
use super::guard::{Places, expand_env, expand_windows, short_name};
use crate::disk_analyzer::protect::parts;
use crate::uninstall::inventory::{self, Scope};
use std::path::{Path, PathBuf};
use winreg::enums::KEY_READ;

/// What a Registry read found. Something that is there but cannot be read is
/// never mistaken for something missing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lookup<T> {
    Missing,
    Found(T),
    Unreadable,
}

/// What the Classes content rules read from the Registry (a trait so tests can
/// use an in-memory fixture).
pub trait ClassReader {
    /// A text value as stored (not expanded); `name` is empty for the default value.
    fn value(&self, hive: Scope, key: &str, name: &str) -> Lookup<String>;
    /// The names of a key's subkeys.
    fn subkeys(&self, hive: Scope, key: &str) -> Lookup<Vec<String>>;
}

/// The live Registry.
pub struct LiveRegistry;

fn open(hive: Scope, key: &str) -> Lookup<winreg::RegKey> {
    match hive.key().open_subkey_with_flags(key, KEY_READ) {
        Ok(key) => Lookup::Found(key),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Lookup::Missing,
        Err(_) => Lookup::Unreadable,
    }
}

impl ClassReader for LiveRegistry {
    fn value(&self, hive: Scope, key: &str, name: &str) -> Lookup<String> {
        let key = match open(hive, key) {
            Lookup::Found(key) => key,
            Lookup::Missing => return Lookup::Missing,
            Lookup::Unreadable => return Lookup::Unreadable,
        };
        match key.get_value::<String, _>(name) {
            Ok(value) => Lookup::Found(value),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Lookup::Missing,
            // Access denied, or not text (a number, binary data).
            Err(_) => Lookup::Unreadable,
        }
    }

    fn subkeys(&self, hive: Scope, key: &str) -> Lookup<Vec<String>> {
        let key = match open(hive, key) {
            Lookup::Found(key) => key,
            Lookup::Missing => return Lookup::Missing,
            Lookup::Unreadable => return Lookup::Unreadable,
        };
        match key.enum_keys().collect::<Result<Vec<String>, _>>() {
            Ok(names) => Lookup::Found(names),
            Err(_) => Lookup::Unreadable,
        }
    }
}

struct Ctx<'a> {
    hive: Scope,
    places: &'a Places,
    reader: &'a dyn ClassReader,
    /// The whole key, as written.
    orig: Vec<&'a str>,
}

impl Ctx<'_> {
    /// The first `n` parts of the key, as written.
    fn path(&self, n: usize) -> String {
        self.orig[..n].join("\\")
    }
}

/// `{8-4-4-4-12}` hexadecimal digits, nothing else.
pub(crate) fn braced(part: &str) -> bool {
    let b = part.as_bytes();
    b.len() == 38
        && b[0] == b'{'
        && b[37] == b'}'
        && [9, 14, 19, 24].iter().all(|&i| b[i] == b'-')
        && b.iter().enumerate().all(|(i, c)| matches!(i, 0 | 9 | 14 | 19 | 24 | 37) || c.is_ascii_hexdigit())
}

/// Without a leading `WOW6432Node`.
fn strip_wow(s: &[String]) -> &[String] {
    match s.first() {
        Some(first) if first == "wow6432node" => &s[1..],
        _ => s,
    }
}

/// The key's parts, lowercase, under `Software` (the WOW64 spelling dropped);
/// `None` when the key is not under `Software`.
fn software_parts(key: &str) -> Option<Vec<String>> {
    let lower: Vec<String> = key.split('\\').filter(|p| !p.is_empty()).map(str::to_lowercase).collect();
    if lower.first()? != "software" {
        return None;
    }
    Some(strip_wow(&lower[1..]).to_vec())
}

/// Top-level class keys that are never an app's own.
const SHARED_CLASSES: &[&str] = &[
    "installer", "protocols", "component categories", "media type", "mediafoundation", "filter", "extensions",
    "activatableclasses", "packagedcom", "desktopbackground", "cid", "record", "file", "ftp", "http", "https", "mailto",
    "news", "nntp", "telnet", "internetshortcut", "compressedfolder", "search", "search-ms", "directshow", "licenses",
    "exefile", "lnkfile", "batfile", "cmdfile", "comfile", "dllfile", "sysfile", "regfile", "inffile", "msifile",
    "mscfile", "cplfile", "scrfile", "piffile", "vbsfile", "vbefile", "jsfile", "jsefile", "wsffile", "wshfile",
    "htmlfile", "mhtmlfile", "txtfile", "xmlfile", "directory", "folder", "drive", "allfilesystemobjects", "unknown",
    "systemfileassociations", "applications", "clsid", "interface", "typelib", "appid", "local settings",
    "virtualstore", "wow6432node", "mime", "network", "printers", "launcher.allfilesystemobjects",
];

/// Windows' own verbs under the shared roots: refused whatever their command
/// says now (another program may have rewritten it).
const SYSTEM_VERBS: &[&str] = &[
    "open", "opennew", "openas", "explore", "find", "runas", "runasuser", "print", "printto", "edit", "properties",
    "cmd", "powershell", "pintohome", "pintohomefile", "pintostartscreen", "removeproperties", "opencontaining",
    "opennewprocess", "opennewtab", "opennewwindow", "play", "preview", "setdesktopwallpaper", "encrypt-bde",
    "encrypt-bde-elev", "manage-bde", "unlock-bde", "resume-bde", "resume-bde-elev", "change-passphrase", "change-pin",
    "3d edit", "3d print",
];

/// Windows' own handler names under the shared roots.
const SYSTEM_HANDLERS: &[&str] = &[
    "new", "sharing", "workfolders", "open with", "open with encryptionmenu", "playto", "modernsharing", "sendto",
    "copyaspathmenu", "library location", "encryptionmenu", "compatibility", "cryptosignmenu", "epp",
];

/// The COM server keys of a class, in the order Windows looks.
const SERVERS: [&str; 2] = ["InprocServer32", "LocalServer32"];

/// `<ext>file`, the way Windows names its own file-type classes (`jpegfile`).
/// Judged on the case-folded name: key names are case-insensitive.
fn windows_style_file(name: &str) -> bool {
    name.strip_suffix("file").is_some_and(|ext| {
        (2..=8).contains(&ext.len()) && ext.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    })
}

/// A top-level class key that could be an app's own ProgID.
fn own_progid(name: &str) -> bool {
    !name.starts_with('.')
        && name != "*"
        && !SHARED_CLASSES.contains(&name)
        && !["ms-", "microsoft.", "windows.", "appx"].iter().any(|p| name.starts_with(p))
        && !windows_style_file(name)
}

/// The roots every file type shares (their `shell` and `shellex` hold Windows' own entries too).
fn shared_root(root: &[String]) -> bool {
    let root: Vec<&str> = root.iter().map(String::as_str).collect();
    matches!(
        root.as_slice(),
        ["*"] | ["directory"] | ["directory", "background"] | ["folder"] | ["drive"] | ["allfilesystemobjects"]
            | ["systemfileassociations", _]
    )
}

/// What lies below `root` in `path`, when `path` is strictly inside it.
fn below<'a>(path: &'a [String], root: &[String]) -> Option<&'a [String]> {
    (path.len() > root.len() && path[..root.len()] == *root).then(|| &path[root.len()..])
}

/// Where a shared folder is: wherever these variables put it on this PC, and its
/// usual name at the root of the file's own drive.
fn shared_folders(drive: &str, variables: &[&str], names: &[&str]) -> Vec<Vec<String>> {
    variables
        .iter()
        .filter_map(std::env::var_os)
        .map(|value| parts(Path::new(&value)))
        .chain(names.iter().map(|name| vec![drive.to_string(), (*name).to_string()]))
        .collect()
}

/// A file that is not Windows' own: a local absolute path with no 8.3 short name
/// in it, outside the Windows folder, outside the Windows-published folders of
/// Program Files (`Windows*`, `Internet Explorer`, `Common Files\Microsoft Shared`,
/// `Common Files\System`) and outside `ProgramData\Microsoft`.
fn not_windows(path: &Path, places: &Places) -> bool {
    if places.windows.is_empty() || inventory::local_path(path).is_none() {
        return false;
    }
    // A short name can stand for any folder, Windows' own included.
    if path.components().any(|part| short_name(&part.as_os_str().to_string_lossy())) {
        return false;
    }
    let p = parts(path);
    if places.windows.iter().any(|w| p.starts_with(&parts(w))) {
        return false;
    }
    let drive = p[0].as_str();
    let program_files = shared_folders(
        drive,
        &["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"],
        &["program files", "program files (x86)"],
    );
    // `Windows*` covers `Windows Defender`, `Windows Kits`, `WindowsApps`, `WindowsPowerShell`…
    // R25: `Common Files\System` holds Windows' ADO and OLE DB classes.
    let windows_program = program_files.iter().filter_map(|root| below(&p, root)).any(|rest| {
        rest[0].starts_with("windows")
            || rest[0] == "internet explorer"
            || (rest[0] == "common files" && rest.get(1).is_some_and(|m| m == "microsoft shared" || m == "system"))
    });
    let program_data = shared_folders(drive, &["ProgramData", "ALLUSERSPROFILE"], &["programdata"]);
    let microsoft_data = program_data.iter().filter_map(|root| below(&p, root)).any(|rest| rest[0] == "microsoft");
    !windows_program && !microsoft_data
}

/// R29: a file outside Windows both as written and as Windows resolves it, so a
/// junction inside Program Files that leads into System32 is seen through. A file
/// that is there is resolved itself (and must resolve); a missing one through its
/// longest existing folder.
pub(crate) fn file_is_not_windows(file: &Path, places: &Places) -> bool {
    let real = match std::fs::symlink_metadata(file) {
        Ok(_) => std::fs::canonicalize(file).ok(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(super::guard::resolve(file)),
        Err(_) => None,
    };
    let real = real.map(|real| {
        // `\\?\C:\…` back to `C:\…`; any other verbatim form stays and is refused.
        let plain = real.to_string_lossy().strip_prefix(r"\\?\").filter(|rest| !rest.starts_with(r"UNC\")).map(PathBuf::from);
        plain.unwrap_or(real)
    });
    not_windows(file, places) && real.is_some_and(|real| not_windows(&real, places))
}

/// R27: a `..` step anywhere in a value that names a file: the text may lead
/// somewhere other than it says.
fn has_parent_step(text: &str) -> bool {
    text.trim().trim_start_matches('"').starts_with("..") || text.contains(r"\..") || text.contains("/..")
}

/// The file a COM server or type library value names: expanded by Windows (a
/// name left unexpanded refuses), then as `named_file` reads it.
fn server_file(value: &str) -> Option<PathBuf> {
    named_file(&expand_env(value)?)
}

/// The file an already expanded value names: quoted, or up to the first program
/// extension that ends a word (a server may be a DLL, which `parse_command` does
/// not accept), or the whole value. Never one with a `..` step anywhere.
pub(super) fn named_file(value: &str) -> Option<PathBuf> {
    if has_parent_step(value) {
        return None;
    }
    let value = value.trim();
    let file = match value.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => {
            // ASCII lowercase keeps every byte where it was, so an index found in
            // `lower` is the same index in `value` (full lowercase is not: `İ`, `K`).
            let lower = value.to_ascii_lowercase();
            let ends_word = |end: usize| lower[end..].chars().next().is_none_or(char::is_whitespace);
            let end = [".exe", ".dll", ".ocx", ".cpl", ".scr"]
                .iter()
                .flat_map(|ext| lower.match_indices(ext).map(move |(at, _)| at + ext.len()))
                .filter(|&end| ends_word(end))
                .min()
                .unwrap_or(value.len());
            &value[..end]
        }
    };
    inventory::local_path(Path::new(file))
}

/// The program a verb's command line runs. Windows expands the variables first;
/// `%1`-style placeholders may stay in the arguments, never in the program.
fn command_file(command: &str) -> Option<PathBuf> {
    let expanded = expand_windows(command)?;
    if has_parent_step(&expanded) {
        return None;
    }
    let (program, _) = inventory::parse_command(&expanded)?;
    (!program.to_string_lossy().contains('%')).then_some(program)
}

/// Whether every one of these keys' default values that is present names a file
/// outside Windows, and at least one is present. A value that is there but cannot
/// be read or resolved refuses.
fn files_are_not_windows(c: &Ctx, keys: impl IntoIterator<Item = String>) -> bool {
    let mut named = false;
    for key in keys {
        match c.reader.value(c.hive, &key, "") {
            Lookup::Missing => {}
            Lookup::Found(value) if server_file(&value).is_some_and(|file| file_is_not_windows(&file, c.places)) => named = true,
            Lookup::Found(_) | Lookup::Unreadable => return false,
        }
    }
    named
}

/// R20: whether a COM class is served only from files outside Windows. Every
/// `InprocServer32` and `LocalServer32` in both Registry views (and under `own`,
/// the class key being judged, wherever it sits) counts.
fn class_is_not_windows(c: &Ctx, clsid: &str, own: Option<String>) -> bool {
    let classes = [format!(r"Software\Classes\CLSID\{clsid}"), format!(r"Software\Classes\WOW6432Node\CLSID\{clsid}")];
    let keys: Vec<String> = classes.into_iter().chain(own).collect();
    files_are_not_windows(c, keys.iter().flat_map(|key| SERVERS.map(|server| format!(r"{key}\{server}"))))
}

/// Every key one level below these keys; `None` when one cannot be listed.
fn children(c: &Ctx, keys: &[String]) -> Option<Vec<String>> {
    let mut found = Vec::new();
    for key in keys {
        match c.reader.subkeys(c.hive, key) {
            Lookup::Missing => {}
            Lookup::Found(names) => found.extend(names.iter().map(|name| format!(r"{key}\{name}"))),
            Lookup::Unreadable => return None,
        }
    }
    Some(found)
}

/// R23: whether a type library names only files outside Windows: every
/// `<version>\<lcid>\<platform>` default (`win32`, `win64`…) in both Registry
/// views and under `own`, the key being judged.
fn library_is_not_windows(c: &Ctx, guid: &str, own: String) -> bool {
    let roots = [format!(r"Software\Classes\TypeLib\{guid}"), format!(r"Software\Classes\WOW6432Node\TypeLib\{guid}"), own];
    let platforms = children(c, &roots)
        .and_then(|versions| children(c, &versions))
        .and_then(|lcids| children(c, &lcids));
    platforms.is_some_and(|platforms| files_are_not_windows(c, platforms))
}

/// A `DelegateExecute` or `ExplorerCommandHandler` value: absent, or a class
/// served only from files outside Windows (`Some(true)` when it is there).
fn runner_is_not_windows(c: &Ctx, key: &str, name: &str) -> Option<bool> {
    match c.reader.value(c.hive, key, name) {
        Lookup::Missing => Some(false),
        Lookup::Found(clsid) if braced(clsid.trim()) && class_is_not_windows(c, clsid.trim(), None) => Some(true),
        Lookup::Found(_) | Lookup::Unreadable => None,
    }
}

/// R19: whether a `shell\<verb>` key under a shared root is an app's own: its
/// name is not one of Windows' verbs, everything present that runs it (the
/// command line, `DelegateExecute`, `ExplorerCommandHandler`) is outside Windows,
/// and the command line or `DelegateExecute` is there. `verb` is case-folded.
fn verb_is_not_windows(c: &Ctx, verb_key: &str, verb: &str) -> bool {
    if SYSTEM_VERBS.contains(&verb) || verb.starts_with("windows.") || verb.starts_with("updateencryptionsettings") {
        return false;
    }
    let command_key = format!(r"{verb_key}\command");
    let command = match c.reader.value(c.hive, &command_key, "") {
        Lookup::Missing => false,
        Lookup::Found(command) if command.trim().is_empty() => false,
        Lookup::Found(command) if command_file(&command).is_some_and(|file| file_is_not_windows(&file, c.places)) => true,
        Lookup::Found(_) | Lookup::Unreadable => return false,
    };
    let Some(delegate) = runner_is_not_windows(c, &command_key, "DelegateExecute") else { return false };
    // The shell runs an `ExplorerCommandHandler` ahead of the other two.
    if runner_is_not_windows(c, verb_key, "ExplorerCommandHandler").is_none() {
        return false;
    }
    command || delegate
}

/// R19: whether a `shellex\<…Handlers>\<name>` key under a shared root is an
/// app's own: its name is not one of Windows' handlers, and every class it names
/// (its default value, and its own name, when braced) is served from outside
/// Windows. `folded` is the case-folded name.
fn handler_is_not_windows(c: &Ctx, handler_key: &str, name: &str, folded: &str) -> bool {
    if SYSTEM_HANDLERS.contains(&folded) {
        return false;
    }
    let mut classes: Vec<String> = Vec::new();
    match c.reader.value(c.hive, handler_key, "") {
        Lookup::Missing => {}
        Lookup::Found(value) => classes.extend(braced(value.trim()).then(|| value.trim().to_string())),
        Lookup::Unreadable => return false,
    }
    classes.extend(braced(name).then(|| name.to_string()));
    !classes.is_empty() && classes.iter().all(|clsid| class_is_not_windows(c, clsid, None))
}

/// `rest` is what follows `Software\Classes`.
fn classes_key(c: &Ctx, rest: &[String]) -> bool {
    let rest = strip_wow(rest);
    let Some(top) = rest.first() else { return false };
    match top.as_str() {
        "local settings" => {
            return rest.get(1).is_some_and(|p| p == "software") && rest.len() > 2 && software_key(c, &rest[2..]);
        }
        "virtualstore" => {
            return rest.len() > 3 && rest[1] == "machine" && rest[2] == "software" && software_key(c, &rest[3..]);
        }
        "installer" | "protocols" => return false,
        _ => {}
    }
    let consumed = c.orig.len() - rest.len();
    let after_first = |name: &str| rest.iter().skip(1).position(|p| p == name).map(|i| i + 1);
    // Under the shared roots: a verb or handler is deletable only when its name
    // and content show it is not Windows'.
    let marker = [after_first("shell"), after_first("shellex")].into_iter().flatten().min();
    if let Some(i) = marker.filter(|&i| shared_root(&rest[..i])) {
        if rest[i] == "shell" {
            return rest.len() > i + 1 && verb_is_not_windows(c, &c.path(consumed + i + 2), &rest[i + 1]);
        }
        return rest.len() >= i + 3
            && rest[i + 1].ends_with("handlers")
            && handler_is_not_windows(c, &c.path(consumed + i + 3), c.orig[consumed + i + 2], &rest[i + 2]);
    }
    match top.as_str() {
        // R23: a class or a type library goes only when every file it names is outside Windows.
        "clsid" => {
            rest.get(1).is_some_and(|p| braced(p))
                && class_is_not_windows(c, c.orig[consumed + 1], Some(c.path(consumed + 2)))
        }
        "typelib" => {
            rest.get(1).is_some_and(|p| braced(p)) && library_is_not_windows(c, c.orig[consumed + 1], c.path(consumed + 2))
        }
        // Interface and AppID entries do not say whose they are.
        "interface" | "appid" => false,
        "applications" => rest.get(1).is_some_and(|p| p.ends_with(".exe")),
        name if !own_progid(name) => false,
        // R26: a ProgID naming a class Windows serves (`Scripting.FileSystemObject`,
        // `WScript.Shell`, `ADODB.Connection`…) is Windows'.
        _ if !names_no_windows_class(c, &c.path(consumed + 1)) => false,
        // An app's own ProgID: its handlers are its own, but `shellex` and `…Handlers` stay.
        _ => match after_first("shellex") {
            Some(i) => rest.len() >= i + 3 && rest[i + 1].ends_with("handlers"),
            None => true,
        },
    }
}

/// R26: whether a ProgID's `CLSID` (when it has one) names a class served only
/// from outside Windows. One that cannot be read, is not a class id, or names a
/// class that fails R20 refuses.
fn names_no_windows_class(c: &Ctx, progid: &str) -> bool {
    match c.reader.value(c.hive, &format!(r"{progid}\CLSID"), "") {
        Lookup::Missing => true,
        Lookup::Found(clsid) => braced(clsid.trim()) && class_is_not_windows(c, clsid.trim(), None),
        Lookup::Unreadable => false,
    }
}

/// `s` is what follows `Software`.
fn software_key(c: &Ctx, s: &[String]) -> bool {
    let s = strip_wow(s);
    let Some(first) = s.first() else { return false };
    match first.as_str() {
        "microsoft" => {
            (s.len() >= 5
                && s[1] == "windows"
                && s[2] == "currentversion"
                && (s[3] == "app paths" || s[3] == "uninstall"))
                // What Windows' networking logs about one program, never the component keys beside it.
                || (s.len() == 3 && s[1] == "tracing" && tracing_program(&s[2]).is_some())
        }
        "policies" | "windows" | "registeredapplications" => false,
        "clients" => s.len() >= 3,
        "classes" => classes_key(c, &s[1..]),
        _ => true,
    }
}

/// The program a key of `Microsoft\Tracing` is about (`wand` for
/// `wand_RASAPI32`); `None` for the parts of Windows listed beside them.
/// Judged on the case-folded name.
pub(super) fn tracing_program(name: &str) -> Option<&str> {
    ["_rasapi32", "_rasmancs"].iter().find_map(|end| name.strip_suffix(end)).filter(|program| !program.is_empty())
}

/// Whether deleting this whole key is allowed, reading the Registry as needed.
pub fn check_key(hive: Scope, key: &str, places: &Places) -> Result<(), String> {
    check_key_with(hive, key, places, &LiveRegistry)
}

pub fn check_key_with(hive: Scope, key: &str, places: &Places, reader: &dyn ClassReader) -> Result<(), String> {
    let refused = || Err(format!("The Registry key {key} is shared by Windows or other programs."));
    let lower: Vec<String> = key.split('\\').filter(|p| !p.is_empty()).map(str::to_lowercase).collect();
    let c = Ctx { hive, places, reader, orig: key.split('\\').filter(|p| !p.is_empty()).collect() };
    let ok = match lower.first().map(String::as_str) {
        Some("system") => {
            hive == Scope::Machine
                && lower.len() >= 4
                && lower[1] == "currentcontrolset"
                && lower[2] == "services"
                && (lower[3] != "eventlog" || lower.len() >= 6)
        }
        Some("software") => software_key(&c, &lower[1..]),
        _ => false,
    };
    if ok { Ok(()) } else { refused() }
}

/// Whether deleting this one value is allowed: inside any key `check_key`
/// allows, or in the exact per-app value lists Windows keeps.
pub fn check_value(hive: Scope, key: &str, name: &str, places: &Places) -> Result<(), String> {
    check_value_with(hive, key, name, places, &LiveRegistry)
}

pub fn check_value_with(
    hive: Scope,
    key: &str,
    name: &str,
    places: &Places,
    reader: &dyn ClassReader,
) -> Result<(), String> {
    if name.is_empty() {
        return Err("A value needs a name.".into());
    }
    if check_key_with(hive, key, places, reader).is_ok() {
        return Ok(());
    }
    let parts = software_parts(key).unwrap_or_default();
    let s: Vec<&str> = parts.iter().map(String::as_str).collect();
    let listed = matches!(
        s.as_slice(),
        ["microsoft", "windows", "currentversion", "run" | "runonce"]
            | ["microsoft", "windows nt", "currentversion", "appcompatflags", "layers"]
            | ["microsoft", "windows nt", "currentversion", "appcompatflags", "compatibility assistant", "store" | "persisted"]
            | ["classes", "local settings", "software", "microsoft", "windows", "shell", "muicache"]
            | ["microsoft", "windows", "currentversion", "installer", "folders"]
            | ["microsoft", "windows", "currentversion", "shareddlls"]
            | ["microsoft", "windows", "currentversion", "shell extensions", "approved"]
            | ["registeredapplications"]
            | ["microsoft", "windows", "currentversion", "explorer", "startupapproved", "run" | "run32" | "startupfolder"]
    ) || matches!(
        s.as_slice(),
        ["microsoft", "windows", "currentversion", "explorer", "userassist", guid, "count"] if braced(guid)
    ) || matches!(s.as_slice(), ["classes", ext, "openwithprogids"] if ext.starts_with('.'));
    if listed {
        Ok(())
    } else {
        Err(format!("The value {name} in {key} is shared by Windows or other programs."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const GUID: &str = "{12345678-1234-1234-1234-123456789ABC}";

    fn id(key: &str, name: &str) -> String {
        format!("{}|{}", key.to_lowercase(), name.to_lowercase())
    }

    /// An in-memory Registry. Subkeys are the keys that hold a value.
    #[derive(Default)]
    struct Fixture {
        /// Lowercase `key|name` -> the text, or `None` when it cannot be read.
        values: HashMap<String, Option<String>>,
        /// Lowercase keys whose subkeys cannot be listed.
        unlistable: Vec<String>,
    }

    impl Fixture {
        fn set(&mut self, key: &str, name: &str, value: &str) {
            self.values.insert(id(key, name), Some(value.to_string()));
        }
        fn unreadable(&mut self, key: &str, name: &str) {
            self.values.insert(id(key, name), None);
        }
        fn clsid(&mut self, guid: &str, server: &str) {
            self.set(&format!(r"Software\Classes\CLSID\{guid}\InprocServer32"), "", server);
        }
    }

    impl ClassReader for Fixture {
        fn value(&self, _hive: Scope, key: &str, name: &str) -> Lookup<String> {
            match self.values.get(&id(key, name)) {
                None => Lookup::Missing,
                Some(Some(value)) => Lookup::Found(value.clone()),
                Some(None) => Lookup::Unreadable,
            }
        }
        fn subkeys(&self, _hive: Scope, key: &str) -> Lookup<Vec<String>> {
            let key = key.to_lowercase();
            if self.unlistable.contains(&key) {
                return Lookup::Unreadable;
            }
            let prefix = format!("{key}\\");
            let mut names: Vec<String> = self
                .values
                .keys()
                .filter_map(|id| id.split('|').next()?.strip_prefix(prefix.as_str())?.split('\\').next().map(str::to_string))
                .collect();
            names.sort();
            names.dedup();
            if names.is_empty() { Lookup::Missing } else { Lookup::Found(names) }
        }
    }

    /// An app's own class (`GUID`, served from Program Files\Wand) and type library.
    fn wand() -> Fixture {
        let mut fx = Fixture::default();
        fx.clsid(GUID, r"C:\Program Files\Wand\shell.dll");
        fx.set(&format!(r"Software\Classes\TypeLib\{GUID}\1.0\0\win32"), "", r"C:\Program Files\Wand\wand.tlb");
        fx
    }

    fn places() -> Places {
        Places { windows: vec![PathBuf::from(r"C:\Windows")], ..Places::default() }
    }

    fn with(reader: &Fixture, hive: Scope, key: &str) -> Result<(), String> {
        check_key_with(hive, key, &places(), reader)
    }

    fn ck(hive: Scope, key: &str) -> Result<(), String> {
        with(&Fixture::default(), hive, key)
    }

    fn ok(key: &str) -> bool {
        ck(Scope::Machine, key).is_ok()
    }

    #[test]
    fn the_guard_refuses_shared_registry_branches() {
        assert!(ck(Scope::User, r"Software\Microsoft").is_err());
        assert!(ck(Scope::Machine, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run").is_err());
        assert!(ck(Scope::Machine, r"SOFTWARE\WOW6432Node\Microsoft\Windows NT\CurrentVersion").is_err());
        assert!(ck(Scope::User, r"Software\Wand").is_ok());
        assert!(ck(Scope::User, r"Software\Classes").is_err());
        assert!(ck(Scope::User, r"Software\Classes\CLSID").is_err());
        assert!(ck(Scope::User, r"Software\Classes\Wand.File").is_ok());
        assert!(ck(Scope::User, r"Software\Policies\Microsoft\Windows\Wand").is_err());
        assert!(ck(Scope::Machine, r"SOFTWARE\WOW6432Node").is_err());
        assert!(ck(Scope::Machine, r"SOFTWARE\WOW6432Node\Wand").is_ok());
        assert!(ck(Scope::Machine, r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\wand.exe").is_ok());
        assert!(ck(Scope::Machine, &format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{GUID}")).is_ok());
        assert!(ck(Scope::Machine, r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths").is_err());
        assert!(ck(Scope::Machine, r"SOFTWARE\Microsoft\Tracing\wand_RASAPI32").is_ok());
        assert!(ck(Scope::Machine, r"SOFTWARE\WOW6432Node\Microsoft\Tracing\wand_RASMANCS").is_ok());
        for key in [r"Microsoft\Tracing", r"Microsoft\Tracing\IpHlpSvc", r"Microsoft\Tracing\_RASAPI32", r"Microsoft\Tracing\wand_RASAPI32\x"] {
            assert!(ck(Scope::Machine, &format!(r"SOFTWARE\{key}")).is_err(), "{key}");
        }
        assert!(ck(Scope::Machine, r"SYSTEM\CurrentControlSet\Services\WandSvc").is_ok());
        assert!(ck(Scope::Machine, r"SYSTEM\CurrentControlSet\Services\EventLog").is_err());
        assert!(ck(Scope::Machine, r"SYSTEM\CurrentControlSet\Services\EventLog\Application\Wand").is_ok());
        assert!(ck(Scope::Machine, r"SYSTEM\CurrentControlSet\Services\EventLog\Application").is_err());
        assert!(ck(Scope::Machine, r"SYSTEM\CurrentControlSet\Services").is_err());
        assert!(ck(Scope::Machine, r"SYSTEM\CurrentControlSet\Control").is_err());
        assert!(ck(Scope::User, r"SYSTEM\CurrentControlSet\Services\WandSvc").is_err());
    }

    // C4
    #[test]
    fn shared_branches_below_classes_are_refused() {
        for key in [
            r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository",
            r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\Bags",
            r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache",
            r"Software\Classes\Local Settings",
            r"Software\Classes\Local Settings\Software",
            r"Software\Classes\VirtualStore",
            r"Software\Classes\VirtualStore\MACHINE\SOFTWARE\Microsoft\Foo",
            r"Software\Classes\Wow6432Node\CLSID",
            r"Software\Classes\Wow6432Node\Interface\NotAGuid",
            r"Software\Classes\Wow6432Node\TypeLib",
            r"Software\Classes\Wow6432Node\AppID",
        ] {
            assert!(!ok(key), "{key}");
        }
        assert!(ok(r"Software\Classes\Local Settings\Software\Wand"));
        assert!(ok(r"Software\Classes\VirtualStore\MACHINE\SOFTWARE\Wand"));
        // R23: a class key goes only when its servers are outside Windows.
        assert!(!ok(&format!(r"Software\Classes\Wow6432Node\CLSID\{GUID}")));
        assert!(with(&wand(), Scope::Machine, &format!(r"Software\Classes\Wow6432Node\CLSID\{GUID}")).is_ok());
    }

    // I2 / R1
    #[test]
    fn everything_under_microsoft_and_policies_is_refused_but_two_branches() {
        for key in [
            r"Software\Microsoft\PolicyManager",
            r"Software\Microsoft\Enrollments",
            r"Software\Microsoft\Active Setup\Installed Components",
            r"Software\Microsoft\Wand",
            r"Software\Policies\Microsoft\SystemCertificates",
            r"Software\Policies",
            r"Software\Policies\Wand",
            r"Software\WOW6432Node\Microsoft\Office",
        ] {
            assert!(!ok(key), "{key}");
        }
        assert!(ok(r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Wand"));
        assert!(!ok(r"Software\Microsoft\Windows\CurrentVersion\Uninstall"));
    }

    // I3 / R2 / R9
    #[test]
    fn classes_clients_and_progids_follow_the_narrow_rules() {
        for key in [
            r"Software\RegisteredApplications",
            r"Software\Clients",
            r"Software\Clients\StartMenuInternet",
            r"Software\Clients\Mail",
            r"Software\Classes\.txt",
            r"Software\Classes\.wand",
            r"Software\Classes\exefile",
            r"Software\Classes\exefile\shell\open\command",
            r"Software\Classes\lnkfile",
            r"Software\Classes\Directory",
            r"Software\Classes\Folder",
            r"Software\Classes\Drive",
            r"Software\Classes\AllFilesystemObjects",
            r"Software\Classes\Applications",
            r"Software\Classes\Applications\notanexe",
            r"Software\Classes\SystemFileAssociations",
            r"Software\Classes\*",
            r"Software\Classes\*\shellex",
            r"Software\Classes\*\shellex\ContextMenuHandlers",
            r"Software\Classes\Directory\shellex\ContextMenuHandlers",
            r"Software\Classes\CLSID\notaguid",
            r"Software\Classes\Wand.File\shellex",
            // R23: Interface and AppID entries are never removed.
            &format!(r"Software\Classes\Interface\{GUID}"),
            &format!(r"Software\Classes\AppID\{GUID}"),
        ] {
            assert!(with(&wand(), Scope::Machine, key).is_err(), "{key}");
        }
        for key in [
            r"Software\Clients\Mail\Wand",
            &format!(r"Software\Classes\CLSID\{GUID}"),
            &format!(r"Software\Classes\CLSID\{GUID}\InprocServer32"),
            &format!(r"Software\Classes\TypeLib\{GUID}\1.0"),
            r"Software\Classes\Applications\wand.exe",
            r"Software\Classes\Applications\wand.exe\shell\open",
            r"Software\Classes\Wand.File",
            r"Software\Classes\Wand.File\shell\open\command",
            r"Software\Classes\Wand.File\shellex\ContextMenuHandlers\Wand",
        ] {
            assert!(with(&wand(), Scope::Machine, key).is_ok(), "{key}");
        }
    }

    // N1 / R9 / R15
    #[test]
    fn installer_protocols_and_windows_class_names_are_refused() {
        for key in [
            r"SOFTWARE\Classes\Installer",
            r"SOFTWARE\Classes\Installer\Products",
            r"SOFTWARE\Classes\Installer\UpgradeCodes",
            r"SOFTWARE\Classes\PROTOCOLS\Handler",
            r"SOFTWARE\Classes\PROTOCOLS",
            r"SOFTWARE\Classes\ms-settings",
            r"SOFTWARE\Classes\Microsoft.PowerShellScript.1",
            r"SOFTWARE\Classes\Windows.Foo",
            r"SOFTWARE\Classes\AppX123abc",
            r"SOFTWARE\Classes\jpegfile",
            r"SOFTWARE\Classes\Component Categories",
            r"SOFTWARE\Classes\http",
            r"SOFTWARE\Classes\ActivatableClasses",
            r"SOFTWARE\Classes\WOW6432Node\Installer\Products",
            // Key names are case-insensitive, so every casing is the same key.
            r"SOFTWARE\Classes\WandFile",
        ] {
            assert!(!ok(key), "{key}");
        }
        for name in ["JPEGFILE", "JpegFile", "jpegfile"] {
            assert!(!ok(&format!(r"SOFTWARE\Classes\{name}")), "{name}");
        }
        assert!(ok(r"SOFTWARE\Classes\Wand.File"));
        assert!(ok(r"SOFTWARE\Classes\Wand.Document.1"));
    }

    const WIN_GUID: &str = "{b8cdcb65-b1bf-4b42-9428-1dfdb7ee92af}";

    /// Windows' own entries: each verb's command and each handler's server sit in `C:\Windows\System32`.
    fn windows_own() -> (Fixture, Vec<&'static str>) {
        let mut fx = Fixture::default();
        let verbs = [
            r"Software\Classes\Drive\shell\encrypt-bde",
            r"Software\Classes\Drive\shell\encrypt-bde-elev",
            r"Software\Classes\Drive\shell\manage-bde",
            r"Software\Classes\Drive\shell\unlock-bde",
            r"Software\Classes\Drive\shell\resume-bde",
            r"Software\Classes\Drive\shell\resume-bde-elev",
            r"Software\Classes\Drive\shell\change-passphrase",
            r"Software\Classes\Drive\shell\change-pin",
            r"Software\Classes\Directory\shell\UpdateEncryptionSettings",
            r"Software\Classes\*\shell\pintohomefile",
            r"Software\Classes\*\shell\UpdateEncryptionSettingsWork",
            r"Software\Classes\SystemFileAssociations\.jpg\Shell\setdesktopwallpaper",
        ];
        for verb in verbs {
            fx.set(&format!(r"{verb}\command"), "", r"%SystemRoot%\System32\rundll32.exe shell32.dll,Do");
        }
        fx.set(r"Software\Classes\Drive\shell\encrypt-bde\command", "", "");
        fx.set(r"Software\Classes\Drive\shell\encrypt-bde\command", "DelegateExecute", WIN_GUID);
        fx.clsid(WIN_GUID, r"C:\Windows\System32\shell32.dll");
        let handlers = [
            r"Software\Classes\Directory\Background\shellex\ContextMenuHandlers\New",
            r"Software\Classes\Directory\Background\shellex\ContextMenuHandlers\Sharing",
            r"Software\Classes\Directory\Background\shellex\ContextMenuHandlers\WorkFolders",
            r"Software\Classes\SystemFileAssociations\image\ShellEx\ContextMenuHandlers\PlayTo",
            r"Software\Classes\*\shellex\ContextMenuHandlers\Open With",
            r"Software\Classes\*\shellex\ContextMenuHandlers\Sharing",
            r"Software\Classes\*\shellex\PropertySheetHandlers\1f2e5c40-9550-11ce-99d2-00aa006e086c",
            r"Software\Classes\Drive\shellex\PropertySheetHandlers\Sharing",
        ];
        let mut keys: Vec<&'static str> = verbs.to_vec();
        for handler in handlers {
            fx.set(handler, "", WIN_GUID);
            keys.push(handler);
        }
        (fx, keys)
    }

    // P1 / R16
    #[test]
    fn windows_own_verbs_and_handlers_are_refused_by_their_content() {
        let (fx, keys) = windows_own();
        for key in keys {
            assert!(with(&fx, Scope::User, key).is_err(), "{key}");
        }
        // Deny-set tops refuse everything below, whatever the content says.
        let mut wand = Fixture::default();
        wand.clsid(WIN_GUID, r"C:\Program Files\Wand\shell.dll");
        wand.set(r"Software\Classes\exefile\shell\wand\command", "", r#""C:\Program Files\Wand\wand.exe" "%1""#);
        for key in [
            format!(r"Software\Classes\CompressedFolder\ShellEx\ContextMenuHandlers\{WIN_GUID}"),
            r"Software\Classes\exefile\shellex\PropertySheetHandlers\ShimLayer Property Page".to_string(),
            r"Software\Classes\exefile\shell\wand".to_string(),
        ] {
            assert!(with(&wand, Scope::User, &key).is_err(), "{key}");
        }
        // `shell`, `shellex` and `…Handlers` themselves stay refused.
        for key in [
            r"Software\Classes\*\shell",
            r"Software\Classes\*\shellex",
            r"Software\Classes\*\shellex\ContextMenuHandlers",
            r"Software\Classes\Directory\Background\shell",
            r"Software\Classes\Directory\Background\shellex\ContextMenuHandlers",
        ] {
            assert!(with(&wand, Scope::User, key).is_err(), "{key}");
        }
    }

    // R16
    #[test]
    fn an_apps_own_verbs_and_handlers_are_allowed_by_their_content() {
        let mut fx = Fixture::default();
        fx.set(r"Software\Classes\*\shell\Open with Wand\command", "", r#""C:\Program Files\Wand\wand.exe" "%1""#);
        fx.set(r"Software\Classes\Directory\Background\shell\WandHere\command", "", r#""%ProgramFiles%\Wand\wand.exe" /here"#);
        fx.set(r"Software\Classes\Folder\shell\ViaDelegate\command", "DelegateExecute", GUID);
        fx.set(r"Software\Classes\*\shellex\ContextMenuHandlers\WandMenu", "", GUID);
        fx.clsid(GUID, r"C:\Program Files\Wand\shell.dll");
        let named = format!(r"Software\Classes\Drive\shellex\ContextMenuHandlers\{GUID}");
        fx.set(
            &format!(r"Software\Classes\WOW6432Node\CLSID\{GUID}\LocalServer32"),
            "",
            r#""C:\Program Files\Wand\server.exe" /x"#,
        );
        for key in [
            r"Software\Classes\*\shell\Open with Wand",
            r"Software\Classes\*\shell\Open with Wand\command",
            r"Software\Classes\Directory\Background\shell\WandHere",
            r"Software\Classes\Folder\shell\ViaDelegate",
            r"Software\Classes\*\shellex\ContextMenuHandlers\WandMenu",
            named.as_str(),
        ] {
            assert!(with(&fx, Scope::User, key).is_ok(), "{key}");
        }
        // Missing, unreadable or unresolvable content fails closed.
        for key in [
            r"Software\Classes\*\shell\Nothing",
            r"Software\Classes\*\shellex\ContextMenuHandlers\NoValue",
            r"Software\Classes\Folder\shell\NoCommand\command",
        ] {
            assert!(with(&fx, Scope::User, key).is_err(), "{key}");
        }
        // Windows-published folders of Program Files and relative paths are Windows' or unknown.
        let mut other = Fixture::default();
        other.set(r"Software\Classes\*\shell\A\command", "", r"C:\Program Files\Windows Defender\MpCmdRun.exe");
        other.set(r"Software\Classes\*\shell\B\command", "", r"C:\Program Files\Common Files\Microsoft Shared\x.exe");
        other.set(r"Software\Classes\*\shell\C\command", "", "wand.exe");
        other.set(r"Software\Classes\*\shell\D\command", "", r"C:\Program Files (x86)\Windows Kits\x.exe");
        for verb in ["A", "B", "C", "D"] {
            let key = format!(r"Software\Classes\*\shell\{verb}");
            assert!(with(&other, Scope::User, &key).is_err(), "{key}");
        }
    }

    // R14
    #[test]
    fn only_a_real_guid_counts_as_braced() {
        assert!(braced(GUID));
        assert!(braced("{abcdef01-2345-6789-abcd-ef0123456789}"));
        for bad in ["{ABC}", "{}", "{12345678-1234-1234-1234-12345678ZZZZ}", "12345678-1234-1234-1234-123456789ABC", "{1234567-81234-1234-1234-123456789ABC}"] {
            assert!(!braced(bad), "{bad}");
        }
        assert!(!ok(r"Software\Classes\CLSID\{ABC}"));
    }

    #[test]
    fn values_are_allowed_only_in_per_app_branches() {
        let value = |key: &str, name: &str| {
            check_value_with(Scope::User, key, name, &places(), &Fixture::default()).is_ok()
        };
        assert!(value(r"Software\Microsoft\Windows\CurrentVersion\Run", "Wand"));
        assert!(value(r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\RunOnce", "Wand"));
        assert!(value(&format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist\{GUID}\Count"), "x"));
        assert!(!value(r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist\{ABC}\Count", "x"));
        assert!(value(r"Software\Wand", "Setting"));
        assert!(!value(r"Software\Microsoft\Windows\CurrentVersion\Run", ""));
        assert!(!value(r"Software\Microsoft\Windows\CurrentVersion\Explorer", "Wand"));
        assert!(!value(r"SYSTEM\CurrentControlSet\Control", "Wand"));
        assert!(ck(Scope::User, r"Software\Microsoft\Windows\CurrentVersion\Run").is_err());
        assert!(value(r"Software\RegisteredApplications", "Wand"));
        assert!(value(r"Software\Classes\.txt\OpenWithProgids", "Wand.File"));
        assert!(!value(r"Software\Classes\.txt", "Wand.File"));
        assert!(value(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Shell Extensions\Approved", "{ABC}"));
        assert!(!value(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Shell Extensions", "{ABC}"));
        assert!(value(r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache", "x"));
    }

    // Windows' own classes, as registered on a real PC (servers in System32 / SysWOW64).
    const NEW: &str = "{D969A300-E7FF-11d0-A93B-00A0C90F2719}";
    const SHARING: &str = "{f81e9010-6ea4-11ce-a7ff-00aa003ca9f6}";
    const PLAY_TO: &str = "{7AD84985-87B4-4a16-BE58-8B72A5B390F7}";
    const EXPLORER_FRAME: &str = "{11dbb47c-a525-400b-9e80-a54615a090c0}";

    fn windows_classes(fx: &mut Fixture) {
        for (guid, native, wow) in [
            (NEW, r"%SystemRoot%\system32\shell32.dll", r"%SystemRoot%\system32\shell32.dll"),
            (SHARING, r"%SystemRoot%\system32\ntshrui.dll", r"%SystemRoot%\system32\ntshrui.dll"),
            (PLAY_TO, r"C:\Windows\System32\playtomenu.dll", r"C:\Windows\SysWOW64\playtomenu.dll"),
            (EXPLORER_FRAME, r"%SystemRoot%\system32\explorerframe.dll", r"%SystemRoot%\system32\explorerframe.dll"),
        ] {
            fx.clsid(guid, native);
            fx.set(&format!(r"Software\Classes\WOW6432Node\CLSID\{guid}\InprocServer32"), "", wow);
        }
    }

    // Q1: a server path whose full lowercase changes byte lengths (`İ` grows, the
    // Kelvin sign shrinks, the Ohm sign shrinks) is cut on the original string.
    #[test]
    fn non_ascii_server_paths_are_read_without_panicking() {
        for path in [
            "C:/Users/İlker/AppData/Local/Microsoft/OneDrive/FileSyncShell64.dll",
            "C:\\Users\\\u{212A}elvin\\Apps\\Wand\\shell.dll",
            "C:\\Users\\\u{2126}hm\\\u{212A}\u{212A}\\İİ\\wand.exe",
        ] {
            assert_eq!(server_file(path).as_deref(), Some(Path::new(path)), "{path}");
            let with_args = format!("{path} -Embedding");
            assert_eq!(server_file(&with_args).as_deref(), Some(Path::new(path)), "{with_args}");
        }
        // End to end: the OneDrive handler of a user named İlker is not Windows'.
        let mut fx = Fixture::default();
        fx.set(r"Software\Classes\*\shellex\ContextMenuHandlers\ OneDrive", "", GUID);
        fx.clsid(GUID, "C:/Users/İlker/AppData/Local/Microsoft/OneDrive/FileSyncShell64.dll");
        assert!(with(&fx, Scope::User, r"Software\Classes\*\shellex\ContextMenuHandlers\ OneDrive").is_ok());
        fx.clsid(GUID, "C:\\Windows\\İ\\x.dll");
        assert!(with(&fx, Scope::User, r"Software\Classes\*\shellex\ContextMenuHandlers\ OneDrive").is_err());
        // Audit: the cut only ends at a whole word, so `..` cannot hide past it.
        assert_eq!(server_file(r"C:\Wand.dll\..\Windows\System32\shell32.dll"), None);
        assert_eq!(server_file(r"C:\Program Files\Wand.dllx\x.dll"), Some(PathBuf::from(r"C:\Program Files\Wand.dllx\x.dll")));
        assert_eq!(server_file(r#""C:\Program Files\Wand\server.exe" /x"#), Some(PathBuf::from(r"C:\Program Files\Wand\server.exe")));
    }

    // Q2 / R19
    #[test]
    fn windows_verbs_stay_refused_whatever_runs_them() {
        let app = r#""C:\Program Files\X\x.exe" "%1""#;
        let mut fx = Fixture::default();
        windows_classes(&mut fx);
        fx.clsid(GUID, r"C:\Program Files\X\x.dll");
        // A file-manager replacement rewrote Windows' own verbs.
        fx.set(r"Software\Classes\Folder\shell\open\command", "", app);
        for verb in SYSTEM_VERBS.iter().copied().chain(["Windows.Foo", "UpdateEncryptionSettingsWork", "3D Edit", "OPEN", "RunAs"]) {
            let key = format!(r"Software\Classes\*\shell\{verb}");
            fx.set(&format!(r"{key}\command"), "", app);
            assert!(with(&fx, Scope::Machine, &key).is_err(), "{key}");
            assert!(with(&fx, Scope::Machine, &format!(r"{key}\command")).is_err(), "{key}");
        }
        for key in [r"Software\Classes\Folder\shell\open", r"Software\Classes\Folder\shell\open\command"] {
            assert!(with(&fx, Scope::Machine, key).is_err(), "{key}");
        }
        // The shell runs `DelegateExecute` ahead of the command line: both must be the app's.
        fx.set(r"Software\Classes\*\shell\WandA\command", "", app);
        fx.set(r"Software\Classes\*\shell\WandA\command", "DelegateExecute", EXPLORER_FRAME);
        fx.set(r"Software\Classes\*\shell\WandB\command", "", app);
        fx.set(r"Software\Classes\*\shell\WandB\command", "DelegateExecute", "not a class");
        fx.set(r"Software\Classes\*\shell\WandC\command", "", app);
        fx.set(r"Software\Classes\*\shell\WandC", "ExplorerCommandHandler", EXPLORER_FRAME);
        fx.set(r"Software\Classes\*\shell\WandD\command", "", "");
        fx.set(r"Software\Classes\*\shell\WandE\command", "", app);
        fx.unreadable(r"Software\Classes\*\shell\WandE\command", "DelegateExecute");
        fx.unreadable(r"Software\Classes\*\shell\WandF\command", "");
        fx.set(r"Software\Classes\*\shell\WandF\command", "DelegateExecute", GUID);
        fx.set(r"Software\Classes\*\shell\WandG\command", "", r#""C:\Windows\explorer.exe" "%1""#);
        fx.set(r"Software\Classes\*\shell\WandG\command", "DelegateExecute", GUID);
        for verb in ["WandA", "WandB", "WandC", "WandD", "WandE", "WandF", "WandG"] {
            let key = format!(r"Software\Classes\*\shell\{verb}");
            assert!(with(&fx, Scope::Machine, &key).is_err(), "{key}");
        }
        // Everything present is the app's: allowed.
        fx.set(r"Software\Classes\*\shell\WandH\command", "", app);
        fx.set(r"Software\Classes\*\shell\WandH\command", "DelegateExecute", GUID);
        fx.set(r"Software\Classes\*\shell\WandH", "ExplorerCommandHandler", GUID);
        fx.set(r"Software\Classes\*\shell\WandI\command", "", " ");
        fx.set(r"Software\Classes\*\shell\WandI\command", "DelegateExecute", GUID);
        for verb in ["WandH", "WandI"] {
            let key = format!(r"Software\Classes\*\shell\{verb}");
            assert!(with(&fx, Scope::Machine, &key).is_ok(), "{key}");
        }
        // Windows' own handler names, whatever class they name now.
        for name in SYSTEM_HANDLERS.iter().copied().chain(["Open With", "PlayTo", "ModernSharing", "Library Location"]) {
            let key = format!(r"Software\Classes\Directory\Background\shellex\ContextMenuHandlers\{name}");
            fx.set(&key, "", GUID);
            assert!(with(&fx, Scope::Machine, &key).is_err(), "{key}");
        }
        fx.set(r"Software\Classes\*\shellex\ContextMenuHandlers\WandMenu", "", GUID);
        assert!(with(&fx, Scope::Machine, r"Software\Classes\*\shellex\ContextMenuHandlers\WandMenu").is_ok());
    }

    // R20
    #[test]
    fn every_server_a_class_names_must_be_outside_windows() {
        let handler = r"Software\Classes\*\shellex\ContextMenuHandlers\Wand";
        let native = format!(r"Software\Classes\CLSID\{GUID}");
        let wow = format!(r"Software\Classes\WOW6432Node\CLSID\{GUID}");
        let app = r"C:\Program Files\Wand\shell.dll";
        let judge = |servers: &[(&str, Option<&str>)]| {
            let mut fx = Fixture::default();
            fx.set(handler, "", GUID);
            for (key, value) in servers {
                match value {
                    Some(value) => fx.set(key, "", value),
                    None => fx.unreadable(key, ""),
                }
            }
            with(&fx, Scope::User, handler).is_ok()
        };
        let inproc = format!(r"{native}\InprocServer32");
        let local = format!(r"{native}\LocalServer32");
        let wow_inproc = format!(r"{wow}\InprocServer32");
        let wow_local = format!(r"{wow}\LocalServer32");
        assert!(judge(&[(&inproc, Some(app)), (&wow_inproc, Some(app)), (&local, Some(r"C:\Program Files\Wand\s.exe"))]));
        // Any one present server inside Windows, relative, unexpandable or unreadable refuses.
        assert!(!judge(&[(&inproc, Some(app)), (&wow_inproc, Some(r"C:\Windows\SysWOW64\shell32.dll"))]));
        assert!(!judge(&[(&inproc, Some(app)), (&local, Some("shell32.dll"))]));
        assert!(!judge(&[(&inproc, Some(app)), (&wow_local, Some(r"%MYLE_R20_NOT_SET%\x.exe"))]));
        assert!(!judge(&[(&inproc, Some(app)), (&wow_inproc, None)]));
        assert!(!judge(&[(&inproc, Some(r"%SystemRoot%\System32\shell32.dll"))]));
        assert!(!judge(&[(&inproc, Some(""))]));
        // No server at all refuses.
        assert!(!judge(&[]));
    }

    // R21
    #[test]
    fn the_refusal_set_covers_short_names_store_apps_ie_and_microsofts_program_data() {
        let places = places();
        for path in [
            r"C:\PROGRA~1\Wand\shell.dll",
            r"C:\Users\JOHNSM~1\AppData\Local\Wand\shell.dll",
            r"C:\Program Files\WindowsApps\Wand_1.0_x64__abc\shell.dll",
            r"C:\Program Files\WindowsPowerShell\Modules\x.dll",
            r"C:\Program Files\Windows Defender\MpOav.dll",
            r"C:\Program Files\Internet Explorer\ieproxy.dll",
            r"C:\Program Files (x86)\Internet Explorer\ieproxy.dll",
            r"C:\Program Files (x86)\Common Files\Microsoft Shared\x.dll",
            r"C:\ProgramData\Microsoft\Windows Defender\Platform\x.dll",
            r"C:\ProgramData\Microsoft\x.dll",
            r"D:\Program Files\WindowsApps\x.dll",
            r"D:\ProgramData\Microsoft\x.dll",
            r"C:\Windows\SysWOW64\x.dll",
            r"shell32.dll",
        ] {
            assert!(!not_windows(Path::new(path), &places), "{path}");
        }
        for path in [
            r"C:\Program Files\Wand\shell.dll",
            r"C:\Program Files (x86)\Wand\shell.dll",
            r"C:\ProgramData\Wand\shell.dll",
            r"C:\ProgramData\MicrosoftNot\x.dll",
            r"C:\Users\İlker\AppData\Local\Microsoft\OneDrive\FileSyncShell64.dll",
            r"D:\Games\Wand\shell.dll",
        ] {
            assert!(not_windows(Path::new(path), &places), "{path}");
        }
        // Where this PC's variables put them counts too.
        let data = PathBuf::from(std::env::var_os("ProgramData").unwrap()).join(r"Microsoft\x.dll");
        assert!(!not_windows(&data, &places));
        // End to end through a handler.
        let mut fx = Fixture::default();
        fx.set(r"Software\Classes\*\shellex\ContextMenuHandlers\Wand", "", GUID);
        fx.clsid(GUID, r"C:\Program Files\WindowsApps\Wand_1.0_x64__abc\shell.dll");
        assert!(with(&fx, Scope::User, r"Software\Classes\*\shellex\ContextMenuHandlers\Wand").is_err());
    }

    // R22
    #[test]
    fn unexpandable_commands_and_servers_are_refused() {
        let mut fx = Fixture::default();
        fx.set(r"Software\Classes\*\shell\WandA\command", "", r#""%ProgramFiles%\Wand\wand.exe" "%1" "%2""#);
        fx.set(r"Software\Classes\*\shell\WandB\command", "", r#""%MYLE_R22_NOT_SET%\Wand\wand.exe" "%1""#);
        fx.set(r"Software\Classes\*\shell\WandC\command", "", r#""C:\Wand\100%\wand.exe" "%1""#);
        fx.set(r"Software\Classes\*\shell\WandD\command", "DelegateExecute", GUID);
        fx.clsid(GUID, r"%MYLE_R22_NOT_SET%\shell.dll");
        assert!(with(&fx, Scope::User, r"Software\Classes\*\shell\WandA").is_ok());
        for verb in ["WandB", "WandC", "WandD"] {
            let key = format!(r"Software\Classes\*\shell\{verb}");
            assert!(with(&fx, Scope::User, &key).is_err(), "{key}");
        }
        assert_eq!(server_file(r"%MYLE_R22_NOT_SET%\shell.dll"), None);
        assert_eq!(command_file(r#""%MYLE_R22_NOT_SET%\wand.exe" "%1""#), None);
        let program_files = PathBuf::from(std::env::var_os("ProgramFiles").unwrap());
        assert_eq!(command_file(r#""%ProgramFiles%\Wand\wand.exe" "%1""#), Some(program_files.join(r"Wand\wand.exe")));
    }

    // R23
    #[test]
    fn class_and_type_library_keys_follow_the_files_they_name() {
        let mut fx = wand();
        windows_classes(&mut fx);
        for guid in [NEW, SHARING, PLAY_TO, EXPLORER_FRAME] {
            for key in [
                format!(r"Software\Classes\CLSID\{guid}"),
                format!(r"Software\Classes\CLSID\{guid}\InprocServer32"),
                format!(r"Software\Classes\WOW6432Node\CLSID\{guid}"),
                format!(r"SOFTWARE\WOW6432Node\Classes\CLSID\{guid}"),
            ] {
                assert!(with(&fx, Scope::Machine, &key).is_err(), "{key}");
            }
        }
        for key in [
            format!(r"Software\Classes\CLSID\{GUID}"),
            format!(r"Software\Classes\CLSID\{GUID}\InprocServer32"),
            format!(r"Software\Classes\WOW6432Node\CLSID\{GUID}"),
            format!(r"Software\Classes\TypeLib\{GUID}"),
            format!(r"Software\Classes\TypeLib\{GUID}\1.0\0\win32"),
        ] {
            assert!(with(&fx, Scope::Machine, &key).is_ok(), "{key}");
        }
        // A class with no server says nothing about whose it is.
        let other = "{00000000-1111-2222-3333-444444444444}";
        fx.set(&format!(r"Software\Classes\CLSID\{other}\ProgID"), "", "Wand.File");
        assert!(with(&fx, Scope::Machine, &format!(r"Software\Classes\CLSID\{other}")).is_err());
        // Type libraries: every platform file in every version and language.
        let lib = |entries: &[(&str, &str)]| {
            let mut fx = Fixture::default();
            for (at, file) in entries {
                fx.set(&format!(r"Software\Classes\TypeLib\{GUID}\{at}"), "", file);
            }
            fx
        };
        let key = format!(r"Software\Classes\TypeLib\{GUID}");
        let windows = lib(&[(r"1.0\0\win32", r"C:\Windows\System32\stdole32.tlb")]);
        assert!(with(&windows, Scope::Machine, &key).is_err());
        // OLE Automation, as this PC registers it.
        let stdole = r"Software\Classes\TypeLib\{00020430-0000-0000-C000-000000000046}";
        let mut ole = Fixture::default();
        ole.set(&format!(r"{stdole}\1.0\0\win32"), "", r"C:\Windows\System32\stdole32.tlb");
        ole.set(&format!(r"{stdole}\2.0\0\win32"), "", r"C:\Windows\SysWOW64\stdole2.tlb");
        ole.set(&format!(r"{stdole}\2.0\0\win64"), "", r"C:\Windows\System32\stdole2.tlb");
        ole.set(&format!(r"{stdole}\1.0\FLAGS"), "", "1");
        for key in [stdole.to_string(), format!(r"{stdole}\1.0"), format!(r"{stdole}\2.0\0\win64")] {
            assert!(with(&ole, Scope::Machine, &key).is_err(), "{key}");
        }
        let mixed = lib(&[(r"1.0\0\win32", r"C:\Program Files\Wand\wand.tlb"), (r"2.0\409\win64", r"%SystemRoot%\System32\x.tlb")]);
        assert!(with(&mixed, Scope::Machine, &key).is_err());
        let own = lib(&[(r"1.0\0\win32", r"C:\Program Files\Wand\wand.dll\2"), (r"1.0\0\win64", r"C:\Program Files\Wand\wand64.tlb"), (r"1.0\FLAGS", "0")]);
        assert!(with(&own, Scope::Machine, &key).is_ok());
        let nothing = lib(&[(r"1.0\FLAGS", "0"), (r"1.0\HELPDIR", r"C:\Program Files\Wand")]);
        assert!(with(&nothing, Scope::Machine, &key).is_err());
        let mut hidden = lib(&[(r"1.0\0\win32", r"C:\Program Files\Wand\wand.tlb")]);
        hidden.unlistable.push(format!(r"software\classes\typelib\{GUID}\1.0").to_lowercase());
        assert!(with(&hidden, Scope::Machine, &key).is_err());
        let mut unreadable = lib(&[(r"1.0\0\win32", r"C:\Program Files\Wand\wand.tlb")]);
        unreadable.unreadable(&format!(r"{key}\1.0\0\win64"), "");
        assert!(with(&unreadable, Scope::Machine, &key).is_err());
        // The 32-bit view of the type library counts too.
        let mut wow = lib(&[(r"1.0\0\win32", r"C:\Program Files\Wand\wand.tlb")]);
        wow.set(&format!(r"Software\Classes\WOW6432Node\TypeLib\{GUID}\1.0\0\win32"), "", r"C:\Windows\SysWOW64\x.tlb");
        assert!(with(&wow, Scope::Machine, &key).is_err());
        // Interface and AppID keys are never removed.
        for key in [
            format!(r"Software\Classes\Interface\{GUID}"),
            format!(r"Software\Classes\WOW6432Node\Interface\{GUID}"),
            format!(r"Software\Classes\AppID\{GUID}"),
            format!(r"Software\Classes\AppID\{GUID}\Wand"),
        ] {
            assert!(with(&fx, Scope::Machine, &key).is_err(), "{key}");
        }
    }

    // R24
    #[test]
    fn the_wow_view_and_local_servers_are_reached() {
        let local_only = |base: &str, server: &str, file: &str| {
            let mut fx = Fixture::default();
            fx.set(r"Software\Classes\*\shellex\ContextMenuHandlers\Wand", "", GUID);
            fx.set(&format!(r"Software\Classes\{base}CLSID\{GUID}\{server}"), "", file);
            with(&fx, Scope::User, r"Software\Classes\*\shellex\ContextMenuHandlers\Wand").is_ok()
        };
        // No native InprocServer32, so each of these is the only server read.
        assert!(local_only(r"WOW6432Node\", "LocalServer32", r#""C:\Program Files (x86)\Wand\server.exe" -Embedding"#));
        assert!(!local_only(r"WOW6432Node\", "LocalServer32", r"C:\Windows\SysWOW64\dllhost.exe /Processid:{x}"));
        assert!(local_only(r"WOW6432Node\", "InprocServer32", r"C:\Program Files (x86)\Wand\shell.dll"));
        assert!(!local_only(r"WOW6432Node\", "InprocServer32", r"C:\Windows\SysWOW64\shell32.dll"));
        assert!(local_only("", "LocalServer32", r"C:\Program Files\Wand\server.exe /automation"));
        assert!(!local_only("", "LocalServer32", r"C:\Windows\System32\dllhost.exe"));
        // A handler named by a braced Windows class, with no value of its own.
        let mut fx = Fixture::default();
        windows_classes(&mut fx);
        fx.clsid(GUID, r"C:\Program Files\Wand\shell.dll");
        for guid in [NEW, SHARING, PLAY_TO] {
            let key = format!(r"Software\Classes\Directory\Background\shellex\ContextMenuHandlers\{guid}");
            assert!(with(&fx, Scope::Machine, &key).is_err(), "{key}");
        }
        // The same shape with the app's class is allowed, so the name was what was read.
        let key = format!(r"Software\Classes\Directory\Background\shellex\ContextMenuHandlers\{GUID}");
        assert!(with(&fx, Scope::Machine, &key).is_ok());
        // A braced name and a braced value must both be the app's.
        fx.set(&key, "", NEW);
        assert!(with(&fx, Scope::Machine, &key).is_err());
    }

    // The live Registry: missing, found and unreadable stay apart, and Windows'
    // own classes, libraries and handlers on this PC are refused.
    #[test]
    fn the_live_registry_is_read_and_windows_own_entries_refused() {
        let live = LiveRegistry;
        let nt = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        assert!(matches!(live.value(Scope::Machine, nt, "CurrentBuild"), Lookup::Found(_)));
        assert_eq!(live.value(Scope::Machine, nt, "InstallDate"), Lookup::Unreadable, "a number is not text");
        assert_eq!(live.value(Scope::Machine, nt, "MyleNoSuchValue"), Lookup::Missing);
        assert_eq!(live.value(Scope::Machine, r"SOFTWARE\MyleNoSuchKey", ""), Lookup::Missing);
        assert!(matches!(live.subkeys(Scope::Machine, r"SOFTWARE\Microsoft"), Lookup::Found(names) if !names.is_empty()));
        assert_eq!(live.subkeys(Scope::Machine, r"SOFTWARE\MyleNoSuchKey"), Lookup::Missing);
        let places = Places::of_this_pc();
        for key in [
            format!(r"SOFTWARE\Classes\CLSID\{NEW}"),
            format!(r"SOFTWARE\Classes\CLSID\{SHARING}"),
            format!(r"SOFTWARE\Classes\WOW6432Node\CLSID\{PLAY_TO}"),
            r"SOFTWARE\Classes\TypeLib\{00020430-0000-0000-C000-000000000046}".to_string(),
            r"SOFTWARE\Classes\Directory\Background\shellex\ContextMenuHandlers\New".to_string(),
            r"SOFTWARE\Classes\Folder\shell\open".to_string(),
        ] {
            assert!(check_key(Scope::Machine, &key, &places).is_err(), "{key}");
        }
        // R26 on this PC: Windows' scripting and shell ProgIDs.
        for progid in ["Scripting.FileSystemObject", "WScript.Shell", "Shell.Application"] {
            let key = format!(r"SOFTWARE\Classes\{progid}");
            if LiveRegistry.value(Scope::Machine, &format!(r"{key}\CLSID"), "") != Lookup::Missing {
                assert!(check_key(Scope::Machine, &key, &places).is_err(), "{key}");
            }
        }
    }

    // R25
    #[test]
    fn windows_ado_and_ole_db_folders_are_windows() {
        let places = places();
        for path in [
            r"C:\Program Files\Common Files\System\ado\msado15.dll",
            r"C:\Program Files (x86)\Common Files\System\Ole DB\oledb32.dll",
            r"D:\Program Files\Common Files\System\x.dll",
        ] {
            assert!(!not_windows(Path::new(path), &places), "{path}");
        }
        for path in [r"C:\Program Files\Common Files\Systemic\x.dll", r"C:\Program Files\Common Files\Wand\System\x.dll"] {
            assert!(not_windows(Path::new(path), &places), "{path}");
        }
    }

    // R26
    #[test]
    fn a_progid_naming_a_windows_class_is_refused() {
        let mut fx = Fixture::default();
        // Windows' own, as this PC registers them.
        for (progid, guid, server) in [
            ("Scripting.FileSystemObject", "{0D43FE01-F093-11CF-8940-00A0C9054228}", r"%SystemRoot%\System32\scrrun.dll"),
            ("WScript.Shell", "{72C24DD5-D70A-438B-8A42-98424B88AFB8}", r"C:\Windows\System32\wshom.ocx"),
            ("Shell.Application", "{13709620-C279-11CE-A49E-444553540000}", r"%SystemRoot%\system32\shell32.dll"),
            ("ADODB.Connection", "{00000514-0000-0010-8000-00AA006D2EA4}", r"C:\Program Files\Common Files\System\ado\msado15.dll"),
        ] {
            fx.set(&format!(r"Software\Classes\{progid}\CLSID"), "", guid);
            fx.clsid(guid, server);
        }
        // Classes that fail R20 for other reasons.
        fx.set(r"Software\Classes\Wand.NoServer\CLSID", "", "{00000000-1111-2222-3333-444444444444}");
        fx.set(r"Software\Classes\Wand.NotAClass\CLSID", "", "Wand");
        fx.unreadable(r"Software\Classes\Wand.Unreadable\CLSID", "");
        // The app's own class, and a ProgID with none.
        fx.set(r"Software\Classes\Wand.File\CLSID", "", GUID);
        fx.clsid(GUID, r"C:\Program Files\Wand\shell.dll");
        fx.set(r"Software\Classes\Wand.Plain\shell\open\command", "", r#""C:\Program Files\Wand\wand.exe" "%1""#);
        for progid in [
            "Scripting.FileSystemObject",
            "WScript.Shell",
            "Shell.Application",
            "ADODB.Connection",
            "Wand.NoServer",
            "Wand.NotAClass",
            "Wand.Unreadable",
        ] {
            for key in [format!(r"Software\Classes\{progid}"), format!(r"Software\Classes\{progid}\shell\open")] {
                assert!(with(&fx, Scope::Machine, &key).is_err(), "{key}");
            }
        }
        for key in [
            r"Software\Classes\Wand.File",
            r"Software\Classes\Wand.File\shell\open",
            r"Software\Classes\Wand.Plain",
            r"Software\Classes\Wand.Plain\shell\open\command",
        ] {
            assert!(with(&fx, Scope::Machine, key).is_ok(), "{key}");
        }
    }

    // R27
    #[test]
    fn a_parent_step_anywhere_in_a_server_or_command_refuses() {
        for value in [
            r"C:\Program Files\Wand\wand.dll \..\..\Windows\System32\shell32.dll",
            r"C:\Program Files\Wand\wand.exe /../x",
            r"..\Wand\wand.dll",
            r#""..\Wand\wand.dll""#,
            r#" "..\Wand\wand.dll" -x"#,
        ] {
            assert_eq!(server_file(value), None, "{value}");
            assert_eq!(named_file(value), None, "{value}");
        }
        for command in [r#""C:\Program Files\Wand\wand.exe" "%1" ..\..\Windows"#, r#""C:\Program Files\Wand\wand.exe" /x/../y"#] {
            assert_eq!(command_file(command), None, "{command}");
        }
        // Without one, the same values still name their file.
        assert_eq!(server_file(r"C:\Program Files\Wand\wand.dll -x"), Some(PathBuf::from(r"C:\Program Files\Wand\wand.dll")));
        assert_eq!(command_file(r#""C:\Program Files\Wand\wand.exe" "%1""#), Some(PathBuf::from(r"C:\Program Files\Wand\wand.exe")));
        // End to end.
        let mut fx = Fixture::default();
        fx.set(r"Software\Classes\*\shell\WandA\command", "", r#""C:\Program Files\Wand\wand.exe" "%1" \..\x"#);
        fx.set(r"Software\Classes\*\shellex\ContextMenuHandlers\Wand", "", GUID);
        fx.clsid(GUID, r"C:\Program Files\Wand\shell.dll /..\..\Windows");
        for key in [r"Software\Classes\*\shell\WandA", r"Software\Classes\*\shellex\ContextMenuHandlers\Wand"] {
            assert!(with(&fx, Scope::User, key).is_err(), "{key}");
        }
    }

    /// Removes a junction and its fixture folder even when an assert fails.
    struct Junction {
        link: PathBuf,
        base: PathBuf,
    }
    impl Drop for Junction {
        fn drop(&mut self) {
            let _ = std::process::Command::new(crate::apps::process::system32("cmd.exe")).args(["/c", "rmdir"]).arg(&self.link).output();
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    // R29
    #[test]
    fn a_server_reached_through_a_junction_into_windows_is_refused() {
        let base = super::super::long_temp_dir().join(format!("myle-r29-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&base).unwrap();
        let link = base.join("link");
        let _junction = Junction { link: link.clone(), base: base.clone() };
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        let made = std::process::Command::new(crate::apps::process::system32("cmd.exe")).args(["/c", "mklink", "/J"]).arg(&link).arg(&system).output().unwrap();
        assert!(made.status.success());
        std::fs::write(base.join("own.dll"), b"x").unwrap();
        let places = Places { windows: vec![PathBuf::from(std::env::var_os("SystemRoot").unwrap())], ..Places::default() };
        let through = link.join("shell32.dll");
        assert!(not_windows(&through, &places), "as written it is outside Windows");
        assert!(!file_is_not_windows(&through, &places));
        assert!(!file_is_not_windows(&link.join("myle-missing.dll"), &places), "a missing file is resolved through its folder");
        assert!(file_is_not_windows(&base.join("own.dll"), &places));
        assert!(file_is_not_windows(&base.join("missing.dll"), &places));
        // End to end through a handler and a verb.
        let mut fx = Fixture::default();
        fx.set(r"Software\Classes\*\shellex\ContextMenuHandlers\Wand", "", GUID);
        fx.clsid(GUID, &through.to_string_lossy());
        fx.set(r"Software\Classes\*\shell\WandA\command", "", &format!(r#""{}" "%1""#, link.join("notepad.exe").display()));
        let judge = |key: &str| check_key_with(Scope::User, key, &places, &fx);
        assert!(judge(r"Software\Classes\*\shellex\ContextMenuHandlers\Wand").is_err());
        assert!(judge(r"Software\Classes\*\shell\WandA").is_err());
        fx.clsid(GUID, &base.join("own.dll").to_string_lossy());
        assert!(check_key_with(Scope::User, r"Software\Classes\*\shellex\ContextMenuHandlers\Wand", &places, &fx).is_ok());
    }
}
