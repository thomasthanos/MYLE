use std::ffi::{CStr, CString, c_char, c_void};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::null_mut;

use serde::Serialize;
use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
    LoadLibraryExW,
};

type Handle = *mut c_void;

#[repr(C)]
struct Description {
    id: i32,
    name: *const c_char,
    next: *const Description,
}

#[derive(Serialize)]
pub(super) struct Track {
    id: i32,
    name: String,
}

struct Library(usize);

impl Drop for Library {
    fn drop(&mut self) {
        unsafe { FreeLibrary(self.0 as HMODULE) };
    }
}

macro_rules! api {
    ($($name:ident => $symbol:literal: $signature:ty),+ $(,)?) => {
        struct Api {
            $($name: $signature,)+
            _library: Library,
        }

        impl Api {
            fn open(path: &Path) -> Result<Self, String> {
                let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
                // Search beside the installed libVLC DLL and in the Windows DLL directories.
                let module = unsafe {
                    LoadLibraryExW(path.as_ptr(), null_mut(),
                        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS)
                };
                if module.is_null() {
                    return Err("The player needs the 64-bit VLC playback engine. Install VLC from Install & Update Apps.".into());
                }
                let library = Library(module as usize);
                Ok(Self {
                    $($name: {
                        let address = unsafe {
                            GetProcAddress(module, concat!($symbol, "\0").as_ptr())
                        }.ok_or("Update VLC to install a compatible playback engine.")?;
                        // The signatures below follow the libVLC 3 public headers.
                        unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, $signature>(address) }
                    },)+
                    _library: library,
                })
            }
        }
    };
}

api! {
    new => "libvlc_new": unsafe extern "C" fn(i32, *const *const c_char) -> Handle,
    release => "libvlc_release": unsafe extern "C" fn(Handle),
    make_player => "libvlc_media_player_new": unsafe extern "C" fn(Handle) -> Handle,
    release_player => "libvlc_media_player_release": unsafe extern "C" fn(Handle),
    make_media => "libvlc_media_new_path": unsafe extern "C" fn(Handle, *const c_char) -> Handle,
    option => "libvlc_media_add_option": unsafe extern "C" fn(Handle, *const c_char),
    release_media => "libvlc_media_release": unsafe extern "C" fn(Handle),
    media => "libvlc_media_player_set_media": unsafe extern "C" fn(Handle, Handle),
    hwnd => "libvlc_media_player_set_hwnd": unsafe extern "C" fn(Handle, Handle),
    key_input => "libvlc_video_set_key_input": unsafe extern "C" fn(Handle, u32),
    mouse_input => "libvlc_video_set_mouse_input": unsafe extern "C" fn(Handle, u32),
    play => "libvlc_media_player_play": unsafe extern "C" fn(Handle) -> i32,
    paused => "libvlc_media_player_set_pause": unsafe extern "C" fn(Handle, i32),
    stop => "libvlc_media_player_stop": unsafe extern "C" fn(Handle),
    state => "libvlc_media_player_get_state": unsafe extern "C" fn(Handle) -> i32,
    position => "libvlc_media_player_get_time": unsafe extern "C" fn(Handle) -> i64,
    duration => "libvlc_media_player_get_length": unsafe extern "C" fn(Handle) -> i64,
    seek => "libvlc_media_player_set_time": unsafe extern "C" fn(Handle, i64),
    speed => "libvlc_media_player_set_rate": unsafe extern "C" fn(Handle, f32) -> i32,
    volume => "libvlc_audio_set_volume": unsafe extern "C" fn(Handle, i32) -> i32,
    add_subtitle => "libvlc_media_player_add_slave": unsafe extern "C" fn(Handle, i32, *const c_char, bool) -> i32,
    audio => "libvlc_audio_get_track": unsafe extern "C" fn(Handle) -> i32,
    subtitle => "libvlc_video_get_spu": unsafe extern "C" fn(Handle) -> i32,
    set_audio => "libvlc_audio_set_track": unsafe extern "C" fn(Handle, i32) -> i32,
    set_subtitle => "libvlc_video_set_spu": unsafe extern "C" fn(Handle, i32) -> i32,
    audio_tracks => "libvlc_audio_get_track_description": unsafe extern "C" fn(Handle) -> *const Description,
    subtitle_tracks => "libvlc_video_get_spu_description": unsafe extern "C" fn(Handle) -> *const Description,
    free_tracks => "libvlc_track_description_list_release": unsafe extern "C" fn(*const Description),
}

pub(super) struct Engine {
    api: Api,
    instance: usize,
    player: usize,
}

