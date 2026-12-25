// ! What the System Cleaner is allowed to touch. ! ! Every path is fixed here in the code: the page sends a category id and ! nothing else, and each file is checked against these roots before it is ! deleted. Only the *contents* of a folder are removed, never the folder.
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, SystemTime};
use windows_sys::Win32::Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;
use crate::apps::custom::expand_env;
/// One folder to clean, with an optional file-name filter.
#[derive(Debug, Clone, Copy)]
pub struct Target {
    /// May contain `%VAR%` and, from a rule, `*` for any one folder.
    pub dir: &'static str,
    /// Empty means everything in the folder; otherwise `name_*.ext` patterns.
    pub patterns: &'static [&'static str],
    /// A system folder handled by the administrator helper.
    pub admin: bool,
    /// The program a rule's folder belongs to; empty for Windows' own places.
    pub program: &'static str,
    /// While one of these programs runs, the folder is left alone.
    pub running: &'static [&'static str],
    /// What was made or changed within the last day stays: a setup or a
    /// download may still need it.
    pub fresh_stays: bool,
}
#[derive(Debug, Clone, Copy)]
pub enum Kind {
    Folders(&'static [Target]),
    RecycleBin,
}
#[derive(Debug, Clone, Copy)]
pub struct Category {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    /// Shown next to the size on the card.
    pub hint: &'static str,
    /// Icon name the page maps to a Lucide icon.
    pub icon: &'static str,
    /// Not ticked after a scan: removing it costs the user something.
    pub opt_in: bool,
    pub kind: Kind,
}
const fn folder(dir: &'static str) -> Target {
    Target {
        dir,
        patterns: &[],
        admin: false,
        program: "",
        running: &[],
        fresh_stays: false,
    }
}
const fn admin_folder(dir: &'static str) -> Target {
    Target { admin: true, ..folder(dir) }
}
const fn in_use_for_a_day(target: Target) -> Target {
    Target { fresh_stays: true, ..target }
}
/// How long a temporary file counts as still needed.
const FRESH: Duration = Duration::from_secs(24 * 60 * 60);
/// Whether something with these dates stays. Both count: a setup unpacks files
/// with the dates they were packed with. A date to come says nothing.
pub(super) fn is_fresh(made: Option<SystemTime>, changed: Option<SystemTime>, now: SystemTime) -> bool {
    [made, changed].into_iter().flatten().any(|time| now.duration_since(time).is_ok_and(|age| age < FRESH))
}
fn stays(target: &Target, meta: &std::fs::Metadata, now: SystemTime) -> bool {
    target.fresh_stays && is_fresh(meta.created().ok(), meta.modified().ok(), now)
}
/// Windows' own places, then the caches of known programs.
pub static CATEGORIES: LazyLock<Vec<Category>> =
    LazyLock::new(|| WINDOWS.iter().copied().chain(super::rules::categories()).collect());

const WINDOWS: &[Category] = &[
    Category {
        id: "temp",
        title: "Temporary Files",
        description: "Remove temporary files that nothing touched for a day.",
        hint: "Windows + user temp folders",
        icon: "temp",
        opt_in: false,
        kind: Kind::Folders(&[in_use_for_a_day(folder(r"%TEMP%")), in_use_for_a_day(admin_folder(r"C:\Windows\Temp"))]),
    },
    Category {
        id: "prefetch",
        title: "Prefetch Files",
        description: "Clear the app start-up cache. Windows rebuilds it.",
        hint: r"C:\Windows\Prefetch",
        icon: "prefetch",
        opt_in: false,
        kind: Kind::Folders(&[admin_folder(r"C:\Windows\Prefetch")]),
    },
    Category {
        id: "recycle-bin",
        title: "Empty Recycle Bin",
        description: "Delete everything in the Recycle Bin for good.",
        hint: "All drives",
        icon: "recycle-bin",
        opt_in: false,
        kind: Kind::RecycleBin,
    },
    Category {
        id: "windows-update",
        title: "Windows Update Cache",
        description: "Remove downloaded update files that are already installed.",
        hint: r"SoftwareDistribution\Download",
        icon: "update",
        opt_in: false,
        kind: Kind::Folders(&[admin_folder(r"C:\Windows\SoftwareDistribution\Download")]),
    },
    Category {
        id: "thumbnails",
        title: "Thumbnail Cache",
        description: "Clear File Explorer's thumbnail and icon cache.",
        hint: "Explorer thumbcache",
        icon: "thumbnails",
        opt_in: false,
        kind: Kind::Folders(&[Target {
            dir: r"%LOCALAPPDATA%\Microsoft\Windows\Explorer",
            patterns: &["thumbcache_*.db", "iconcache_*.db"],
            admin: false,
            program: "",
            running: &[],
            fresh_stays: false,
        }]),
    },
    Category {
        id: "errors",
        title: "Error Reports & Crash Dumps",
        description: "Delete crash dumps and Windows error reports.",
        hint: "CrashDumps, WER, Minidump",
        icon: "errors",
        opt_in: false,
        kind: Kind::Folders(&[
            folder(r"%LOCALAPPDATA%\CrashDumps"),
            folder(r"%LOCALAPPDATA%\Microsoft\Windows\WER\ReportArchive"),
            folder(r"%LOCALAPPDATA%\Microsoft\Windows\WER\ReportQueue"),
            admin_folder(r"C:\Windows\Minidump"),
            admin_folder(r"%PROGRAMDATA%\Microsoft\Windows\WER\ReportArchive"),
            admin_folder(r"%PROGRAMDATA%\Microsoft\Windows\WER\ReportQueue"),
        ]),
    },
];
pub fn find(id: &str) -> Option<&'static Category> {
    CATEGORIES.iter().find(|c| c.id == id)
}
impl Category {
    pub fn targets(&self) -> &'static [Target] {
        match self.kind {
            Kind::Folders(targets) => targets,
            Kind::RecycleBin => &[],
        }
    }
}
impl Target {
    /// The folders there are now. A `*` becomes every folder in its place; a
    /// link is never followed into a rule's folder.
    pub fn paths(&self) -> Vec<PathBuf> {
        let text = expand_env(self.dir);
        if self.program.is_empty() {
            return vec![PathBuf::from(text)];
        }
        let is_folder = |path: &PathBuf| path.symlink_metadata().is_ok_and(|meta| meta.is_dir() && !meta.is_symlink());
        let mut pieces = text.split(r"\*\");
        let mut found: Vec<PathBuf> = pieces.next().map(PathBuf::from).into_iter().collect();
        for piece in pieces {
            found = found
                .iter()
                .flat_map(|dir| std::fs::read_dir(dir).into_iter().flatten().flatten())
                .map(|entry| entry.path())
                .filter(is_folder)
                .map(|dir| dir.join(piece))
                .collect();
        }
        found.retain(is_folder);
        found
    }
}

/// The programs running now, by file name in lower case; `None` when Windows
/// does not say.
pub fn running_programs() -> Option<std::collections::HashSet<String>> {
    Some(crate::processes::all()?.into_iter().map(|process| process.name.to_lowercase()).collect())
}
/// The folders listed above, resolved once. Every delete is checked against
/// them, so a bug elsewhere still cannot reach the rest of the disk.
pub struct Allowed(Vec<PathBuf>);
impl Allowed {
    pub fn new() -> Self {
        Self(
            CATEGORIES
                .iter()
                .flat_map(Category::targets)
                .flat_map(Target::paths)
                .map(|path| normalize(&path))
                .collect(),
        )
    }
    /// True when `path` sits inside one of the folders.
    pub fn contains(&self, path: &Path) -> bool {
        // "..\.." would otherwise walk back out of an allowed root.
        if path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return false;
        }
        self.holds(&normalize(path))
    }
    /// `contains` for a link (a symlink or a junction) itself, wherever it
    /// points: only its own place counts, since only it is removed.
    pub fn contains_link(&self, path: &Path) -> bool {
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return false;
        };
        if path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return false;
        }
        self.holds(&normalize(parent).join(name.to_string_lossy().to_ascii_lowercase()))
    }
    /// `contains` for a file (not a link) a walk found: its folder is
    /// resolved once for every file in it (`folders` keeps them), not once
    /// per file, which in a `%TEMP%` of 100,000 files is most of the run.
    pub fn contains_file(&self, path: &Path, folders: &mut std::collections::HashMap<PathBuf, PathBuf>) -> bool {
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return false;
        };
        if path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return false;
        }
        let folder = folders.entry(parent.to_path_buf()).or_insert_with(|| normalize(parent));
        self.holds(&folder.join(name.to_string_lossy().to_ascii_lowercase()))
    }
    fn holds(&self, candidate: &Path) -> bool {
        // A root itself is not a target: only what is inside it.
        self.0
            .iter()
            .any(|root| candidate.starts_with(root) && candidate != root)
    }
}
/// Lower-cased, `..` resolved as far as possible, trailing separators dropped.
fn normalize(path: &Path) -> PathBuf {
    let cleaned = canonical(path);
    let text = cleaned.to_string_lossy().to_ascii_lowercase();
    PathBuf::from(
        text.trim_end_matches(['\\', '/'])
            .trim_start_matches(r"\\?\"),
    )
}
/// `canonicalize`, also for a path that does not exist (yet): its deepest
/// existing folder is resolved and the rest appended. A root and a file under
/// it then compare alike even when one is spelled with 8.3 short names
/// (`C:\Users\RUNNER~1\...`) and the other is not.
fn canonical(path: &Path) -> PathBuf {
    let mut missing = Vec::new();
    let mut current = path;
    loop {
        if let Ok(mut real) = current.canonicalize() {
            real.extend(missing.iter().rev());
            return real;
        }
        match (current.parent(), current.file_name()) {
            (Some(parent), Some(name)) => {
                missing.push(name.to_os_string());
                current = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}
/// `thumbcache_*.db` style matching (one `*`, case-insensitive).
pub fn matches(name: &str, patterns: &[&str]) -> bool {
    if patterns.is_empty() {
        return true;
    }
    let name = name.to_ascii_lowercase();
    patterns.iter().any(|pattern| {
        let pattern = pattern.to_ascii_lowercase();
        match pattern.split_once('*') {
            Some((prefix, suffix)) => {
                name.len() >= prefix.len() + suffix.len()
                    && name.starts_with(prefix)
                    && name.ends_with(&suffix)
            }
            None => name == pattern,
        }
    })
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Measured {
    pub bytes: u64,
    pub files: u64,
    /// Something could not be read: administrator rights are needed.
    pub locked: bool,
}
/// Adds up what a target holds, without touching anything.
pub fn measure(target: &Target, stop: &(impl Fn() -> bool + ?Sized)) -> Measured {
    let mut out = Measured::default();
    let now = SystemTime::now();
    for dir in target.paths().into_iter().filter(|dir| dir.exists()) {
        walk(
            &dir,
            target.patterns,
            &mut |_path, meta| {
                if !stays(target, meta, now) {
                    out.bytes += meta.len();
                    out.files += 1;
                }
            },
            &mut out.locked,
            stop,
        );
    }
    out
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Cleaned {
    pub bytes: u64,
    pub files: u64,
    /// In use by another program, or not ours to delete.
    pub skipped: u64,
    /// Bytes belonging to skipped items.
    pub skipped_bytes: u64,
    /// Of the skipped files, those with a Windows sharing or lock violation.
    pub in_use: u64,
    pub in_use_bytes: u64,
    /// Of `skipped`, those in folders the administrator pass cleans again.
    pub admin_skipped: u64,
    /// Of `skipped_bytes`, the part the administrator pass cleans again.
    pub admin_skipped_bytes: u64,
    pub locked: bool,
}
/// Deletes the contents of a target. The folder itself stays.
pub fn clean(target: &Target) -> Cleaned {
    let mut out = Cleaned::default();
    let dirs: Vec<PathBuf> = target.paths().into_iter().filter(|dir| dir.exists()).collect();
    if dirs.is_empty() {
        return out;
    }
    let allowed = Allowed::new();
    for dir in dirs {
        clean_folder(&dir, target, &allowed, &mut out);
    }
    out
}

fn clean_folder(dir: &Path, target: &Target, allowed: &Allowed, out: &mut Cleaned) {
    let mut folders = std::collections::HashMap::new();
    let mut files = Vec::new();
    let now = SystemTime::now();
    walk(
        dir,
        target.patterns,
        &mut |path, meta| {
            if !stays(target, meta, now) {
                files.push((path, meta.len()));
            }
        },
        &mut out.locked,
        &|| false,
    );
    for (path, size) in files {
        let link = path
            .symlink_metadata()
            .ok()
            .filter(|meta| meta.file_type().is_symlink());
        let inside = match link {
            Some(_) => allowed.contains_link(&path),
            None => allowed.contains_file(&path, &mut folders),
        };
        if !inside {
            out.skipped += 1;
            out.skipped_bytes += size;
            continue;
        }
        let removed = match link {
            // A link to a folder (a junction, say) is removed as a folder: the link itself goes, and what it points to is never touched.
            Some(meta) if meta.file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0 => {
                std::fs::remove_dir(&path)
            }
            _ => std::fs::remove_file(&path),
        };
        match removed {
            Ok(()) => {
                out.bytes += size;
                out.files += 1;
            }
            Err(error) => {
                out.skipped += 1;
                out.skipped_bytes += size;
                if is_in_use(&error) {
                    out.in_use += 1;
                    out.in_use_bytes += size;
                }
            }
        }
    }
    // Then the directories that are now empty, deepest first. Only when the whole folder was in scope: a filtered target leaves the structure alone.
    if target.patterns.is_empty() {
        let mut dirs = Vec::new();
        collect_dirs(dir, &mut dirs, &mut out.locked);
        dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
        for path in dirs {
            // Emptying it a moment ago changed its date: only when it was made counts.
            let fresh = target.fresh_stays && is_fresh(std::fs::metadata(&path).and_then(|meta| meta.created()).ok(), None, now);
            if !fresh && allowed.contains(&path) {
                let _ = std::fs::remove_dir(path);
            }
        }
    }
}
pub(super) fn is_in_use(error: &std::io::Error) -> bool {
    matches!(
        error.raw_os_error().map(|code| code as u32),
        Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
    )
}
/// Visits every matching file under `dir`. Symlinks and junctions are reported
/// as files (so they are unlinked, never followed). `stop` ends it early.
fn walk(
    dir: &Path,
    patterns: &[&str],
    visit: &mut impl FnMut(PathBuf, &std::fs::Metadata),
    locked: &mut bool,
    stop: &(impl Fn() -> bool + ?Sized),
) {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        if stop() {
            return;
        }
        let entries = match std::fs::read_dir(&current) {
            Ok(entries) => entries,
            Err(e) => {
                *locked |= e.kind() == std::io::ErrorKind::PermissionDenied;
                continue;
            }
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.path().symlink_metadata() else {
                *locked = true;
                continue;
            };
            if meta.is_dir() && !meta.is_symlink() {
                // Filtered targets only look at the top level.
                if patterns.is_empty() {
                    stack.push(path);
                }
                continue;
            }
            let name = entry.file_name();
            if matches(&name.to_string_lossy(), patterns) {
                visit(path, &meta);
            }
        }
    }
}
fn collect_dirs(dir: &Path, out: &mut Vec<PathBuf>, locked: &mut bool) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        *locked = true;
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry
            .file_type()
            .is_ok_and(|t| t.is_dir() && !t.is_symlink())
        {
            collect_dirs(&path, out, locked);
            out.push(path);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_category_has_usable_targets() {
        assert_eq!(WINDOWS.len(), 6);
        for category in CATEGORIES.iter() {
            assert!(!category.title.is_empty() && !category.description.is_empty());
            for target in category.targets() {
                let text = expand_env(target.dir);
                assert!(
                    !text.contains('%'),
                    "{} still has an unexpanded variable: {text}",
                    category.id
                );
                assert!(Path::new(&text).is_absolute(), "{text} is not absolute");
            }
        }
        assert!(WINDOWS.iter().all(|category| !category.hint.is_empty() && !category.opt_in));
        let ids: std::collections::HashSet<_> = CATEGORIES.iter().map(|category| category.id).collect();
        assert_eq!(ids.len(), CATEGORIES.len());
        assert!(matches!(
            find("recycle-bin").unwrap().kind,
            Kind::RecycleBin
        ));
        assert!(find("nope").is_none());
    }
    #[test]
    fn only_files_inside_the_listed_folders_may_be_deleted() {
        let allowed = Allowed::new();
        let is_allowed = |path: &Path| allowed.contains(path);
        let temp = PathBuf::from(expand_env("%TEMP%"));
        assert!(is_allowed(&temp.join("some-file.tmp")));
        assert!(is_allowed(&temp.join("deep").join("nested.log")));
        // The roots themselves, and everything else, are off limits.
        assert!(!is_allowed(&temp));
        assert!(!is_allowed(Path::new(r"C:\Windows\System32\kernel32.dll")));
        assert!(!is_allowed(&PathBuf::from(expand_env(
            r"%USERPROFILE%\Documents\notes.txt"
        ))));
        assert!(!is_allowed(&PathBuf::from(expand_env(
            r"%USERPROFILE%\Downloads"
        ))));
        assert!(!is_allowed(&temp.join("..").join("..").join("Documents")));
        // Resolving each folder once answers the same as each file on its own.
        let mut folders = std::collections::HashMap::new();
        for path in [
            temp.join("some-file.tmp"),
            temp.join("deep").join("nested.log"),
            temp.join("deep").join("other.log"),
            temp.clone(),
            PathBuf::from(r"C:\Windows\System32\kernel32.dll"),
            temp.join("..").join("..").join("Documents").join("notes.txt"),
        ] {
            assert_eq!(allowed.contains_file(&path, &mut folders), allowed.contains(&path), "{}", path.display());
        }
    }
    /// A junction is removed itself, wherever it points, and what it points
    /// to is left as it was.
    #[test]
    fn links_are_removed_without_touching_what_they_point_to() {
        let root = PathBuf::from(expand_env("%TEMP%")).join(format!("myle-clean-links-{}", std::process::id()));
        // Outside every allowed folder.
        let elsewhere = std::env::current_dir()
            .unwrap()
            .join("target")
            .join(format!("myle-clean-elsewhere-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&elsewhere);
        std::fs::create_dir_all(root.join("kept")).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("sentinel.txt"), b"keep").unwrap();
        std::fs::write(root.join("kept").join("inside.txt"), b"x").unwrap();
        let junction = |link: &Path, to: &Path| {
            let status = std::process::Command::new("cmd")
                .args(["/d", "/c", "mklink", "/J"])
                .arg(link)
                .arg(to)
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap();
            assert!(status.success());
        };
        junction(&root.join("to-elsewhere"), &elsewhere);
        let sibling = PathBuf::from(expand_env("%TEMP%")).join(format!("myle-clean-sibling-{}", std::process::id()));
        std::fs::create_dir_all(&sibling).unwrap();
        std::fs::write(sibling.join("sentinel.txt"), b"keep").unwrap();
        junction(&root.join("to-sibling"), &sibling);
        let target = Target {
            dir: Box::leak(root.to_string_lossy().into_owned().into_boxed_str()),
            patterns: &[],
            admin: false,
            program: "",
            running: &[],
            fresh_stays: false,
        };
        let cleaned = clean(&target);
        assert_eq!(cleaned.skipped, 0, "{cleaned:?}");
        assert!(!root.join("to-elsewhere").exists() && !root.join("to-sibling").exists());
        assert!(!root.join("kept").exists());
        assert_eq!(std::fs::read(elsewhere.join("sentinel.txt")).unwrap(), b"keep");
        assert_eq!(std::fs::read(sibling.join("sentinel.txt")).unwrap(), b"keep");
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&elsewhere);
        let _ = std::fs::remove_dir_all(&sibling);
    }
    /// A rule's `*` is every profile folder; only the caches in them are its
    /// own, and a link in the place of one is left alone.
    #[test]
    fn a_rule_reaches_the_cache_of_every_profile_and_nothing_beside_it() {
        let root = PathBuf::from(expand_env("%TEMP%")).join(format!("myle-clean-rule-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for file in [r"Default\Cache\a", r"Profile 1\Cache\b", r"Default\Cookies", r"Default\Login Data", r"elsewhere\c", r"Cache\d"] {
            std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
            std::fs::write(root.join(file), b"xx").unwrap();
        }
        std::fs::create_dir_all(root.join("Profile 2")).unwrap();
        let linked = std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(root.join(r"Profile 2\Cache"))
            .arg(root.join("elsewhere"))
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(linked.success());
        let target = Target {
            dir: Box::leak(format!(r"{}\*\Cache", root.display()).into_boxed_str()),
            patterns: &[],
            admin: false,
            program: "Browser",
            running: &[],
            fresh_stays: false,
        };
        assert_eq!(measure(&target, &|| false).files, 2);
        let cleaned = clean(&target);
        assert_eq!((cleaned.files, cleaned.skipped), (2, 0));
        for kept in [r"Default\Cache", r"Default\Cookies", r"Default\Login Data", r"elsewhere\c", r"Cache\d"] {
            assert!(root.join(kept).exists(), "{kept}");
        }
        let _ = std::fs::remove_dir(root.join(r"Profile 2\Cache"));
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn running_programs_include_this_one() {
        let own = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().to_lowercase();
        assert!(running_programs().unwrap().contains(&own));
    }
    #[test]
    fn patterns_match_like_a_file_filter() {
        assert!(matches("anything.txt", &[]));
        assert!(matches("thumbcache_256.db", &["thumbcache_*.db"]));
        assert!(matches("ICONCACHE_16.DB", &["iconcache_*.db"]));
        assert!(!matches("thumbcache_256.dbx", &["thumbcache_*.db"]));
        assert!(!matches(
            "notes.txt",
            &["thumbcache_*.db", "iconcache_*.db"]
        ));
        assert!(matches("exact.log", &["exact.log"]));
    }
    #[test]
    fn temporary_files_of_the_last_day_stay() {
        use std::os::windows::fs::FileTimesExt;
        let root = crate::test_dirs::temp_dir("clean-fresh");
        let day = |days: u64| SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60 + 60);
        let write = |name: &str, made: SystemTime, changed: SystemTime| {
            let path = root.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"xx").unwrap();
            let times = std::fs::FileTimes::new().set_created(made).set_modified(changed);
            std::fs::File::options().write(true).open(&path).unwrap().set_times(times).unwrap();
        };
        write("old.tmp", day(3), day(2));
        write("written-now.log", day(3), day(0));
        write("unpacked-now/lib.dll", day(0), day(900));
        let target = Target { dir: Box::leak(root.to_string_lossy().into_owned().into_boxed_str()), ..in_use_for_a_day(folder("")) };
        assert_eq!(measure(&target, &|| false).files, 1, "the page shows only what goes");
        assert_eq!(measure(&target, &|| true).files, 0, "stopped before it began");
        let cleaned = clean(&target);
        assert_eq!((cleaned.files, cleaned.skipped), (1, 0));
        assert!(!root.join("old.tmp").exists());
        assert!(root.join("written-now.log").exists() && root.join("unpacked-now/lib.dll").exists());
        assert!(find("temp").unwrap().targets().iter().all(|target| target.fresh_stays));
    }
    #[test]
    fn cleaning_empties_a_folder_but_keeps_it_and_skips_open_files() {
        // A folder inside %TEMP%, so it is inside an allowed root.
        let root = PathBuf::from(expand_env("%TEMP%"))
            .join(format!("myle-clean-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("sub").join("deeper")).unwrap();
        std::fs::write(root.join("a.log"), vec![b'x'; 1000]).unwrap();
        std::fs::write(root.join("sub").join("b.log"), vec![b'y'; 500]).unwrap();
        std::fs::write(root.join("sub").join("deeper").join("c.log"), b"zz").unwrap();
        use std::os::windows::fs::OpenOptionsExt;
        let open = std::fs::File::options()
            .read(true)
            .share_mode(0) // deny everything: the file cannot be deleted
            .open(root.join("a.log"))
            .unwrap();
        let target = Target {
            dir: Box::leak(root.to_string_lossy().into_owned().into_boxed_str()),
            patterns: &[],
            admin: false,
            program: "",
            running: &[],
            fresh_stays: false,
        };
        let measured = measure(&target, &|| false);
        assert_eq!((measured.bytes, measured.files), (1502, 3));
        let cleaned = clean(&target);
        assert_eq!(cleaned.files, 2, "the open file is skipped");
        assert_eq!(cleaned.bytes, 502);
        assert_eq!(cleaned.skipped, 1);
        assert_eq!((cleaned.in_use, cleaned.in_use_bytes), (1, 1000));
        assert_eq!(
            cleaned.skipped_bytes, 1000,
            "what is left in use is told in bytes too"
        );
        assert!(root.exists(), "the folder itself stays");
        assert!(!root.join("sub").exists(), "empty subfolders go");
        assert!(root.join("a.log").exists());
        drop(open);
        let _ = std::fs::remove_dir_all(&root);
    }
}
