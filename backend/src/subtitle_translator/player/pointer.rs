//! The mouse over the video. The video is a window of its own in front of the
//! page, so the page never sees the pointer there. This tells it: a click
//! pauses, a double click changes fullscreen, and a move brings the controls.
//! VLC's own window is disabled, so everything arrives at the surface under it.

use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{Emitter, WebviewWindow};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetCursorPos, GetParent, HTCLIENT, IDC_ARROW, LoadCursorW, SetCursor,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY, WM_NCHITTEST,
    WM_SETCURSOR, WindowFromPoint,
};

const EVENT: &str = "subtitle-player-pointer";
const ID: usize = 1;

struct Pointer {
    window: WebviewWindow,
    at: Cell<Option<LPARAM>>,
    /// The button went down here: its release is a click.
    pressed: Cell<bool>,
    hide_cursor: Arc<AtomicBool>,
}

impl Pointer {
    fn tell(&self, what: &str) {
        let _ = self.window.emit_to(self.window.label(), EVENT, what);
    }
}

/// Call on the thread that made `surface`.
pub(super) fn follow(surface: HWND, window: WebviewWindow, hide_cursor: Arc<AtomicBool>) {
    let pointer = Box::into_raw(Box::new(Pointer {
        window,
        at: Cell::new(None),
        pressed: Cell::new(false),
        hide_cursor,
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
            unsafe { SetCursor(cursor(!pointer.hide_cursor.load(Ordering::Relaxed))) };
            return 1;
        }
        // Windows also sends a move when something changes under a still pointer.
        WM_MOUSEMOVE if pointer.at.replace(Some(lparam)) != Some(lparam) => pointer.tell("move"),
        WM_LBUTTONDOWN => {
            pointer.pressed.set(true);
            // SAFETY: the surface and its parent belong to this thread.
            unsafe { focus_page(surface) };
        }
        WM_LBUTTONUP if pointer.pressed.replace(false) => pointer.tell("click"),
        // Comes in place of the second press; its release is not another click.
        WM_LBUTTONDBLCLK => pointer.tell("double"),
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
