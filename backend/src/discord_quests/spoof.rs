//! Windows process lifetime and validation of its cache paths and executable.
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek};
use std::os::windows::{
    fs::{MetadataExt, OpenOptionsExt},
    io::AsRawHandle,
};
use std::path::{Component, Path, PathBuf, Prefix};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use crate::apps::process::JobObject;
use sha2::{Digest, Sha256};
use windows_sys::Win32::Foundation::GENERIC_READ;
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FileDispositionInfo, GetFileInformationByHandle,
    SetFileInformationByHandle,
};
/// The flag that makes a run of MYLE the dummy process instead of the app.
pub const DUMMY_FLAG: &str = "--discord-quest-dummy";
/// A last safety net, in case a parent never says otherwise.
const MAX_MINUTES: u64 = 720;
/// A cached game executable no session has touched for this long is stale.
const STALE_AGE: std::time::Duration = std::time::Duration::from_secs(3600);
/// Characters Windows refuses in a file name, and the ones a path uses.
const ILLEGAL: [char; 9] = ['<', '>', ':', '"', '|', '?', '*', '/', '\\'];
/// One "game" to fake: which executable name, and where inside this app's own folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FakeGame {
    pub app_id: String,
    pub game_name: String,
    /// Relative to the fake game's own folder: `steamapps\common\Foo\foo.exe`.
    pub relative_path: String,
}
impl FakeGame {
    pub fn file_name(&self) -> String {
        self.relative_path.rsplit('\\').next().unwrap_or(&self.relative_path).to_string()
    }
    pub fn full_path(&self) -> Result<PathBuf, String> {
        Ok(games_folder()?.join(&self.app_id).join(&self.relative_path))
    }
}
/// Where the fake executables live, under MYLE's local data folder.
pub fn games_folder() -> Result<PathBuf, String> {
    Ok(crate::storage::local_dir()?.join(super::settings::DIR).join("games"))
}
/// The path Discord expects, made safe to write: no drive letter, no `..`,
/// no character Windows refuses, and always ending in `.exe`.
pub fn normalize_executable_path(raw: &str) -> String {
    let raw = raw.trim();
    let raw = raw.strip_prefix('>').unwrap_or(raw).trim();
    // `C:\Games\Foo.exe` and `C:` alike: the drive is not part of the name.
    let raw = match raw.as_bytes() {
        [letter, b':', ..] if letter.is_ascii_alphabetic() => &raw[2..],
        _ => raw,
    };
    let mut segments: Vec<String> = Vec::new();
    for segment in raw.split(['\\', '/']) {
        let segment = sanitize(segment);
        // `..` and `.` are dropped rather than followed: a path from Discord is
        // never allowed to lead outside this app's own folder.
        if segment.is_empty() || segment == "." || segment == ".." {
            continue;
        }
        segments.push(segment);
    }
    let Some(last) = segments.pop() else {
        return String::new();
    };
    let mut last = last;
    if !last.to_ascii_lowercase().ends_with(".exe") {
        last.push_str(".exe");
    }
    segments.push(last);
    segments.join("\\")
}
fn sanitize(segment: &str) -> String {
    let cleaned: String = segment
        .chars()
        .filter(|character| !character.is_control() && !ILLEGAL.contains(character))
        .collect();
    cleaned.trim().trim_end_matches('.').trim().to_string()
}
/// The target for a quest's game, or `None` when Discord's answer names no
/// usable executable.
pub fn build_target(app_id: &str, game_name: &str, raw_executable: Option<&str>) -> Option<FakeGame> {
    let relative_path = normalize_executable_path(raw_executable?);
    if relative_path.is_empty() {
        return None;
    }
    let app_id = if super::client::is_numeric(app_id.trim()) { app_id.trim() } else { "manual" };
    Some(FakeGame {
        app_id: app_id.to_string(),
        game_name: game_name.trim().to_string(),
        relative_path,
    })
}
/// Puts MYLE's own program where Discord expects the game: a hard link when
/// the drive allows one (no space at all), a copy when it does not.
fn materialize(target: &Path) -> Result<VerifiedExecutable, String> {
    let source = std::env::current_exe().map_err(|error| format!("MYLE's own program could not be found: {error}"))?;
    materialize_from(&source, target)
}
pub(crate) fn materialize_from(source: &Path, target: &Path) -> Result<VerifiedExecutable, String> {
    // Anything inside this app's own games folder is a copy this app put there,
    // so a copy left by an older build may be replaced. Anywhere else it must
    // carry the mark of a run of ours, and otherwise is left alone.
    let in_cache = games_folder().is_ok_and(|root| target.starts_with(&root));
    materialize_once(source, target, in_cache || ours_to_replace(target))
}
/// A copy this app wrote is remembered beside it, by the hash of what was written.
/// Without that, an update of MYLE would leave every cached copy mismatched, and
/// the quest could never start again — the error a user saw.
fn cache_mark(target: &Path) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(".myle");
    target.with_file_name(name)
}
fn hex(hash: &[u8; 32]) -> String {
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}
fn remember(target: &Path, hash: &[u8; 32]) {
    // Best effort: a missing mark only means a later update cannot reuse it.
    let _ = std::fs::write(cache_mark(target), hex(hash));
}
/// Whether the cached file is exactly the copy this app wrote, which makes it
/// safe to replace after an update. Anything else is left alone.
fn ours_to_replace(target: &Path) -> bool {
    let Ok(marked) = std::fs::read_to_string(cache_mark(target)) else {
        return false;
    };
    let Ok(mut file) = open_regular_file(target, false) else {
        return false;
    };
    digest(&mut file).is_ok_and(|hash| marked.trim().eq_ignore_ascii_case(&hex(&hash)))
}
fn materialize_once(source: &Path, target: &Path, may_replace: bool) -> Result<VerifiedExecutable, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::CreateHardLinkW;
    let parent = target.parent().ok_or("The executable has no cache folder.")?;
    let directories = lock_directories(parent, true).map_err(|error| error.to_string())?;
    let mut trusted = open_regular_file(source, false).map_err(|error| error.to_string())?;
    let mut created = false;
    let mut candidate = match open_regular_file(target, false) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let wide = |path: &Path| -> Vec<u16> { path.as_os_str().encode_wide().chain(Some(0)).collect() };
            let (from, to) = (wide(target), wide(source));
            // The hard link is created exclusively; it cannot replace an existing file.
            if unsafe { CreateHardLinkW(from.as_ptr(), to.as_ptr(), std::ptr::null()) } != 0 {
                created = true;
            } else {
                match OpenOptions::new()
                    .write(true)
                    .access_mode(windows_sys::Win32::Foundation::GENERIC_WRITE | DELETE)
                    .create_new(true)
                    .share_mode(0)
                    .open(target)
                {
                    Ok(mut file) => {
                        if let Err(error) = io::copy(&mut trusted, &mut file) {
                            mark_for_deletion(&file);
                            return Err(error.to_string());
                        }
                        created = true;
                    }
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                    Err(error) => return Err(error.to_string()),
                }
            }
            open_regular_file(target, false).map_err(|error| error.to_string())?
        }
        Err(error) => return Err(error.to_string()),
    };
    let info = file_info(&candidate).map_err(|error| error.to_string())?;
    let trusted_info = file_info(&trusted).map_err(|error| error.to_string())?;
    let same_identity = identity(&info) == identity(&trusted_info);
    let same_bytes = !same_identity
        && digest(&mut candidate).map_err(|error| error.to_string())?
            == digest(&mut trusted).map_err(|error| error.to_string())?;
    if !same_identity && !same_bytes {
        // A cached copy this app wrote before it was updated is replaced, so a
        // new build never leaves a quest unable to start. A file this app did
        // not write is still refused, and left untouched.
        if !may_replace {
            return Err("The cached executable does not match MYLE. It was not opened.".into());
        }
        drop(candidate);
        drop(trusted);
        drop(directories);
        std::fs::remove_file(cache_mark(target)).ok();
        std::fs::remove_file(target).map_err(|error| error.to_string())?;
        return materialize_once(source, target, false);
    }
    // Remember what was written, so a later update of MYLE can replace it.
    if let Ok(mut file) = open_regular_file(target, false)
        && let Ok(hash) = digest(&mut file)
    {
        remember(target, &hash);
    }
    Ok(VerifiedExecutable {
        path: target.to_owned(),
        file: Some(candidate),
        id: identity(&info),
        created,
        _directories: directories,
    })
}

