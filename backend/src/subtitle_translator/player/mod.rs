mod engine;
mod pointer;

use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, HRGN, RGN_DIFF, SetWindowRgn,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetClientRect, HWND_TOP, SW_HIDE, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SetWindowPos, ShowWindow, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
    WS_EX_NOACTIVATE,
};

use super::{ResultKind, SubtitleTranslator, enhance::ExportKind, episodes, media};
use engine::{Engine, Track};

#[derive(Default)]
pub(crate) struct PlayerState(Mutex<Option<Player>>);

struct Player {
    // Drop the decoder before its native video surface is destroyed.
    engine: Engine,
    surface: Surface,
    token: String,
    playlist: Vec<PathBuf>,
    first: usize,
    chosen_subtitle: Option<PathBuf>,
    auto_subtitles: bool,
    pending_subtitle: Option<PathBuf>,
    subtitle_file: Option<String>,
    notice: Option<String>,
    speed: f32,
    volume: i32,
    starting: bool,
}

impl PlayerState {
    fn lock(&self) -> MutexGuard<'_, Option<Player>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn use_player<T>(
        &self,
        token: &str,
        action: impl FnOnce(&mut Player) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut state = self.lock();
        let player = state
            .as_mut()
            .filter(|player| player.token == token)
            .ok_or("The player is closed.")?;
        action(player)
    }
}

struct Surface {
    handle: usize,
    parent: usize,
    window: WebviewWindow,
    previous_fullscreen: Option<bool>,
    hide_cursor: Arc<AtomicBool>,
}

impl Surface {
    async fn create(window: WebviewWindow) -> Result<Self, String> {
        let (send, receive) = tokio::sync::oneshot::channel();
        let owner = window.clone();
        window
            .run_on_main_thread(move || {
                let result = (|| {
                    let parent = owner.hwnd().map_err(|error| error.to_string())?.0 as HWND;
                    let class: Vec<u16> = "STATIC".encode_utf16().chain(Some(0)).collect();
                    // A black Win32 child receives the hardware video surface and stays clipped
                    // to the host window. The webview draws all controls outside that rectangle.
                    let handle = unsafe {
                        CreateWindowExW(
                            WS_EX_NOACTIVATE,
                            class.as_ptr(),
                            std::ptr::null(),
                            WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS | 4, // SS_BLACKRECT
                            0,
                            0,
                            1,
                            1,
                            parent,
                            null_mut(),
                            null_mut(),
                            std::ptr::null(),
                        )
                    };
                    if handle.is_null() {
                        return Err("Couldn't create the video surface.".into());
                    }
                    let hide_cursor = Arc::new(AtomicBool::new(false));
                    let page = owner.clone();
                    let tell = move |what| {
                        let _ = page.emit_to(page.label(), pointer::EVENT, what);
                    };
                    pointer::follow(handle, tell, hide_cursor.clone());
                    Ok(Self {
                        handle: handle as usize,
                        parent: parent as usize,
                        window: owner,
                        previous_fullscreen: None,
                        hide_cursor,
                    })
                })();
                let _ = send.send(result);
            })
            .map_err(|error| error.to_string())?;
        receive.await.map_err(|_| "The player window has closed.")?
    }

