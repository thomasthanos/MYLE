//! The mouse over the video. The video is a window of its own in front of the
//! page, so the page never sees the pointer there. This tells it: a click
//! pauses, a double click changes fullscreen, and a move shows the cursor or,
//! low in the picture, the bar with the controls.
//! VLC's own window is disabled, so everything arrives at the surface under it.

use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetCursorPos, GetParent, HTCLIENT, IDC_ARROW, LoadCursorW, SetCursor,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY, WM_NCHITTEST,
    WM_SETCURSOR, WindowFromPoint,
};

pub(super) const EVENT: &str = "subtitle-player-pointer";
const ID: usize = 1;
/// A mouse can move a thousand times a second; the page is told this often.
const MOVES_EVERY: Duration = Duration::from_millis(100);

/// What the page wants of the pointer now.
pub(super) struct Wishes {
    pub hide_cursor: AtomicBool,
    /// From this height on, in the surface's pixels, a move is for the bar.
    pub bar_from: AtomicI32,
}

impl Default for Wishes {
    fn default() -> Self {
        Self { hide_cursor: AtomicBool::new(false), bar_from: AtomicI32::new(i32::MAX) }
    }
}

/// The move that was told last: when, and whether it was low.
#[derive(Default)]
struct Moves(Cell<Option<(Instant, bool)>>);

impl Moves {
    /// What to tell of a move, if anything: into or out of the bar's part at once, others now and then.
    fn next(&self, now: Instant, low: bool) -> Option<&'static str> {
        if self.0.get().is_some_and(|(at, before)| before == low && now.duration_since(at) < MOVES_EVERY) {
            return None;
        }
        self.0.set(Some((now, low)));
        Some(if low { "low" } else { "move" })
    }
}

struct Pointer {
    tell: Box<dyn Fn(&'static str)>,
    at: Cell<Option<LPARAM>>,
    moves: Moves,
    /// The button went down here: its release is a click.
    pressed: Cell<bool>,
    wishes: Arc<Wishes>,
}

/// Call on the thread that made `surface`. `tell` gets "move", "low", "click" and "double".
pub(super) fn follow(
    surface: HWND,
    tell: impl Fn(&'static str) + 'static,
    wishes: Arc<Wishes>,
) {
    let pointer = Box::into_raw(Box::new(Pointer {
        tell: Box::new(tell),
        at: Cell::new(None),
        moves: Moves::default(),
        pressed: Cell::new(false),
        wishes,
    }));
    // SAFETY: the surface belongs to this thread. It gives the box back when it
    // is destroyed; without the subclass it is freed here.
    unsafe {
        if SetWindowSubclass(surface, Some(messages), ID, pointer as usize) == 0 {
            drop(Box::from_raw(pointer));
        }
    }
}

/// Changes the cursor now if it is over the video; otherwise the next move does.
/// SAFETY: call on the thread of `surface`.
pub(super) unsafe fn show_cursor(surface: HWND, visible: bool) {
    unsafe {
        let mut point = POINT::default();
        if GetCursorPos(&mut point) != 0 && WindowFromPoint(point) == surface {
            SetCursor(cursor(visible));
        }
    }
}

unsafe fn cursor(visible: bool) -> windows_sys::Win32::UI::WindowsAndMessaging::HCURSOR {
    if visible {
        unsafe { LoadCursorW(std::ptr::null_mut(), IDC_ARROW) }
    } else {
        std::ptr::null_mut()
    }
}

/// Keys belong to the page (Esc, Space, the arrows), also after a click here.
unsafe fn focus_page(surface: HWND) {
    unsafe {
        let class: Vec<u16> = "WRY_WEBVIEW".encode_utf16().chain(Some(0)).collect();
        let page = FindWindowExW(
            GetParent(surface),
            std::ptr::null_mut(),
            class.as_ptr(),
            std::ptr::null(),
        );
        if !page.is_null() {
            SetFocus(page);
        }
    }
}

unsafe extern "system" fn messages(
    surface: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: the box lives until WM_NCDESTROY, the last message.
    let pointer = unsafe { &*(data as *const Pointer) };
    match message {
        // A static control lets the mouse through to what is behind it.
        WM_NCHITTEST => return HTCLIENT as LRESULT,
        WM_SETCURSOR => {
            // SAFETY: a system cursor, or none.
            unsafe { SetCursor(cursor(!pointer.wishes.hide_cursor.load(Ordering::Relaxed))) };
            return 1;
        }
        // Windows also sends a move when something changes under a still pointer.
        WM_MOUSEMOVE if pointer.at.replace(Some(lparam)) != Some(lparam) => {
            let y = i32::from((lparam >> 16) as i16);
            if let Some(what) = pointer.moves.next(Instant::now(), y >= pointer.wishes.bar_from.load(Ordering::Relaxed)) {
                (pointer.tell)(what);
            }
        }
        WM_LBUTTONDOWN => {
            pointer.pressed.set(true);
            // SAFETY: the surface and its parent belong to this thread.
            unsafe { focus_page(surface) };
        }
        WM_LBUTTONUP if pointer.pressed.replace(false) => (pointer.tell)("click"),
        // Comes in place of the second press; its release is not another click.
        WM_LBUTTONDBLCLK => (pointer.tell)("double"),
        WM_NCDESTROY => {
            // SAFETY: nothing comes after this message, so the box has one owner again.
            unsafe {
                RemoveWindowSubclass(surface, Some(messages), ID);
                drop(Box::from_raw(data as *mut Pointer));
            }
        }
        _ => {}
    }
    // SAFETY: the arguments Windows gave.
    unsafe { DefSubclassProc(surface, message, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_hears_at_once_of_the_bars_part_and_seldom_of_the_rest() {
        let moves = Moves::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(moves.next(at(0), false), Some("move"));
        assert_eq!((1..100).filter_map(|ms| moves.next(at(ms), false)).count(), 0);
        assert_eq!(moves.next(at(100), false), Some("move"));
        assert_eq!(moves.next(at(101), true), Some("low"), "into the bar's part");
        assert_eq!(moves.next(at(102), true), None);
        assert_eq!(moves.next(at(103), false), Some("move"), "and out of it");
        assert_eq!(Wishes::default().bar_from.into_inner(), i32::MAX, "nothing is low before the page says so");
    }
}