/// Hold every path component against replacement while it is used.
pub(super) fn lock_directories(path: &Path, create: bool) -> io::Result<Vec<File>> {
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return Err(io::Error::other("The cache requires an absolute local path."));
    };
    if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        || components.next() != Some(Component::RootDir)
    {
        return Err(io::Error::other("The cache requires an absolute local path."));
    }
    let mut current = PathBuf::from(prefix.as_os_str());
    current.push(r"\");
    let mut held = Vec::new();
    let open = |path: &Path| {
        OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)
    };
    for part in components {
        let Component::Normal(name) = part else {
            return Err(io::Error::other("The cache path contains an invalid component."));
        };
        current.push(name);
        let file = match open(&current) {
            Err(error) if create && error.kind() == io::ErrorKind::NotFound => {
                match std::fs::create_dir(&current) {
                    Ok(()) => {}
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                    Err(error) => return Err(error),
                }
                open(&current)?
            }
            result => result?,
        };
        if file_info(&file)?.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT)
            != FILE_ATTRIBUTE_DIRECTORY
        {
            return Err(io::Error::other("The cache path crosses a link or non-directory."));
        }
        held.push(file);
    }
    Ok(held)
}

fn open_regular_file(path: &Path, delete: bool) -> io::Result<File> {
    let file = OpenOptions::new()
        .access_mode(GENERIC_READ | if delete { DELETE } else { 0 })
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    if file_info(&file)?.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
        return Err(io::Error::other("The executable is not an ordinary file."));
    }
    Ok(file)
}