    fn place(&self, rect: Bounds) -> Result<(), String> {
        let handle = self.handle;
        let parent = self.parent;
        let cursor_changed =
            self.hide_cursor.swap(rect.hide_cursor, Ordering::Relaxed) != rect.hide_cursor;
        self.window
            .run_on_main_thread(move || unsafe {
                let handle = handle as HWND;
                if cursor_changed {
                    pointer::show_cursor(handle, !rect.hide_cursor);
                }
                let mut client = RECT::default();
                if GetClientRect(parent as HWND, &mut client) == 0 {
                    return;
                }
                let left = rect.left.clamp(0, client.right);
                let top = rect.top.clamp(0, client.bottom);
                let right = rect.right.clamp(0, client.right);
                let bottom = rect.bottom.clamp(0, client.bottom);
                if right > left && bottom > top {
                    let width = right - left;
                    let height = bottom - top;
                    clip_video(handle, left, top, width, height, &rect);
                    SetWindowPos(
                        handle,
                        HWND_TOP,
                        left,
                        top,
                        width,
                        height,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                } else {
                    ShowWindow(handle, SW_HIDE);
                }
            })
            .map_err(|error| error.to_string())
    }

    fn set_fullscreen(&mut self, fullscreen: bool) -> Result<(), String> {
        if fullscreen && self.previous_fullscreen.is_none() {
            let previous = self
                .window
                .is_fullscreen()
                .map_err(|error| error.to_string())?;
            self.window
                .set_fullscreen(true)
                .map_err(|error| error.to_string())?;
            self.previous_fullscreen = Some(previous);
        } else if !fullscreen && let Some(previous) = self.previous_fullscreen {
            self.window
                .set_fullscreen(previous)
                .map_err(|error| error.to_string())?;
            self.previous_fullscreen = None;
        }
        Ok(())
    }
}

// Clip the native child where the webview draws its controls, keeping the decoder's geometry fixed.
unsafe fn clip_video(handle: HWND, left: i32, top: i32, width: i32, height: i32, bounds: &Bounds) {
    unsafe {
        let mut region: HRGN = null_mut();
        for overlay in bounds.overlays.iter().take(4) {
            let x1 = overlay.left.saturating_sub(left);
            let y1 = overlay.top.saturating_sub(top);
            let x2 = overlay.right.saturating_sub(left);
            let y2 = overlay.bottom.saturating_sub(top);
            if x1.max(0) >= x2.min(width) || y1.max(0) >= y2.min(height) {
                continue;
            }
            if region.is_null() {
                region = CreateRectRgn(0, 0, width, height);
                if region.is_null() {
                    break;
                }
            }
            let diameter = overlay
                .radius
                .saturating_mul(2)
                .clamp(0, x2.saturating_sub(x1).min(y2.saturating_sub(y1)));
            let cutout = if diameter > 0 {
                CreateRoundRectRgn(x1, y1, x2, y2, diameter, diameter)
            } else {
                CreateRectRgn(x1, y1, x2, y2)
            };
            if !cutout.is_null() {
                CombineRgn(region, region, cutout, RGN_DIFF);
                DeleteObject(cutout);
            }
        }
        if SetWindowRgn(handle, region, 1) == 0 && !region.is_null() {
            DeleteObject(region); // Windows owns the region only after success.
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        let handle = self.handle;
        let _ = self.window.run_on_main_thread(move || unsafe {
            DestroyWindow(handle as HWND);
        });
        let _ = self.set_fullscreen(false);
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Bounds {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    #[serde(default)]
    overlays: Vec<OverlayBounds>,
    /// Over the video, while it plays and nothing else is on it.
    #[serde(default)]
    hide_cursor: bool,
}

#[derive(Deserialize)]
struct OverlayBounds {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    radius: i32,
}

#[derive(Deserialize)]
pub(crate) struct Selection {
    track: u32,
    version: ResultKind,
}

#[derive(Serialize)]
pub(crate) struct Playlist {
    token: String,
    paths: Vec<PathBuf>,
    index: usize,
    /// Which of `paths` have a finished enhancement.
    enhanced: Vec<bool>,
}

/// What was opened for an episode.
#[derive(Serialize)]
pub(crate) struct Opened {
    enhanced: bool,
}

/// The newest finished enhancement of each episode, where there is one. Read
/// from the disk each time, so an episode counts as soon as its export is done.
fn enhanced_versions(episodes: &[PathBuf]) -> Vec<Option<PathBuf>> {
    let mut folders: HashMap<&Path, episodes::Enhanced> = HashMap::new();
    episodes
        .iter()
        .map(|episode| {
            let folder = episode.parent()?;
            folders
                .entry(folder)
                .or_insert_with(|| episodes::Enhanced::find(folder))
                .of(episode)
                .cloned()
        })
        .collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PlayerView {
    mode: &'static str,
    position: i64,
    duration: i64,
    audio_id: i32,
    subtitle_id: i32,
    audio: Vec<Track>,
    subtitles: Vec<Track>,
    subtitle_file: Option<String>,
    notice: Option<String>,
}

fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn subtitle_rank(stem: &str, path: &Path) -> Option<(u8, u32, bool)> {
    let ass = path.extension()?.eq_ignore_ascii_case("ass")
        || path.extension()?.eq_ignore_ascii_case("ssa");
    if !ass && !path.extension()?.eq_ignore_ascii_case("srt") {
        return None;
    }
    let base = path.file_stem()?.to_str()?.to_lowercase();
    let suffix = base.strip_prefix(stem)?;
    if suffix.is_empty() {
        return Some((1, 0, ass));
    }
    let mut parts = suffix.strip_prefix('.')?.split('.');
    let language = parts.next()?;
    if !matches!(language, "el" | "ell" | "gre" | "gr" | "greek") {
        return None;
    }
    let (review, number) = match parts.next() {
        Some("reviewed") => (
            true,
            parts.next().map(str::parse).transpose().ok()?.unwrap_or(1),
        ),
        Some(version) => (false, version.parse().ok()?),
        None => (false, 1),
    };
    parts
        .next()
        .is_none()
        .then_some((if review { 3 } else { 2 }, number, ass))
}

fn find_subtitle(video: &Path) -> Option<PathBuf> {
    let folder = video.parent()?;
    let stem = video.file_stem()?.to_str()?.to_lowercase();
    let short = episodes::short_path(video);
    let short_stem = short
        .as_ref()
        .and_then(|path| path.file_stem())
        .and_then(|stem| stem.to_str())
        .map(str::to_lowercase);
    media::output_locations(folder)
        .map(|output| output.join("Subtitles"))
        .chain(std::iter::once(folder.to_owned()))
        .enumerate()
        .filter_map(|(priority, folder)| Some((priority, std::fs::read_dir(folder).ok()?)))
        .flat_map(|(priority, entries)| {
            entries
                .filter_map(Result::ok)
                .map(move |entry| (priority, entry.path()))
        })
        .filter_map(|(priority, path)| {
            let rank = subtitle_rank(&stem, &path).or_else(|| {
                short_stem
                    .as_ref()
                    .and_then(|stem| subtitle_rank(stem, &path))
            })?;
            path.is_file().then_some(((rank, Reverse(priority)), path))
        })
        .max()
        .map(|(_, path)| path)
}

fn vlc_library() -> Result<PathBuf, String> {
    ["ProgramFiles", "ProgramW6432"]
        .into_iter()
        .filter_map(|var| {
            Some(PathBuf::from(std::env::var_os(var)?).join(r"VideoLAN\VLC\libvlc.dll"))
        })
        .find(|path| path.is_file())
        .ok_or(
            "Install 64-bit VLC from Install & Update Apps to enable playback inside MYLE.".into(),
        )
}

#[tauri::command]
pub(crate) async fn subtitle_translator_player_open(
    window: WebviewWindow,
    state: State<'_, PlayerState>,
    translator: State<'_, SubtitleTranslator>,
    selection: Option<Selection>,
    enhancement: Option<ExportKind>,
) -> Result<Playlist, String> {
    let (paths, index, subtitle, auto_subtitles) = {
        let session = translator.lock();
        if let Some(kind) = enhancement {
            let path = session
                .enhancements
                .path(kind)
                .filter(|path| path.is_file())
                .ok_or("This enhancement file is unavailable.")?;
            let subtitle = if matches!(kind, ExportKind::Video) {
                session
                    .output
                    .as_ref()
                    .map(|output| {
                        output
                            .reviewed
                            .as_ref()
                            .unwrap_or(&output.original)
                            .path
                            .clone()
                    })
                    .filter(|file| file.is_file())
                    .or_else(|| find_subtitle(&session.video.as_ref()?.path))
            } else {
                None
            };
            (vec![path.to_owned()], 0, subtitle, false)
        } else {
            let output = selection
                .as_ref()
                .map(|selection| {
                    session
                        .output
                        .as_ref()
                        .filter(|output| output.track == selection.track)
                        .ok_or("Select a translated subtitle first.")
                })
                .transpose()?;
            let selected = selection.as_ref().zip(output);
            if let Some((selection, output)) =
                selected.filter(|(selection, _)| matches!(selection.version, ResultKind::Burned))
            {
                (
                    vec![output.path(selection.version)?.to_owned()],
                    0,
                    None,
                    false,
                )
            } else {
                let subtitle = selected
                    .map(|(selection, output)| output.path(selection.version).map(Path::to_owned))
                    .transpose()?;
                let (paths, index) = if let Some(folder) = &session.folder {
                    folder.playback()
                } else {
                    (
                        vec![
                            session
                                .video
                                .as_ref()
                                .ok_or("Choose a video or folder first.")?
                                .path
                                .clone(),
                        ],
                        0,
                    )
                };
                (paths, index, subtitle, true)
            }
        }
    };
    let library = vlc_library()?;
    let enhanced = {
        let paths = paths.clone();
        tauri::async_runtime::spawn_blocking(move || enhanced_versions(&paths))
            .await
            .map_err(|error| error.to_string())?
            .iter()
            .map(Option::is_some)
            .collect()
    };
    let surface = Surface::create(window).await?;
    let engine = Engine::new(&library, surface.handle)?;
    let token = uuid::Uuid::new_v4().to_string();
    let old = state.lock().replace(Player {
        token: token.clone(),
        playlist: paths.clone(),
        first: index,
        chosen_subtitle: subtitle,
        auto_subtitles,
        surface,
        engine,
        pending_subtitle: None,
        subtitle_file: None,
        notice: None,
        speed: 1.0,
        volume: 75,
        starting: false,
    });
    close(old);
    Ok(Playlist {
        token,
        paths,
        index,
        enhanced,
    })
}

/// Which episodes of the open player have a finished enhancement by now: the
/// player asks while an enhancement runs, and they appear as they are done.
#[tauri::command]
pub(crate) async fn subtitle_translator_player_enhanced(
    state: State<'_, PlayerState>,
    token: String,
) -> Result<Vec<bool>, String> {
    let paths = state.use_player(&token, |player| Ok(player.playlist.clone()))?;
    tauri::async_runtime::spawn_blocking(move || {
        enhanced_versions(&paths)
            .iter()
            .map(Option::is_some)
            .collect()
    })
    .await
    .map_err(|error| error.to_string())
}

#[tauri::command]
pub(crate) async fn subtitle_translator_player_layout(
    state: State<'_, PlayerState>,
    token: String,
    bounds: Bounds,
) -> Result<(), String> {
    state.use_player(&token, |player| player.surface.place(bounds))
}

#[tauri::command]
pub(crate) async fn subtitle_translator_player_fullscreen(
    state: State<'_, PlayerState>,
    token: String,
    fullscreen: bool,
) -> Result<(), String> {
    state.use_player(&token, |player| player.surface.set_fullscreen(fullscreen))
}

#[tauri::command]
pub(crate) async fn subtitle_translator_player_load(
    state: State<'_, PlayerState>,
    token: String,
    index: usize,
    start: i64,
    enhanced: bool,
) -> Result<Opened, String> {
    state.use_player(&token, |player| {
        // Subtitles and the place in the episode go by the episode itself: an
        // enhancement keeps its frames and times.
        let video = player
            .playlist
            .get(index)
            .ok_or("This episode is unavailable.")?;
        let version = enhanced
            .then(|| enhanced_versions(std::slice::from_ref(video)).pop().flatten())
            .flatten();
        let file = version.as_ref().unwrap_or(video);
        if !file.is_file() {
            return Err("This episode is unavailable.".into());
        }
        player.engine.load(file, start.clamp(0, 86_400_000))?;
        let opened = Opened {
            enhanced: version.is_some(),
        };
        player.pending_subtitle = (index == player.first)
            .then(|| player.chosen_subtitle.clone())
            .flatten()
            .filter(|path| path.is_file())
            .or_else(|| {
                player
                    .auto_subtitles
                    .then(|| find_subtitle(video))
                    .flatten()
            });
        player.subtitle_file = None;
        player.notice = None;
        player.starting = true;
        Ok(opened)
    })
}

#[tauri::command]
pub(crate) async fn subtitle_translator_player_status(
    state: State<'_, PlayerState>,
    token: String,
) -> Result<PlayerView, String> {
    state.use_player(&token, |player| {
        let engine = &player.engine;
        let mode = match engine.state() {
            1 | 2 => "loading",
            3 => "playing",
            4 => "paused",
            6 => "ended",
            7 => "error",
            _ => "idle",
        };
        if player.starting && mode == "playing" {
            player.starting = false;
            engine.speed(player.speed);
            engine.volume(player.volume);
            if let Some(path) = player.pending_subtitle.take() {
                match engine.add_subtitle(&path) {
                    Ok(()) => player.subtitle_file = Some(name(&path)),
                    Err(error) => player.notice = Some(error),
                }
            }
        }
        Ok(PlayerView {
            mode,
            position: engine.position(),
            duration: engine.duration(),
            audio_id: engine.track_id(true),
            subtitle_id: engine.track_id(false),
            audio: engine.tracks(true),
            subtitles: engine.tracks(false),
            subtitle_file: player.subtitle_file.clone(),
            notice: player.notice.clone(),
        })
    })
}

#[derive(Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
pub(crate) enum Control {
    Play,
    Pause,
    Seek(i64),
    Speed(f32),
    Volume(i32),
    Audio(i32),
    Subtitle(i32),
}

#[tauri::command]
pub(crate) async fn subtitle_translator_player_control(
    state: State<'_, PlayerState>,
    token: String,
    control: Control,
) -> Result<(), String> {
    state.use_player(&token, |player| {
        let engine = &player.engine;
        match control {
            Control::Play => engine.play()?,
            Control::Pause => engine.pause(),
            Control::Seek(ms) => engine.seek(ms),
            Control::Speed(speed) => {
                player.speed = speed.clamp(0.5, 2.0);
                engine.speed(player.speed);
            }
            Control::Volume(volume) => {
                player.volume = volume.clamp(0, 100);
                engine.volume(player.volume);
            }
            Control::Audio(id) => engine.select(true, id)?,
            Control::Subtitle(id) => {
                engine.select(false, id)?;
                player.subtitle_file = None;
            }
        }
        Ok(())
    })
}

#[tauri::command]
pub(crate) async fn subtitle_translator_player_import_subtitles(
    app: AppHandle,
    state: State<'_, PlayerState>,
    token: String,
) -> Result<(), String> {
    let file = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Choose subtitle file")
            .add_filter("Subtitles", &["ass", "ssa", "srt"])
            .blocking_pick_file()
    })
    .await
    .map_err(|error| error.to_string())?;
    let Some(file) = file else {
        return Ok(());
    };
    let path = file.into_path().map_err(|error| error.to_string())?;
    if !path.is_file()
        || !path.extension().is_some_and(|ext| {
            ["ass", "ssa", "srt"]
                .iter()
                .any(|kind| ext.eq_ignore_ascii_case(kind))
        })
    {
        return Err("Choose an ASS, SSA or SRT subtitle file.".into());
    }
    state.use_player(&token, |player| {
        player.engine.add_subtitle(&path)?;
        player.subtitle_file = Some(name(&path));
        player.notice = None;
        Ok(())
    })
}

#[tauri::command]
pub(crate) async fn subtitle_translator_player_close(
    state: State<'_, PlayerState>,
    token: String,
) -> Result<(), String> {
    let player = {
        let mut slot = state.lock();
        if slot.as_ref().is_some_and(|player| player.token == token) {
            slot.take()
        } else {
            None
        }
    };
    close(player);
    Ok(())
}

/// Takes the video off the page at once. Ending the playback can wait for the
/// decoder, and nobody has to wait for that.
fn close(player: Option<Player>) {
    if let Some(player) = player {
        let _ = player.surface.place(Bounds::default());
        std::thread::spawn(move || drop(player));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropdown_clip_leaves_video_visible_at_the_rounded_corners() {
        use windows_sys::Win32::Graphics::Gdi::{GetWindowRgn, PtInRegion};
        use windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP;

        let class: Vec<u16> = "STATIC".encode_utf16().chain(Some(0)).collect();
        let host = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                240,
                160,
                null_mut(),
                null_mut(),
                null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!host.is_null());
        let region = unsafe { CreateRectRgn(0, 0, 0, 0) };
        assert!(!region.is_null());
        let bounds = Bounds {
            overlays: vec![
                OverlayBounds {
                    left: 50,
                    top: 50,
                    right: 130,
                    bottom: 150,
                    radius: 10,
                },
                OverlayBounds {
                    left: 10,
                    top: 150,
                    right: 250,
                    bottom: 170,
                    radius: 4,
                },
            ],
            ..Bounds::default()
        };
        let (got_region, outside, corner, menu, controls) = unsafe {
            clip_video(host, 10, 10, 240, 160, &bounds);
            let result = (
                GetWindowRgn(host, region),
                PtInRegion(region, 35, 55),
                PtInRegion(region, 40, 40),
                PtInRegion(region, 60, 55),
                PtInRegion(region, 15, 145),
            );
            DeleteObject(region);
            DestroyWindow(host);
            result
        };
        assert_ne!(got_region, 0);
        assert_eq!((outside, corner, menu, controls), (1, 1, 0, 0));
    }

    /// A page's window with the video's surface in it, as `Surface::create` makes it.
    fn surface_in_a_window(visible: bool) -> (HWND, HWND) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
        };
        let class: Vec<u16> = "STATIC".encode_utf16().chain(Some(0)).collect();
        let make = |extended, style, parent| unsafe {
            CreateWindowExW(
                extended,
                class.as_ptr(),
                std::ptr::null(),
                style | if visible { WS_VISIBLE } else { 0 },
                0,
                0,
                320,
                180,
                parent,
                null_mut(),
                null_mut(),
                std::ptr::null(),
            )
        };
        let window = make(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            WS_POPUP | WS_CLIPCHILDREN,
            null_mut(),
        );
        let surface = make(
            WS_EX_NOACTIVATE,
            WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS | 4,
            window,
        );
        assert!(!window.is_null() && !surface.is_null());
        (window, surface)
    }

    #[test]
    fn the_page_hears_of_clicks_and_moves_over_the_video() {
        use std::cell::RefCell;
        use std::rc::Rc;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            HTCLIENT, SendMessageW, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
            WM_NCHITTEST,
        };
        let (window, surface) = surface_in_a_window(false);
        let heard = Rc::new(RefCell::new(Vec::new()));
        let hear = heard.clone();
        pointer::follow(
            surface,
            move |what| hear.borrow_mut().push(what),
            Arc::default(),
        );
        let send = |message, at| unsafe { SendMessageW(surface, message, 0, at) };
        assert_eq!(send(WM_NCHITTEST, 0), HTCLIENT as isize);
        // A move that goes nowhere comes when only the picture changed.
        for at in [5, 5, 6] {
            send(WM_MOUSEMOVE, at);
        }
        assert_eq!(heard.take(), ["move", "move"]);
        // Windows sends a double click as press, release, double, release.
        for message in [WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDBLCLK, WM_LBUTTONUP] {
            send(message, 6);
        }
        assert_eq!(heard.take(), ["click", "double"]);
        // A button pressed elsewhere and released here is not a click.
        send(WM_LBUTTONUP, 6);
        assert!(heard.take().is_empty());
        unsafe { DestroyWindow(window) };
        assert_eq!(Rc::strong_count(&heard), 1, "freed with the window");
    }

