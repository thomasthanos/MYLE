//! Windows services, kernel drivers, scheduled tasks and firewall rules an app
//! leaves behind. They are read from the running system once (`read`), tied to
//! the app by the program they run (`references` before the uninstaller, `scan`
//! after) and rated by `score`. Their removal needs administrator rights.
use super::guard::{self, Places};
use super::{reg_guard, scm};
use super::score::{Level, NameMatch, Reason, Score, is_generic, name_match, normalize};
use super::{Evidence, Group};
use crate::cleaner::health::sys;
use crate::uninstall::cleanup::{Candidate, Target};
use crate::uninstall::inventory::{self, Scope};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// The registry key that holds Windows Firewall's rules, one string value each.
const FIREWALL_RULES: &str = r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules";

/// What the running system registers, as the scan needs it.
#[derive(Clone, Debug, Default)]
pub struct SystemItems {
    /// (service name, its executable as registered, is a kernel driver)
    pub services: Vec<(String, String, bool)>,
    pub(super) service_states: HashMap<String, u32>,
    /// (task path such as `\Vendor\Task`, the program one of its actions runs)
    pub tasks: Vec<(String, String)>,
    /// (rule id, the raw rule string `v2.x|Action=Allow|…|App=<path>|…`)
    pub firewall: Vec<(String, String)>,
}

const FALLBACK_SERVICES: &str = r"
$ErrorActionPreference = 'Stop'
$items = @()
try {
    $items += @(Get-CimInstance Win32_Service | Where-Object PathName | ForEach-Object {
        @{ kind = 'service'; name = $_.Name; value = $_.PathName }
    })
} catch {}
try {
    $items += @(Get-CimInstance Win32_SystemDriver | Where-Object PathName | ForEach-Object {
        @{ kind = 'driver'; name = $_.Name; value = $_.PathName }
    })
} catch {}
ConvertTo-Json -InputObject $items -Compress
";

const TASKS: &str = r"
$ErrorActionPreference = 'Stop'
$items = @()
try {
    $items += @(Get-ScheduledTask | ForEach-Object {
        $task = $_
        foreach ($action in $task.Actions) {
            if ($action.Execute) {
                @{ kind = 'task'; name = $task.TaskPath + $task.TaskName; value = $action.Execute }
            }
        }
    })
} catch {}
ConvertTo-Json -InputObject $items -Compress
";

/// Reads the Service Control Manager directly. A task query failure must not
/// hide drivers, and the previous service probe remains a fallback.
pub fn read() -> SystemItems {
    let mut items = match scm::read() {
        Ok(registrations) if !registrations.is_empty() => {
            let mut items = SystemItems::default();
            for service in registrations {
                let driver = service.is_driver();
                items
                    .service_states
                    .insert(service.name.to_ascii_lowercase(), service.state);
                items.services.push((service.name, service.image, driver));
            }
            items
        }
        _ => sys::powershell(FALLBACK_SERVICES)
            .and_then(|output| parse_probe(&output))
            .unwrap_or_default(),
    };
    if let Ok(tasks) = sys::powershell(TASKS).and_then(|output| parse_probe(&output)) {
        items.tasks = tasks.tasks;
    }
    items.firewall = read_firewall();
    items
}

fn parse_probe(output: &str) -> Result<SystemItems, String> {
    let text = output.trim();
    if !text.is_empty() && serde_json::from_str::<serde_json::Value>(text).is_err() {
        return Err("Windows returned an unreadable list of services and tasks.".into());
    }
    let mut items = SystemItems::default();
    for item in sys::json_list(text) {
        let field = |name: &str| item.get(name).and_then(serde_json::Value::as_str).map(str::to_string);
        let (Some(kind), Some(name), Some(value)) = (field("kind"), field("name"), field("value")) else {
            continue;
        };
        match kind.as_str() {
            "service" => items.services.push((name, value, false)),
            "driver" => items.services.push((name, value, true)),
            "task" => items.tasks.push((name, value)),
            _ => {}
        }
    }
    Ok(items)
}

fn read_firewall() -> Vec<(String, String)> {
    let Ok(key) = Scope::Machine.key().open_subkey_with_flags(FIREWALL_RULES, winreg::enums::KEY_READ) else {
        return Vec::new();
    };
    super::readable_values(&key)
        .filter_map(|(name, _)| key.get_value::<String, _>(&name).ok().map(|raw| (name, raw)))
        .collect()
}

/// The `App=` program of a raw firewall rule (`v2.31|Action=Allow|App=C:\x.exe|…`).
pub fn firewall_app(raw: &str) -> Option<String> {
    firewall_field(raw, "App")
}

fn firewall_field(raw: &str, field: &str) -> Option<String> {
    raw.split('|').find_map(|part| {
        let (name, value) = part.split_once('=')?;
        (name.eq_ignore_ascii_case(field) && !value.trim().is_empty()).then(|| value.trim().to_string())
    })
}

fn windows_dir() -> PathBuf {
    use windows_sys::Win32::UI::Shell::FOLDERID_Windows;
    crate::storage::known_folder(&FOLDERID_Windows)
        .or_else(|| std::env::var_os("SystemRoot").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
}

/// `text` without a leading `prefix`, compared without regard to case.
fn after_prefix<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &text[prefix.len()..])
}

/// The file a registered program text names: Windows' own forms (`\??\C:\x.sys`,
/// `\SystemRoot\…`, `%SystemRoot%\…`, `system32\…` relative to the Windows folder),
/// environment variables, quotes and trailing arguments. Anything else, and any
/// text with a `..` step, is not a file.
pub(crate) fn resolve_image(raw: &str, windows: &Path) -> Option<PathBuf> {
    resolve_image_with(raw, windows, crate::uninstall::paths::normalize_on_this_pc)
}