fn file_info(file: &File) -> io::Result<BY_HANDLE_FILE_INFORMATION> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the file handle is live and the output is a valid writable struct.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(info)
}

fn identity(info: &BY_HANDLE_FILE_INFORMATION) -> (u32, u32, u32) {
    (info.dwVolumeSerialNumber, info.nFileIndexHigh, info.nFileIndexLow)
}

fn digest(file: &mut File) -> io::Result<[u8; 32]> {
    file.rewind()?;
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            return Ok(hash.finalize().into());
        }
        hash.update(&buffer[..read]);
    }
}

pub(crate) struct VerifiedExecutable {
    path: PathBuf,
    file: Option<File>,
    id: (u32, u32, u32),
    created: bool,
    _directories: Vec<File>,
}
impl Drop for VerifiedExecutable {
    fn drop(&mut self) {
        if !self.created {
            return;
        }
        drop(self.file.take());
        // The ancestor locks still hold. A replacement at the leaf must not be deleted.
        if let Ok(file) = open_regular_file(&self.path, true)
            && file_info(&file).is_ok_and(|info| identity(&info) == self.id)
        {
            mark_for_deletion(&file);
        }
    }
}

fn mark_for_deletion(file: &File) {
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: the handle was opened for DELETE and the disposition outlives the call.
    unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&disposition as *const FILE_DISPOSITION_INFO).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        );
    }
}
/// A dummy process that is running now.
pub struct DummyProcess {
    child: Child,
    job: Arc<JobObject>,
    target: FakeGame,
    executable: Option<VerifiedExecutable>,
}
/// Removes cached executables an earlier run left behind. Each one is this
/// app's own copy or hard link, none is in use (a running file cannot be
/// deleted), and a new build would have to replace each one anyway — so a
/// cache left by an older MYLE never piles up, and never causes a mismatched
/// copy. Walks the nested folders a game's executable path can name.
pub fn sweep_stale_cache() -> u32 {
    games_folder().map_or(0, |root| sweep_stale_cache_in(&root, STALE_AGE))
}

fn sweep_stale_cache_in(root: &Path, minimum_age: std::time::Duration) -> u32 {
    let mut removed = 0;
    sweep_folder(root, minimum_age, &mut removed);
    removed
}

