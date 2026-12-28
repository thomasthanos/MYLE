// ! Filling in logins in Chromium browsers (Chrome, Edge, Brave, Vivaldi, Opera, ! Arc, Thorium) and Firefox browsers (Firefox, Zen, LibreWolf, Waterfox, Floorp). ! ! The browser extension (`extension/`) talks to a "native messaging host" ! the browser starts: this same program, run by the browser with the ! extension's id as its argument (`run_native_host`). The host passes each ! request over a named pipe to the app that is running, which answers from ! the unlocked vault (`serve`). ! ! Who may ask: ! - the browser starts the host only for our extension (the manifests list ! its id), and the host also checks the id it was given and that a ! browser started it; ! - the app answers only a host that is this same program, and the host ! only talks to an app that is this same program; ! - the app answers only while browser filling is on and the vault is ! unlocked, gives a password only for an entry saved for that site, and ! only for https pages (or this PC's own `localhost`); ! - it answers only so many requests a minute: plenty for a person ! clicking, far too few for a program trying to empty the vault; ! - look-ups from the browser never keep an unattended vault open; only ! what the extension does at the user's click (fill, save, a new ! password) counts as using it; ! - a page can change only the login saved for its own host, never one of ! another subdomain (the password it replaces goes into the history).
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::ServerOptions;
use windows_sys::Win32::Foundation::{ERROR_PIPE_BUSY, HANDLE};
use windows_sys::Win32::System::Pipes::{GetNamedPipeClientProcessId, GetNamedPipeServerProcessId};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use zeroize::Zeroizing;
use super::PasswordsState;
use super::browser_vault;
use super::hello::Consent;
use super::passkeys;
use super::vault::{EntryInput, Status};
use myle_vault::activity::What;
use myle_vault::sites::saved_host;
/// The native messaging host's name, as the extension asks for it.
pub const HOST_NAME: &str = "com.thomasthanos.myle";
/// The extension's ids in Chrome, Edge, Brave and Vivaldi: the Chrome Web Store's,
/// and the one the `key` in its manifest fixes when it is loaded unpacked
/// (the Store's zip leaves the `key` out, so the Store gives its own).
pub const CHROME_EXTENSION_IDS: [&str; 2] = [CHROME_STORE_ID, CHROME_FOLDER_ID];
/// The Chrome Web Store's copy (Chrome, Edge, Brave, Vivaldi): it updates itself.
const CHROME_STORE_ID: &str = "mifjffbnaeeljjfboiglbcoaokgdilca";
/// The copy loaded from MYLE's folder ("Load unpacked"), for testing.
const CHROME_FOLDER_ID: &str = "gaelkhdpkgnffkfmaaklknijinjmmopo";
/// Its id in Firefox (`browser_specific_settings.gecko.id`).
pub const FIREFOX_EXTENSION_ID: &str = "myle-passwords@thomast.uk";
/// Browsers the host may be started by: program file name, and what to call it.
/// The Chromium ones take the Chrome Web Store's copy, the Firefox ones
/// (Zen, LibreWolf, Waterfox, Floorp) the Firefox copy.
const BROWSERS: [(&str, &str); 13] = [
    ("chrome.exe", "Chrome"),
    ("chromium.exe", "Chromium"),
    ("msedge.exe", "Edge"),
    ("brave.exe", "Brave"),
    ("vivaldi.exe", "Vivaldi"),
    ("opera.exe", "Opera"),
    ("arc.exe", "Arc"),
    ("thorium.exe", "Thorium"),
    ("firefox.exe", "Firefox"),
    ("zen.exe", "Zen"),
    ("librewolf.exe", "LibreWolf"),
    ("waterfox.exe", "Waterfox"),
    ("floorp.exe", "Floorp"),
];
/// Where each browser looks for native messaging hosts, the manifest it
/// reads, and the browser. Vivaldi, Opera and Arc use Chrome's registration,
/// Thorium and other Chromium builds Chromium's, the Firefox forks Firefox's.
const HOST_KEYS: [(&str, &str, &str); 5] = [
    (r"Software\Google\Chrome\NativeMessagingHosts", "chrome.json", "Chrome"),
    (r"Software\Microsoft\Edge\NativeMessagingHosts", "chrome.json", "Edge"),
    (r"Software\BraveSoftware\Brave-Browser\NativeMessagingHosts", "chrome.json", "Brave"),
    (r"Software\Chromium\NativeMessagingHosts", "chrome.json", "Chromium"),
    (r"Software\Mozilla\NativeMessagingHosts", "firefox.json", "Firefox"),
];
/// Refused starts of the host kept in `host.log`, newest last.
const REFUSALS_KEPT: usize = 10;
/// A native message larger than this is not ours (a screenshot of a tab,
/// for its 2FA QR code, is the largest).
const MAX_MESSAGE: u32 = 8 * 1024 * 1024;
/// Website icons sent with a site's logins: each small, and all together
/// well under the browser's 1 MB limit for an answer.
const MAX_ICON: usize = 48 * 1024;
const ICONS_PER_ANSWER: usize = 384 * 1024;
/// Requests a minute that give out, check or change a password, and
/// look-ups of which logins a site has.
const SENSITIVE_PER_MINUTE: usize = 20;
const LOOKUPS_PER_MINUTE: usize = 120;
/// New passwords a minute (a slider in the popup's generator asks for many):
/// they give nothing of the vault away.
const MADE_PER_MINUTE: usize = 600;
static SENSITIVE: Mutex<VecDeque<Instant>> = Mutex::new(VecDeque::new());
static LOOKUPS: Mutex<VecDeque<Instant>> = Mutex::new(VecDeque::new());
/// Searches of the vault from the toolbar popup.
const SEARCHES_PER_MINUTE: usize = 300;
static MADE: Mutex<VecDeque<Instant>> = Mutex::new(VecDeque::new());
static SEARCHES: Mutex<VecDeque<Instant>> = Mutex::new(VecDeque::new());
/// Counts a request against `bucket`; false when the minute's share is used.
fn allow(bucket: &Mutex<VecDeque<Instant>>, per_minute: usize) -> bool {
    let mut times = bucket.lock().unwrap_or_else(|p| p.into_inner());
    let now = Instant::now();
    while times
        .front()
        .is_some_and(|at| now.duration_since(*at) >= Duration::from_secs(60))
    {
        times.pop_front();
    }
    if times.len() >= per_minute {
        return false;
    }
    times.push_back(now);
    true
}
// --------------------------------------------------------------------------- Registration
fn manifest_dir() -> Result<PathBuf, String> {
    Ok(crate::storage::local_dir()?.join("native-messaging"))
}
/// The program the browsers and `myle:` links start: the installed MYLE
/// whenever there is one. A dev build must not take them over: started by a
/// browser, it opens on a dev server that is not running ("can't reach this
/// page"). Without an install, this program.
fn browser_exe() -> Result<PathBuf, String> {
    match crate::updater::installed_exe().or_else(crate::updater::installed_copy) {
        Some(exe) => Ok(exe),
        None => std::env::current_exe().map_err(|e| e.to_string()),
    }
}
/// What the browsers are told about the host: a registry key per browser,
/// pointing at a manifest that names the program (`browser_exe`).
struct Hosts {
    /// Put before every registry key: empty, except in tests.
    root: String,
    dir: PathBuf,
    exe: PathBuf,
}
impl Hosts {
    fn here() -> Result<Self, String> {
        Ok(Self {
            root: String::new(),
            dir: manifest_dir()?,
            exe: browser_exe()?,
        })
    }
    fn key(&self, browsers: &str) -> String {
        format!(r"{}{browsers}\{HOST_NAME}", self.root)
    }
    /// Each manifest's file name and text.
    fn manifests(&self) -> Result<[(&'static str, String); 2], String> {
        let description = "MYLE: fills in logins from your password vault";
        let chrome = json!({
            "name": HOST_NAME,
            "description": description,
            "path": self.exe,
            "type": "stdio",
            "allowed_origins": CHROME_EXTENSION_IDS.map(|id| format!("chrome-extension://{id}/")),
        });
        let firefox = json!({
            "name": HOST_NAME,
            "description": description,
            "path": self.exe,
            "type": "stdio",
            "allowed_extensions": [FIREFOX_EXTENSION_ID],
        });
        let text = |manifest: &Value| serde_json::to_string_pretty(manifest).map_err(|e| e.to_string());
        Ok([("chrome.json", text(&chrome)?), ("firefox.json", text(&firefox)?)])
    }
    fn write(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        for (name, text) in self.manifests()? {
            std::fs::write(self.dir.join(name), text).map_err(|e| e.to_string())?;
        }
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for (key, file, _) in HOST_KEYS {
            let (host, _) = hkcu.create_subkey(self.key(key)).map_err(|e| e.to_string())?;
            host.set_value("", &self.dir.join(file).to_string_lossy().into_owned())
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    /// Why a browser would not start this program as the host, if one would not.
    fn check(&self) -> Result<(), String> {
        let manifests = self.manifests()?;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for (key, file, browser) in HOST_KEYS {
            let registered: String = hkcu
                .open_subkey(self.key(key))
                .and_then(|host| host.get_value(""))
                .map_err(|_| format!("{browser} has not been told where MYLE is."))?;
            let manifest = self.dir.join(file);
            if !registered.eq_ignore_ascii_case(&manifest.to_string_lossy()) {
                return Err(format!("{browser} looks for MYLE in another place."));
            }
            let expected = manifests.iter().find(|(name, _)| *name == file).map(|(_, text)| text);
            match std::fs::read_to_string(&manifest) {
                Ok(text) if Some(&text) == expected => {}
                Ok(_) => return Err(format!("{browser} would start another copy of MYLE.")),
                Err(_) => return Err(format!("The note that tells {browser} where MYLE is, is missing.")),
            }
        }
        Ok(())
    }
    fn remove(&self) {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for (key, _, _) in HOST_KEYS {
            let _ = hkcu.delete_subkey_all(self.key(key));
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// Tells the Chromium and Firefox browsers where the host is, unless they
/// already know: checked on every start, unlock and look at the setup, so a
/// moved program or a deleted manifest mends itself.
pub fn ensure_registered() -> Result<(), String> {
    if crate::one_copy::trial().is_some() {
        return Ok(());
    }
    let hosts = Hosts::here()?;
    if hosts.check().is_ok() {
        return Ok(());
    }
    hosts.write()?;
    hosts.check()
}
/// Writes the registration again, whatever is there now.
pub fn register_hosts() -> Result<(), String> {
    let hosts = Hosts::here()?;
    hosts.write()?;
    hosts.check()
}
/// Browser filling switched off: the browsers forget the host.
pub fn unregister_hosts() {
    if crate::one_copy::trial().is_some() {
        return;
    }
    if let Ok(hosts) = Hosts::here() {
        hosts.remove();
    }
}
// --------------------------------------------------------------------------- Diagnostics: which browser last asked, and whom the host turned away. No addresses or logins, only the browser and when.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Contact {
    pub browser: String,
    /// Seconds since 1970.
    pub at: u64,
    /// Which copy of the extension: "store", "folder" or "firefox".
    #[serde(default)]
    pub copy: String,
    /// The extension's own version, when it says (1.5.1 and later).
    #[serde(default)]
    pub version: String,
    /// The keys that open its menu there (12.0 and later).
    #[serde(default)]
    pub keys: String,
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InstalledBrowser {
    pub name: String,
    /// `"chromium"` or `"firefox"`.
    pub family: String,
    /// Whether the MYLE Passwords extension was found in this browser's profile(s).
    pub extension_installed: bool,
    /// When its extension last asked MYLE for something, and which one it is.
    pub contact: Option<Contact>,
}

struct BrowserSpec {
    exe: &'static str,
    name: &'static str,
    family: &'static str,
    /// Relative to `%LocalAppData%`, `%ProgramFiles%`, or `%ProgramFiles(x86)%`.
    exe_paths: &'static [&'static str],
    /// Relative to `%LocalAppData%` (Chromium) or `%AppData%` (Firefox / Opera).
    data_dir: Option<(&'static str, &'static str)>,
}

const BROWSER_SPECS: [BrowserSpec; 13] = [
    BrowserSpec {
        exe: "chrome.exe",
        name: "Chrome",
        family: "chromium",
        exe_paths: &[r"Google\Chrome\Application\chrome.exe"],
        data_dir: Some(("LOCALAPPDATA", r"Google\Chrome\User Data")),
    },
    BrowserSpec {
        exe: "msedge.exe",
        name: "Edge",
        family: "chromium",
        exe_paths: &[r"Microsoft\Edge\Application\msedge.exe"],
        data_dir: Some(("LOCALAPPDATA", r"Microsoft\Edge\User Data")),
    },
    BrowserSpec {
        exe: "brave.exe",
        name: "Brave",
        family: "chromium",
        exe_paths: &[r"BraveSoftware\Brave-Browser\Application\brave.exe"],
        data_dir: Some(("LOCALAPPDATA", r"BraveSoftware\Brave-Browser\User Data")),
    },
    BrowserSpec {
        exe: "vivaldi.exe",
        name: "Vivaldi",
        family: "chromium",
        exe_paths: &[r"Vivaldi\Application\vivaldi.exe"],
        data_dir: Some(("LOCALAPPDATA", r"Vivaldi\User Data")),
    },
    BrowserSpec {
        exe: "opera.exe",
        name: "Opera",
        family: "chromium",
        exe_paths: &[r"Programs\Opera\opera.exe", r"Programs\Opera GX\opera.exe", r"Opera\opera.exe", r"Opera GX\opera.exe"],
        data_dir: Some(("APPDATA", r"Opera Software\Opera Stable")),
    },
    BrowserSpec {
        exe: "arc.exe",
        name: "Arc",
        family: "chromium",
        exe_paths: &[r"Programs\Arc\Arc.exe"],
        data_dir: Some(("LOCALAPPDATA", r"Packages\TheBrowserCompany.Arc_ttt1ap7aakyb4\LocalCache\Local\Arc\User Data")),
    },
    BrowserSpec {
        exe: "chromium.exe",
        name: "Chromium",
        family: "chromium",
        exe_paths: &[r"Chromium\Application\chrome.exe", r"Chromium\Application\chromium.exe"],
        data_dir: Some(("LOCALAPPDATA", r"Chromium\User Data")),
    },
    BrowserSpec {
        exe: "thorium.exe",
        name: "Thorium",
        family: "chromium",
        exe_paths: &[r"Thorium\Application\thorium.exe"],
        data_dir: Some(("LOCALAPPDATA", r"Thorium\User Data")),
    },
    BrowserSpec {
        exe: "firefox.exe",
        name: "Firefox",
        family: "firefox",
        exe_paths: &[r"Mozilla Firefox\firefox.exe"],
        data_dir: Some(("APPDATA", r"Mozilla\Firefox\Profiles")),
    },
    BrowserSpec {
        exe: "zen.exe",
        name: "Zen",
        family: "firefox",
        exe_paths: &[r"Zen Browser\zen.exe", r"Programs\Zen Browser\zen.exe"],
        data_dir: Some(("APPDATA", r"zen\Profiles")),
    },
    BrowserSpec {
        exe: "librewolf.exe",
        name: "LibreWolf",
        family: "firefox",
        exe_paths: &[r"LibreWolf\librewolf.exe"],
        data_dir: Some(("APPDATA", r"librewolf\Profiles")),
    },
    BrowserSpec {
        exe: "waterfox.exe",
        name: "Waterfox",
        family: "firefox",
        exe_paths: &[r"Waterfox\waterfox.exe"],
        data_dir: Some(("APPDATA", r"Waterfox\Profiles")),
    },
    BrowserSpec {
        exe: "floorp.exe",
        name: "Floorp",
        family: "firefox",
        exe_paths: &[r"Ablaze Floorp\floorp.exe", r"Programs\Ablaze Floorp\floorp.exe"],
        data_dir: Some(("APPDATA", r"Floorp\Profiles")),
    },
];

/// The browser's program, where Windows says it is (App Paths) or in one of
/// the usual places.
fn program_of(spec: &BrowserSpec) -> Option<PathBuf> {
    app_path(spec.exe).or_else(|| known_exe(spec.exe_paths))
}

fn app_path(exe: &str) -> Option<PathBuf> {
    let subkey = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe}");
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        if let Ok(key) = RegKey::predef(hive).open_subkey(&subkey)
            && let Ok(raw) = key.get_value::<String, _>("")
        {
            let trimmed = raw.trim().trim_matches('"');
            if !trimmed.is_empty() && Path::new(trimmed).is_file() {
                return Some(PathBuf::from(trimmed));
            }
        }
    }
    None
}

fn known_exe(rel_paths: &[&str]) -> Option<PathBuf> {
    ["LOCALAPPDATA", "ProgramFiles", "ProgramFiles(x86)"]
        .iter()
        .filter_map(std::env::var_os)
        .flat_map(|base| rel_paths.iter().map(move |rel| PathBuf::from(&base).join(rel)))
        .find(|path| path.is_file())
}

/// Opens `url`, a page of the browsers' stores and nothing else, in `browser`
/// itself and not in whichever is the default.
pub fn open_store(browser: &str, url: &str) -> Result<(), String> {
    const STORES: [&str; 2] = ["https://chromewebstore.google.com/", "https://addons.mozilla.org/"];
    if !STORES.iter().any(|store| url.starts_with(store)) {
        return Err("That is not a page of the browser's store.".into());
    }
    let spec = BROWSER_SPECS.iter().find(|spec| spec.name == browser).ok_or("MYLE does not know that browser.")?;
    let program = program_of(spec).ok_or_else(|| format!("{browser} was not found on this PC."))?;
    std::process::Command::new(program).arg(url).spawn().map(drop).map_err(|e| e.to_string())
}

fn chromium_profile_has_extension(user_data: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(user_data) else { return false };
    for entry in entries.flatten() {
        let profile = entry.path();
        if !profile.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name != "Default" && !name.starts_with("Profile ") {
            continue;
        }
        let ext_dir = profile.join("Extensions");
        for id in CHROME_EXTENSION_IDS {
            let dir = ext_dir.join(id);
            if dir.is_dir()
                && std::fs::read_dir(&dir)
                    .map(|mut d| d.next().is_some())
                    .unwrap_or(false)
            {
                return true;
            }
        }
    }
    false
}

fn firefox_profiles_have_extension(profiles_dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(profiles_dir) else { return false };
    for entry in entries.flatten() {
        let profile = entry.path();
        if !profile.is_dir() {
            continue;
        }
        if profile
            .join("extensions")
            .join(format!("{FIREFOX_EXTENSION_ID}.xpi"))
            .is_file()
        {
            return true;
        }
        if let Ok(text) = std::fs::read_to_string(profile.join("extensions.json"))
            && text.contains(FIREFOX_EXTENSION_ID)
        {
            return true;
        }
    }
    false
}

/// Detects supported browsers installed on this PC and whether the MYLE
/// Passwords extension is already installed in each.
pub fn installed_browsers(contacts: &[Contact]) -> Vec<InstalledBrowser> {
    let mut found = Vec::new();
    for spec in &BROWSER_SPECS {
        // The newest first.
        let contact = contacts.iter().find(|c| c.browser.eq_ignore_ascii_case(spec.name)).cloned();
        let contacted = contact.is_some();
        let installed = contacted || program_of(spec).is_some();
        if !installed {
            continue;
        }
        let ext_in_profile = spec
            .data_dir
            .and_then(|(var, rel)| std::env::var_os(var).map(|b| PathBuf::from(b).join(rel)))
            .is_some_and(|dir| {
                if spec.family == "firefox" {
                    firefox_profiles_have_extension(&dir)
                } else {
                    chromium_profile_has_extension(&dir)
                }
            });
        found.push(InstalledBrowser {
            name: spec.name.to_string(),
            family: spec.family.to_string(),
            extension_installed: contacted || ext_in_profile,
            contact,
        });
    }
    found
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Refusal {
    /// The program that started the host (`vivaldi.exe`), if known.
    pub program: String,
    pub reason: String,
    pub at: u64,
}
/// Sent to the page when a browser asks for the first time in a while.
pub const CONTACT_EVENT: &str = "passwords-browser-contact";
/// Every browser whose extension asked something, the latest first; read from
/// disk the first time.
static CONTACTS: Mutex<Option<Vec<Contact>>> = Mutex::new(None);
fn with_contacts<T>(work: impl FnOnce(&mut Vec<Contact>) -> T) -> T {
    let mut kept = CONTACTS.lock().unwrap_or_else(|p| p.into_inner());
    work(kept.get_or_insert_with(|| {
        let read = |name: &str| std::fs::read(manifest_dir().ok()?.join(name)).ok();
        // Up to 13.2 only the last browser was kept.
        read("contacts.json")
            .and_then(|text| serde_json::from_slice(&text).ok())
            .or_else(|| Some(vec![serde_json::from_slice(&read("contact.json")?).ok()?]))
            .unwrap_or_default()
    }))
}
/// Notes a request; true for the first of a browser in a minute, or when its
/// extension changed (kept on disk too, so the setup still knows after a
/// restart).
fn note_contact(browser: &str, copy: &str, version: &str, keys: &str) -> bool {
    let contact = Contact {
        browser: browser.to_string(),
        at: super::vault::now(),
        copy: copy.to_string(),
        version: version.to_string(),
        keys: keys.to_string(),
    };
    with_contacts(|all| {
        if !take_contact(all, contact) {
            return false;
        }
        if let Ok(dir) = manifest_dir() {
            let _ = std::fs::write(dir.join("contacts.json"), serde_json::to_vec(all).unwrap_or_default());
        }
        true
    })
}
/// Puts `contact` first, in place of what was known of that browser. False
/// when nothing about it is new.
fn take_contact(all: &mut Vec<Contact>, contact: Contact) -> bool {
    let at = all.iter().position(|c| c.browser == contact.browser);
    let known = at.map(|at| all.remove(at));
    let recent = known.is_some_and(|c| {
        c.copy == contact.copy && c.version == contact.version && c.keys == contact.keys && contact.at.saturating_sub(c.at) < 60
    });
    all.insert(0, contact);
    !recent
}
/// The browsers whose extension asked something, the latest first.
pub fn contacts() -> Vec<Contact> {
    with_contacts(|all| all.clone())
}
/// Whether `browser`'s extension opens its menu with `keys`: then MYLE, which
/// holds them for Windows programs, hands them on to it.
pub(super) fn answers_to(browser: &str, keys: &str) -> bool {
    let named = |text: &str| {
        let mut names: Vec<String> = text.split('+').map(|key| key.trim().to_lowercase()).collect();
        names.sort();
        names
    };
    with_contacts(|all| all.iter().any(|c| c.browser == browser && !c.keys.is_empty() && named(&c.keys) == named(keys)))
}
/// Called by the host when it turns a start away.
fn note_refusal(program: &str, reason: &str) {
    let Ok(dir) = manifest_dir() else { return };
    let path = dir.join("host.log");
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<String> = old.lines().map(str::to_string).collect();
    lines.push(format!("{}\t{program}\t{reason}", super::vault::now()));
    let keep = lines.len().saturating_sub(REFUSALS_KEPT);
    let _ = std::fs::write(&path, lines[keep..].join("\n"));
}
pub fn last_refusal() -> Option<Refusal> {
    let text = std::fs::read_to_string(manifest_dir().ok()?.join("host.log")).ok()?;
    parse_refusal(text.lines().last()?)
}
fn parse_refusal(line: &str) -> Option<Refusal> {
    let mut parts = line.splitn(3, '\t');
    let at = parts.next()?.parse().ok()?;
    Some(Refusal {
        program: parts.next()?.to_string(),
        reason: parts.next()?.to_string(),
        at,
    })
}
// --------------------------------------------------------------------------- Processes
/// The pipe both sides meet at, one per Windows user.
fn pipe_name() -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    let domain = std::env::var("USERDOMAIN").unwrap_or_default();
    let digest = Sha256::digest(format!("{domain}\\{user}").to_lowercase().as_bytes());
    let id: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
    // The browsers talk to the installed MYLE; a debug copy hears only a browser started with the same MYLE_COPY.
    let copy = crate::one_copy::trial().map(|name| format!("-{name}")).unwrap_or_default();
    format!(r"\\.\pipe\myle-passwords-{id}{copy}")
}
/// This process's parent, grandparent and so on (Chrome starts the host
/// through `cmd.exe`), as program file names, lowercase.
fn ancestors() -> Vec<String> {
    let all: std::collections::HashMap<u32, crate::processes::Process> =
        crate::processes::all().unwrap_or_default().into_iter().map(|process| (process.id, process)).collect();
    let mut chain = Vec::new();
    let mut pid = std::process::id();
    for _ in 0..4 {
        let Some(parent) = all.get(&pid).and_then(|process| all.get(&process.parent)) else { break };
        chain.push(parent.name.to_lowercase());
        pid = parent.id;
    }
    chain
}
// --------------------------------------------------------------------------- The host, started by the browser
/// `Some(exit code)` when a browser started this program as the extension's
/// native messaging host; `None` for a normal start.
pub fn run_native_host() -> Option<i32> {
    let args: Vec<String> = crate::arguments().skip(1).collect();
    let asked = args.iter().any(|a| a.starts_with("chrome-extension://"))
        || args.iter().any(|a| a.ends_with(".json")) && args.iter().any(|a| a.contains('@'));
    if !asked {
        return None;
    }
    let chain = ancestors();
    let browser = chain.iter().find_map(|name| browser_name(name));
    let starter = chain.iter().find(|name| *name != "cmd.exe").map_or("unknown", String::as_str);
    let Some(copy) = which_copy(&args) else {
        note_refusal(starter, "another extension");
        return Some(3);
    };
    let Some(browser) = browser else {
        note_refusal(starter, "not a supported browser");
        return Some(3);
    };
    Some(match host_loop(browser, copy) {
        Ok(()) => 0,
        Err(_) => 2,
    })
}
/// What to call a browser, from its program file name; `None` for any
/// other program.
pub(super) fn browser_name(program: &str) -> Option<&'static str> {
    BROWSERS
        .iter()
        .find(|(file, _)| program.eq_ignore_ascii_case(file))
        .map(|(_, name)| *name)
}
/// Which copy of our extension started the host, if one did. Chrome and
/// Edge pass the extension's origin, sometimes without the trailing slash;
/// Firefox the path of the manifest and the extension's id.
fn which_copy(args: &[String]) -> Option<&'static str> {
    args.iter().find_map(|arg| {
        if arg == FIREFOX_EXTENSION_ID {
            return Some("firefox");
        }
        let id = arg.strip_suffix('/').unwrap_or(arg).strip_prefix("chrome-extension://")?;
        match id {
            CHROME_STORE_ID => Some("store"),
            CHROME_FOLDER_ID => Some("folder"),
            _ => None,
        }
    })
}
#[cfg(test)]
fn started_by_our_extension(args: &[String]) -> bool {
    which_copy(args).is_some()
}
/// One message from the browser, or why it was not taken (its bytes are
/// read all the same, so the next message is read as it should be).
enum Frame {
    Message(Value),
    TooLarge,
    Invalid,
}
fn read_frame(input: &mut impl Read) -> std::io::Result<Option<Frame>> {
    let mut length = [0u8; 4];
    match input.read_exact(&mut length) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let length = u32::from_le_bytes(length);
    if length > MAX_MESSAGE {
        // Skipped in pieces, never held: the browser gets "tooLarge".
        std::io::copy(&mut input.by_ref().take(u64::from(length)), &mut std::io::sink())?;
        return Ok(Some(Frame::TooLarge));
    }
    let mut body = Zeroizing::new(vec![0u8; length as usize]);
    input.read_exact(&mut body)?;
    Ok(Some(serde_json::from_slice(&body).map_or(Frame::Invalid, Frame::Message)))
}
#[cfg(test)]
fn read_message(input: &mut impl Read) -> std::io::Result<Option<Value>> {
    match read_frame(input)? {
        None => Ok(None),
        Some(Frame::Message(value)) => Ok(Some(value)),
        Some(_) => Err(std::io::ErrorKind::InvalidData.into()),
    }
}
fn write_message(output: &mut impl Write, value: &Value) -> std::io::Result<()> {
    let body = Zeroizing::new(serde_json::to_vec(value)?);
    output.write_all(&(body.len() as u32).to_le_bytes())?;
    output.write_all(&body)?;
    output.flush()
}
/// How long the host waits for the app it started to answer, before it tells
/// the browser the app is not running after all.
const APP_START_WAIT: Duration = Duration::from_secs(20);
/// How often it looks for the app's pipe while it waits.
const APP_START_POLL: Duration = Duration::from_millis(250);
/// Passes each message from the browser to the app and back, saying which
/// browser it came from.
fn host_loop(browser: &str, copy: &str) -> std::io::Result<()> {
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    relay(&mut input, &mut output, |message| reply_for(browser, copy, message))
}
/// Answers each message with `reply`; one too large or not understood is
/// answered too, and the next one read.
fn relay(input: &mut impl Read, output: &mut impl Write, mut reply: impl FnMut(&Value) -> Value) -> std::io::Result<()> {
    while let Some(frame) = read_frame(input)? {
        let answer = match frame {
            Frame::Message(message) => reply(&message),
            Frame::TooLarge => json!({ "ok": false, "error": "tooLarge" }),
            Frame::Invalid => json!({ "ok": false, "error": "badRequest" }),
        };
        write_message(output, &answer)?;
    }
    Ok(())
}
/// The app's answer to one message from the browser.
fn reply_for(browser: &str, copy: &str, message: &Value) -> Value {
    {
        // An open-and-close availability probe consumes the listening pipe instance. Send the request on our first connection instead.
        let request = request_from(browser, copy, message);
        match ask_app(&request) {
            Ok(reply) => reply,
            Err(AppError::Failed) => lost_app_reply(),
            // MYLE runs as administrator: the browser's host may not reach it, and a second MYLE is never started next to it.
            Err(AppError::Denied) => json!({ "ok": false, "error": "elevated" }),
            Err(AppError::Busy) => json!({ "ok": false, "error": "busy" }),
            Err(AppError::TimedOut) => json!({ "ok": false, "error": "timeout" }),
            Err(AppError::Unavailable) if is_open(message) => {
                // The extension's own "open": start it (it shows the vault).
                let how = launch_app(browser, copy);
                json!({ "ok": how.is_some(), "detail": how.unwrap_or("could not start MYLE") })
            }
            Err(AppError::Unavailable) if !wants_the_app(message) => {
                // A page's status poll or logins never starts the app.
                json!({ "ok": false, "error": "notRunning" })
            }
            Err(AppError::Unavailable) => {
                // No connection was made: start the app and wait until this request can be dispatched. A lost answer is never retried.
                let how = launch_app(browser, copy);
                let answer = how.map_or(Err(AppError::Unavailable), |_| wait_for_app(&request, APP_START_WAIT));
                match answer {
                    Ok(answer) => answer,
                    Err(AppError::Failed) => lost_app_reply(),
                    Err(AppError::Denied) => json!({ "ok": false, "error": "elevated" }),
                    Err(AppError::Busy) => json!({ "ok": false, "error": "busy" }),
                    Err(AppError::TimedOut) => json!({ "ok": false, "error": "timeout" }),
                    Err(AppError::Unavailable) => json!({
                        "ok": false,
                        "error": "notRunning",
                        "detail": match how {
                            Some(how) => format!("{how}; MYLE did not answer in {}s", APP_START_WAIT.as_secs()),
                            None => "could not start MYLE".to_owned(),
                        },
                    }),
                }
            }
        }
    }
}
fn request_from(browser: &str, copy: &str, message: &Value) -> Value {
    let said = |name: &str| message.get(name).and_then(Value::as_str).unwrap_or("");
    json!({ "browser": browser, "copy": copy, "version": said("extVersion"), "keys": said("extKeys"), "request": message })
}
/// Whether the host starts MYLE for this request when it is closed: passkeys
/// only. A passkey request means the user is reaching for MYLE (a sign-in with
/// one, or a page offering one), so starting it is what makes the click carry
/// on instead of hearing "not running". Filling in a login is not started here:
/// the extension's menu has its own Open MYLE button.
fn wants_the_app(message: &Value) -> bool {
    match message.get("type").and_then(Value::as_str) {
        Some("passkeyGet") | Some("passkeyCreate") => true,
        Some("passkeyList") => message.get("wake").and_then(Value::as_bool) == Some(true),
        _ => false,
    }
}
fn is_open(message: &Value) -> bool {
    message.get("type").and_then(Value::as_str) == Some("open")
}
/// The flag MYLE starts with to open on the Password Manager and ask to be
/// unlocked; also what the `myle:` link starts it with.
pub const OPEN_FLAG: &str = "--open-passwords";
/// MYLE's own link scheme (`myle://passwords`), registered for this user.
const PROTOCOL: &str = "myle";
/// Starts MYLE on the Password Manager page, and says how.
///
/// A program the browser starts lives in the browser's job: what it starts can
/// be ended with it, and it holds the browser's pipes. So the app is started on
/// its own (no console, no inherited handles, out of the job when allowed), and
/// if it is still not up after a moment, through Windows' shell with MYLE's
/// `myle:` link, which starts it from Explorer like a click on its shortcut.
fn launch_app(browser: &str, copy: &str) -> Option<&'static str> {
    // For a debug copy, the installed MYLE is not the one asked for.
    if crate::one_copy::trial().is_some() {
        return None;
    }
    if !spawn_detached() {
        return open_link().then_some("asked Windows to open MYLE");
    }
    let status = request_from(browser, copy, &json!({ "type": "status" }));
    if wait_for_app(&status, Duration::from_secs(6)).is_ok() {
        return Some("started");
    }
    Some(if open_link() { "started, then asked Windows to open MYLE" } else { "started" })
}
fn spawn_detached() -> bool {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    let Ok(exe) = std::env::current_exe() else { return false };
    let start = |flags: u32| {
        Command::new(&exe)
            .arg(OPEN_FLAG)
            .current_dir(exe.parent().unwrap_or(Path::new(".")))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(flags)
            .spawn()
            .is_ok()
    };
    // Breaking away is refused in a job that does not allow it: then as is.
    start(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB) || start(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
}
/// Opens `myle://passwords` through Explorer: the copy it starts is
/// Explorer's, not the browser's.
fn open_link() -> bool {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    if register_protocol().is_err() {
        return false;
    }
    Command::new(crate::apps::process::explorer())
        .arg(format!("{PROTOCOL}://passwords"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x0100_0000 | 0x0000_0008)
        .spawn()
        .or_else(|_| {
            Command::new(crate::apps::process::explorer())
                .arg(format!("{PROTOCOL}://passwords"))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        })
        .is_ok()
}
/// `myle:` links start MYLE (`browser_exe`) on the Password Manager (for
/// this user only). Whatever the link says after the scheme is not passed on.
pub fn register_protocol() -> Result<(), String> {
    if crate::one_copy::trial().is_some() {
        return Ok(());
    }
    let exe = browser_exe()?;
    let command = format!("\"{}\" {OPEN_FLAG}", exe.display());
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey(format!(r"Software\Classes\{PROTOCOL}")).map_err(|e| e.to_string())?;
    let current: Option<String> = key.open_subkey(r"shell\open\command").and_then(|k| k.get_value("")).ok();
    if current.as_deref() == Some(command.as_str()) {
        return Ok(());
    }
    key.set_value("", &"URL:MYLE").map_err(|e| e.to_string())?;
    key.set_value("URL Protocol", &"").map_err(|e| e.to_string())?;
    let (open, _) = key.create_subkey(r"shell\open\command").map_err(|e| e.to_string())?;
    open.set_value("", &command).map_err(|e| e.to_string())
}
/// Waits, up to `limit`, for the app to answer on its pipe. Milliseconds
/// count: the app's window and vault come up in a couple of seconds.
fn wait_for_app(message: &Value, limit: Duration) -> Result<Value, AppError> {
    let until = Instant::now() + limit;
    loop {
        match ask_app(message) {
            Err(AppError::Unavailable) if Instant::now() < until => {
                std::thread::sleep(APP_START_POLL);
            }
            // The app may have committed a request with a lost answer. Retry only while no connection has been established.
            answer => return answer,
        }
    }
}
fn open_app_pipe(name: &str, limit: Duration) -> std::io::Result<std::fs::File> {
    let until = Instant::now() + limit;
    loop {
        match std::fs::OpenOptions::new().read(true).write(true).open(name) {
            // The app accepts an instance and replenishes its listener on another task. A simultaneous request can reach that short gap.
            Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) && Instant::now() < until => {
                std::thread::sleep(until.saturating_duration_since(Instant::now()).min(Duration::from_millis(10)));
            }
            result => return result,
        }
    }
}
/// One request, distinguishing unavailable connection from a lost answer.
fn ask_app(message: &Value) -> Result<Value, AppError> {
    ask_app_on(&pipe_name(), message)
}
#[derive(Debug, PartialEq, Eq)]
enum AppError {
    /// No connection was made: MYLE is not running (or not yet).
    Unavailable,
    /// Connected, but the answer was lost: never asked again.
    Failed,
    /// MYLE runs as administrator: this host may not open its pipe.
    Denied,
    /// MYLE's pipe stayed busy.
    Busy,
    /// MYLE took the request and did not answer in time.
    TimedOut,
}
/// What a failure to open MYLE's pipe means. Only "not there" may lead to
/// starting MYLE: an elevated or busy MYLE is running already.
fn open_error(error: &std::io::Error) -> AppError {
    const ERROR_ACCESS_DENIED: i32 = 5;
    match error.raw_os_error() {
        Some(ERROR_ACCESS_DENIED) => AppError::Denied,
        Some(code) if code == ERROR_PIPE_BUSY as i32 => AppError::Busy,
        _ => AppError::Unavailable,
    }
}
/// How long the host waits for MYLE's pipe to have a free instance (the app
/// makes the next one right after each connection, retrying if it fails).
const PIPE_BUSY_WAIT: Duration = Duration::from_secs(10);
/// How long the host waits for MYLE's answer; a passkey waits for the user
/// (Windows Hello, picking one) a good while longer.
const REPLY_WAIT: Duration = Duration::from_secs(25);
const PASSKEY_REPLY_WAIT: Duration = Duration::from_secs(140);
fn reply_wait(message: &Value) -> Duration {
    let patient = message.pointer("/request/patient").and_then(Value::as_bool) == Some(true);
    match message.pointer("/request/type").and_then(Value::as_str) {
        Some("passkeyGet" | "passkeyCreate") => PASSKEY_REPLY_WAIT,
        _ if patient => PASSKEY_REPLY_WAIT,
        _ => REPLY_WAIT,
    }
}
/// Whether this request may bring MYLE to the front: opening it, a sign-in waiting on a passkey,
/// or a page asking to wake it. `message` is the host's envelope around the browser's request.
fn may_come_forward(message: &Value) -> bool {
    match message.pointer("/request/type").and_then(Value::as_str) {
        // Filling, a code or a copy may have Windows Hello ask first (a guarded login).
        Some("open" | "passkeyGet" | "passkeyCreate" | "fill" | "totp" | "copy" | "copyItem" | "formFill" | "openItem") => true,
        Some("passkeyList") => message.pointer("/request/wake").and_then(Value::as_bool) == Some(true),
        _ => false,
    }
}
fn ask_app_on(name: &str, message: &Value) -> Result<Value, AppError> {
    let pipe = open_app_pipe(name, PIPE_BUSY_WAIT).map_err(|error| open_error(&error))?;
    let mut server = 0u32;
    let ok = unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle() as HANDLE, &mut server) };
    if ok == 0 || !crate::processes::is_this_program(server) {
        return Err(AppError::Failed);
    }
    if may_come_forward(message) {
        // The browser started this host at the user's click, so it may hand MYLE the right to come
        // to the front, and its Windows Hello prompt with it. Without it, Windows keeps both behind
        // the browser. Refused quietly when this host has no such right itself.
        // SAFETY: a plain call with a process id.
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(server) };
    }
    let mut writer = pipe.try_clone().map_err(|_| AppError::Failed)?;
    let mut line = Zeroizing::new(serde_json::to_string(message).map_err(|_| AppError::Failed)?);
    line.push('\n');
    writer.write_all(line.as_bytes()).map_err(|_| AppError::Failed)?;
    writer.flush().map_err(|_| AppError::Failed)?;
    // Read on a thread of its own, so a MYLE that never answers cannot keep this host (and the browser's request) waiting for ever.
    let (sent, answered) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut answer = Zeroizing::new(String::new());
        let read = BufReader::new(pipe).read_line(&mut answer).map(|_| answer);
        let _ = sent.send(read);
    });
    match answered.recv_timeout(reply_wait(message)) {
        Ok(Ok(answer)) => serde_json::from_str(answer.trim()).map_err(|_| AppError::Failed),
        Ok(Err(_)) => Err(AppError::Failed),
        Err(_) => Err(AppError::TimedOut),
    }
}
fn lost_app_reply() -> Value {
    json!({ "ok": false, "error": "hostExited", "detail": "MYLE's connection closed without an answer; the request was not retried" })
}
// --------------------------------------------------------------------------- The app's side
/// How the app's end of the bridge stands, for Browser filling's health.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerHealth {
    /// A pipe instance is waiting for the browsers.
    pub listening: bool,
    /// The last thing that went wrong, while it lasts.
    pub error: Option<String>,
    /// Unix milliseconds of the last request answered.
    pub last_served_at: Option<u64>,
}
static HEALTH: Mutex<ServerHealth> = Mutex::new(ServerHealth { listening: false, error: None, last_served_at: None });
pub fn server_health() -> ServerHealth {
    HEALTH.lock().unwrap_or_else(|p| p.into_inner()).clone()
}
fn health(update: impl FnOnce(&mut ServerHealth)) {
    update(&mut HEALTH.lock().unwrap_or_else(|p| p.into_inner()));
}
/// Waits between failed tries, twice as long each time up to `limit`.
struct Backoff {
    first: Duration,
    next: Duration,
    limit: Duration,
}
impl Backoff {
    fn new(first: Duration, limit: Duration) -> Self {
        Self { first, next: first, limit }
    }
    fn wait(&mut self) -> Duration {
        let wait = self.next;
        self.next = (self.next * 2).min(self.limit);
        wait
    }
    fn reset(&mut self) {
        self.next = self.first;
    }
}
type PipeServer = tokio::net::windows::named_pipe::NamedPipeServer;
/// A pipe instance: the first (only this copy may own the name) or another.
/// Open to this account (and administrators, SYSTEM) only, not readable by
/// everyone as the default security leaves a pipe.
fn pipe_instance(name: &str, first: bool) -> std::io::Result<PipeServer> {
    let mut options = ServerOptions::new();
    options.first_pipe_instance(first).reject_remote_clients(true);
    crate::elevated_pipe::create_private(&options, name)
}
/// The pipe's first instance, tried until it is this copy's. A previous copy
/// holding it (a live update) is waited for; any other error is retried
/// too, longer and longer: browser filling is never off for the whole run.
async fn browser_listener(make: &mut impl FnMut(bool) -> std::io::Result<PipeServer>) -> PipeServer {
    let mut backoff = Backoff::new(Duration::from_millis(250), Duration::from_secs(30));
    loop {
        match make(true) {
            Ok(server) => {
                health(|h| {
                    h.listening = true;
                    h.error = None;
                });
                return server;
            }
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                tokio::time::sleep(APP_START_POLL).await;
            }
            Err(error) => {
                health(|h| {
                    h.listening = false;
                    h.error = Some(error.to_string());
                });
                tokio::time::sleep(backoff.wait()).await;
            }
        }
    }
}
/// Accepts the browsers' hosts forever, handing each to `serve_client`. A
/// host that could not be accepted, or a next instance that could not be
/// made, never stops it: the host just connected is answered all the same
/// and the next instance is tried again (the one in use keeps the name).
async fn accept_loop(
    mut make: impl FnMut(bool) -> std::io::Result<PipeServer>,
    mut serve_client: impl FnMut(PipeServer),
) {
    let mut server = browser_listener(&mut make).await;
    let mut backoff = Backoff::new(Duration::from_millis(50), Duration::from_secs(5));
    loop {
        match server.connect().await {
            Ok(()) => {
                serve_client(server);
                server = loop {
                    match make(false) {
                        Ok(next) => {
                            backoff.reset();
                            health(|h| {
                                h.listening = true;
                                h.error = None;
                            });
                            break next;
                        }
                        Err(error) => {
                            health(|h| {
                                h.listening = false;
                                h.error = Some(error.to_string());
                            });
                            tokio::time::sleep(backoff.wait()).await;
                        }
                    }
                };
            }
            Err(error) => {
                health(|h| h.error = Some(error.to_string()));
                drop(server);
                tokio::time::sleep(backoff.wait()).await;
                server = match make(false) {
                    Ok(next) => next,
                    // No instance of ours is left: the name is taken again.
                    Err(_) => browser_listener(&mut make).await,
                };
            }
        }
    }
}
/// What to do with the browsers' registration at start: point them at this
/// program, remove it (filling off), or, when the preference could not be
/// read (the vault file held by a backup or an antivirus), leave it as is:
/// a passing read error never disconnects the browsers.
#[derive(Debug, PartialEq, Eq)]
enum Registration {
    Register,
    Unregister,
    Keep,
}
fn registration_for(filling: &Result<bool, String>) -> Registration {
    match filling {
        Ok(true) => Registration::Register,
        Ok(false) => Registration::Unregister,
        Err(_) => Registration::Keep,
    }
}
/// How long a connected host may take to send its request.
const REQUEST_WAIT: Duration = Duration::from_secs(10);
/// Answers the hosts while the app runs. `filling`: browser filling is on
/// (an error: the vault could not be read just now).
pub fn serve(app: AppHandle, state: PasswordsState, filling: Result<bool, String>) {
    // The browsers are pointed at this program (or, filling off, forget it) whether or not the pipe is this copy's yet.
    let registration = registration_for(&filling);
    tauri::async_runtime::spawn_blocking(move || match registration {
        Registration::Register => {
            let _ = ensure_registered();
            let _ = register_protocol();
        }
        Registration::Unregister => unregister_hosts(),
        Registration::Keep => {}
    });
    tauri::async_runtime::spawn(async move {
        let name = pipe_name();
        accept_loop(
            |first| pipe_instance(&name, first),
            |client| {
                tauri::async_runtime::spawn(serve_client(app.clone(), state.clone(), client));
            },
        )
        .await;
    });
}
/// Reads until the host goes away (it sends nothing after its request).
async fn until_gone(reader: &mut (impl tokio::io::AsyncRead + Unpin)) {
    use tokio::io::AsyncReadExt;
    let mut byte = [0u8; 1];
    loop {
        match reader.read(&mut byte).await {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
    }
}
/// Runs `work` while the host is there: the host gone (the browser closed
/// the tab, or the extension gave up), `work` is dropped, which cancels a
/// passkey operation and closes its Windows Hello prompt. `None` then.
async fn while_connected<T>(client: &mut (impl tokio::io::AsyncRead + Unpin), work: impl std::future::Future<Output = T>) -> Option<T> {
    tokio::select! {
        done = work => Some(done),
        () = until_gone(client) => None,
    }
}
/// One host's request, answered.
async fn serve_client(app: AppHandle, state: PasswordsState, client: PipeServer) {
    let mut pid = 0u32;
    let ok = unsafe { GetNamedPipeClientProcessId(client.as_raw_handle() as HANDLE, &mut pid) };
    let ours = ok != 0 && tauri::async_runtime::spawn_blocking(move || crate::processes::is_this_program(pid)).await.unwrap_or(false);
    if !ours {
        return;
    }
    let mut client = tokio::io::BufReader::new(client);
    let mut line = Zeroizing::new(String::new());
    // A host that connects and says nothing is not waited for.
    match tokio::time::timeout(REQUEST_WAIT, client.read_line(&mut line)).await {
        Ok(Ok(read)) if read > 0 => {}
        _ => return,
    }
    let reply = match serde_json::from_str::<Envelope>(line.trim()) {
        Ok(Envelope { browser, copy, version, keys, request }) => {
            let (who, which) = (browser.clone(), copy.clone());
            if tauri::async_runtime::spawn_blocking(move || note_contact(&who, &which, &version, &keys)).await.unwrap_or(false) {
                let _ = app.emit(CONTACT_EVENT, contacts().first());
            }
            if request.is_passkey() {
                let work = passkey_reply(&app, &state, &browser, &copy, request);
                match while_connected(&mut client, work).await {
                    Some(reply) => reply.unwrap_or_else(|error| json!({ "ok": false, "error": error })),
                    None => return,
                }
            } else if let Request::Alias { url } = &request {
                match alias_reply(&state, url).await {
                    Ok(alias) => json!({ "ok": true, "alias": alias }),
                    // The service's own words are for the user ("detail"); what MYLE says itself is a name.
                    Err(error) if error.contains(' ') => json!({ "ok": false, "error": "aliasRefused", "detail": error }),
                    Err(error) => json!({ "ok": false, "error": error }),
                }
            } else {
                // The vault's lock, files and the clipboard block: not on the runtime's own threads.
                let answered = async |request: Request| {
                    let (app, state) = (app.clone(), state.clone());
                    tauri::async_runtime::spawn_blocking(move || answer(&app, &state, request))
                        .await
                        .unwrap_or_else(|_| json!({ "ok": false, "error": "failed" }))
                };
                let again = request.for_a_secret();
                let reply = answered(request).await;
                match again {
                    // A guarded login: the user confirms it is them first.
                    Some((id, request)) if reply["error"] == super::vault::CONFIRM_FIRST => {
                        if super::safety::confirmed_for_browser(&app, &state, &id, request.patient()).await {
                            answered(request).await
                        } else {
                            json!({ "ok": false, "error": "notVerified" })
                        }
                    }
                    _ => reply,
                }
            }
        }
        Err(_) => refusal(&line),
    };
    health(|h| h.last_served_at = Some(super::vault::now() * 1000));
    let mut out = Zeroizing::new(reply.to_string());
    out.push('\n');
    let _ = client.get_mut().write_all(out.as_bytes()).await;
    let _ = client.get_mut().flush().await;
}
/// A new email address for the page's website, while filling is on and the
/// vault is open.
async fn alias_reply(state: &PasswordsState, url: &str) -> Result<String, String> {
    let (enabled, status) = state.with_quiet(|vault| Ok((vault.prefs().browser_filling, vault.status())))?;
    if !enabled {
        return Err("disabled".into());
    }
    match status {
        Status::Unlocked => {}
        Status::Locked => return Err("locked".into()),
        Status::New => return Err("noVault".into()),
    }
    let page = page_address(url).ok_or("insecure")?;
    if !allow(&SENSITIVE, SENSITIVE_PER_MINUTE) {
        return Err("busy".into());
    }
    super::send::alias_for(state, page.host.trim_start_matches("www.")).await
}
/// The bridge's version: what a newer extension can count on from this MYLE.
const BRIDGE_PROTOCOL: u32 = 4;
/// Every request type this MYLE answers (`Request`).
const KNOWN_TYPES: [&str; 36] = [
    "status", "open", "logins", "fill", "totp", "saveTotp", "totpFromImage", "totpKnown", "totpFromPixels", "known",
    "save", "never", "neverList", "neverRemove", "copy", "copyMade", "generate", "passkeySites", "passkeyList",
    "passkeyCreate", "passkeyGet", "passkeyCancel", "search", "item", "copyItem", "saveItem", "openItem", "siteCounts",
    "formItems", "formFill", "cardKnown", "saveCard", "elsewhere", "trust", "username", "alias",
];
/// The answer to a line that is not a request this MYLE takes: a type it
/// does not know (from a newer extension, which can then say MYLE needs an
/// update) is told apart from a malformed message.
fn refusal(line: &str) -> Value {
    let kind = serde_json::from_str::<Value>(line.trim())
        .ok()
        .and_then(|value| value.get("request")?.get("type")?.as_str().map(str::to_string));
    match kind {
        Some(kind) if !KNOWN_TYPES.contains(&kind.as_str()) => json!({ "ok": false, "error": "unknownType", "protocol": BRIDGE_PROTOCOL }),
        _ => json!({ "ok": false, "error": "badRequest" }),
    }
}
/// What the host passes on: the browser's request, and which browser.
#[derive(Deserialize)]
struct Envelope {
    browser: String,
    #[serde(default)]
    copy: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    keys: String,
    request: Request,
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum Request {
    Status,
    Open,
    Logins { url: String },
    /// `patient`: the extension knows the login is guarded, and waits for as
    /// long as the user takes to confirm it is them (as below).
    Fill { id: String, url: String, #[serde(default)] patient: bool },
    /// The login's 2FA code, for the code field the user clicked.
    Totp { id: String, url: String, #[serde(default)] patient: bool },
    /// A 2FA key a site showed, kept at the user's click: for login `id`,
    /// or as a new login of its own.
    SaveTotp { url: String, id: Option<String>, secret: String },
    /// The 2FA QR code in a screenshot of the tab (a PNG, base64), from the
    /// toolbar popup.
    TotpFromImage { image: String },
    /// Whether a login of the site already has this 2FA key (so a setup page
    /// showing it again is not offered).
    TotpKnown { url: String, secret: String },
    /// A picture on a page (grey levels, base64), read for a 2FA QR code.
    TotpFromPixels { width: usize, height: usize, pixels: String },
    Known { url: String, username: String, password: String },
    Save {
        url: String,
        username: String,
        password: String,
        /// The login the user chose for it; its password is replaced.
        #[serde(default)]
        id: Option<String>,
        /// What a new login is called; its website's name otherwise.
        #[serde(default)]
        title: String,
        /// The user chose a new login: never one that is there already.
        #[serde(default)]
        fresh: bool,
    },
    /// "Never here": no offers to save logins on the page's website.
    Never { url: String },
    /// Those websites, for the toolbar popup.
    NeverList,
    NeverRemove { site: String },
    /// A login's user name, password or 2FA code onto the clipboard (marked
    /// secret and cleared after 30 seconds), from the toolbar popup at the
    /// user's click. The text itself never goes back to the browser.
    Copy { id: String, url: String, field: String, #[serde(default)] patient: bool },
    /// Text the toolbar popup made (a new password), copied the same way.
    CopyMade { text: String },
    /// A strong new password: for a sign-up or password-change form, made the
    /// way the user likes them; from the popup's generator, with `options`,
    /// which `keep` makes the user's own from then on.
    Generate {
        #[serde(default)]
        options: Option<super::generator::Options>,
        #[serde(default)]
        keep: bool,
    },
    /// The sites (relying parties) the vault has passkeys for, never the
    /// passkeys: the extension remembers them (salted and hashed) so that a
    /// locked or closed MYLE can still be offered on those sites.
    PasskeySites,
    /// The passkeys a page may use (never their keys): for MYLE's prompt.
    PasskeyList {
        url: String,
        rp_id: Option<String>,
        #[serde(default)]
        allow: Vec<String>,
        /// The site's own request waits on it (not a menu on a field): a
        /// closed MYLE is started, a locked one asks to be unlocked.
        #[serde(default)]
        wake: bool,
    },
    /// A new passkey, for the page's `navigator.credentials.create()`.
    PasskeyCreate {
        #[serde(default)]
        operation_id: Option<String>,
        url: String,
        rp_id: Option<String>,
        #[serde(default)]
        rp_name: String,
        user_id: String,
        #[serde(default)]
        user_name: String,
        #[serde(default)]
        user_display_name: String,
        challenge: String,
        #[serde(default)]
        algorithms: Vec<i64>,
        #[serde(default)]
        exclude: Vec<String>,
        #[serde(default)]
        user_verification: String,
    },
    /// Signing in with a passkey, for the page's `navigator.credentials.get()`.
    PasskeyGet {
        #[serde(default)]
        operation_id: Option<String>,
        url: String,
        rp_id: Option<String>,
        challenge: String,
        credential_id: String,
        #[serde(default)]
        user_verification: String,
    },
    // From the toolbar popup alone (background.js, `forPopup`): the whole vault, by name (browser_vault.rs).
    Search { #[serde(default)] query: String },
    /// One entry, to look at or change: never a secret of it.
    Item { id: String },
    /// One of its values onto the clipboard, wherever the browser is.
    CopyItem { id: String, field: String, #[serde(default)] patient: bool },
    /// A login made or changed there; `password` left out keeps the saved one.
    SaveItem {
        #[serde(default)]
        id: Option<String>,
        title: String,
        #[serde(default)]
        username: String,
        #[serde(default)]
        password: Option<String>,
        #[serde(default)]
        urls: Vec<String>,
    },
    /// Shows the entry in MYLE.
    OpenItem { id: String },
    /// How many logins each website has: the number on the toolbar button.
    SiteCounts,
    /// The cards (`card`) or addresses (`identity`) for a form of the page the
    /// user clicked in.
    FormItems { url: String, kind: String },
    /// The values of one, for the fields the form has (`wants`).
    FormFill { url: String, id: String, wants: Vec<String>, #[serde(default)] patient: bool },
    /// Whether a card the user sent in a page is in the vault.
    CardKnown { number: String },
    /// Keeps it, at the user's click. Its security code (`code`) only when
    /// they asked for that too.
    SaveCard {
        #[serde(default)]
        title: String,
        #[serde(default)]
        holder: String,
        number: String,
        #[serde(default)]
        expiry: String,
        #[serde(default)]
        code: String,
    },
    /// Whether the password the user just typed is another website's, and
    /// whether this one's name is like one the vault knows.
    Elsewhere { url: String, password: String },
    /// "It is right": the page's website is not asked about again.
    Trust { url: String },
    /// A random user name for a sign-up form, and a new email address of the
    /// user's alias service for its website, at their click.
    Username,
    Alias { url: String },
    /// Withdraws this browser copy's operation for exactly this origin.
    PasskeyCancel { url: String, operation_id: String },
}
impl Request {
    /// The request again and the login it is about, for those that give one
    /// of its secrets: a guarded login has the user asked in between.
    fn for_a_secret(&self) -> Option<(String, Self)> {
        let (id, again) = match self {
            Self::Fill { id, url, patient } => (id, Self::Fill { id: id.clone(), url: url.clone(), patient: *patient }),
            Self::Totp { id, url, patient } => (id, Self::Totp { id: id.clone(), url: url.clone(), patient: *patient }),
            Self::Copy { id, url, field, patient } => (id, Self::Copy { id: id.clone(), url: url.clone(), field: field.clone(), patient: *patient }),
            Self::CopyItem { id, field, patient } => (id, Self::CopyItem { id: id.clone(), field: field.clone(), patient: *patient }),
            Self::FormFill { url, id, wants, patient } => (id, Self::FormFill { url: url.clone(), id: id.clone(), wants: wants.clone(), patient: *patient }),
            _ => return None,
        };
        Some((id.clone(), again))
    }
    /// Whether the extension waits for the user as long as it takes.
    fn patient(&self) -> bool {
        matches!(
            self,
            Self::Fill { patient: true, .. } | Self::Totp { patient: true, .. } | Self::Copy { patient: true, .. } | Self::CopyItem { patient: true, .. } | Self::FormFill { patient: true, .. }
        )
    }
    fn is_passkey(&self) -> bool {
        matches!(self, Self::PasskeyList { .. } | Self::PasskeyCreate { .. } | Self::PasskeyGet { .. } | Self::PasskeyCancel { .. })
    }
}
#[derive(Serialize)]
struct Login {
    id: String,
    title: String,
    username: String,
    /// Saved for this host (this exact origin on loopback), or for another host on the same site.
    exact: bool,
    /// The host it was saved for, shown when it is not the page's own.
    site: String,
    /// The website's icon from the vault's cache (a `data:` URL), if known.
    #[serde(skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    /// It has a 2FA key: its code can be filled in.
    totp: bool,
    /// It has a password (a login made from a 2FA QR code may not). Older
    /// MYLE versions leave this out; the extension then takes it as true.
    #[serde(rename = "hasPassword")]
    has_password: bool,
    /// It asks that it is the user first (Windows Hello): the extension says
    /// so while it waits.
    guarded: bool,
}
pub(super) struct PageAddress {
    pub(super) host: String,
    pub(super) loopback_origin: Option<String>,
}
impl PageAddress {
    fn login_url(&self) -> String {
        self.loopback_origin.clone().unwrap_or_else(|| format!("https://{}", self.host))
    }
}
fn loopback_host(host: &str) -> bool {
    host == "localhost"
        || host.ends_with(".localhost")
        || host.trim_matches(['[', ']']).parse::<std::net::IpAddr>().is_ok_and(|ip| ip.to_canonical().is_loopback())
}
/// The address of a page we can fill: HTTPS, or HTTP on the hosts in the extension manifests.
pub(super) fn page_address(url: &str) -> Option<PageAddress> {
    let parsed = reqwest::Url::parse(url).ok()?;
    let host = parsed.host_str()?.trim_end_matches('.').to_lowercase();
    let local_http = matches!(host.as_str(), "localhost" | "127.0.0.1");
    if parsed.scheme() != "https" && !(parsed.scheme() == "http" && local_http) {
        return None;
    }
    let loopback_origin = loopback_host(&host).then(|| parsed.origin().ascii_serialization());
    Some(PageAddress { host, loopback_origin })
}
/// WebAuthn's relying party validation uses the host independently of the credential origin.
fn page_host(url: &str) -> Option<String> {
    page_address(url).map(|page| page.host)
}
/// The part of a host that one owner controls (`accounts.google.com` →
/// `google.com`, `a.b.co.uk` → `b.co.uk`), from the Public Suffix List.
pub(super) fn site(host: &str) -> String {
    // An address is its own site. The list would read `192.168.1.1` with the
    // catch-all rule (suffix `1`, site `1.1`) and put it with `10.20.1.1`.
    // The extension reckons it the same way (`siteOf` in background.js).
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if bare.parse::<std::net::IpAddr>().is_ok() || !host.contains('.') {
        return host.to_string();
    }
    psl::domain_str(host).unwrap_or(host).to_string()
}
/// Loopback services are identified by scheme, host and effective port.
/// For other hosts this returns `Some(true)` for the same host or `Some(false)` for the same site.
pub(super) fn fits(saved: &str, page: &PageAddress) -> Option<bool> {
    if let Some(origin) = &page.loopback_origin {
        let address = if saved.contains("://") { saved.to_string() } else { format!("https://{saved}") };
        let parsed = reqwest::Url::parse(&address).ok()?;
        return (matches!(parsed.scheme(), "http" | "https") && parsed.origin().ascii_serialization() == *origin).then_some(true);
    }
    let saved = saved_host(saved)?;
    if loopback_host(&saved) {
        return None;
    }
    let page_bare = page.host.trim_start_matches("www.");
    if saved == page_bare {
        Some(true)
    } else if site(&saved) == site(page_bare) {
        Some(false)
    } else {
        None
    }
}
fn answer(app: &AppHandle, state: &PasswordsState, request: Request) -> Value {
    if let Request::Open = request {
        let locked = state.with_quiet(|vault| Ok(vault.status())).is_ok_and(|status| status == Status::Locked);
        if locked {
            ask_to_unlock(app);
        } else {
            open_vault(app);
        }
        return json!({ "ok": true });
    }
    let opened = state.with_quiet(|vault| Ok((vault.prefs(), vault.status())));
    let app_version = app.package_info().version.to_string();
    // How MYLE looks, and which version of the extension its folder has: the extension's own pages follow the one, a copy loaded from there the other.
    let (theme, extension) = (crate::game_saves::notice::theme(), super::folder_extension_version(app));
    if let Request::Status = request {
        // `appVersion` tells the extension how old this MYLE is. A vault file that can't be read is said so, never taken for "no vault yet".
        return match opened {
            Ok((prefs, status)) => json!({
                "ok": true, "enabled": prefs.browser_filling, "state": status, "appVersion": app_version, "protocol": BRIDGE_PROTOCOL,
                "theme": theme, "extension": extension, "generator": prefs.generator, "clipboardSeconds": prefs.clipboard_seconds,
            }),
            Err(_) => json!({ "ok": false, "error": "vaultError", "appVersion": app_version }),
        };
    }
    let Ok((prefs, status)) = opened else {
        return json!({ "ok": false, "error": "vaultError" });
    };
    let enabled = prefs.browser_filling;
    if !enabled {
        return json!({ "ok": false, "error": "disabled" });
    }
    let within_limit = match request {
        Request::Logins { .. }
        | Request::TotpKnown { .. }
        | Request::TotpFromPixels { .. }
        | Request::PasskeySites
        | Request::NeverList
        | Request::SiteCounts
        | Request::FormItems { .. }
        | Request::CardKnown { .. }
        | Request::Elsewhere { .. } => allow(&LOOKUPS, LOOKUPS_PER_MINUTE),
        // Asked as the user types in the popup.
        Request::Search { .. } | Request::Item { .. } => allow(&SEARCHES, SEARCHES_PER_MINUTE),
        Request::Generate { .. } => allow(&MADE, MADE_PER_MINUTE),
        _ => allow(&SENSITIVE, SENSITIVE_PER_MINUTE),
    };
    if !within_limit {
        return json!({ "ok": false, "error": "busy" });
    }
    if let Request::TotpFromPixels { width, height, pixels } = &request {
        return match qr_in_pixels(*width, *height, pixels) {
            Some(link) => json!({ "ok": true, "link": link }),
            None => json!({ "ok": false, "error": "noQr" }),
        };
    }
    if let Request::TotpFromImage { image } = &request {
        // Decoded here and given back for the popup to show; kept only when the user then picks the login for it.
        return match qr_in_screenshot(image) {
            Ok(link) => {
                let info = super::totp::Totp::parse(&link).map(|key| key.info()).ok();
                json!({ "ok": true, "link": link, "info": info })
            }
            Err(error) => json!({ "ok": false, "error": "noQr", "detail": error }),
        };
    }
    if let Request::Generate { options, keep } = request {
        // Asked at the user's click on a sign-up form: keep the vault open until the form is sent and the new login can be saved.
        let _ = state.with_quiet(|vault| {
            vault.touch();
            Ok(())
        });
        if let Some(options) = options.clone().filter(|_| keep) {
            let _ = state.with_quiet(|vault| vault.set_prefs(super::vault::Prefs { generator: Some(options), ..vault.prefs() }));
        }
        let options = options
            .or(prefs.generator)
            .unwrap_or_else(|| super::generator::Options { avoid_ambiguous: true, ..Default::default() });
        return match super::generator::generate(&options) {
            Ok(password) => {
                let strength = super::strength::strength(&password);
                json!({ "ok": true, "password": password.as_str(), "strength": strength })
            }
            Err(error) => json!({ "ok": false, "error": error }),
        };
    }
    if let Request::CopyMade { text } = request {
        let text = Zeroizing::new(text);
        return match super::clipboard::copy_secret(&text, state.clipboard_time()) {
            Ok(()) => json!({ "ok": true }),
            Err(error) => json!({ "ok": false, "error": error }),
        };
    }
    if status != Status::Unlocked {
        return json!({ "ok": false, "error": if status == Status::New { "noVault" } else { "locked" } });
    }
    if let Request::OpenItem { id } = &request {
        open_vault(app);
        let _ = app.emit(SHOW_EVENT, id);
        return json!({ "ok": true });
    }
    let copying = match &request {
        Request::Copy { id, url, field, .. } => Some((id, Some(url), field)),
        Request::CopyItem { id, field, .. } => Some((id, None, field)),
        _ => None,
    };
    if let Some((id, url, field)) = copying {
        // Read under the vault's lock; copied after it, so the clipboard's retries never hold the vault.
        let text = state.with_quiet(|vault| match url {
            Some(url) => copy_text(vault, id, url, field),
            None => browser_vault::copied(vault, id, field),
        });
        return match text.and_then(|text| super::clipboard::copy_secret(&text, state.clipboard_time())) {
            Ok(()) => json!({ "ok": true }),
            Err(error) => json!({ "ok": false, "error": error }),
        };
    }
    let changes = matches!(
        request,
        Request::Save { .. } | Request::SaveTotp { .. } | Request::Never { .. } | Request::NeverRemove { .. } | Request::SaveItem { .. } | Request::SaveCard { .. } | Request::Trust { .. }
    );
    let result = state.with_quiet(|vault| from_vault(vault, &request));
    if changes && result.is_ok() {
        let _ = app.emit(super::CHANGED_EVENT, ());
    }
    match result {
        Ok(mut answer) => {
            // A page asks for its logins far more often than for the state of MYLE.
            if let (Request::Logins { .. }, Some(fields)) = (&request, answer.as_object_mut()) {
                fields.insert("theme".into(), json!(theme));
                fields.insert("extension".into(), json!(extension));
            }
            answer
        }
        Err(error) => json!({ "ok": false, "error": error }),
    }
}
/// Gives entries on their way to the popup their websites' icons (`site` →
/// `icon`), as the logins of a page have: only those the app has already, and
/// no more than an answer has room for.
pub(super) fn icons_for(vault: &super::vault::Vault, items: &mut [Value]) {
    if !vault.prefs().website_icons {
        return;
    }
    let Some(cache) = vault.loaded_icons() else { return };
    let mut budget = ICONS_PER_ANSWER;
    for item in items {
        let icon = item["site"]
            .as_str()
            .and_then(super::icons::icon_host)
            .and_then(|host| cache.icons.get(&host))
            .and_then(|cached| cached.data.as_ref())
            .filter(|data| data.len() <= MAX_ICON.min(budget));
        if let Some(icon) = icon {
            budget -= icon.len();
            item["icon"] = json!(icon);
        }
    }
}
/// What an open vault answers.
fn from_vault(vault: &mut super::vault::Vault, request: &Request) -> Result<Value, String> {
    match request {
        Request::Logins { url } => {
            let page = page_address(url).ok_or("insecure")?;
            let mut logins = logins_of(vault, &page)?;
            // A page none of them is for may be made to look like one that has some.
            let like = if logins.is_empty() { browser_vault::look_alike(vault, &page)? } else { None };
            // Only what the app already has: the browser never makes it fetch.
            if vault.prefs().website_icons && let Some(cache) = vault.loaded_icons() {
                let mut budget = ICONS_PER_ANSWER;
                for login in &mut logins {
                    let icon = super::icons::icon_host(&login.site)
                        .and_then(|host| cache.icons.get(&host))
                        .and_then(|cached| cached.data.as_ref())
                        .filter(|data| data.len() <= MAX_ICON.min(budget));
                    if let Some(icon) = icon {
                        budget -= icon.len();
                        login.icon = Some(icon.clone());
                    }
                }
            }
            // Whether a sign-up form can be offered a new address.
            let aliases = vault.alias_info()?.is_some();
            Ok(json!({ "ok": true, "logins": logins, "like": like, "aliases": aliases }))
        }
        Request::Search { query } => browser_vault::search(vault, query),
        Request::Item { id } => browser_vault::item(vault, id),
        Request::SaveItem { id, title, username, password, urls } => browser_vault::save(vault, id.as_deref(), title, username, password.as_deref(), urls),
        Request::SiteCounts => browser_vault::site_counts(vault),
        Request::FormItems { url, kind } => browser_vault::form_items(vault, url, kind),
        Request::FormFill { url, id, wants, .. } => browser_vault::form_fill(vault, url, id, wants),
        Request::CardKnown { number } => browser_vault::card_known(vault, number),
        Request::SaveCard { title, holder, number, expiry, code } => browser_vault::save_card(vault, title, [holder, number, expiry, code]),
        Request::Elsewhere { url, password } => browser_vault::elsewhere(vault, url, password),
        Request::Trust { url } => browser_vault::trust(vault, url),
        Request::Username => Ok(json!({ "ok": true, "username": myle_vault::generator::username() })),
        Request::PasskeySites => {
            let mut sites: Vec<String> = vault
                .logins()?
                .flat_map(|(_, entry)| entry.passkeys.iter().map(|key| key.rp_id.trim().trim_end_matches('.').to_lowercase()))
                .filter(|site| !site.is_empty())
                .collect();
            sites.sort();
            sites.dedup();
            Ok(json!({ "ok": true, "sites": sites }))
        }
        Request::Fill { id, url, .. } => {
            let page = page_address(url).ok_or("insecure")?;
            let entry = login_for(vault, id, &page)?;
            let password = vault.password(id)?;
            vault.note(What::Filled, id, "password", &page.host);
            vault.touch();
            Ok(json!({ "ok": true, "username": entry.username, "password": password.as_str() }))
        }
        Request::TotpKnown { url, secret } => {
            let page = page_address(url).ok_or("insecure")?;
            let Ok(key) = super::totp::Totp::parse(secret) else {
                return Ok(json!({ "ok": true, "known": false }));
            };
            let known = vault.logins()?.any(|(_, entry)| {
                !entry.totp.is_empty()
                    && entry.urls.iter().any(|u| fits(u, &page).is_some())
                    && super::totp::Totp::parse(&entry.totp).is_ok_and(|saved| saved.same_key(&key))
            });
            Ok(json!({ "ok": true, "known": known }))
        }
        Request::SaveTotp { url, id, secret } => {
            let page = page_address(url).ok_or("insecure")?;
            let key = super::totp::Totp::parse(secret).map_err(|_| "badKey".to_string())?;
            let saved = match id {
                Some(id) => {
                    let entry = login_for(vault, id, &page)?;
                    // One that has a key already is changed only from its own host, as with a password.
                    if entry.has_totp && !entry.urls.iter().any(|u| fits(u, &page) == Some(true)) {
                        return Err("wrongSite".to_string());
                    }
                    vault.set_totp(id, &key)?;
                    json!({ "ok": true, "id": id, "replaced": entry.has_totp })
                }
                None => {
                    let title = page.host.trim_start_matches("www.");
                    let id = vault.add_totp_login(title, &page.login_url(), &key)?;
                    json!({ "ok": true, "id": id, "replaced": false })
                }
            };
            vault.touch();
            Ok(saved)
        }
        Request::Totp { id, url, .. } => {
            let page = page_address(url).ok_or("insecure")?;
            login_for(vault, id, &page)?;
            let code = vault.totp(id).map_err(no_totp)?.now();
            vault.note(What::Filled, id, "totp", &page.host);
            vault.touch();
            Ok(json!({ "ok": true, "code": code.code, "remaining": code.remaining, "period": code.period }))
        }
        Request::Known { url, username, password } => {
            let page = page_address(url).ok_or("insecure")?;
            let same = same_login(vault, &page, username)?;
            let mut known = false;
            for id in &same.same_site {
                if vault.password_is(id, password)? {
                    known = true;
                    break;
                }
            }
            if known {
                return Ok(json!({ "ok": true, "known": true, "update": false }));
            }
            // For the card that offers to save it: whether this website is never asked about, its logins, and the one it most likely goes into.
            let never = vault.never_sites()?.contains(&never_name(&page));
            let mut logins = if never { Vec::new() } else { logins_of(vault, &page)? };
            logins.retain(|login| vault.may_change(&login.id).is_ok());
            Ok(json!({ "ok": true, "known": false, "never": never, "update": same.exact.is_some(), "into": same.exact, "logins": logins }))
        }
        Request::Never { url } => {
            let page = page_address(url).ok_or("insecure")?;
            vault.set_never(&never_name(&page), true)?;
            Ok(json!({ "ok": true }))
        }
        Request::NeverList => Ok(json!({ "ok": true, "sites": vault.never_sites()? })),
        Request::NeverRemove { site } => {
            vault.set_never(site, false)?;
            Ok(json!({ "ok": true }))
        }
        Request::Save { url, username, password, id, title, fresh } => {
            let page = page_address(url).ok_or("insecure")?;
            if password.is_empty() {
                return Err("empty".into());
            }
            let existing = match id {
                // The one the user chose on the card: any login of this website.
                Some(id) => {
                    login_for(vault, id, &page)?;
                    Some(id.clone())
                }
                None if *fresh => None,
                None => same_login(vault, &page, username)?.exact,
            };
            let input = match &existing {
                Some(id) => {
                    let e = vault.summary(id)?.ok_or("notFound")?;
                    EntryInput {
                        id: Some(id.clone()),
                        title: e.title,
                        // A login made without one (from a 2FA QR code, say) gets it now.
                        username: if e.username.is_empty() { username.clone() } else { e.username },
                        password: Some(password.clone()),
                        urls: e.urls,
                        apps: e.apps,
                        notes: e.notes,
                        favorite: e.favorite,
                        folder: e.folder,
                        kind: String::new(),
                        guarded: None,
                        vault: None,
                        left_out: None,
                        totp: None,
                        fields: None,
                        tags: None,
                    }
                }
                None => EntryInput {
                    id: None,
                    title: match title.trim() {
                        "" => page.host.trim_start_matches("www.").to_string(),
                        title => title.to_string(),
                    },
                    username: username.clone(),
                    password: Some(password.clone()),
                    urls: vec![page.login_url()],
                    apps: Vec::new(),
                    notes: None,
                    favorite: false,
                    folder: String::new(),
                    guarded: None,
                    vault: None,
                    left_out: None,
                    kind: String::new(),
                    totp: None,
                    fields: None,
                    tags: None,
                },
            };
            vault.save(&input)?;
            vault.touch();
            Ok(json!({ "ok": true, "updated": existing.is_some() }))
        }
        Request::Status
        | Request::Open
        | Request::Copy { .. }
        | Request::CopyItem { .. }
        | Request::Alias { .. }
        | Request::OpenItem { .. }
        | Request::CopyMade { .. }
        | Request::Generate { .. }
        | Request::TotpFromImage { .. }
        | Request::TotpFromPixels { .. } => unreachable!("answered above"),
        Request::PasskeyList { .. } | Request::PasskeyCreate { .. } | Request::PasskeyGet { .. } | Request::PasskeyCancel { .. } => {
            unreachable!("answered by passkey_reply")
        }
    }
}
/// Login `id`, only for the website it was saved for, whatever the page asks;
/// never a card or a note.
fn login_for(vault: &mut super::vault::Vault, id: &str, page: &PageAddress) -> Result<super::vault::Summary, String> {
    let entry = vault.summary(id)?.filter(|entry| entry.kind == super::kinds::LOGIN).ok_or("notFound")?;
    if !entry.urls.iter().any(|u| fits(u, page).is_some()) {
        return Err("wrongSite".to_string());
    }
    Ok(entry)
}
/// The logins saved for the page's website, those of its own host first, then
/// by name.
fn logins_of(vault: &mut super::vault::Vault, page: &PageAddress) -> Result<Vec<Login>, String> {
    let mut logins: Vec<Login> = vault
        .logins()?
        .filter_map(|(id, entry)| {
            let (exact, saved) = entry
                .urls
                .iter()
                .filter_map(|u| fits(u, page).map(|exact| (exact, u)))
                .max_by_key(|(exact, _)| *exact)?;
            Some(Login {
                site: saved_host(saved).unwrap_or_default(),
                id: id.to_string(),
                title: entry.title.clone(),
                username: entry.username.clone(),
                exact,
                icon: None,
                totp: !entry.totp.is_empty(),
                has_password: !entry.password.is_empty(),
                guarded: entry.guarded,
            })
        })
        .collect();
    logins.sort_by(|a, b| {
        b.exact
            .cmp(&a.exact)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            .then_with(|| a.username.to_lowercase().cmp(&b.username.to_lowercase()))
    });
    Ok(logins)
}
/// What the page's website is called in the list of those never asked about:
/// all of one owner's hosts together, or an origin on this PC.
fn never_name(page: &PageAddress) -> String {
    page.loopback_origin.clone().unwrap_or_else(|| site(page.host.trim_start_matches("www.")))
}
/// What `Request::Copy` puts on the clipboard: only for a login saved for
/// the page's site, by the same rule as filling it.
fn copy_text(vault: &mut super::vault::Vault, id: &str, url: &str, field: &str) -> Result<Zeroizing<String>, String> {
    let page = page_address(url).ok_or("insecure")?;
    let entry = login_for(vault, id, &page)?;
    let text = match field {
        "username" if !entry.username.is_empty() => Zeroizing::new(entry.username),
        "password" if entry.has_password => vault.password(id)?,
        "totp" if entry.has_totp => Zeroizing::new(vault.totp(id).map_err(no_totp)?.now().code),
        "username" | "password" | "totp" => return Err("empty".to_string()),
        _ => return Err("badRequest".to_string()),
    };
    if field != "username" {
        vault.note(What::Copied, id, field, &page.host);
    }
    vault.touch();
    Ok(text)
}
/// Why a login gave no 2FA code: it asks the user first, or it has none.
pub(super) fn no_totp(error: String) -> String {
    if error == super::vault::CONFIRM_FIRST { error } else { "noTotp".into() }
}
const PASSKEY_VERIFY_WAIT: Duration = Duration::from_secs(120);
const OPERATION_KEEP: Duration = Duration::from_secs(300);
const OPERATIONS_MAX: usize = 128;
#[derive(Clone, PartialEq, Eq)]
struct OperationKey {
    browser: String,
    copy: String,
    origin: String,
    id: String,
}
impl OperationKey {
    fn new(browser: &str, copy: &str, url: &str, id: &str) -> Result<Self, String> {
        if id.is_empty() || id.len() > 80 || page_host(url).is_none() {
            return Err("badRequest".into());
        }
        let origin = passkeys::origin_of(url).ok_or("insecure")?;
        Ok(Self { browser: browser.into(), copy: copy.into(), origin, id: id.into() })
    }
}
struct PasskeyOperation {
    until: Instant,
    keep_until: Instant,
    cancelled: Mutex<bool>,
    changed: tokio::sync::Notify,
}
impl PasskeyOperation {
    fn new(now: Instant) -> Self {
        Self {
            until: now + PASSKEY_VERIFY_WAIT,
            keep_until: now + OPERATION_KEEP,
            cancelled: Mutex::new(false),
            changed: tokio::sync::Notify::new(),
        }
    }
    fn cancel(&self) {
        *self.cancelled.lock().unwrap_or_else(|p| p.into_inner()) = true;
        self.changed.notify_waiters();
    }
    // Cancellation and the final vault commit share this lock. Verification never holds it: once cancellation is accepted there can be no save.
    fn commit<T>(&self, run: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        let cancelled = self.cancelled.lock().unwrap_or_else(|p| p.into_inner());
        if *cancelled || Instant::now() >= self.until {
            return Err("cancelled".into());
        }
        run()
    }
    async fn verify<T>(&self, verification: impl std::future::Future<Output = Result<T, String>>) -> Result<T, String> {
        let changed = self.changed.notified();
        tokio::pin!(changed);
        changed.as_mut().enable();
        self.commit(|| Ok(()))?;
        tokio::select! {
            biased;
            _ = &mut changed => Err("cancelled".into()),
            answer = tokio::time::timeout_at(self.until.into(), verification) => {
                answer.map_err(|_| "cancelled".to_string())?
            }
        }
    }
}
struct OperationRegistry(Vec<(OperationKey, Arc<PasskeyOperation>)>);
impl OperationRegistry {
    fn prune(&mut self, now: Instant) {
        self.0.retain(|(_, operation)| now < operation.keep_until);
    }
    fn start(&mut self, key: OperationKey, now: Instant) -> Result<OperationGuard, String> {
        self.prune(now);
        // A pre-arrived cancellation is a tombstone; reusing a consumed ID must never restart the same request after its page withdrew it.
        if self.0.iter().any(|(found, _)| found == &key) {
            return Err("cancelled".into());
        }
        if self.0.len() >= OPERATIONS_MAX {
            return Err("busy".into());
        }
        let operation = Arc::new(PasskeyOperation::new(now));
        self.0.push((key, operation.clone()));
        Ok(OperationGuard(operation))
    }
    fn cancel(&mut self, key: OperationKey, now: Instant) -> Result<(), String> {
        self.prune(now);
        if let Some((_, operation)) = self.0.iter().find(|(found, _)| found == &key) {
            operation.cancel();
        } else {
            if self.0.len() >= OPERATIONS_MAX {
                return Err("busy".into());
            }
            let operation = Arc::new(PasskeyOperation::new(now));
            operation.cancel();
            self.0.push((key, operation));
        }
        Ok(())
    }
}
static OPERATIONS: Mutex<OperationRegistry> = Mutex::new(OperationRegistry(Vec::new()));
struct OperationGuard(Arc<PasskeyOperation>);
impl std::ops::Deref for OperationGuard {
    type Target = PasskeyOperation;
    fn deref(&self) -> &Self::Target { &self.0 }
}
impl Drop for OperationGuard {
    fn drop(&mut self) { self.0.cancel(); }
}
fn start_operation(browser: &str, copy: &str, url: &str, id: Option<String>) -> Result<OperationGuard, String> {
    // Older extensions have no operation ID; their verification still expires.
    let id = id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let key = OperationKey::new(browser, copy, url, &id)?;
    OPERATIONS.lock().unwrap_or_else(|p| p.into_inner()).start(key, Instant::now())
}
/// Passkeys. Using one may ask the user to confirm with Windows Hello, so
/// the vault is not held while that prompt shows.
async fn passkey_reply(app: &AppHandle, state: &PasswordsState, browser: &str, copy: &str, request: Request) -> Result<Value, String> {
    if let Request::PasskeyCancel { url, operation_id } = &request {
        let key = OperationKey::new(browser, copy, url, operation_id)?;
        OPERATIONS.lock().unwrap_or_else(|p| p.into_inner()).cancel(key, Instant::now())?;
        return Ok(json!({ "ok": true }));
    }
    let (enabled, status) = state.with_quiet(|vault| Ok((vault.prefs().browser_filling, vault.status())))?;
    if !enabled {
        return Err("disabled".into());
    }
    let within_limit = match request {
        Request::PasskeyList { .. } => allow(&LOOKUPS, LOOKUPS_PER_MINUTE),
        _ => allow(&SENSITIVE, SENSITIVE_PER_MINUTE),
    };
    if !within_limit {
        return Err("busy".into());
    }
    if status != Status::Unlocked {
        let wakes = !matches!(request, Request::PasskeyList { wake: false, .. });
        if status != Status::New && wakes {
            // A sign-in waits on MYLE: it comes forward and asks to be unlocked (Windows Hello when it is on).
            ask_to_unlock(app);
        }
        return Err(if status == Status::New { "noVault" } else { "locked" }.into());
    }
    match request {
        Request::PasskeyList { url, rp_id, allow, .. } => {
            let host = page_host(&url).ok_or("insecure")?;
            let rp_id = passkeys::rp_id_for(&host, rp_id.as_deref())?;
            if allow.len() > 64 {
                return Err("badRequest".into());
            }
            let found = state.with_quiet(|vault| vault.passkey_infos_for(&rp_id, &allow))?;
            // Passkeys of this site the page did not ask for (its list names others): MYLE says so instead of quietly stepping aside. Their ids (not secret: sites list them) help the debug log.
            let unlisted: Vec<String> = if allow.is_empty() {
                Vec::new()
            } else {
                state
                    .with_quiet(|vault| vault.passkey_infos_for(&rp_id, &[]))?
                    .into_iter()
                    .map(|(_, _, key)| key.credential_id)
                    .filter(|id| !found.iter().any(|(_, _, key)| key.credential_id == *id))
                    .take(8)
                    .collect()
            };
            let list: Vec<Value> = found
                .iter()
                .map(|(_, title, key)| {
                    json!({
                        "credentialId": key.credential_id,
                        "userName": key.user_name,
                        "userDisplayName": key.user_display_name,
                        "title": title,
                    })
                })
                .collect();
            Ok(json!({ "ok": true, "rpId": rp_id, "passkeys": list, "unlisted": unlisted.len(), "unlistedIds": unlisted }))
        }
        Request::PasskeyCreate {
            operation_id,
            url,
            rp_id,
            rp_name,
            user_id,
            user_name,
            user_display_name,
            challenge,
            algorithms,
            exclude,
            user_verification,
        } => {
            let page = page_address(&url).ok_or("insecure")?;
            let origin = passkeys::origin_of(&url).ok_or("insecure")?;
            let rp_id = passkeys::rp_id_for(&page.host, rp_id.as_deref())?;
            if !algorithms.is_empty() && !algorithms.contains(&passkeys::ES256) {
                return Err("notSupported".into());
            }
            if exclude.len() > 64 {
                return Err("badRequest".into());
            }
            // The vault already holds a passkey the site lists as taken.
            if !exclude.is_empty() && !state.with_quiet(|vault| vault.passkey_infos_for(&rp_id, &exclude))?.is_empty() {
                return Err("excluded".into());
            }
            let operation = start_operation(browser, copy, &url, operation_id)?;
            let verified = operation.verify(verify_user(app, &user_verification, &rp_id)).await?;
            let user = passkeys::User { handle: user_id, name: user_name, display_name: user_display_name };
            let (passkey, credential) =
                passkeys::create(&rp_id, &rp_name, &user, &challenge, &origin, verified, super::vault::now())?;
            let title = if rp_name.trim().is_empty() { rp_id.clone() } else { rp_name.trim().to_string() };
            operation.commit(|| state.with_quiet(|vault| {
                // The login of that account on this site, if there is one.
                let same = same_login(vault, &page, &passkey.user_name)?;
                let target = same.exact.or_else(|| same.same_site.first().cloned());
                let address = page.loopback_origin.unwrap_or_else(|| format!("https://{rp_id}"));
                vault.add_passkey(target.as_deref(), passkey, &title, &address)?;
                vault.touch();
                Ok(())
            }))?;
            let _ = app.emit(super::CHANGED_EVENT, ());
            Ok(json!({ "ok": true, "credential": credential }))
        }
        Request::PasskeyGet { url, rp_id, challenge, credential_id, user_verification, operation_id } => {
            let host = page_host(&url).ok_or("insecure")?;
            let origin = passkeys::origin_of(&url).ok_or("insecure")?;
            let rp_id = passkeys::rp_id_for(&host, rp_id.as_deref())?;
            // Only whether it exists here, and in which login: the key stays in the vault.
            let (login, guarded) = state.with_quiet(|vault| {
                let found = vault.passkey_infos_for(&rp_id, std::slice::from_ref(&credential_id))?;
                let id = found.into_iter().next().map(|(id, _, _)| id).ok_or("notFound")?;
                let guarded = vault.needs_confirming(&id)?;
                Ok((id, guarded))
            })?;
            let operation = start_operation(browser, copy, &url, operation_id)?;
            // A guarded login has the user confirm it is them, whether the site cares or not.
            let wanted = if guarded { "required" } else { user_verification.as_str() };
            let verified = operation.verify(verify_user(app, wanted, &rp_id)).await?;
            // Signed inside the vault, after the user said yes: a vault that
            // locked during the prompt answers "locked" and signs nothing.
            let credential = operation.commit(|| {
                state.with_quiet(|vault| {
                    let credential = vault.passkey_sign_in(&rp_id, &credential_id, &challenge, &origin, verified)?;
                    vault.note(What::SignedIn, &login, "", &rp_id);
                    vault.touch();
                    Ok(credential)
                })
            })?;
            Ok(json!({ "ok": true, "credential": credential }))
        }
        _ => Err("badRequest".into()),
    }
}
/// Whether the user confirmed it is them, when the site asks for that
/// ("preferred" unless it says otherwise): Windows Hello. Without Windows
/// Hello, a site that insists gets the master password asked in MYLE.
async fn verify_user(app: &AppHandle, wanted: &str, site: &str) -> Result<bool, String> {
    if wanted == "discouraged" {
        return Ok(false);
    }
    let consent = super::hello::verify(format!("Use your passkey for {site}")).await;
    match consent {
        Consent::Verified => Ok(true),
        Consent::Refused => Err("notVerified".into()),
        Consent::Unavailable if wanted == "required" => {
            if super::ask_master(app, site, super::Confirming::Passkey).await { Ok(true) } else { Err("notVerified".into()) }
        }
        Consent::Unavailable => Ok(false),
    }
}
/// The otpauth:// link in a picture's grey levels, if it is a 2FA QR code.
fn qr_in_pixels(width: usize, height: usize, pixels: &str) -> Option<String> {
    use base64::Engine;
    if width == 0 || height == 0 || width > 2000 || height > 2000 {
        return None;
    }
    let pixels = base64::engine::general_purpose::STANDARD.decode(pixels).ok()?;
    if pixels.len() != width * height {
        return None;
    }
    super::qr::otpauth_in(&super::qr::Grey { width, height, pixels }).ok()
}
/// The otpauth:// link in a tab's screenshot (base64, or a data: URL).
fn qr_in_screenshot(image: &str) -> Result<String, String> {
    use base64::Engine;
    let data = image.split_once("base64,").map_or(image, |(_, data)| data);
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.trim())
        .map_err(|_| "That is not a picture.".to_string())?;
    super::qr::otpauth_in(&super::qr::grey_from_bytes(&bytes)?)
}
/// The logins saved with one user name for a page.
#[derive(Debug, Default, PartialEq)]
struct SameLogin {
    /// The one saved for this host, or for this origin on loopback. Only this login can be changed by the page.
    exact: Option<String>,
    /// Every one on the same site (subdomains too); a typed password that
    /// any of them holds is already known.
    same_site: Vec<String>,
}
fn same_login(vault: &mut super::vault::Vault, page: &PageAddress, username: &str) -> Result<SameLogin, String> {
    let logins = vault.logins()?.map(|(id, e)| (id, e.username.as_str(), e.urls.as_slice()));
    let mut found = same_login_in(logins, page, username);
    // One the user may only look at, in a shared vault, is not the one a new password goes into.
    found.exact.take_if(|id| vault.may_change(id).is_err());
    Ok(found)
}
fn same_login_in<'a>(
    entries: impl IntoIterator<Item = (&'a str, &'a str, &'a [String])>,
    page: &PageAddress,
    username: &str,
) -> SameLogin {
    let wanted = username.trim();
    let mut found = SameLogin::default();
    let mut on_host = Vec::new();
    for (id, name, urls) in entries {
        // A password-change form often has no user name field: then any login of the site may be the one.
        if !wanted.is_empty() && !name.eq_ignore_ascii_case(wanted) {
            continue;
        }
        if let Some(exact) = urls.iter().filter_map(|u| fits(u, page)).max() {
            if exact {
                on_host.push(id.to_string());
            }
            found.same_site.push(id.to_string());
        }
    }
    // Without a user name, only a host with a single login says which one.
    if !wanted.is_empty() || on_host.len() == 1 {
        found.exact = on_host.into_iter().next();
    }
    found
}
/// Brings the app forward on the Password Manager page.
/// What the Password Manager hears when a website waits for the vault: it
/// asks to be unlocked at once.
pub const UNLOCK_EVENT: &str = "myle-unlock-wanted";
/// The popup wants an entry shown in MYLE: its id.
const SHOW_EVENT: &str = "passwords-show-entry";
/// Brings MYLE to its vault and asks for it to be unlocked: at most every
/// few seconds, however many requests a sign-in makes.
pub fn ask_to_unlock(app: &AppHandle) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|at| at.elapsed() < Duration::from_secs(4)) {
            return;
        }
        *last = Some(Instant::now());
    }
    open_vault(app);
    let _ = app.emit(UNLOCK_EVENT, ());
}
pub fn open_vault(app: &AppHandle) {
    // Still starting: the splash hands over to the vault by itself.
    if crate::opening::is_open() {
        crate::tray::show_window(app);
    }
    crate::boot::navigate(app, "password-manager");
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_what_brings_myle_forward_may_take_the_front() {
        let envelope = |request: Value| json!({ "browser": "Edge", "copy": "store", "version": "10.2.0", "request": request });
        assert!(may_come_forward(&envelope(json!({ "type": "open" }))));
        assert!(may_come_forward(&envelope(json!({ "type": "passkeyGet", "url": "https://a.example/" }))));
        assert!(may_come_forward(&envelope(json!({ "type": "passkeyCreate", "url": "https://a.example/" }))));
        assert!(may_come_forward(&envelope(json!({ "type": "passkeyList", "url": "https://a.example/", "wake": true }))));
        assert!(!may_come_forward(&envelope(json!({ "type": "passkeyList", "url": "https://a.example/" }))));
        assert!(!may_come_forward(&envelope(json!({ "type": "logins", "url": "https://a.example/" }))));
        assert!(!may_come_forward(&json!({ "type": "open" })), "only a request the host wrapped");
    }
    #[test]
    fn what_the_extension_sends_is_understood() {
        for request in [
            json!({ "type": "search", "query": "" }),
            json!({ "type": "item", "id": "a" }),
            json!({ "type": "copyItem", "id": "a", "field": "card.number", "patient": true }),
            json!({ "type": "saveItem", "id": null, "title": "T", "username": "u", "password": null, "urls": [] }),
            json!({ "type": "openItem", "id": "a" }),
            json!({ "type": "siteCounts" }),
            json!({ "type": "formItems", "url": "https://a.example/", "kind": "card" }),
            json!({ "type": "formFill", "url": "https://a.example/", "id": "a", "wants": ["card.number"] }),
            json!({ "type": "cardKnown", "number": "4111111111111111" }),
            json!({ "type": "saveCard", "title": "", "holder": "", "number": "4111111111111111", "expiry": "", "code": "" }),
            json!({ "type": "elsewhere", "url": "https://a.example/", "password": "p" }),
            json!({ "type": "trust", "url": "https://a.example/" }),
            json!({ "type": "username" }),
            json!({ "type": "alias", "url": "https://a.example/" }),
        ] {
            let kind = request["type"].as_str().unwrap().to_string();
            assert!(KNOWN_TYPES.contains(&kind.as_str()), "{kind}");
            let read: Request = serde_json::from_value(request.clone()).unwrap_or_else(|e| panic!("{kind}: {e}"));
            assert_eq!(read.patient(), request["patient"] == true, "{kind}");
            assert_eq!(read.for_a_secret().is_some(), matches!(kind.as_str(), "copyItem" | "formFill"), "{kind}");
        }
        let envelope = |patient: bool| json!({ "browser": "Edge", "request": { "type": "fill", "id": "a", "url": "https://a.example/", "patient": patient } });
        assert!(reply_wait(&envelope(true)) > reply_wait(&envelope(false)), "the user is given the time to confirm");
    }
    #[test]
    fn a_login_says_whether_it_has_a_password() {
        let login = Login {
            id: "a".into(),
            title: "Example".into(),
            username: "ana".into(),
            exact: true,
            site: "example.com".into(),
            icon: None,
            totp: true,
            has_password: false,
            guarded: false,
        };
        let json = serde_json::to_value(&login).unwrap();
        assert_eq!(json["hasPassword"], false);
        assert_eq!(json["totp"], true);
        assert!(json.get("icon").is_none());
    }
    #[test]
    fn passkey_cancel_request_is_supported() {
        let request: Request = serde_json::from_value(json!({
            "type": "passkeyCancel", "url": "https://example.com/", "operationId": "operation"
        })).expect("native passkey cancellation must be accepted");
        assert!(request.is_passkey());
    }
    fn operation_key(id: &str) -> OperationKey {
        OperationKey::new("Edge", "folder", "https://example.com/", id).unwrap()
    }
    #[tokio::test]
    async fn passkey_cancellation_interrupts_verification_before_commit() {
        let mut registry = OperationRegistry(Vec::new());
        let key = operation_key("pending");
        let operation = registry.start(key.clone(), Instant::now()).unwrap();
        let (reply, answer) = tokio::sync::oneshot::channel::<bool>();
        let verification = operation.verify(async { Ok(answer.await.unwrap()) });
        tokio::pin!(verification);
        assert!(tokio::time::timeout(Duration::from_millis(10), &mut verification).await.is_err());
        registry.cancel(key, Instant::now()).unwrap();
        assert_eq!(verification.await.unwrap_err(), "cancelled");
        assert!(reply.send(true).is_err(), "the obsolete verification no longer has a waiting consumer");
        let mut committed = false;
        assert!(operation.commit(|| { committed = true; Ok(()) }).is_err());
        assert!(!committed);
    }
    #[tokio::test]
    async fn passkey_cancellation_after_verification_still_prevents_commit() {
        let mut registry = OperationRegistry(Vec::new());
        let key = operation_key("ready");
        let operation = registry.start(key.clone(), Instant::now()).unwrap();
        assert!(operation.verify(async { Ok(true) }).await.unwrap());
        registry.cancel(key, Instant::now()).unwrap();
        let mut committed = false;
        assert!(operation.commit(|| { committed = true; Ok(()) }).is_err());
        assert!(!committed);
    }
    #[tokio::test]
    async fn passkey_verification_expires_before_it_can_commit() {
        let operation = PasskeyOperation {
            until: Instant::now() + Duration::from_millis(10),
            ..PasskeyOperation::new(Instant::now())
        };
        assert_eq!(operation.verify(std::future::pending::<Result<bool, String>>()).await.unwrap_err(), "cancelled");
        let mut committed = false;
        assert!(operation.commit(|| { committed = true; Ok(()) }).is_err());
        assert!(!committed);
    }
    #[test]
    fn passkey_cancellation_tombstones_are_scoped_bounded_and_expire() {
        let mut registry = OperationRegistry(Vec::new());
        let now = Instant::now();
        let key = operation_key("first");
        registry.cancel(key.clone(), now).unwrap();
        assert!(registry.start(key.clone(), now).is_err(), "an abort can reach native before its create/get");
        for key in [
            OperationKey::new("Chrome", "folder", "https://example.com/", "first").unwrap(),
            OperationKey::new("Edge", "store", "https://example.com/", "first").unwrap(),
            OperationKey::new("Edge", "folder", "https://other.com/", "first").unwrap(),
            operation_key("another-tab"),
        ] {
            let operation = registry.start(key, now).unwrap();
            assert!(operation.commit(|| Ok(())).is_ok(), "another browser, copy, origin or operation is unaffected");
        }
        while registry.0.len() < OPERATIONS_MAX {
            registry.cancel(operation_key(&format!("id-{}", registry.0.len())), now).unwrap();
        }
        assert!(registry.start(operation_key("full"), now).is_err());
        assert_eq!(registry.0.len(), OPERATIONS_MAX);
        assert!(registry.start(key, now + OPERATION_KEEP).is_ok());
        assert_eq!(registry.0.len(), 1);
    }
    #[test]
    fn only_https_pages_and_this_pc_are_filled() {
        assert_eq!(page_host("https://Accounts.Google.com/signin?x=1").as_deref(), Some("accounts.google.com"));
        assert_eq!(page_host("http://localhost:5173/login").as_deref(), Some("localhost"));
        assert_eq!(page_host("http://example.com/login"), None);
        assert_eq!(page_host("file:///C:/login.html"), None);
        assert_eq!(page_host("https://user@evil.com@bank.com/"), Some("bank.com".into()));
    }
    fn fit(saved: &str, url: &str) -> Option<bool> {
        fits(saved, &page_address(url).unwrap())
    }
    #[test]
    fn a_login_fits_its_own_site_and_never_a_look_alike() {
        assert_eq!(fit("https://github.com/login", "https://github.com"), Some(true));
        assert_eq!(fit("github.com", "https://www.github.com"), Some(true));
        assert_eq!(fit("https://accounts.google.com", "https://mail.google.com"), Some(false));
        assert_eq!(fit("https://google.com", "https://google.com.evil.io"), None);
        assert_eq!(fit("https://bank.co.uk", "https://evil.co.uk"), None);
        assert_eq!(fit("https://mybank.co.uk", "https://login.mybank.co.uk"), Some(false));
    }
    #[test]
    fn an_ip_address_is_its_own_site() {
        assert_eq!(site("192.168.1.1"), "192.168.1.1");
        assert_ne!(site("192.168.1.1"), site("10.20.1.1"));
        assert_eq!(fit("https://192.168.1.1", "https://203.0.1.1"), None);
        assert_eq!(fit("https://192.168.1.1/admin", "https://192.168.1.1"), Some(true));
        assert_eq!(fit("https://[2001:db8::1]", "https://[2001:db9::1]"), None);
    }
    #[test]
    fn loopback_logins_belong_to_their_exact_origin() {
        let page = page_address("http://LOCALHOST:8180/sign-in").unwrap();
        assert_eq!(fits("http://localhost:8180/account", &page), Some(true));
        assert_eq!(fits("http://localhost:8181/account", &page), None);
        assert_eq!(fits("https://localhost:8180/account", &page), None);
        assert_eq!(fits("http://127.0.0.1:8180/account", &page), None);
        assert_eq!(fit("https://www.localhost:8180", "https://localhost:8180"), None);
    }
    #[test]
    fn loopback_logins_use_effective_ports_and_keep_the_saved_scheme() {
        assert_eq!(fit("http://localhost:80/", "http://localhost/"), Some(true));
        assert_eq!(fit("localhost", "https://localhost:443/"), Some(true));
        assert_eq!(fit("localhost:8180", "https://localhost:8180/"), Some(true));
        assert_eq!(fit("localhost:8180", "http://localhost:8180/"), None);
        let page = page_address("http://LOCALHOST:8180/sign-in?test=1").unwrap();
        assert_eq!(page.login_url(), "http://localhost:8180");
        assert_eq!(passkeys::rp_id_for(&page.host, None).unwrap(), "localhost");
    }
    #[test]
    fn native_messages_round_trip() {
        let mut buffer = Vec::new();
        write_message(&mut buffer, &json!({ "type": "status" })).unwrap();
        let mut reader = &buffer[..];
        assert_eq!(read_message(&mut reader).unwrap().unwrap()["type"], "status");
        assert!(read_message(&mut reader).unwrap().is_none());
        let too_big = (MAX_MESSAGE + 1).to_le_bytes();
        assert!(read_message(&mut &too_big[..]).is_err());
    }
    #[test]
    fn a_vault_that_cannot_be_read_at_start_leaves_the_browsers_registered() {
        assert_eq!(registration_for(&Ok(true)), Registration::Register);
        assert_eq!(registration_for(&Ok(false)), Registration::Unregister);
        assert_eq!(registration_for(&Err("locked by a backup".into())), Registration::Keep);
    }
    #[test]
    fn only_a_missing_pipe_may_lead_to_starting_myle() {
        assert_eq!(open_error(&std::io::Error::from_raw_os_error(2)), AppError::Unavailable);
        // Running as administrator, or busy: running already, never started again.
        assert_eq!(open_error(&std::io::Error::from_raw_os_error(5)), AppError::Denied);
        assert_eq!(open_error(&std::io::Error::from_raw_os_error(231)), AppError::Busy);
    }
    #[test]
    fn a_passkey_waits_longer_for_its_answer_than_a_look_up() {
        let passkey = request_from("Edge", "store", &json!({ "type": "passkeyGet" }));
        let logins = request_from("Edge", "store", &json!({ "type": "logins", "url": "https://a.com" }));
        assert_eq!(reply_wait(&passkey), PASSKEY_REPLY_WAIT);
        assert_eq!(reply_wait(&logins), REPLY_WAIT);
        assert!(REPLY_WAIT < Duration::from_secs(30), "within the extension's own limit");
    }
    #[test]
    fn a_message_too_large_is_answered_and_the_next_one_still_read() {
        let mut input = Vec::new();
        input.extend_from_slice(&(MAX_MESSAGE + 1).to_le_bytes());
        input.extend(std::iter::repeat_n(b'x', (MAX_MESSAGE + 1) as usize));
        input.extend_from_slice(&3u32.to_le_bytes());
        input.extend_from_slice(b"{x}");
        write_message(&mut input, &json!({ "type": "status" })).unwrap();
        let mut output = Vec::new();
        relay(&mut &input[..], &mut output, |message| json!({ "ok": true, "type": message["type"] })).unwrap();
        let mut answers = &output[..];
        assert_eq!(read_message(&mut answers).unwrap().unwrap()["error"], "tooLarge");
        assert_eq!(read_message(&mut answers).unwrap().unwrap()["error"], "badRequest");
        assert_eq!(read_message(&mut answers).unwrap().unwrap()["type"], "status");
        assert!(read_message(&mut answers).unwrap().is_none());
    }
    #[tokio::test]
    async fn a_passkey_request_is_dropped_when_its_host_goes_away() {
        let (mut ours, theirs) = tokio::io::duplex(64);
        drop(theirs);
        let never = std::future::pending::<Value>();
        assert!(while_connected(&mut ours, never).await.is_none(), "the browser went: the request ends");
        let (mut ours, _theirs) = tokio::io::duplex(64);
        assert_eq!(while_connected(&mut ours, async { 7 }).await, Some(7));
    }
    #[tokio::test]
    async fn the_pipe_keeps_answering_after_its_next_instance_could_not_be_made() {
        let name = format!(r"\\.\pipe\myle-browser-supervision-test-{}", uuid::Uuid::new_v4());
        let failed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let served = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (pipe, fail, count) = (name.clone(), failed.clone(), served.clone());
        let server = tokio::spawn(accept_loop(
            move |first| {
                // The first next instance fails once.
                if !first && !fail.swap(true, std::sync::atomic::Ordering::SeqCst) {
                    return Err(std::io::Error::other("no more instances just now"));
                }
                pipe_instance(&pipe, first)
            },
            move |client| {
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                drop(client);
            },
        ));
        for expected in 1..=2 {
            let open = name.clone();
            // While the server makes its next instance again, a host finds no pipe for a moment (and asks again, as the extension does).
            tokio::task::spawn_blocking(move || {
                let until = Instant::now() + Duration::from_secs(5);
                loop {
                    match open_app_pipe(&open, Duration::from_secs(1)) {
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound && Instant::now() < until => {
                            std::thread::sleep(Duration::from_millis(20));
                        }
                        result => return result,
                    }
                }
            })
            .await
            .unwrap()
            .expect("the pipe is there for the next host too");
            for _ in 0..100 {
                if served.load(std::sync::atomic::Ordering::SeqCst) >= expected {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            assert_eq!(served.load(std::sync::atomic::Ordering::SeqCst), expected);
        }
        assert!(failed.load(std::sync::atomic::Ordering::SeqCst));
        server.abort();
    }
    #[tokio::test]
    async fn browser_listener_takes_over_after_the_previous_version_exits() {
        let name = format!(r"\\.\pipe\myle-browser-update-test-{}", uuid::Uuid::new_v4());
        let previous = ServerOptions::new().first_pipe_instance(true).reject_remote_clients(true).create(&name).unwrap();
        let mut make = |first| pipe_instance(&name, first);
        let listener = browser_listener(&mut make);
        tokio::pin!(listener);
        // Updates deliberately overlap the two app processes. The new one must wait without joining the previous version's pipe.
        assert!(tokio::time::timeout(Duration::from_millis(50), &mut listener).await.is_err());
        drop(previous);
        let server = tokio::time::timeout(Duration::from_secs(2), listener).await.unwrap();
        drop(server);
    }
    #[tokio::test]
    async fn a_busy_browser_pipe_is_retried_until_the_next_listener_is_ready() {
        let name = format!(r"\\.\pipe\myle-browser-busy-test-{}", uuid::Uuid::new_v4());
        let previous = ServerOptions::new().first_pipe_instance(true).reject_remote_clients(true).create(&name).unwrap();
        let probe = std::fs::OpenOptions::new().read(true).write(true).open(&name).unwrap();
        previous.connect().await.unwrap();
        let next_name = name.clone();
        let asking = tokio::task::spawn_blocking(move || open_app_pipe(&next_name, Duration::from_secs(1)));
        tokio::time::sleep(Duration::from_millis(50)).await;
        let next = ServerOptions::new().reject_remote_clients(true).create(&name).unwrap();
        assert!(asking.await.unwrap().is_ok(), "a connected probe or simultaneous request must not mean MYLE is not running");
        drop((probe, previous, next));
    }
    #[tokio::test]
    async fn waiting_for_a_busy_browser_pipe_has_a_deadline() {
        let name = format!(r"\\.\pipe\myle-browser-busy-deadline-{}", uuid::Uuid::new_v4());
        let server = ServerOptions::new().first_pipe_instance(true).reject_remote_clients(true).create(&name).unwrap();
        let occupied = std::fs::OpenOptions::new().read(true).write(true).open(&name).unwrap();
        server.connect().await.unwrap();
        let asking = tokio::task::spawn_blocking(move || {
            let started = Instant::now();
            let error = open_app_pipe(&name, Duration::from_millis(30)).unwrap_err();
            (started.elapsed(), error.raw_os_error())
        });
        let (elapsed, error) = asking.await.unwrap();
        assert_eq!(error, Some(ERROR_PIPE_BUSY as i32));
        assert!(elapsed >= Duration::from_millis(30), "busy instances should be given time to become available");
        assert!(elapsed < Duration::from_secs(1), "a busy pipe must not block the host indefinitely");
        drop((occupied, server));
    }
    #[test]
    fn a_missing_browser_pipe_is_reported_without_waiting() {
        let name = format!(r"\\.\pipe\myle-browser-missing-test-{}", uuid::Uuid::new_v4());
        let started = Instant::now();
        assert_eq!(open_app_pipe(&name, Duration::from_secs(2)).unwrap_err().kind(), std::io::ErrorKind::NotFound);
        assert!(started.elapsed() < Duration::from_secs(1));
    }
    #[tokio::test]
    async fn a_lost_browser_reply_is_not_classified_as_safe_to_resend() {
        let name = format!(r"\\.\pipe\myle-browser-lost-reply-{}", uuid::Uuid::new_v4());
        let server = ServerOptions::new().first_pipe_instance(true).reject_remote_clients(true).create(&name).unwrap();
        let asking = tokio::task::spawn_blocking(move || ask_app_on(&name, &json!({ "type": "passkeyCreate" })));
        server.connect().await.unwrap();
        let mut server = tokio::io::BufReader::new(server);
        let mut request = String::new();
        server.read_line(&mut request).await.unwrap();
        assert!(request.contains("passkeyCreate"));
        // The app could already have committed this request; an EOF before its acknowledgement must not make the host dispatch it again.
        drop(server);
        assert_eq!(asking.await.unwrap(), Err(AppError::Failed));
    }
    #[test]
    fn a_page_changes_only_the_login_saved_for_its_own_host() {
        let urls = |u: &str| vec![u.to_string()];
        let (main, shop, other) = (urls("https://example.com"), urls("https://shop.example.com"), urls("https://other.org"));
        let entries = [("main", "Alice", main.as_slice()), ("shop", "alice", shop.as_slice()), ("other", "alice", other.as_slice())];
        let find = |url, user| same_login_in(entries, &page_address(url).unwrap(), user);
        // On shop.example.com: its own login may change; example.com's only counts as known.
        let found = find("https://shop.example.com", " alice ");
        assert_eq!(found.exact.as_deref(), Some("shop"));
        assert_eq!(found.same_site, ["main", "shop"]);
        // A subdomain with no login of its own changes nothing.
        let found = find("https://evil.example.com", "alice");
        assert_eq!(found.exact, None);
        assert_eq!(found.same_site, ["main", "shop"]);
        assert_eq!(find("https://example.com", "bob"), SameLogin::default());
        // A password-change form without a user name: the host's only login.
        assert_eq!(find("https://shop.example.com", "").exact.as_deref(), Some("shop"));
        let (a, b) = (urls("https://two.example.com"), urls("https://two.example.com/login"));
        let two = [("a", "x", a.as_slice()), ("b", "y", b.as_slice())];
        let page = page_address("https://two.example.com").unwrap();
        assert_eq!(same_login_in(two, &page, "").exact, None, "which of the two is unclear");
    }
    fn browser_vault() -> (PathBuf, super::super::vault::Vault) {
        let path = std::env::temp_dir().join(format!("myle-browser-vault-{}.json", uuid::Uuid::new_v4()));
        let mut vault = super::super::vault::Vault::open(path.clone()).unwrap();
        let quick = myle_vault::crypto::KdfParams { memory: 256, iterations: 1, ..myle_vault::crypto::KdfParams::new() };
        vault.create("made only for this test", quick).unwrap();
        (path, vault)
    }
    fn asked(vault: &mut super::super::vault::Vault, request: Value) -> Value {
        let request: Request = serde_json::from_value(request).expect("a request MYLE knows");
        from_vault(vault, &request).unwrap_or_else(|error| json!({ "ok": false, "error": error }))
    }
    #[test]
    fn a_new_password_goes_into_the_login_the_user_chose() {
        let (path, mut vault) = browser_vault();
        let url = "https://accounts.example.com/change";
        for (user, password) in [("ana", "first"), ("ben", "second")] {
            let saved = asked(&mut vault, json!({ "type": "save", "url": "https://example.com/", "username": user, "password": password }));
            assert_eq!(saved["updated"], false);
        }
        // A password-change form names nobody: MYLE says which logins there are, and picks none.
        let known = asked(&mut vault, json!({ "type": "known", "url": url, "username": "", "password": "new one" }));
        assert_eq!((&known["known"], &known["into"]), (&json!(false), &Value::Null));
        let logins = known["logins"].as_array().unwrap();
        assert_eq!(logins.len(), 2);
        assert!(known.to_string().find("second").is_none(), "never a password");
        let ben = logins.iter().find(|login| login["username"] == "ben").unwrap()["id"].as_str().unwrap().to_string();
        let saved = asked(&mut vault, json!({ "type": "save", "url": url, "username": "", "password": "new one", "id": ben }));
        assert_eq!(saved["updated"], true);
        assert_eq!(vault.password(&ben).unwrap().as_str(), "new one");
        assert_eq!(vault.username(&ben).unwrap(), "ben", "his name stays");
        assert_eq!(vault.history(&ben).unwrap()[0].password, "second", "and what he had is kept");
        assert_eq!(vault.summaries().unwrap().len(), 2, "no third login");
        // Never one of another website, whatever the browser says.
        let stolen = asked(&mut vault, json!({ "type": "save", "url": "https://evil.io/", "username": "", "password": "x", "id": ben }));
        assert_eq!(stolen["error"], "wrongSite");
        // "A new login" is one, even with a user name that is there already.
        let fresh = asked(&mut vault, json!({ "type": "save", "url": "https://example.com/", "username": "ana", "password": "third", "title": "Ana at work", "fresh": true }));
        assert_eq!(fresh["updated"], false);
        assert!(vault.summaries().unwrap().iter().any(|login| login.title == "Ana at work"));
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn a_website_never_hears_of_anything_but_logins() {
        let (path, mut vault) = browser_vault();
        let url = "https://shop.example/";
        let card: EntryInput = serde_json::from_value(json!({
            "kind": "card", "title": "Shop card", "urls": [url], "fields": [{ "id": "card.number", "value": "4111111111111111" }],
        })).unwrap();
        let card = vault.save(&card).unwrap();
        assert_eq!(asked(&mut vault, json!({ "type": "logins", "url": url }))["logins"], json!([]));
        for request in [
            json!({ "type": "fill", "id": card, "url": url }),
            json!({ "type": "totp", "id": card, "url": url }),
            json!({ "type": "saveTotp", "id": card, "url": url, "secret": "JBSWY3DPEHPK3PXP" }),
            json!({ "type": "save", "id": card, "url": url, "username": "me", "password": "pw" }),
        ] {
            assert_eq!(asked(&mut vault, request.clone())["error"], "notFound", "{request}");
        }
        assert_eq!(copy_text(&mut vault, &card, url, "card.number").unwrap_err(), "notFound");
        assert_eq!(vault.field(&card, "card.number").unwrap().as_str(), "4111111111111111");
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn a_guarded_login_waits_for_the_user_and_what_is_given_is_written_down() {
        let (path, mut vault) = browser_vault();
        let url = "https://bank.example/login";
        let bank: EntryInput = serde_json::from_value(json!({
            "title": "Bank", "username": "ana", "password": "pw", "urls": [url], "totp": "JBSWY3DPEHPK3PXP", "guarded": true,
        })).unwrap();
        let id = vault.save(&bank).unwrap();
        let fill = json!({ "type": "fill", "id": id, "url": url });
        let code = json!({ "type": "totp", "id": id, "url": url });
        let logins = asked(&mut vault, json!({ "type": "logins", "url": url }));
        assert_eq!(logins["logins"][0]["username"], "ana", "it is offered like any other");
        for request in [&fill, &code] {
            assert_eq!(asked(&mut vault, request.clone())["error"], super::super::vault::CONFIRM_FIRST);
            // The same request goes again once the user has confirmed, whole.
            let parsed: Request = serde_json::from_value(request.clone()).unwrap();
            let (asked_for, again) = parsed.for_a_secret().unwrap();
            assert_eq!(asked_for, id);
            assert_eq!(from_vault(&mut vault, &again).unwrap_err(), super::super::vault::CONFIRM_FIRST);
        }
        assert_eq!(copy_text(&mut vault, &id, url, "totp").unwrap_err(), super::super::vault::CONFIRM_FIRST);
        // Another website is turned away before anyone is asked anything.
        assert_eq!(asked(&mut vault, json!({ "type": "fill", "id": id, "url": "https://evil.example/" }))["error"], "wrongSite");
        // A password the user has typed is known without asking, and a new one can be saved.
        assert_eq!(asked(&mut vault, json!({ "type": "known", "url": url, "username": "ana", "password": "pw" }))["known"], true);
        assert_eq!(asked(&mut vault, json!({ "type": "save", "url": url, "username": "ana", "password": "newer" }))["updated"], true);
        vault.confirm(&id).unwrap();
        assert_eq!(asked(&mut vault, fill)["password"], "newer");
        assert_eq!(asked(&mut vault, code)["ok"], true);
        let done: Vec<_> = vault.activity().unwrap().into_iter().map(|e| (e.what, e.field, e.place)).collect();
        assert_eq!(done[..3], [
            (What::Filled, "totp".to_string(), "bank.example".to_string()),
            (What::Filled, "password".to_string(), "bank.example".to_string()),
            (What::Changed, "password".to_string(), String::new()),
        ]);
        for other in [json!({ "type": "logins", "url": url }), json!({ "type": "generate" })] {
            assert!(serde_json::from_value::<Request>(other).unwrap().for_a_secret().is_none());
        }
        let _ = std::fs::remove_file(path.with_file_name(format!("{}-activity.bin", path.file_stem().unwrap().to_string_lossy())));
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn a_website_the_user_said_never_to_is_not_asked_about() {
        let (path, mut vault) = browser_vault();
        let sent = json!({ "type": "known", "url": "https://login.shop.co.uk/", "username": "ana", "password": "p" });
        assert_eq!(asked(&mut vault, sent.clone())["never"], false);
        assert_eq!(asked(&mut vault, json!({ "type": "never", "url": "https://www.shop.co.uk/basket" }))["ok"], true);
        assert_eq!(asked(&mut vault, sent.clone())["never"], true, "all of the owner's hosts together");
        assert_eq!(asked(&mut vault, json!({ "type": "neverList" }))["sites"], json!(["shop.co.uk"]));
        assert_eq!(asked(&mut vault, json!({ "type": "known", "url": "https://bank.co.uk/", "username": "ana", "password": "p" }))["never"], false);
        assert!(vault.summaries().unwrap().is_empty(), "the list is not a login");
        asked(&mut vault, json!({ "type": "neverRemove", "site": "shop.co.uk" }));
        assert_eq!(asked(&mut vault, sent)["never"], false);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn requests_of_an_older_extension_are_still_understood() {
        for request in [
            json!({ "type": "save", "url": "https://a.com", "username": "u", "password": "p" }),
            json!({ "type": "generate" }),
            json!({ "type": "known", "url": "https://a.com", "username": "u", "password": "p" }),
        ] {
            assert!(serde_json::from_value::<Request>(request.clone()).is_ok(), "{request}");
        }
        for kind in KNOWN_TYPES {
            let error = serde_json::from_value::<Request>(json!({ "type": kind })).err().map(|e| e.to_string()).unwrap_or_default();
            assert!(!error.contains("unknown variant"), "{kind} is a request");
        }
        assert_eq!(refusal(r#"{"request":{"type":"fromTheFuture"}}"#)["error"], "unknownType");
    }
    #[test]
    fn each_browser_keeps_its_own_last_contact() {
        let contact = |browser: &str, at: u64, version: &str| Contact {
            browser: browser.into(), at, copy: "store".into(), version: version.into(), keys: String::new(),
        };
        let mut all = Vec::new();
        assert!(take_contact(&mut all, contact("Chrome", 100, "12.0.0")));
        assert!(take_contact(&mut all, contact("Firefox", 110, "12.0.0")));
        assert!(!take_contact(&mut all, contact("Chrome", 130, "12.0.0")), "the same one, a moment later");
        assert!(take_contact(&mut all, contact("Chrome", 140, "12.1.0")), "it was updated");
        assert_eq!(all.iter().map(|c| (c.browser.as_str(), c.at)).collect::<Vec<_>>(), [("Chrome", 140), ("Firefox", 110)]);
    }
    #[test]
    fn loopback_login_updates_use_the_origin_of_the_submission() {
        let other = ["http://localhost:8180".to_string()];
        let current = ["http://localhost:8181".to_string()];
        let entries = [("other", "user", other.as_slice()), ("current", "user", current.as_slice())];
        let page = page_address("http://localhost:8181/sign-in").unwrap();
        let found = same_login_in(entries, &page, "user");
        assert_eq!(found.exact.as_deref(), Some("current"));
        assert_eq!(found.same_site, ["current"]);
    }
    #[test]
    fn a_script_cannot_ask_for_more_than_a_minutes_share() {
        let bucket = Mutex::new(VecDeque::new());
        for _ in 0..5 {
            assert!(allow(&bucket, 5));
        }
        assert!(!allow(&bucket, 5), "the sixth in the same minute is refused");
    }
    #[test]
    fn only_our_extension_starts_the_host() {
        let args = |list: &[&str]| list.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        for id in CHROME_EXTENSION_IDS {
            assert!(started_by_our_extension(&args(&[&format!("chrome-extension://{id}/")])));
            assert!(started_by_our_extension(&args(&[&format!("chrome-extension://{id}"), "--parent-window=0"])));
        }
        assert!(started_by_our_extension(&args(&[r"C:\x\firefox.json", FIREFOX_EXTENSION_ID])));
        assert!(!started_by_our_extension(&args(&["chrome-extension://abcdefghijklmnopabcdefghijklmnop/"])));
        assert!(!started_by_our_extension(&args(&["chrome-extension://mifjffbnaeeljjfboiglbcoaokgdilca/x"])));
        assert!(!started_by_our_extension(&args(&[r"C:\x\firefox.json", "evil@example.com"])));
    }
    #[test]
    fn a_closed_app_is_started_for_a_passkey_and_left_alone_for_the_rest() {
        // A passkey request is the user reaching for MYLE: it is started, so the click they already made carries on instead of hearing "not running" and making MYLE look as if it had no passkey at all.
        for message in [
            json!({ "type": "passkeyList", "url": "https://accounts.google.com/", "wake": true }),
            json!({ "type": "passkeyGet", "url": "https://x.com/", "challenge": "Y2g", "credentialId": "a" }),
            json!({ "type": "passkeyCreate", "url": "https://x.com/", "rpName": "X" }),
        ] {
            assert!(wants_the_app(&message), "{message} starts the app");
        }
        // Filling in a login does not: the menu has its own Open MYLE button, and a page must never bring the app up by itself. The extension's own "open" starts it through the host's other path.
        for message in [
            // The menu on a sign-in field asking what MYLE has, by itself.
            json!({ "type": "passkeyList", "url": "https://accounts.google.com/" }),
            json!({ "type": "logins", "url": "https://x.com/" }),
            json!({ "type": "fill", "id": "1" }),
            json!({ "type": "open" }),
            json!({ "type": "status" }),
        ] {
            assert!(!wants_the_app(&message), "{message} leaves it closed");
        }
    }
    #[test]
    fn a_request_to_the_app_carries_the_browser_and_the_copy() {
        let envelope = request_from("Edge", "folder", &json!({ "type": "status" }));
        assert_eq!(envelope["browser"], "Edge");
        assert_eq!(envelope["copy"], "folder");
        assert_eq!(envelope["request"]["type"], "status");
    }
    #[test]
    fn a_registration_that_lost_its_manifest_or_points_elsewhere_is_found() {
        let key = crate::test_dirs::TestKey::new("hosts");
        let dir = crate::test_dirs::temp_dir("hosts").join("native-messaging");
        let hosts = Hosts { root: format!(r"{}\", key.path()), dir: dir.clone(), exe: PathBuf::from(r"C:\Apps\MYLE\MYLE.exe") };
        assert!(hosts.check().unwrap_err().contains("not been told"), "nothing yet");
        hosts.write().unwrap();
        hosts.check().unwrap();
        // What this PC had: the browsers' keys, but the manifests gone.
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(hosts.check().unwrap_err().contains("missing"));
        hosts.write().unwrap();
        hosts.check().unwrap();
        // The program moved (or another copy registered): written again.
        let moved = Hosts { root: hosts.root.clone(), dir: dir.clone(), exe: PathBuf::from(r"D:\MYLE\MYLE.exe") };
        assert!(moved.check().unwrap_err().contains("another copy"));
        moved.write().unwrap();
        moved.check().unwrap();
        moved.remove();
        assert!(!dir.exists());
        assert!(moved.check().is_err());
    }
    #[test]
    fn browsers_start_the_installed_myle_rather_than_a_dev_build() {
        // Tests run from target\debug, as a dev build does.
        let exe = browser_exe().unwrap();
        match crate::updater::installed_copy() {
            Some(installed) => {
                assert_eq!(exe, installed);
                assert!(installed.parent().unwrap().join("install.json").is_file());
            }
            None => assert_eq!(exe, std::env::current_exe().unwrap()),
        }
    }
    #[test]
    fn the_host_names_the_browser_and_notes_whom_it_turned_away() {
        assert_eq!(browser_name("msedge.exe"), Some("Edge"));
        assert_eq!(browser_name("Chrome.exe"), Some("Chrome"));
        assert_eq!(browser_name("Chromium.exe"), Some("Chromium"));
        assert_eq!(browser_name("vivaldi.exe"), Some("Vivaldi"));
        assert_eq!(browser_name("VIVALDI.EXE"), Some("Vivaldi"));
        assert_eq!(browser_name("zen.exe"), Some("Zen"));
        assert_eq!(browser_name("LibreWolf.exe"), Some("LibreWolf"));
        assert_eq!(browser_name("opera.exe"), Some("Opera"));
        assert_eq!(browser_name("powershell.exe"), None);
        assert_eq!(
            parse_refusal("1700000000\tvivaldi.exe\tnot a supported browser"),
            Some(Refusal { program: "vivaldi.exe".into(), reason: "not a supported browser".into(), at: 1_700_000_000 })
        );
        assert_eq!(parse_refusal("garbage"), None);
        let envelope: Envelope = serde_json::from_value(json!({ "browser": "Edge", "request": { "type": "status" } })).unwrap();
        assert_eq!(envelope.browser, "Edge");
        assert!(matches!(envelope.request, Request::Status));
        assert!(serde_json::from_value::<Envelope>(json!({ "type": "status" })).is_err(), "a bare request is refused");
    }
    #[test]
    fn a_request_from_a_newer_extension_is_told_apart_from_a_malformed_one() {
        let newer = refusal(r#"{"browser":"Edge","request":{"type":"somethingNew"}}"#);
        assert_eq!(newer["error"], "unknownType");
        assert_eq!(newer["protocol"], BRIDGE_PROTOCOL);
        assert_eq!(refusal("not json")["error"], "badRequest");
        // A known type with wrong fields is malformed, not unknown.
        assert_eq!(refusal(r#"{"browser":"Edge","request":{"type":"fill"}}"#)["error"], "badRequest");
        // Every type in the list is one `Request` reads.
        for kind in KNOWN_TYPES {
            let error = serde_json::from_value::<Request>(json!({ "type": kind })).err().map(|e| e.to_string()).unwrap_or_default();
            assert!(!error.contains("unknown variant"), "{kind}: {error}");
        }
    }
    #[test]
    fn passkey_requests_are_read_with_the_extensions_names() {
        let create: Request = serde_json::from_value(json!({
            "type": "passkeyCreate", "url": "https://example.com/", "rpId": "example.com", "rpName": "Example",
            "userId": "dXNlcg", "userName": "me", "userDisplayName": "Me", "challenge": "Y2hhbGxlbmdl",
            "algorithms": [-7, -257], "exclude": [], "userVerification": "preferred"
        }))
        .unwrap();
        assert!(create.is_passkey());
        assert!(matches!(
            create,
            Request::PasskeyCreate { ref rp_id, ref user_verification, ref user_display_name, .. }
                if rp_id.as_deref() == Some("example.com") && user_verification == "preferred" && user_display_name == "Me"
        ));
        let get: Request = serde_json::from_value(json!({
            "type": "passkeyGet", "url": "https://example.com/", "challenge": "Y2g", "credentialId": "abc"
        }))
        .unwrap();
        assert!(matches!(get, Request::PasskeyGet { rp_id: None, ref credential_id, .. } if credential_id == "abc"));
        let fill: Request = serde_json::from_value(json!({ "type": "fill", "id": "1", "url": "https://x.com" })).unwrap();
        assert!(!fill.is_passkey());
    }
    #[test]
    fn the_host_tells_the_stores_copy_from_a_folders() {
        let args = |list: &[&str]| list.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        assert_eq!(which_copy(&args(&["chrome-extension://mifjffbnaeeljjfboiglbcoaokgdilca/"])), Some("store"));
        assert_eq!(which_copy(&args(&["chrome-extension://gaelkhdpkgnffkfmaaklknijinjmmopo", "--parent-window=0"])), Some("folder"));
        assert_eq!(which_copy(&args(&[r"C:\x\firefox.json", FIREFOX_EXTENSION_ID])), Some("firefox"));
        assert_eq!(which_copy(&args(&["chrome-extension://abcdefghijklmnopabcdefghijklmnop/"])), None);
        let old: Envelope = serde_json::from_value(json!({ "browser": "Edge", "request": { "type": "status" } })).unwrap();
        assert_eq!(old.copy, "", "a host without the copy still works");
    }
    #[test]
    fn a_page_picture_must_be_whole_and_a_2fa_qr_code() {
        use base64::Engine;
        let b64 = |bytes: Vec<u8>| base64::engine::general_purpose::STANDARD.encode(bytes);
        assert_eq!(qr_in_pixels(0, 0, ""), None);
        assert_eq!(qr_in_pixels(10, 10, &b64(vec![0; 99])), None, "not the size it says");
        assert_eq!(qr_in_pixels(4000, 10, &b64(vec![0; 40_000])), None, "too large");
        assert_eq!(qr_in_pixels(100, 100, &b64(vec![255; 10_000])), None, "a blank picture");
        assert_eq!(qr_in_pixels(10, 10, "not base64!"), None);
    }
    #[test]
    fn the_pipe_is_per_user_and_ours() {
        assert!(pipe_name().starts_with(r"\\.\pipe\myle-passwords-"));
        assert_eq!(pipe_name(), pipe_name());
    }
    #[test]
    fn detects_extension_in_chromium_and_firefox_profiles() {
        let base = std::env::temp_dir().join(format!("myle-browser-detect-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let chrome = base.join("chrome");
        let ext_ver = chrome.join("Default").join("Extensions").join(CHROME_STORE_ID).join("1.0.0_0");
        std::fs::create_dir_all(&ext_ver).unwrap();
        assert!(chromium_profile_has_extension(&chrome));
        assert!(!chromium_profile_has_extension(&base.join("missing")));

        let ff = base.join("firefox");
        let ff_ext = ff.join("abc.default-release").join("extensions");
        std::fs::create_dir_all(&ff_ext).unwrap();
        assert!(!firefox_profiles_have_extension(&ff));
        std::fs::write(ff_ext.join(format!("{FIREFOX_EXTENSION_ID}.xpi")), b"zip").unwrap();
        assert!(firefox_profiles_have_extension(&ff));

        let _ = std::fs::remove_dir_all(&base);
    }
}