    #[test]
    #[ignore = "shows a small window with the installed VLC and a local MKV for a moment"]
    fn the_mouse_reaches_the_surface_through_vlcs_window() {
        use std::time::{Duration, Instant};
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, GW_CHILD, GetWindow, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
            WindowFromPoint,
        };
        let video =
            PathBuf::from(std::env::var_os("MYLE_TEST_SUBTITLE_VIDEO").expect("sample MKV"));
        let (window, surface) = surface_in_a_window(true);
        pointer::follow(surface, |_| {}, Arc::default());
        let pump = |until: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(10);
            while !until() && Instant::now() < deadline {
                let mut message = MSG::default();
                unsafe {
                    while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                        TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            until()
        };
        let engine = Engine::new(&vlc_library().unwrap(), surface as usize).unwrap();
        engine.volume(0);
        engine.load(&video, 60_000).unwrap();
        assert!(pump(&|| engine.position() > 60_000
            && !unsafe { GetWindow(surface, GW_CHILD) }.is_null()));
        let under = unsafe { WindowFromPoint(POINT { x: 160, y: 90 }) };
        let reached = under == surface;
        let close = std::thread::spawn(move || drop(engine));
        pump(&|| close.is_finished());
        close.join().unwrap();
        unsafe { DestroyWindow(window) };
        assert!(reached, "VLC's window kept the mouse");
    }