fn sweep_folder(folder: &Path, minimum_age: std::time::Duration, removed: &mut u32) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(metadata) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        // Never follow a junction or symlink out of our own cache.
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            continue;
        }
        if metadata.is_dir() {
            sweep_folder(&path, minimum_age, removed);
            // Best effort: remove folders left empty by the sweep.
            let _ = std::fs::remove_dir(&path);
            continue;
        }
        let stale = metadata.is_file()
            && path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
            && last_used(&path, &metadata).is_some_and(|age| age > minimum_age);
        if stale && std::fs::remove_file(&path).is_ok() {
            let _ = std::fs::remove_file(cache_mark(&path));
            *removed += 1;
        }
        if metadata.is_file()
            && path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("myle"))
            && last_used(&path, &metadata).is_some_and(|age| age > minimum_age)
            && !path.with_extension("").exists()
        {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// A hard link carries the MYLE build's own file times, so age alone would
/// call a session that just linked an older build stale. The marker is written
/// when the link is used, and is the better clock.
fn last_used(path: &Path, metadata: &std::fs::Metadata) -> Option<std::time::Duration> {
    let age = |time: io::Result<std::time::SystemTime>| time.ok()?.elapsed().ok();
    age(std::fs::symlink_metadata(cache_mark(path)).and_then(|marker| marker.modified()))
        .or_else(|| age(metadata.modified()))
}
impl DummyProcess {
    /// Puts the executable in place and starts it. The caller must drop or stop
    /// it: dropping the job is what ends the process.
    pub fn start(target: FakeGame) -> Result<Self, String> {
        let path = target.full_path()?;
        let job = Arc::new(JobObject::new().ok_or("The process group for the fake game could not be set up.")?);
        let executable = materialize(&path)?;
        let parent = std::process::id();
        let mut command = Command::new(&path);
        command
            .arg(format!("{DUMMY_FLAG}=1"))
            .arg(format!("--title={}", target.game_name))
            .arg(format!("--parent={parent}"))
            .arg(format!("--max-minutes={MAX_MINUTES}"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .current_dir(path.parent().unwrap_or(Path::new(".")));
        // Own console hidden: the helper draws its own window.
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let child = command
            .spawn()
            .map_err(|error| format!("{} could not be started: {error}", target.file_name()))?;
        {
            if !job.assign(child.as_raw_handle() as _) {
                // Without a job the process could outlive MYLE: stop it now.
                let mut child = child;
                let _ = child.kill();
                let _ = child.wait();
                return Err("The fake game could not be kept with MYLE.".into());
            }
        }
        Ok(DummyProcess { child, job, target, executable: Some(executable) })
    }
    pub fn pid(&self) -> u32 {
        self.child.id()
    }
    pub fn file_name(&self) -> String {
        self.target.file_name()
    }
    /// Whether the process is still there: a helper that died must not be
    /// reported as a game that is being played.
    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
    /// Ends it and removes its hard link. Safe to call twice.
    pub fn stop(&mut self) {
        self.job.kill();
        let _ = self.child.wait();
        drop(self.executable.take());
    }
}
impl Drop for DummyProcess {
    fn drop(&mut self) {
        self.stop();
    }
}
/// Whether a program with this file name is already running, which is how a
/// real game the user is playing is noticed.
pub fn process_running(file_name: &str) -> bool {
    let name = file_name.rsplit(['\\', '/']).next().unwrap_or(file_name);
    !name.is_empty() && crate::cloud::launch::process_running(name)
}
/// Handles a run of MYLE that was started as the dummy process. `None` means
/// this is an ordinary start of the app.
pub fn run_from_args() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    args.iter().position(|argument| argument.as_str() == DUMMY_FLAG || argument.starts_with(&format!("{DUMMY_FLAG}=")))?;
    let title = value_of(&args, "--title").unwrap_or_else(|| "Game".into());
    let parent = value_of(&args, "--parent").and_then(|value| value.parse().ok()).unwrap_or(0);
    let max_minutes = value_of(&args, "--max-minutes").and_then(|value| value.parse().ok()).unwrap_or(MAX_MINUTES);
    Some(dummy_loop(&title, parent, max_minutes))
}
fn value_of(args: &[String], name: &str) -> Option<String> {
    let prefix = format!("{name}=");
    args.iter().find_map(|argument| argument.strip_prefix(&prefix).map(str::to_string))
}
/// A hidden top-level window with a message loop, kept alive until MYLE ends
/// (or the safety timer runs out). A real window is what Discord's own
/// A small dark window showing which game is being played. It has to exist and
/// be shown — Discord's detection ignores a window it was never shown — but it
/// sits 32,000 pixels off every screen, is a tool window (no taskbar button, no
/// Alt-Tab entry) and is shown without taking the focus, so it is never in the
/// way of anything.
fn dummy_loop(title: &str, parent_pid: u32, max_minutes: u64) -> i32 {
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BeginPaint, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE,
        DT_VCENTER, DrawTextW, EndPaint, FillRect, SelectObject, SetBkMode, SetTextColor,
        TRANSPARENT,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetMessageW, PostQuitMessage, RegisterClassW,
        SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, ShowWindow, TranslateMessage,
        MSG, WM_DESTROY, WM_PAINT, WNDCLASSW,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_OVERLAPPEDWINDOW,
    };
    /// The window's colours, in the order Windows wants them (blue, green, red):
    /// MYLE's own graphite, and the two text greys.
    const BACKGROUND: u32 = 0x00_1A_17_21;
    const TEXT: u32 = 0x00_F3_F3_F3;
    const MUTED: u32 = 0x00_A0_A0_A0;
    /// What the dark window shows: the game, and who is playing it.
    static TITLE: OnceLock<Vec<u16>> = OnceLock::new();
    static BRUSH: OnceLock<isize> = OnceLock::new();
    static TITLE_FONT: OnceLock<isize> = OnceLock::new();
    static SMALL_FONT: OnceLock<isize> = OnceLock::new();
    /// Paints the panel: a dark fill, the game's name, and a quiet line under
    /// it. A destroyed window ends the message loop, or the process would stay
    /// alive with nothing to show.
    unsafe extern "system" fn window_proc(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match message {
            WM_PAINT => {
                // SAFETY: BeginPaint and EndPaint bracket this window's painting,
                // and the brush and fonts are made once, before it is shown.
                unsafe {
                    let mut paint: windows_sys::Win32::Graphics::Gdi::PAINTSTRUCT = std::mem::zeroed();
                    let device = BeginPaint(window, &mut paint);
                    let mut client: RECT = std::mem::zeroed();
                    GetClientRect(window, &mut client);
                    if let Some(brush) = BRUSH.get() {
                        FillRect(device, &client, *brush as _);
                    }
                    SetBkMode(device, TRANSPARENT as i32);
                    let middle = client.bottom / 2;
                    if let Some(font) = TITLE_FONT.get() {
                        SelectObject(device, *font as _);
                    }
                    SetTextColor(device, TEXT);
                    let title = TITLE.get().map(Vec::as_slice).unwrap_or_default();
                    let mut title_box = RECT {
                        left: 0,
                        top: middle - 52,
                        right: client.right,
                        bottom: middle + 6,
                    };
                    DrawTextW(
                        device,
                        title.as_ptr(),
                        title.len() as i32,
                        &mut title_box,
                        DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
                    );
                    if let Some(font) = SMALL_FONT.get() {
                        SelectObject(device, *font as _);
                    }
                    SetTextColor(device, MUTED);
                    let caption: Vec<u16> = "MYLE · Discord Quests".encode_utf16().collect();
                    let mut caption_box = RECT {
                        left: 0,
                        top: middle + 18,
                        right: client.right,
                        bottom: middle + 48,
                    };
                    DrawTextW(
                        device,
                        caption.as_ptr(),
                        caption.len() as i32,
                        &mut caption_box,
                        DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
                    );
                    EndPaint(window, &paint);
                }
                0
            }
            WM_DESTROY => {
                // SAFETY: a plain user32 call, and the only way out of the loop.
                unsafe { PostQuitMessage(0) };
                0
            }
            // SAFETY: every other message is Windows's own business.
            _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
        }
    }
    let face: Vec<u16> = "Segoe UI".encode_utf16().chain(Some(0)).collect();
    let _ = TITLE.set(title.encode_utf16().collect());
    // SAFETY: GDI calls that create objects this process owns for its lifetime.
    unsafe {
        let _ = BRUSH.set(CreateSolidBrush(BACKGROUND) as isize);
        let _ = TITLE_FONT.set(
            CreateFontW(28, 0, 0, 0, 700, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, 0, 0, face.as_ptr()) as isize,
        );
        let _ = SMALL_FONT.set(
            CreateFontW(15, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, 0, 0, face.as_ptr()) as isize,
        );
    }
    let class_name: Vec<u16> = "MYLE.DiscordQuestDummy\0".encode_utf16().collect();
    let window_title: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    // SAFETY: a null module name asks for this program's own module; the strings live to the end.
    let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
    let class = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(window_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance,
        hIcon: std::ptr::null_mut(),
        hCursor: std::ptr::null_mut(),
        hbrBackground: BRUSH.get().map(|brush| *brush as _).unwrap_or(std::ptr::null_mut()),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class_name.as_ptr(),
    };
    // SAFETY: plain Win32 calls on a class and strings that outlive them.
    let window = unsafe {
        RegisterClassW(&class);
        CreateWindowExW(
            // A tool window that never takes the focus: no taskbar button, no
            // Alt-Tab entry, nothing to click. It is still a real, *shown*
            // top-level window, which is the only part Discord's detection asks
            // for, and it sits off every screen.
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class_name.as_ptr(),
            window_title.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            // Off every screen, as the C# helper did: a real window, never seen.
            -32_000,
            -32_000,
            800,
            600,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        )
    };
    if window.is_null() {
        // No window: the process alone is not what Discord looks for, so say so
        // rather than pretending a game is running.
        eprintln!("MYLE could not make the window Discord needs for a quest.");
        wait_for_parent(parent_pid, max_minutes);
        return 1;
    }
    // **Shown, and that is the whole point.** Discord's detection needs a main
    // window: a created-but-never-shown window is ignored, which is why the
    // first version looked like nothing was running.
    // SAFETY: `window` is the window just created, alive until the loop ends.
    unsafe {
        ShowWindow(window, SW_SHOWNOACTIVATE);
        // Pinned off-screen after being shown, so nothing can clamp it onto a
        // monitor: 32,000 pixels away, never focused, never resized.
        SetWindowPos(
            window,
            std::ptr::null_mut(),
            -32_000,
            -32_000,
            800,
            600,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
    let handle = window as usize;
    std::thread::spawn(move || {
        wait_for_parent(parent_pid, max_minutes);
        // SAFETY: the window is alive on the other thread until its loop ends.
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                handle as HWND,
                windows_sys::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                0,
                0,
            );
        }
    });
    let mut message: MSG = unsafe { std::mem::zeroed() };
    loop {
        // SAFETY: `message` is a valid MSG; a null window means "any message for this thread".
        let result = unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) };
        if result <= 0 {
            break;
        }
        // SAFETY: the message `GetMessageW` just filled in.
        unsafe {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    0
}
/// Blocks until MYLE ends or the safety timer runs out, whichever is first.
fn wait_for_parent(parent_pid: u32, max_minutes: u64) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject};
    /// `SYNCHRONIZE`, the access a wait needs.
    const SYNCHRONIZE: u32 = 0x0010_0000;
    /// Infinite, for the case where only the timer applies.
    const INFINITE: u32 = 0xFFFF_FFFF;
    let millis = (max_minutes.max(1).saturating_mul(60_000)).min(u64::from(INFINITE - 1)) as u32;
    if parent_pid == 0 {
        std::thread::sleep(std::time::Duration::from_millis(u64::from(millis)));
        return;
    }
    // SAFETY: opening a process handle we own and close below; a parent that is
    // gone answers null, and the timer covers that.
    unsafe {
        let parent = OpenProcess(SYNCHRONIZE, 0, parent_pid);
        if parent.is_null() {
            std::thread::sleep(std::time::Duration::from_millis(u64::from(millis)));
            return;
        }
        WaitForSingleObject(parent, millis);
        CloseHandle(parent);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_path_from_discord_becomes_a_relative_one_this_app_may_write() {
        assert_eq!(
            normalize_executable_path(">steamapps/common/Hades II/Hades2.exe"),
            r"steamapps\common\Hades II\Hades2.exe"
        );
        assert_eq!(
            normalize_executable_path(r"C:\Program Files\Epic Games\Fortnite\FortniteGame\Binaries\Win64\FortniteClient-Win64-Shipping.exe"),
            r"Program Files\Epic Games\Fortnite\FortniteGame\Binaries\Win64\FortniteClient-Win64-Shipping.exe"
        );
        assert_eq!(normalize_executable_path("game"), r"game.exe");
        assert_eq!(normalize_executable_path("  >  /  "), "");
        assert_eq!(normalize_executable_path(""), "");
        assert_eq!(normalize_executable_path("C:"), "");
    }
    #[test]
    fn a_path_can_never_lead_out_of_the_helpers_folder() {
        assert_eq!(normalize_executable_path(r"..\..\Windows\System32\cmd.exe"), r"Windows\System32\cmd.exe");
        assert_eq!(normalize_executable_path(r"a/../b"), r"a\b.exe");
        assert!(!normalize_executable_path(r"..\..\evil.exe").contains(".."));
    }
    #[test]
    fn what_windows_refuses_is_dropped_rather_than_written() {
        assert_eq!(normalize_executable_path(r#"bad<>:"|?*name.exe"#), "badname.exe");
        assert_eq!(normalize_executable_path("trailing..."), "trailing.exe");
        assert_eq!(normalize_executable_path("tab\there.exe"), "tabhere.exe");
    }
    #[test]
    fn a_target_needs_a_usable_executable_name() {
        let target = build_target("1200000000000000101", "Hades II", Some(">steamapps/common/Hades II/Hades2.exe")).unwrap();
        assert_eq!(target.app_id, "1200000000000000101");
        assert_eq!(target.file_name(), "Hades2.exe");
        assert_eq!(target.relative_path, r"steamapps\common\Hades II\Hades2.exe");
        assert!(build_target("1", "Game", None).is_none());
        assert!(build_target("1", "Game", Some("   ")).is_none());
        // An application id that is not one cannot name a folder.
        assert_eq!(build_target("../..", "Game", Some("game.exe")).unwrap().app_id, "manual");
    }
    #[test]
    fn unknown_cached_files_are_preserved_and_never_opened_for_execution() {
        let folder = crate::test_dirs::temp_dir("discord-quests-cache-integrity");
        let source = folder.join("source.exe");
        let target = folder.join("target.exe");
        std::fs::write(&source, b"known data").unwrap();
        std::fs::write(&target, b"other data").unwrap();
        assert!(materialize_from(&source, &target).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"other data");
        std::fs::remove_file(&target).unwrap();

        let guarded = materialize_from(&source, &target).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"known data");
        drop(guarded);
        assert!(!target.exists(), "the file created by this run is removed");
        assert_eq!(std::fs::read(&source).unwrap(), b"known data", "the source is preserved");
    }
    #[test]
    fn an_unknown_cached_file_is_refused_but_a_stale_copy_of_ours_is_replaced() {
        let folder = crate::test_dirs::temp_dir("discord-quests-cache-refresh");
        let source = folder.join("source.exe");
        let target = folder.join("target.exe");
        std::fs::write(&source, b"new build").unwrap();
        std::fs::write(&target, b"old build").unwrap();
        // Nothing says this app wrote it, so it is someone else's file.
        assert!(materialize_from(&source, &target).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"old build");
        // With the mark a previous run left, it is this app's own stale copy.
        let mut file = open_regular_file(&target, false).unwrap();
        let old = digest(&mut file).unwrap();
        drop(file);
        remember(&target, &old);
        let refreshed = materialize_from(&source, &target).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"new build", "the stale copy is replaced");
        assert!(refreshed.file.is_some());
        drop(refreshed);
        assert_eq!(std::fs::read(&source).unwrap(), b"new build", "the source is preserved");
    }
    #[test]
    fn stale_nested_copies_are_removed_but_a_freshly_used_link_is_kept() {
        let folder = crate::test_dirs::temp_dir("discord-quests-cache-sweep");
        let old = folder.join("111").join("win64").join("old.exe");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, b"old build").unwrap();
        let old_mark = cache_mark(&old);
        std::fs::write(&old_mark, b"mark").unwrap();
        let two_hours_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 60 * 60);
        for path in [&old, &old_mark] {
            std::fs::File::options().write(true).open(path).unwrap().set_modified(two_hours_ago).unwrap();
        }
        let fresh_exe = folder.join("222").join("bin").join("fresh.exe");
        std::fs::create_dir_all(fresh_exe.parent().unwrap()).unwrap();
        // The executable may carry an old build's time, but its marker says a
        // session used it just now.
        std::fs::write(&fresh_exe, b"older build").unwrap();
        std::fs::File::options().write(true).open(&fresh_exe).unwrap().set_modified(two_hours_ago).unwrap();
        std::fs::write(cache_mark(&fresh_exe), b"mark").unwrap();
        let orphan = folder.join("333").join("gone.exe.myle");
        std::fs::create_dir_all(orphan.parent().unwrap()).unwrap();
        std::fs::write(&orphan, b"mark").unwrap();
        std::fs::File::options().write(true).open(&orphan).unwrap().set_modified(two_hours_ago).unwrap();

        assert_eq!(sweep_stale_cache_in(&folder, STALE_AGE), 1);
        assert!(!old.exists());
        assert!(!old_mark.exists());
        assert!(!orphan.exists(), "a marker without its executable is removed too");
        assert!(!folder.join("111").exists(), "the empty folders go too");
        assert!(fresh_exe.exists());
        assert!(cache_mark(&fresh_exe).exists());
        let _ = std::fs::remove_dir_all(folder);
    }

    /// The real folder the quests engine writes into: a copy left there by an
    /// older build has to be replaced, not refused.
    /// `cargo test live_a_stale_cache_copy_is_replaced -- --ignored --nocapture`
    #[test]
    #[ignore = "writes into this PC's real quests cache folder"]
    fn live_a_stale_cache_copy_is_replaced() {
        let root = games_folder().expect("a games folder");
        let folder = root.join("manual-test");
        std::fs::create_dir_all(&folder).unwrap();
        let target = folder.join("stale.exe");
        std::fs::write(&target, b"an older build of MYLE").unwrap();
        let source = std::env::current_exe().unwrap();
        let started = materialize_from(&source, &target).expect("a stale copy is replaced");
        let written = std::fs::metadata(&target).unwrap().len();
        let mine = std::fs::metadata(&source).unwrap().len();
        println!("cache copy {} bytes, MYLE {} bytes", written, mine);
        assert_eq!(written, mine, "the copy is this build");
        drop(started);
        let _ = std::fs::remove_dir_all(&folder);
    }
    #[test]
    fn directory_locks_refuse_reparse_points() {
        let folder = crate::test_dirs::temp_dir("discord-quests-cache-link");
        let ordinary = folder.join("ordinary");
        let link = folder.join("junction");
        std::fs::create_dir(&ordinary).unwrap();
        assert!(lock_directories(&ordinary, false).is_ok());
        assert!(Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&link)
            .arg(&ordinary)
            .output()
            .unwrap()
            .status
            .success());
        assert!(lock_directories(&link, true).is_err());
        assert!(lock_directories(&link.join("child"), true).is_err());
        assert!(!ordinary.join("child").exists());
        std::fs::remove_dir(link).unwrap();
    }
    #[test]
    fn a_program_that_is_not_running_is_not_reported_as_running() {
        assert!(!process_running("definitely-not-a-program-myle-tests.exe"));
        assert!(!process_running(""));
    }
    #[test]
    fn the_dummy_flag_is_told_apart_from_an_ordinary_start() {
        let args = vec![format!("{DUMMY_FLAG}=1"), "--title=Hades II".to_string()];
        assert!(args.iter().any(|argument| argument.as_str() == DUMMY_FLAG || argument.starts_with(&format!("{DUMMY_FLAG}="))));
        assert_eq!(value_of(&args, "--title").as_deref(), Some("Hades II"));
        assert_eq!(value_of(&args, "--parent"), None);
        let ordinary = ["--autostart".to_string()];
        assert!(!ordinary.iter().any(|argument| argument.as_str() == DUMMY_FLAG || argument.starts_with(&format!("{DUMMY_FLAG}="))));
    }
}
