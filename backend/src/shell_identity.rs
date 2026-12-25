//! Shared Windows shell identity for the app and its installer.
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PVCHF_DEFAULT, PropVariantChangeType,
};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::IShellLinkW;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::core::{GUID, Interface};
pub const APP_ID: &str = "com.thomasthanos.makeyourlifeeasier";
pub const ICON_FILE: &str = "MYLE.ico";
pub const APP_ID_KEY: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 5,
};
/// Older installations have only the executable; new ones ship a stable icon.
pub fn icon_path(exe: &Path) -> PathBuf {
    let icon = exe.with_file_name(ICON_FILE);
    if icon.is_file() { icon } else { exe.to_path_buf() }
}
pub fn set_link_identity(link: &IShellLinkW) -> windows::core::Result<()> {
    let source = PROPVARIANT::from(APP_ID);
    let mut value = PROPVARIANT::default();
    // SAFETY: valid variants, owned by this scope. SetValue copies the string.
    unsafe {
        PropVariantChangeType(&mut value, &source, PVCHF_DEFAULT, VT_LPWSTR)?;
        let properties: IPropertyStore = link.cast()?;
        properties.SetValue(&APP_ID_KEY, &value)?;
        properties.Commit()
    }
}
pub fn notify_update(path: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{
        SHCNE_UPDATEITEM, SHCNF_FLUSHNOWAIT, SHCNF_PATHW, SHChangeNotify, SHUpdateImageW, Shell_GetCachedImageIndexW,
    };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: a live NUL-terminated path; the shell copies it during the calls.
    unsafe {
        if path.extension().is_some_and(|extension| !extension.eq_ignore_ascii_case("lnk")) {
            // Windows remembers a file's icon by its path: a pinned MYLE would keep the previous picture after an update.
            SHUpdateImageW(wide.as_ptr(), 0, 0, Shell_GetCachedImageIndexW(wide.as_ptr(), 0, 0));
        }
        SHChangeNotify(SHCNE_UPDATEITEM as i32, SHCNF_PATHW | SHCNF_FLUSHNOWAIT, wide.as_ptr().cast(), std::ptr::null());
    }
}
/// Gives a window the icons drawn for its screen's scale. Tauri sets one
/// picture of 32 px, which Windows stretches or squeezes on every other one.
pub fn set_window_icon(window: &tauri::WebviewWindow) {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, SendMessageW, WM_SETICON,
    };
    /// The number `tauri-build` gives the program's icon.
    const RESOURCE: usize = 32512;
    /// One of each size, kept while the program runs: the windows use them.
    static LOADED: Mutex<Option<HashMap<i32, usize>>> = Mutex::new(None);
    let (Ok(hwnd), Ok(scale)) = (window.hwnd(), window.scale_factor()) else {
        return;
    };
    // 16 beside the title in Alt+Tab, 24 on the taskbar.
    for (kind, size) in [(ICON_SMALL, 16.0), (ICON_BIG, 24.0)] {
        let size = (size * scale).round() as i32;
        let icon = *LOADED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get_or_insert_default()
            .entry(size)
            // SAFETY: reads this program's own icon resource; null when there is none.
            .or_insert_with(|| unsafe {
                LoadImageW(GetModuleHandleW(std::ptr::null()), RESOURCE as *const u16, IMAGE_ICON, size, size, LR_DEFAULTCOLOR)
                    as usize
            });
        if icon != 0 {
            // SAFETY: a live window of this program and an icon that is never destroyed.
            unsafe { SendMessageW(hwnd.0, WM_SETICON, kind as usize, icon as isize) };
        }
    }
}