impl Engine {
    pub fn new(library: &Path, surface: usize) -> Result<Self, String> {
        let api = Api::open(library)?;
        let args = [
            c"--no-video-title-show",
            c"--no-osd",
            c"--no-sub-autodetect-file",
            c"--quiet",
        ]
        .map(CStr::as_ptr);
        let instance = unsafe { (api.new)(args.len() as i32, args.as_ptr()) };
        if instance.is_null() {
            return Err("The VLC playback engine could not initialize.".into());
        }
        let player = unsafe { (api.make_player)(instance) };
        if player.is_null() {
            unsafe { (api.release)(instance) };
            return Err("The playback engine could not create a player.".into());
        }
        unsafe {
            (api.hwnd)(player, surface as Handle);
            (api.key_input)(player, 0);
            (api.mouse_input)(player, 0);
        }
        Ok(Self {
            api,
            instance: instance as usize,
            player: player as usize,
        })
    }

    fn handle(&self) -> Handle {
        self.player as Handle
    }

    pub fn load(&self, path: &Path, start: i64) -> Result<(), String> {
        let path = CString::new(
            path.to_str()
                .ok_or("This video path is not valid Unicode.")?,
        )
        .map_err(|_| "The video path is invalid.")?;
        let media = unsafe { (self.api.make_media)(self.instance as Handle, path.as_ptr()) };
        if media.is_null() {
            return Err("The playback engine could not open this video.".into());
        }
        unsafe {
            (self.api.stop)(self.handle());
            if start > 0 {
                let start = CString::new(format!(":start-time={:.3}", start as f64 / 1000.0))
                    .expect("numeric time");
                (self.api.option)(media, start.as_ptr());
            }
            (self.api.media)(self.handle(), media);
            (self.api.release_media)(media);
        }
        self.play()
    }

    pub fn play(&self) -> Result<(), String> {
        (unsafe { (self.api.play)(self.handle()) } == 0)
            .then_some(())
            .ok_or("The video could not start.".into())
    }
    pub fn pause(&self) {
        unsafe { (self.api.paused)(self.handle(), 1) }
    }
    pub fn state(&self) -> i32 {
        unsafe { (self.api.state)(self.handle()) }
    }
    pub fn position(&self) -> i64 {
        unsafe { (self.api.position)(self.handle()) }.max(0)
    }
    pub fn duration(&self) -> i64 {
        unsafe { (self.api.duration)(self.handle()) }.max(0)
    }
    pub fn seek(&self, ms: i64) {
        unsafe { (self.api.seek)(self.handle(), ms.clamp(0, self.duration())) }
    }
    pub fn speed(&self, speed: f32) {
        unsafe { (self.api.speed)(self.handle(), speed) };
    }
    pub fn volume(&self, volume: i32) {
        unsafe { (self.api.volume)(self.handle(), volume) };
    }

    pub fn add_subtitle(&self, path: &Path) -> Result<(), String> {
        let url = tauri::Url::from_file_path(path).map_err(|_| "Invalid subtitle path.")?;
        let uri = CString::new(url.as_str()).map_err(|_| "Invalid subtitle path.")?;
        (unsafe { (self.api.add_subtitle)(self.handle(), 0, uri.as_ptr(), true) } == 0)
            .then_some(())
            .ok_or("Could not load this subtitle file.".into())
    }

    pub fn track_id(&self, audio: bool) -> i32 {
        unsafe {
            if audio {
                (self.api.audio)(self.handle())
            } else {
                (self.api.subtitle)(self.handle())
            }
        }
    }

    pub fn tracks(&self, audio: bool) -> Vec<Track> {
        let head = unsafe {
            if audio {
                (self.api.audio_tracks)(self.handle())
            } else {
                (self.api.subtitle_tracks)(self.handle())
            }
        };
        let mut next = head;
        let mut tracks = Vec::new();
        unsafe {
            while let Some(description) = next.as_ref() {
                let name = if description.name.is_null() {
                    "Unknown track".into()
                } else {
                    CStr::from_ptr(description.name)
                        .to_string_lossy()
                        .into_owned()
                };
                tracks.push(Track {
                    id: description.id,
                    name,
                });
                next = description.next;
            }
            if !head.is_null() {
                (self.api.free_tracks)(head);
            }
        }
        tracks
    }

    pub fn select(&self, audio: bool, id: i32) -> Result<(), String> {
        let result = unsafe {
            if audio {
                (self.api.set_audio)(self.handle(), id)
            } else {
                (self.api.set_subtitle)(self.handle(), id)
            }
        };
        (result == 0)
            .then_some(())
            .ok_or("This track is unavailable.".into())
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe {
            (self.api.stop)(self.handle());
            (self.api.release_player)(self.handle());
            (self.api.release)(self.instance as Handle);
        }
    }
}