fn resolve_image_with(raw: &str, windows: &Path, normalize: impl FnOnce(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    let raw = raw.trim();
    if raw.is_empty() || raw.contains(['\0', '\r', '\n']) {
        return None;
    }
    let quoted = raw.starts_with('"');
    let text = raw.strip_prefix('"').unwrap_or(raw);
    let windows_text = windows.to_string_lossy();
    let text = if let Some(rest) = after_prefix(text, "%SystemRoot%").or_else(|| after_prefix(text, "%windir%")) {
        format!("{windows_text}{rest}")
    } else if let Some(rest) = after_prefix(text, r"\SystemRoot").filter(|rest| rest.starts_with('\\')) {
        format!("{windows_text}{rest}")
    } else if let Some(rest) = after_prefix(text, r"system32\") {
        format!(r"{windows_text}\System32\{rest}")
    } else {
        text.to_string()
    };
    // Quoted: up to the closing quote. Otherwise up to the end of the first
    // program (`.exe`, `.sys`…) that ends a word, else the whole text. Only that
    // program is expanded and checked; its arguments may hold `%1` or `..\`.
    let file = if quoted {
        text.split_once('"')?.0
    } else {
        let lower = text.to_ascii_lowercase();
        let ends_word = |end: usize| lower[end..].chars().next().is_none_or(char::is_whitespace);
        let end = [".exe", ".sys", ".dll", ".com", ".bat", ".cmd"]
            .iter()
            .flat_map(|ext| lower.match_indices(ext).map(move |(at, _)| at + ext.len()))
            .filter(|&end| ends_word(end))
            .min()
            .unwrap_or(text.len());
        &text[..end]
    };
    let file = sys::expand(file.trim());
    if file.contains('%') || file.split(['\\', '/']).any(|part| part == "..") {
        return None;
    }
    normalize(&file)
}

/// Whether the program is the app's own: inside its vetted install folder, or
/// one of its (filtered) programs that is not a host or a shared launcher. By
/// full path, never by file name.
fn is_app_program(path: &Path, root: Option<&Path>, executables: &[PathBuf]) -> bool {
    let name = path.file_name().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
    root.is_some_and(|root| inventory::within(path, root) && !inventory::same_path(path, root))
        || (!super::HOSTS.contains(&name.as_str())
            && !super::is_shared_program(path)
            && executables.iter().any(|known| inventory::same_path(known, path)))
}

/// Names of the services and drivers, the task paths and the firewall rule ids
/// whose program is inside the app's install folder or is one of its programs.
/// Run before the app's own uninstaller removes them (`Evidence::capture`).
pub fn references(root: Option<&Path>, executables: &[PathBuf], items: &SystemItems) -> (Vec<String>, Vec<String>, Vec<String>) {
    references_in(&windows_dir(), root, executables, items)
}

fn references_in(windows: &Path, root: Option<&Path>, executables: &[PathBuf], items: &SystemItems) -> (Vec<String>, Vec<String>, Vec<String>) {
    let own = |text: &str| resolve_image(text, windows).is_some_and(|path| is_app_program(&path, root, executables));
    let mut services: Vec<String> = Vec::new();
    for (name, image, _) in &items.services {
        if own(image) && !services.contains(name) {
            services.push(name.clone());
        }
    }
    let mut tasks: Vec<String> = Vec::new();
    for (path, action) in &items.tasks {
        if own(action) && !tasks.contains(path) {
            tasks.push(path.clone());
        }
    }
    let mut firewall: Vec<String> = Vec::new();
    for (id, raw) in &items.firewall {
        if firewall_app(raw).is_some_and(|app| own(&app)) && !firewall.contains(id) {
            firewall.push(id.clone());
        }
    }
    (services, tasks, firewall)
}

/// A company name the file's version resource gives (`CompanyName`).
fn company_name(path: &Path) -> Option<String> {
    version_text(path, "CompanyName")
}

/// One of the texts in a file's version resource (`CompanyName`, `ProductName`).
pub(in crate::uninstall) fn version_text(path: &Path, name: &str) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: `wide` is NUL-terminated; the buffer is as large as Windows asks; every pointer
    // VerQueryValueW returns points into `data` and is read only up to the length it reports.
    unsafe {
        let size = GetFileVersionInfoSizeW(wide.as_ptr(), std::ptr::null_mut());
        if size == 0 {
            return None;
        }
        // A u32 buffer, so every string Windows points into it is at least 2-byte aligned.
        let mut data = vec![0u32; (size as usize).div_ceil(4)];
        if GetFileVersionInfoW(wide.as_ptr(), 0, data.len() as u32 * 4, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let query = |block: &str| -> Option<(*mut std::ffi::c_void, u32)> {
            let block: Vec<u16> = block.encode_utf16().chain(Some(0)).collect();
            let mut info: *mut std::ffi::c_void = std::ptr::null_mut();
            let mut length = 0u32;
            (VerQueryValueW(data.as_ptr().cast(), block.as_ptr(), &mut info, &mut length) != 0 && !info.is_null() && length > 0)
                .then_some((info, length))
        };
        let mut languages: Vec<(u16, u16)> = Vec::new();
        if let Some((info, length)) = query(r"\VarFileInfo\Translation") {
            for index in 0..(length as usize / 4) {
                let pair = std::ptr::read_unaligned(info.cast::<u16>().add(index * 2).cast::<[u16; 2]>());
                languages.push((pair[0], pair[1]));
            }
        }
        languages.extend([(0x0409, 0x04B0), (0x0409, 0x04E4), (0x0409, 0)]);
        for (language, code_page) in languages {
            if let Some((info, length)) = query(&format!(r"\StringFileInfo\{language:04x}{code_page:04x}\{name}")) {
                let units: Vec<u16> = (0..length as usize).map(|at| std::ptr::read_unaligned(info.cast::<u16>().add(at))).collect();
                let text = String::from_utf16_lossy(&units);
                let text = text.trim_end_matches('\0').trim();
                if !text.is_empty() {
                    return Some(text.to_string());
                }
            }
        }
        None
    }
}

/// Every service, driver, task and firewall rule of the app, rated. `e` must be
/// the filtered evidence (`Evidence::filtered`); items the guards refuse and
/// ones that score Bad are left out.
#[cfg(test)]
pub fn scan(e: &Evidence, items: &SystemItems, out: &mut Vec<Candidate>) {
    scan_in(e, items, &Places::of_this_pc(), out);
}

/// `scan` with the deny list's places the caller already gathered.
pub(super) fn scan_in(e: &Evidence, items: &SystemItems, places: &Places, out: &mut Vec<Candidate>) {
    let profile = std::env::var_os("USERPROFILE").map(PathBuf::from);
    scan_with(e, items, &Context { places, profile: profile.as_deref(), company: &company_name }, out);
}

struct Context<'a> {
    places: &'a Places,
    /// The current user's profile folder, where per-user tasks live.
    profile: Option<&'a Path>,
    /// A program file's CompanyName.
    company: &'a dyn Fn(&Path) -> Option<String>,
}