    #[test]
    fn finished_enhancements_are_offered_beside_their_episodes() {
        let root = crate::test_dirs::temp_dir("player-enhanced");
        let output = media::output_folder(&root);
        std::fs::create_dir_all(&output).unwrap();
        let episodes = ["Show - 01.mkv", "Show - 02.mkv"].map(|name| root.join(name));
        assert_eq!(enhanced_versions(&episodes), [None, None]);
        let export = output.join("Show - 02.enhanced.1080p.mkv");
        std::fs::write(&export, b"video").unwrap();
        assert_eq!(enhanced_versions(&episodes), [None, Some(export.clone())]);
        // An export opened by itself has no enhancement of its own.
        assert_eq!(enhanced_versions(&[export]), [None]);
    }

    #[test]
    fn finds_reviewed_greek_exports_for_only_the_matching_episode() {
        let root = crate::test_dirs::temp_dir("player-subtitles");
        let video = root.join("Wangan Midnight - 07 - Highway.mkv");
        let nested = media::subtitles_folder(&root);
        std::fs::create_dir_all(&nested).unwrap();
        let reviewed = nested.join("Wangan Midnight - 07.el.reviewed.2.ass");
        for path in [
            reviewed.clone(),
            nested.join("Wangan Midnight - 07.el.reviewed.ass"),
            nested.join("Wangan Midnight - 07.el.ass"),
            nested.join("Wangan Midnight - 08.el.reviewed.3.ass"),
            root.join("Wangan Midnight - 07 - Highway.srt"),
        ] {
            std::fs::write(path, "subtitle").unwrap();
        }
        assert_eq!(find_subtitle(&video), Some(reviewed));
        assert!(find_subtitle(&root.join("Wangan Midnight - 09.mkv")).is_none());
    }

