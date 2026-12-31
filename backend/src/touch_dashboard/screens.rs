//! Which screen the dashboard goes on. Windows knows which one takes touches
//! by its digitizer; a screen's name can be wrong, and its port can change.
use std::ptr::{null, null_mut};
use serde::{Deserialize, Serialize};
use windows_sys::Win32::Foundation::{LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    DISPLAY_DEVICEW, EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows_sys::Win32::UI::Controls::{POINTER_DEVICE_INFO, POINTER_DEVICE_TYPE_TOUCH};
use windows_sys::Win32::UI::Input::Pointer::GetPointerDevices;
use windows_sys::Win32::UI::WindowsAndMessaging::EDD_GET_DEVICE_INTERFACE_NAME;

/// What the dashboard is made for: a 7" panel.
const PANEL: (u32, u32) = (1024, 600);

/// In physical pixels; left of or above the first screen the place is negative.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Screen {
    /// Windows' path of the device: the same after a restart, another one at another port.
    pub(super) id: String,
    pub(super) touch: bool,
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) width: u32,
    pub(super) height: u32,
}
impl Screen {
    fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum Pick {
    One(Screen),
    /// More than one takes touches, and the user has not said which.
    Ask(Vec<Screen>),
    None,
}
/// The one the user chose; the one that takes touches; the one it was on
/// last; one of the panel's size, whose USB cable may be the one that is out.
pub(super) fn pick(screens: &[Screen], chosen: Option<&str>, last: Option<&str>) -> Pick {
    let known = |id: Option<&str>| id.and_then(|id| screens.iter().find(|screen| screen.id == id));
    if let Some(screen) = known(chosen) {
        return Pick::One(screen.clone());
    }
    let touch: Vec<_> = screens.iter().filter(|screen| screen.touch).cloned().collect();
    if touch.len() > 1 {
        return Pick::Ask(touch);
    }
    let found = touch.first().or_else(|| known(last)).or_else(|| screens.iter().find(|screen| screen.size() == PANEL));
    found.cloned().map_or(Pick::None, Pick::One)
}
/// The screen `home` was, now: moved by Windows, or plugged in again, also at
/// another port. Never just any other: that may be the one with the game.
pub(super) fn again(home: &Screen, screens: &[Screen]) -> Option<Screen> {
    let same = screens.iter().find(|screen| screen.id == home.id);
    same.or_else(|| screens.iter().find(|screen| screen.touch && screen.size() == home.size())).cloned()
}

/// Every screen that is on, from left to right.
pub(super) fn all() -> Vec<Screen> {
    #[cfg(debug_assertions)]
    if let Some(made_up) = made_up() {
        return made_up;
    }
    let touch: Vec<HMONITOR> = devices().iter().filter(|device| device.pointerDeviceType == POINTER_DEVICE_TYPE_TOUCH).map(|device| device.monitor).collect();
    let mut monitors = Vec::<HMONITOR>::new();
    // SAFETY: the list outlives the call, which hands it to `each` one monitor at a time.
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(each), &raw mut monitors as LPARAM) };
    let mut screens: Vec<_> = monitors.into_iter().filter_map(|monitor| screen(monitor, touch.contains(&monitor))).collect();
    screens.sort_by_key(|screen| (screen.x, screen.y));
    screens
}
unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> i32 {
    // SAFETY: the list of `all`, which waits for this.
    unsafe { (*(list as *mut Vec<HMONITOR>)).push(monitor) };
    1
}
/// Debug copies only (`MYLE_COPY`): the screens in the file `MYLE_TOUCH_SCREENS`
/// names, to try plugging one in and out without touching a cable.
#[cfg(debug_assertions)]
fn made_up() -> Option<Vec<Screen>> {
    crate::one_copy::trial()?;
    serde_json::from_slice(&std::fs::read(std::env::var_os("MYLE_TOUCH_SCREENS")?).ok()?).ok()
}