fn scan_with(e: &Evidence, items: &SystemItems, cx: &Context, out: &mut Vec<Candidate>) {
    let Some(windows) = cx.places.windows.first() else { return };
    services(e, items, windows, cx, out);
    tasks(e, items, windows, cx, out);
    firewall(e, items, windows, cx, out);
}

/// A firewall rule id: any text (Windows' own prompts name rules `TCP Query User{GUID}C:\x\a.exe`).
fn rule_id(id: &str) -> bool {
    !id.trim().is_empty() && !id.contains(['\0', '\r', '\n'])
}

/// A name that is one Registry key level and nothing else.
fn plain_name(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= 256 && !name.contains(['\\', '/', '\0', '\r', '\n'])
}

fn keep(out: &mut Vec<Candidate>, candidate: Candidate) {
    // Bad findings are hidden.
    if candidate.view.level > Level::Bad {
        out.push(candidate);
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverDetail {
    name: String,
    path: PathBuf,
    kind: &'static str,
    state: Option<&'static str>,
    startup: Option<&'static str>,
    file_present: Option<bool>,
}

pub(super) fn registered_drivers(e: &Evidence, places: &Places) -> Result<Vec<DriverDetail>, String> {
    let windows = places.windows.first().ok_or("The Windows folder is unavailable.")?;
    let cx = Context { places, profile: None, company: &company_name };
    let drivers = scm::read_drivers().map_err(|error| {
        format!("Windows couldn't list the registered drivers. {error}")
    })?;
    let mut found = Vec::new();
    for driver in drivers.into_iter().filter(scm::Registration::is_driver) {
        let Some((path, _)) = service_image(e, &driver.name, &driver.image, true, windows, &cx) else {
            continue;
        };
        let kind = driver.driver_kind();
        let startup = driver.startup();
        let file_present = match std::fs::metadata(&path) {
            Ok(metadata) => Some(metadata.is_file()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(false),
            Err(_) => None,
        };
        found.push(DriverDetail {
            name: driver.name,
            path,
            kind,
            state: scm::state_name(driver.state),
            startup,
            file_present,
        });
    }
    found.sort_by_cached_key(|driver| (driver.state != Some("Running"), driver.name.to_lowercase()));
    Ok(found)
}

fn service_image(e: &Evidence, name: &str, raw: &str, driver: bool, windows: &Path, cx: &Context) -> Option<(PathBuf, bool)> {
    if !plain_name(name) {
        return None;
    }
    let image = resolve_image(raw, windows)?;
    let inside = is_app_program(&image, e.root.as_deref(), &e.executables);
    // A name captured before the uninstall counts only through the program the item runs now.
    if !(inside || (driver && outside_driver(e, name, &image, cx))) {
        return None;
    }
    let key = format!(r"SYSTEM\CurrentControlSet\Services\{name}");
    reg_guard::check_key(Scope::Machine, &key, cx.places).ok()?;
    guard::check_path(&image, cx.places, driver.then_some(image.as_path())).ok()?;
    Some((image, inside))
}

fn services(e: &Evidence, items: &SystemItems, windows: &Path, cx: &Context, out: &mut Vec<Candidate>) {
    let mut seen = HashSet::new();
    for (name, raw, driver) in &items.services {
        let Some((image, inside)) = service_image(e, name, raw, *driver, windows, cx) else { continue };
        if !seen.insert(name.to_lowercase()) {
            continue;
        }
        let mut reasons = vec![Reason::Explicit];
        if *driver && !inside {
            reasons.push(Reason::DriverOutsideFolder);
        }
        let score = Score { reasons };
        let kind = if *driver { "Kernel driver" } else { "Service" };
        let state = items.service_states
            .get(&name.to_ascii_lowercase())
            .and_then(|state| scm::state_name(*state));
        let detail = match state {
            Some(state) => format!("{kind} · {state} · {}", image.display()),
            None => format!("{kind} · {}", image.display()),
        };
        keep(
            out,
            Candidate::scored(
                name.clone(),
                detail,
                Group::Services,
                &score,
                Some(Target::Service { name: name.clone(), driver: *driver }),
                None,
                true,
            ),
        );
    }
}

/// A driver outside the app's folder counts only when its file says the app's
/// publisher made it and its service name matches the app's name.
fn outside_driver(e: &Evidence, name: &str, image: &Path, cx: &Context) -> bool {
    let publisher = normalize(&e.publisher, "");
    if publisher.is_empty() || name_match(&e.name, &e.publisher, name).and_then(|found| found.here(false)).is_none() {
        return false;
    }
    (cx.company)(image).is_some_and(|company| normalize(&company, "") == publisher)
}

/// A task path such as `\Vendor\Task`: absolute, no empty or dotted parts, and
/// never inside Windows' own `\Microsoft` folder.
fn task_folders(path: &str) -> Option<Vec<&str>> {
    let rest = path.strip_prefix('\\')?;
    let parts: Vec<&str> = rest.split('\\').collect();
    let valid = |part: &&str| !part.trim().is_empty() && *part != "." && *part != ".." && !part.contains(['\0', '/', ':', '*', '?', '"', '<', '>', '|']);
    if parts.is_empty() || !parts.iter().all(valid) || parts[0].eq_ignore_ascii_case("microsoft") {
        return None;
    }
    Some(parts[..parts.len() - 1].to_vec())
}

fn tasks(e: &Evidence, items: &SystemItems, windows: &Path, cx: &Context, out: &mut Vec<Candidate>) {
    let root = e.root.as_deref();
    // One task has one entry per action.
    let mut order: Vec<&str> = Vec::new();
    for (path, _) in &items.tasks {
        if !order.iter().any(|known| known.eq_ignore_ascii_case(path)) {
            order.push(path);
        }
    }
    for path in order {
        let Some(folders) = task_folders(path) else { continue };
        let actions: Vec<(&str, Option<PathBuf>)> = items
            .tasks
            .iter()
            .filter(|(known, _)| known.eq_ignore_ascii_case(path))
            .map(|(_, action)| (action.as_str(), resolve_image(action, windows)))
            .collect();
        let own = actions.iter().find(|(_, exe)| exe.as_ref().is_some_and(|exe| is_app_program(exe, root, &e.executables)));
        let reasons = if own.is_some() {
            vec![Reason::Explicit]
        } else {
            let by_name = task_name_reasons(e, &folders);
            if by_name.is_empty() {
                continue;
            }
            by_name
        };
        let shown = own.or(actions.first()).map(|(action, _)| *action).unwrap_or_default();
        // A task whose program is in the user's profile belongs to that user.
        let per_user = cx.profile.is_some_and(|profile| {
            !actions.is_empty() && actions.iter().all(|(_, exe)| exe.as_ref().is_some_and(|exe| inventory::within(exe, profile)))
        });
        let score = Score { reasons };
        keep(
            out,
            Candidate::scored(
                path.to_string(),
                format!("Scheduled task · {shown}"),
                Group::Tasks,
                &score,
                Some(Target::Task { path: path.to_string() }),
                None,
                !per_user,
            ),
        );
    }
}

/// The name score of a task whose folder is named after the app or its publisher.
fn task_name_reasons(e: &Evidence, folders: &[&str]) -> Vec<Reason> {
    let publisher = normalize(&e.publisher, "");
    let mut best: Option<(NameMatch, bool)> = None;
    let mut by_publisher = false;
    for folder in folders {
        if let Some(found) = name_match(&e.name, &e.publisher, folder).and_then(|found| found.here(by_publisher)) {
            let candidate = (found, is_generic(folder));
            if best.is_none_or(|(known, _)| found < known) {
                best = Some(candidate);
            }
        } else if publisher.chars().count() >= 4 && normalize(folder, "") == publisher {
            by_publisher = true;
        }
    }
    match (best, by_publisher) {
        (Some((found, generic)), _) => {
            let mut reasons = vec![match found {
                NameMatch::Exact | NameMatch::UnderPublisher => Reason::Exact,
                NameMatch::Close => Reason::Close,
                NameMatch::Short => Reason::ShortName,
                NameMatch::Dodgy => Reason::Dodgy,
            }];
            if generic {
                reasons.push(Reason::Generic);
            }
            reasons
        }
        // The publisher's folder holds its other apps' tasks too.
        (None, true) => vec![Reason::Exact, Reason::NameIsPublisher],
        (None, false) => Vec::new(),
    }
}

fn firewall(e: &Evidence, items: &SystemItems, windows: &Path, cx: &Context, out: &mut Vec<Candidate>) {
    let root = e.root.as_deref();
    let mut seen = HashSet::new();
    for (id, raw) in &items.firewall {
        let app = firewall_app(raw).and_then(|app| resolve_image(&app, windows));
        let inside = app.as_ref().is_some_and(|app| is_app_program(app, root, &e.executables));
        if !inside || !rule_id(id) || !seen.insert(id.to_lowercase()) {
            continue;
        }
        if reg_guard::check_key(Scope::Machine, FIREWALL_RULES, cx.places).is_err()
            || app.as_ref().is_some_and(|app| guard::check_path(app, cx.places, None).is_err())
        {
            continue;
        }
        let label = firewall_field(raw, "Name")
            .filter(|name| !name.starts_with('@'))
            .or_else(|| app.as_ref().and_then(|app| app.file_name()).map(|name| name.to_string_lossy().into_owned()))
            .unwrap_or_else(|| id.clone());
        let detail = match &app {
            Some(app) => format!("Firewall rule · {}", app.display()),
            None => "Firewall rule".to_string(),
        };
        let score = Score { reasons: vec![Reason::Explicit] };
        keep(
            out,
            Candidate::scored(label, detail, Group::Firewall, &score, Some(Target::FirewallRule { id: id.clone() }), None, true),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::uninstall::leftovers::long_temp_dir;

    fn windows() -> PathBuf {
        std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
    }

    fn places() -> Places {
        Places { windows: vec![windows()], ..Default::default() }
    }

    fn evidence(root: &Path) -> Evidence {
        Evidence { name: "Wandflt Studio".into(), publisher: "Acme Inc.".into(), root: Some(root.to_path_buf()), ..Default::default() }
    }

    fn run(e: &Evidence, items: &SystemItems, company: &dyn Fn(&Path) -> Option<String>, profile: Option<&Path>) -> Vec<Candidate> {
        let places = places();
        let mut out = Vec::new();
        scan_with(e, items, &Context { places: &places, profile, company }, &mut out);
        out
    }

    fn none(_: &Path) -> Option<String> {
        None
    }

    fn fixture_root() -> PathBuf {
        long_temp_dir().join(format!("myle-system-{}", uuid::Uuid::new_v4())).join("Wand")
    }

    fn service(name: &str, image: &str, driver: bool) -> (String, String, bool) {
        (name.into(), image.into(), driver)
    }

    #[test]
    fn the_app_name_of_a_rule_is_read_from_its_app_field() {
        let raw = r"v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|Profile=Domain|App=C:\Program Files\Wand\wand.exe|Name=Wand|Desc=x|";
        assert_eq!(firewall_app(raw).as_deref(), Some(r"C:\Program Files\Wand\wand.exe"));
        assert_eq!(firewall_app("v2.31|Action=Allow|Dir=In|Name=Rule|"), None);
        assert_eq!(firewall_app("v2.31|app=|Dir=In|"), None);
        assert_eq!(firewall_app("v2.31|app=D:\\x\\y.exe|"), Some(r"D:\x\y.exe".into()));
    }

    #[test]
    fn registered_program_forms_resolve_against_the_windows_folder() {
        let windows = PathBuf::from(r"C:\Windows");
        let drivers = PathBuf::from(r"C:\Windows\System32\drivers\wandflt.sys");
        for raw in [
            r"\SystemRoot\System32\drivers\wandflt.sys",
            r"\systemroot\system32\drivers\wandflt.sys",
            r"%SystemRoot%\System32\drivers\wandflt.sys",
            r"system32\drivers\wandflt.sys",
            r"System32\DRIVERS\wandflt.sys",
            r"\??\C:\Windows\System32\drivers\wandflt.sys",
            r"C:\Windows\System32\drivers\wandflt.sys",
        ] {
            let resolved = resolve_image(raw, &windows).unwrap_or_else(|| panic!("{raw}"));
            assert!(inventory::same_path(&resolved, &drivers), "{raw}: {resolved:?}");
        }
        assert_eq!(
            resolve_image(r#""C:\Program Files\Wand\wand svc.exe" -k run"#, &windows),
            Some(PathBuf::from(r"C:\Program Files\Wand\wand svc.exe"))
        );
        assert_eq!(
            resolve_image(r"C:\Program Files\Wand\wand.exe /service", &windows),
            Some(PathBuf::from(r"C:\Program Files\Wand\wand.exe"))
        );
        for raw in ["", "wand.exe", r"..\x.sys", r"\Device\Wand", r"C:\Windows\..\x.sys", r"\\server\share\x.exe", "%Unknown%\\x.sys"] {
            assert_eq!(resolve_image(raw, &windows), None, "{raw}");
        }
    }

    #[test]
    fn service_and_driver_paths_use_the_same_local_volume_aliases_as_the_monitor() {
        let aliases = [(r"\Device\HarddiskVolume42".into(), 'D')];
        let windows = Path::new(r"C:\Windows");
        let resolve = |raw| resolve_image_with(raw, windows, |path| crate::uninstall::paths::normalize(path, &aliases));
        assert_eq!(resolve(r#""\Device\HarddiskVolume42\Example App\service.exe" --start"#),
            Some(PathBuf::from(r"D:\Example App\service.exe")));
        assert_eq!(resolve(r"\Device\HarddiskVolume42\Example\filter.sys"),
            Some(PathBuf::from(r"D:\Example\filter.sys")));
        assert_eq!(resolve(r#""\Device\HarddiskVolume42\Example\filter.sys"#), None);
        assert_eq!(resolve(r"\Device\HarddiskVolume421\Example\filter.sys"), None);
    }

    #[test]
    fn a_service_whose_program_is_inside_the_install_folder_is_very_good() {
        let root = fixture_root();
        let items = SystemItems {
            services: vec![
                service("WandSvc", &format!(r#""{}" --service"#, root.join("bin").join("wandsvc.exe").display()), false),
                service("OtherSvc", r"C:\Program Files\Other\other.exe", false),
                service("Spooler", r"C:\Windows\System32\spoolsv.exe", false),
            ],
            ..Default::default()
        };
        let found = run(&evidence(&root), &items, &none, None);
        assert_eq!(found.len(), 1, "{:?}", found.iter().map(|c| &c.view.label).collect::<Vec<_>>());
        let view = &found[0].view;
        assert_eq!(view.label, "WandSvc");
        assert_eq!(view.level, Level::VeryGood);
        assert_eq!(view.group, Group::Services);
        assert!(view.needs_admin);
        assert!(view.eligible);
        assert!(matches!(&found[0].target, Some(Target::Service { name, driver: false }) if name == "WandSvc"));
    }

    #[test]
    fn a_service_running_one_of_the_apps_programs_counts_but_a_captured_name_alone_does_not() {
        let root = fixture_root();
        let elsewhere = long_temp_dir().join("myle-system-elsewhere").join("tool.exe");
        let mut e = evidence(&root);
        e.services = vec!["wandnamed".into()];
        e.executables = vec![elsewhere.clone()];
        let items = SystemItems {
            services: vec![
                service("WandNamed", r"C:\Program Files\Moved\x.exe", false),
                service("ToolSvc", &elsewhere.to_string_lossy(), false),
                // Same file name, another folder: a file name alone is nothing.
                service("Imposter", &long_temp_dir().join("myle-system-other").join("tool.exe").to_string_lossy(), false),
            ],
            ..Default::default()
        };
        let mut names: Vec<String> = run(&e, &items, &none, None).into_iter().map(|c| c.view.label).collect();
        names.sort();
        // The captured name says nothing once the service runs something else.
        assert_eq!(names, vec!["ToolSvc".to_string()]);
    }

    // X1: a name captured with a root or program that has since been refused (a browser web app
    // captures `chrome.exe`; a vendor folder holds a sibling app) must not reach other apps' items.
    #[test]
    fn captured_names_count_only_through_the_program_the_item_runs_now() {
        let root = fixture_root();
        let chrome = r"C:\Program Files\Google\Chrome\Application\chrome.exe";
        let mut refused = Evidence { name: "Wand".into(), publisher: "Acme".into(), root: None, ..Default::default() };
        refused.services = vec!["ChromeSvc".into(), "WandSvc".into()];
        refused.tasks = vec![r"\Google\Update".into()];
        refused.firewall = vec!["{chrome-mdns}".into()];
        let items = SystemItems {
            services: vec![
                service("ChromeSvc", chrome, false),
                service("WandSvc", &root.join("wandsvc.exe").to_string_lossy(), false),
            ],
            tasks: vec![(r"\Google\Update".into(), chrome.into())],
            firewall: vec![("{chrome-mdns}".into(), format!("v2.31|Action=Allow|App={chrome}|Name=Google Chrome (mDNS-In)|"))],
            ..Default::default()
        };
        // The root was refused, so nothing it held is the app's.
        assert!(run(&refused, &items, &none, None).is_empty());
        // `chrome.exe` was captured but filtered away: its rule survives only as a name.
        let mut filtered = evidence(&root);
        filtered.services = refused.services.clone();
        filtered.tasks = refused.tasks.clone();
        filtered.firewall = refused.firewall.clone();
        let found = run(&filtered, &items, &none, None);
        let labels: Vec<&str> = found.iter().map(|c| c.view.label.as_str()).collect();
        assert_eq!(labels, vec!["WandSvc"], "only the service that ran a program inside the vetted folder");
        // A program that has been deleted from the vetted folder is still the app's.
        assert!(!root.exists());
        assert_eq!(found[0].view.level, Level::VeryGood);
    }

    #[test]
    fn a_service_the_guards_refuse_is_left_out() {
        let root = fixture_root();
        let mut e = evidence(&root);
        // Taken as the app's program, but it is a Windows file: removing it must never touch that.
        e.executables = vec![windows().join(r"System32\spoolsv.exe")];
        let items = SystemItems {
            services: vec![
                service("Spooler", r"C:\Windows\System32\spoolsv.exe", false),
                service(r"A\B", &root.join("a.exe").to_string_lossy(), false),
                service("WandSvc", &root.join("a.exe").to_string_lossy(), false),
            ],
            ..Default::default()
        };
        let names: Vec<String> = run(&e, &items, &none, None).into_iter().map(|c| c.view.label).collect();
        assert_eq!(names, vec!["WandSvc".to_string()]);
    }

    #[test]
    fn a_driver_outside_the_folder_needs_its_publisher_and_a_matching_name_and_never_goes_automatically() {
        let root = fixture_root();
        let e = evidence(&root);
        let image = r"\SystemRoot\System32\drivers\wandflt.sys";
        let items = SystemItems {
            services: vec![service("wandflt", image, true), service("unrelatedflt", r"\SystemRoot\System32\drivers\unrelatedflt.sys", true)],
            ..Default::default()
        };
        let acme = |_: &Path| Some("Acme, Inc.".to_string());
        let found = run(&e, &items, &acme, None);
        assert_eq!(found.len(), 1);
        let view = &found[0].view;
        assert_eq!(view.label, "wandflt");
        assert_eq!(view.level, Level::Good);
        assert!(view.needs_admin);
        assert!(view.reasons.contains(&Reason::DriverOutsideFolder.describe()));
        assert!(matches!(&found[0].target, Some(Target::Service { name, driver: true }) if name == "wandflt"));
        // Another company's file, an unreadable one, or a service name that does not match: nothing.
        for company in [Some("Other Corp"), None] {
            let reader = move |_: &Path| company.map(String::from);
            assert!(run(&e, &items, &reader, None).is_empty(), "{company:?}");
        }
        let mut other_app = e.clone();
        other_app.name = "Gadget Pro".into();
        assert!(run(&other_app, &items, &acme, None).is_empty());
        // A service that is not a driver never takes this route.
        let plain = SystemItems { services: vec![service("wandflt", image, false)], ..Default::default() };
        assert!(run(&e, &plain, &acme, None).is_empty());
    }

    #[test]
    fn a_driver_inside_the_folder_is_very_good_and_one_in_windows_is_never_taken_without_its_own_path() {
        let root = fixture_root();
        let e = evidence(&root);
        let inside = root.join("drv").join("wand.sys");
        let items = SystemItems {
            services: vec![service("wanddrv", &format!(r"\??\{}", inside.display()), true)],
            service_states: HashMap::from([("wanddrv".into(), windows_sys::Win32::System::Services::SERVICE_RUNNING)]),
            ..Default::default()
        };
        let found = run(&e, &items, &none, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].view.level, Level::VeryGood);
        assert_eq!(found[0].view.detail, format!("Kernel driver · Running · {}", inside.display()));
        assert!(found[0].view.needs_admin);
        // Named in the evidence but it runs another driver file in Windows: the guard lets
        // through only the service's own registered `.sys`, so `ntfs.sys` never.
        let mut named = e.clone();
        named.executables = vec![windows().join(r"System32\ntoskrnl.exe")];
        let windows_driver = SystemItems {
            services: vec![service("ntfs", r"\SystemRoot\System32\ntoskrnl.exe", true)],
            ..Default::default()
        };
        assert!(run(&named, &windows_driver, &none, None).is_empty());
    }

    #[test]
    #[ignore = "requires MYLE_TEST_DRIVER_ROOT and MYLE_TEST_DRIVER_NAMES for locally installed drivers"]
    fn local_kernel_drivers_are_attributed_read_only() {
        let root = PathBuf::from(std::env::var_os("MYLE_TEST_DRIVER_ROOT").expect("driver root"));
        let names = std::env::var("MYLE_TEST_DRIVER_NAMES").expect("comma-separated service names");
        let evidence = Evidence {
            root: Some(root.clone()),
            ..Default::default()
        };
        let mut findings = Vec::new();
        let items = read();
        scan(&evidence, &items, &mut findings);
        let direct_preview = registered_drivers(&evidence, &Places::of_this_pc()).expect("read-only driver preview");
        for name in names.split(',') {
            let finding = findings
                .iter()
                .find(|candidate| matches!(&candidate.target, Some(Target::Service { name: service, driver: true }) if service.eq_ignore_ascii_case(name)))
                .unwrap_or_else(|| panic!("missing registered driver {name}"));
            let (_, details) = finding.view.detail.split_once(" · ").expect("driver detail");
            let (state, path) = details.split_once(" · ").expect("state and path");
            assert!(!state.is_empty());
            assert!(Path::new(path).is_file() && inventory::within(Path::new(path), &root));
            assert!(direct_preview.iter().any(|driver| driver.name.eq_ignore_ascii_case(name)), "driver-only query is missing {name}");
            println!("{name} · {state} · {path}");
        }

        if let Ok(app_name) = std::env::var("MYLE_TEST_DRIVER_APP") {
            use crate::uninstall::{registered_drivers_for_app, selection_revision};
            let apps = inventory::desktop().expect("installed apps");
            let app = apps.iter().find(|app| app.display_name().eq_ignore_ascii_case(&app_name))
                .expect("installed app for driver preview");
            let id = selection_revision(app);
            let others: Vec<_> = apps.iter().filter(|other| other.identity != app.identity).cloned().collect();
            let places = Places::of_this_pc();
            let evidence = Evidence::capture_vetting(app, &super::super::files::Rules::real());
            let mut leftovers = Vec::new();
            scan_in(
                &evidence.filtered(&others, &places),
                &items,
                &places,
                &mut leftovers,
            );
            let drivers = registered_drivers_for_app(&id, apps).expect("driver preview");
            for name in names.split(',') {
                let driver = drivers.iter().find(|driver| driver.name.eq_ignore_ascii_case(name))
                    .unwrap_or_else(|| panic!("driver preview is missing {name}"));
                assert!(driver.state.is_some() && driver.startup.is_some());
                assert_eq!(driver.file_present, Some(true));
                assert!(inventory::within(&driver.path, &root));
                assert!(leftovers.iter().any(|finding| matches!(
                    &finding.target,
                    Some(Target::Service { name: service, driver: true }) if service.eq_ignore_ascii_case(name)
                )), "live scan is missing {name}");
                println!("Preview · {} · {} · {}", driver.name, driver.kind, driver.startup.unwrap());
            }
        }
    }

    #[test]
    fn a_task_is_rated_by_its_program_its_name_or_its_folder() {
        let root = fixture_root();
        let mut e = evidence(&root);
        e.name = "Wand".into();
        e.publisher = "Acme Inc.".into();
        let profile = long_temp_dir().join("myle-profile");
        let items = SystemItems {
            tasks: vec![
                (r"\WandUpdate".into(), root.join("update.exe").to_string_lossy().into_owned()),
                (r"\Wand\Sync".into(), r"C:\Tools\sync.exe".into()),
                (r"\Acme Inc\Backup".into(), r"C:\Tools\backup.exe".into()),
                (r"\Gadget\Sync".into(), r"C:\Tools\sync.exe".into()),
                (r"\Microsoft\Windows\Wand\X".into(), root.join("x.exe").to_string_lossy().into_owned()),
                (r"\Wand\Mine".into(), profile.join("wand.exe").to_string_lossy().into_owned()),
            ],
            ..Default::default()
        };
        let found = run(&e, &items, &none, Some(&profile));
        let by = |label: &str| found.iter().find(|c| c.view.label == label).map(|c| &c.view);
        let explicit = by(r"\WandUpdate").expect("explicit");
        assert_eq!(explicit.level, Level::VeryGood);
        assert!(explicit.needs_admin);
        assert_eq!(explicit.group, Group::Tasks);
        let named = by(r"\Wand\Sync").expect("folder named after the app");
        assert_eq!(named.level, Level::Good, "a name alone is never very good");
        assert!(named.needs_admin);
        let publisher = by(r"\Acme Inc\Backup").expect("folder named after the publisher");
        assert_eq!(publisher.level, Level::Questionable);
        assert!(by(r"\Gadget\Sync").is_none());
        assert!(by(r"\Microsoft\Windows\Wand\X").is_none(), "Windows' own folder is never touched");
        assert!(!by(r"\Wand\Mine").expect("per user").needs_admin);
        assert!(matches!(found.iter().find(|c| c.view.label == r"\WandUpdate").unwrap().target, Some(Target::Task { ref path }) if path == r"\WandUpdate"));
    }

    #[test]
    fn a_task_path_must_be_plain() {
        let root = fixture_root();
        let e = evidence(&root);
        let program = root.join("job.exe").to_string_lossy().into_owned();
        let items = SystemItems {
            tasks: vec![
                (r"\Vendor\Job".into(), program.clone()),
                (r"\..\Job".into(), program.clone()),
                ("Job".into(), program.clone()),
                (r"\Vendor\\Job".into(), program),
            ],
            ..Default::default()
        };
        let labels: Vec<String> = run(&e, &items, &none, None).into_iter().map(|c| c.view.label).collect();
        assert_eq!(labels, vec![r"\Vendor\Job".to_string()]);
    }

    #[test]
    fn a_firewall_rule_is_taken_by_its_program() {
        let root = fixture_root();
        let mut e = evidence(&root);
        e.executables = vec![windows().join(r"System32\svchost2.exe")];
        let rule = |app: &str| format!("v2.31|Action=Allow|Active=TRUE|Dir=In|App={app}|Name=@{{x}}|");
        let items = SystemItems {
            firewall: vec![
                ("{inside}".into(), rule(&root.join("wand.exe").to_string_lossy())),
                // Windows' own prompt names rules with a path, backslashes and all.
                (prompt_rule(&root), rule(&root.join("wand.exe").to_string_lossy())),
                ("{other}".into(), rule(r"C:\Program Files\Other\other.exe")),
                ("{windows}".into(), "v2.31|Action=Allow|Dir=In|Name=x|".into()),
                ("{refused}".into(), rule(&windows().join(r"System32\svchost2.exe").to_string_lossy())),
            ],
            ..Default::default()
        };
        let found = run(&e, &items, &none, None);
        let mut ids: Vec<String> = found
            .iter()
            .filter_map(|c| match &c.target {
                Some(Target::FirewallRule { id }) => Some(id.clone()),
                _ => None,
            })
            .collect();
        ids.sort();
        let mut expected = vec!["{inside}".to_string(), prompt_rule(&root)];
        expected.sort();
        assert_eq!(ids, expected);
        for candidate in &found {
            assert_eq!(candidate.view.level, Level::VeryGood);
            assert_eq!(candidate.view.group, Group::Firewall);
            assert!(candidate.view.needs_admin);
        }
        assert_eq!(found.iter().find(|c| matches!(&c.target, Some(Target::FirewallRule { id }) if id == "{inside}")).unwrap().view.label, "wand.exe");
    }

    /// The id Windows' own "Allow" prompt gives a rule: it holds the program's path.
    fn prompt_rule(root: &Path) -> String {
        format!("TCP Query User{{3F0A}}{}", root.join("wand.exe").display())
    }

    // Y3
    #[test]
    fn only_the_program_is_checked_not_its_arguments() {
        let windows = PathBuf::from(r"C:\Windows");
        let wand = PathBuf::from(r"C:\Program Files\Wand\w.exe");
        assert_eq!(resolve_image(r#""C:\Program Files\Wand\w.exe" --arg=%1 ..\x"#, &windows), Some(wand.clone()));
        assert_eq!(resolve_image(r"C:\Program Files\Wand\w.exe %1 ..\x", &windows), Some(wand));
        assert_eq!(resolve_image(r#""C:\Program Files\..\w.exe" x"#, &windows), None);
        assert_eq!(resolve_image(r#""%Nope%\w.exe" x"#, &windows), None);
    }

    // Y5
    #[test]
    fn hosts_are_never_the_apps_program() {
        let root = fixture_root();
        let svchost = windows().join(r"System32\svchost.exe");
        let mut e = evidence(&root);
        // Even if a host sneaks into the programs, it is not taken.
        let copy = long_temp_dir().join("myle-system-host").join("cmd.exe");
        e.executables = vec![svchost.clone(), copy.clone()];
        let items = SystemItems {
            services: vec![
                service("HostedSvc", &format!("{} -k netsvcs", svchost.display()), false),
                service("CopiedHost", &copy.to_string_lossy(), false),
            ],
            firewall: vec![("{host}".into(), r"v2.31|Action=Allow|App=%SystemRoot%\system32\svchost.exe|Name=x|".into())],
            ..Default::default()
        };
        assert!(run(&e, &items, &none, None).is_empty());
    }

    // Y2
    #[test]
    fn a_files_company_name_is_read() {
        let company = company_name(&windows().join(r"System32\kernel32.dll")).expect("kernel32 has a version resource");
        assert!(company.to_lowercase().contains("microsoft"), "{company}");
        assert_eq!(company_name(&windows().join("no-such-file.dll")), None);
    }

    #[test]
    fn references_list_what_runs_the_apps_programs_before_the_uninstaller() {
        let root = fixture_root();
        let tool = long_temp_dir().join("myle-system-refs").join("tool.exe");
        let windows = PathBuf::from(r"C:\Windows");
        let items = SystemItems {
            services: vec![
                service("WandSvc", &root.join("wand.exe").to_string_lossy(), false),
                service("ToolSvc", &format!("\"{}\" /run", tool.display()), false),
                service("Other", r"C:\Program Files\Other\o.exe", false),
                service("WandRoot", &root.to_string_lossy(), false),
            ],
            tasks: vec![
                (r"\Wand".into(), root.join("t.exe").to_string_lossy().into_owned()),
                (r"\Wand".into(), root.join("u.exe").to_string_lossy().into_owned()),
                (r"\Other".into(), r"C:\o.exe".into()),
            ],
            firewall: vec![
                ("{a}".into(), format!("v2.31|App={}|", root.join("w.exe").display())),
                ("{b}".into(), "v2.31|App=C:\\o.exe|".into()),
            ],
            ..Default::default()
        };
        let (services, tasks, firewall) = references_in(&windows, Some(&root), std::slice::from_ref(&tool), &items);
        assert_eq!(services, vec!["WandSvc".to_string(), "ToolSvc".to_string()]);
        assert_eq!(tasks, vec![r"\Wand".to_string()]);
        assert_eq!(firewall, vec!["{a}".to_string()]);
        let (none_s, none_t, none_f) = references_in(&windows, None, &[], &items);
        assert!(none_s.is_empty() && none_t.is_empty() && none_f.is_empty());
    }

    #[test]
    fn the_probe_output_becomes_services_drivers_and_tasks() {
        let json = r#"[{"kind":"service","name":"A","value":"C:\\a.exe"},{"kind":"driver","name":"D","value":"\\SystemRoot\\x.sys"},{"kind":"task","name":"\\T","value":"C:\\t.exe"},{"kind":"other","name":"?","value":"?"}]"#;
        let items = parse_probe(json).unwrap();
        assert_eq!(items.services, vec![service("A", r"C:\a.exe", false), service("D", r"\SystemRoot\x.sys", true)]);
        assert_eq!(items.tasks, vec![(r"\T".to_string(), r"C:\t.exe".to_string())]);
        assert!(parse_probe("").unwrap().services.is_empty());
        assert!(parse_probe("not json").is_err());
    }
}