    #[test]
    #[ignore = "uses the installed 64-bit VLC runtime and local MKV"]
    fn plays_a_local_mkv_and_attaches_its_greek_subtitles() {
        use std::time::{Duration, Instant};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage, WS_POPUP,
        };
        let video =
            PathBuf::from(std::env::var_os("MYLE_TEST_SUBTITLE_VIDEO").expect("sample MKV"));
        let subtitle = find_subtitle(&video).expect("existing Greek subtitles for the sample");
        let class: Vec<u16> = "STATIC".encode_utf16().chain(Some(0)).collect();
        let host = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP | WS_CLIPCHILDREN,
                0,
                0,
                640,
                360,
                null_mut(),
                null_mut(),
                null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!host.is_null());
        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) {
                unsafe {
                    DestroyWindow(self.0);
                }
            }
        }
        let _host = TestWindow(host);
        let engine = Engine::new(&vlc_library().unwrap(), host as usize).unwrap();
        engine.volume(0);
        engine.load(&video, 12000).unwrap();
        let wait_until = |ready: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(8);
            while Instant::now() < deadline {
                let mut message = MSG::default();
                unsafe {
                    while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                        TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
                if ready() {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            false
        };
        let started = wait_until(&|| engine.state() == 3 && engine.position() >= 12000);
        let before = engine.tracks(false).len();
        let subtitles = started
            && engine.add_subtitle(&subtitle).is_ok()
            && wait_until(&|| engine.tracks(false).len() > before && engine.track_id(false) != -1);
        let seeked = if started {
            engine.seek(30000);
            engine.speed(1.25);
            wait_until(&|| engine.position() >= 30000)
        } else {
            false
        };
        let paused = if started {
            engine.pause();
            wait_until(&|| engine.state() == 4)
        } else {
            false
        };
        let close = std::thread::spawn(move || drop(engine));
        assert!(
            wait_until(&|| close.is_finished()),
            "Playback did not close"
        );
        close.join().unwrap();
        assert!(started, "Playback did not resume at the saved time");
        assert!(subtitles, "The Greek subtitle track did not load");
        assert!(seeked, "Seek did not finish");
        assert!(paused, "Playback did not pause");
    }
}