fn devices() -> Vec<POINTER_DEVICE_INFO> {
    let mut count = 0;
    // SAFETY: without a list, Windows only says how many there are.
    if unsafe { GetPointerDevices(&mut count, null_mut()) } == 0 {
        return Vec::new();
    }
    // One may be plugged in between the two calls.
    count += 2;
    let mut devices = vec![POINTER_DEVICE_INFO::default(); count as usize];
    // SAFETY: `count` is the room the list has, and becomes how many came.
    if unsafe { GetPointerDevices(&mut count, devices.as_mut_ptr()) } == 0 {
        return Vec::new();
    }
    devices.truncate(count as usize);
    devices
}
fn screen(monitor: HMONITOR, touch: bool) -> Option<Screen> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: a local struct that says its own size; a monitor that is gone is refused.
    if unsafe { GetMonitorInfoW(monitor, (&raw mut info).cast::<MONITORINFO>()) } == 0 {
        return None;
    }
    let area = info.monitorInfo.rcMonitor;
    let mut device = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    // SAFETY: the name ends with a zero, as Windows gave it, and the struct says its own size.
    let named = unsafe { EnumDisplayDevicesW(info.szDevice.as_ptr(), 0, &mut device, EDD_GET_DEVICE_INTERFACE_NAME) } != 0;
    // Without a path, Windows' number for it has to do.
    let id = if named && device.DeviceID[0] != 0 { text(&device.DeviceID) } else { text(&info.szDevice) };
    Some(Screen {
        id,
        touch,
        x: area.left,
        y: area.top,
        width: u32::try_from(area.right - area.left).ok()?,
        height: u32::try_from(area.bottom - area.top).ok()?,
    })
}
fn text(units: &[u16]) -> String {
    String::from_utf16_lossy(&units[..units.iter().position(|&unit| unit == 0).unwrap_or(units.len())])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(id: &str, touch: bool, x: i32, size: (u32, u32)) -> Screen {
        Screen { id: id.into(), touch, x, y: 0, width: size.0, height: size.1 }
    }
    fn panel() -> Screen {
        screen("panel", true, -4864, PANEL)
    }
    fn game() -> Screen {
        screen("game", false, 0, (3840, 2160))
    }
    fn laptop() -> Screen {
        screen("laptop", true, 0, (1920, 1080))
    }

    #[test]
    fn the_screen_that_takes_touches_is_found_by_itself() {
        assert_eq!(pick(&[panel(), game()], None, None), Pick::One(panel()));
        assert_eq!(pick(&[laptop(), game()], None, Some("game")), Pick::One(laptop()), "touch before the last one");
        assert_eq!(pick(&[game()], None, None), Pick::None);
    }
    #[test]
    fn two_that_take_touches_are_a_question_until_one_is_chosen() {
        let both = [panel(), laptop()];
        assert_eq!(pick(&both, None, Some("panel")), Pick::Ask(both.to_vec()));
        assert_eq!(pick(&both, Some("laptop"), None), Pick::One(laptop()));
        assert_eq!(pick(&[panel(), game()], Some("laptop"), None), Pick::One(panel()), "the chosen one is not there");
        assert_eq!(pick(&[panel(), game()], Some("game"), None), Pick::One(game()), "whatever was chosen, touch or not");
    }
    #[test]
    fn without_touch_it_is_the_last_one_or_one_of_the_panels_size() {
        let mute = Screen { touch: false, ..panel() };
        assert_eq!(pick(&[game(), mute.clone()], None, None), Pick::One(mute));
        assert_eq!(pick(&[game(), screen("other", false, 0, (800, 480))], None, Some("other")), Pick::One(screen("other", false, 0, (800, 480))));
    }
    #[test]
    fn a_screen_that_went_away_is_known_when_it_comes_back() {
        let moved = Screen { x: -1024, ..panel() };
        assert_eq!(again(&panel(), &[moved.clone(), game()]), Some(moved), "Windows arranged them anew");
        let other_port = Screen { id: "panel at another port".into(), ..panel() };
        assert_eq!(again(&panel(), &[game(), other_port.clone()]), Some(other_port));
        assert_eq!(again(&panel(), &[game(), laptop()]), None, "never over the game, touch or not");
    }
    #[test]
    #[ignore = "for looking at the screens of a real PC"]
    fn what_this_pc_has() {
        for screen in all() {
            println!("{screen:?}");
        }
    }
}
