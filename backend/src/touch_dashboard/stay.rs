//! Keeps the panel on its screen. When that is unplugged, Windows would move
//! the window to another one, over the game: it is hidden in the same step,
//! and comes back with its screen. It can also be put away by hand.
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU8, Ordering};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use super::screens::{self, Screen};
use super::store;

/// Its timer on the panel.
pub(super) const LOOK: usize = 0x4D59_4C48;
/// While Windows arranges its screens anew, for a while; and while the screen is gone.
const SOON: u32 = 100;
const SOON_TIMES: u8 = 25;
const NOW_AND_THEN: u32 = 1000;
const NOT_THERE: &str = "The touch screen is not connected. The dashboard comes back with it.";

/// Why the panel is not to be seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[repr(u8)]
pub(super) enum Away {
    /// By hand; until it is called again.
    PutAway = 1,
    /// Its screen is gone; until that is back.
    NoScreen = 2,
}
static AWAY: AtomicU8 = AtomicU8::new(0);
/// `None` while it can be seen, or is no panel.
pub(super) fn away() -> Option<Away> {
    match AWAY.load(Ordering::SeqCst) {
        1 => Some(Away::PutAway),
        2 => Some(Away::NoScreen),
        _ => None,
    }
}
pub(super) fn set_away(away: Option<Away>) {
    AWAY.store(away.map_or(0, |away| away as u8), Ordering::SeqCst);
}

/// On the UI thread, with the guard it is part of.
pub(super) struct Stay {
    panel: HWND,
    home: RefCell<Screen>,
    /// The move that is going on is ours.
    ours: Cell<bool>,
    soon: Cell<u8>,
}
impl Stay {
    pub(super) fn new(panel: HWND, home: Screen) -> Self {
        set_away(None);
        Self { panel, home: RefCell::new(home), ours: Cell::new(false), soon: Cell::new(0) }
    }

    /// To its place, over everything there, and not activated. Moving to a
    /// screen with another scale makes Windows ask for another size, so it is
    /// given again once it is there.
    pub(super) fn place(&self, show: bool) -> Result<(), String> {
        let home = self.home.borrow().clone();
        let size = (home.width as i32, home.height as i32);
        let flags = SWP_NOACTIVATE | if show { SWP_SHOWWINDOW } else { 0 };
        self.ours.set(true);
        let there = (0..3).any(|_| {
            let mut now = RECT::default();
            // SAFETY: a window of this thread, and a local.
            unsafe {
                SetWindowPos(self.panel, HWND_TOPMOST, home.x, home.y, size.0, size.1, flags);
                GetWindowRect(self.panel, &mut now);
            }
            (now.left, now.top, now.right - now.left, now.bottom - now.top) == (home.x, home.y, size.0, size.1)
        });
        self.ours.set(false);
        there.then_some(()).ok_or_else(|| "Windows did not let the dashboard fill the touch screen.".into())
    }
    fn hide(&self, why: Away) {
        set_away(Some(why));
        let flags = SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        // SAFETY: a window of this thread.
        unsafe { SetWindowPos(self.panel, std::ptr::null_mut(), 0, 0, 0, 0, flags) };
    }
    pub(super) fn put_away(&self) {
        if away().is_none() {
            self.hide(Away::PutAway);
        }
    }
    /// Called for: to the front, from wherever it is.
    pub(super) fn come(&self) -> Result<(), String> {
        let Some(home) = screens::again(&self.home.borrow(), &screens::all()) else {
            set_away(Some(Away::NoScreen));
            self.look_every(NOW_AND_THEN);
            return Err(NOT_THERE.into());
        };
        self.move_to(home)
    }
    fn move_to(&self, home: Screen) -> Result<(), String> {
        if self.home.replace(home.clone()).id != home.id {
            // Plugged in at another port.
            let _ = store::change(|settings| settings.last = Some(home.id));
        }
        set_away(None);
        self.place(true)
    }

    /// Windows is about to change where the panel is (`WM_WINDOWPOSCHANGING`).
    pub(super) fn about_to_move(&self, change: &mut WINDOWPOS) {
        if self.ours.get() || !leaves(&self.home.borrow(), change) {
            return;
        }
        // Not even for a moment on another screen.
        change.flags = change.flags & !SWP_SHOWWINDOW | SWP_HIDEWINDOW;
        if away().is_none() {
            set_away(Some(Away::NoScreen));
        }
        self.look_soon();
    }
    /// The screens changed (`WM_DISPLAYCHANGE`), or are about to.
    pub(super) fn look_soon(&self) {
        self.soon.set(SOON_TIMES);
        self.look_every(SOON);
    }
    fn look_every(&self, wait: u32) {
        // SAFETY: a timer of our own window; the same number replaces the one before.
        unsafe { SetTimer(self.panel, LOOK, wait, None) };
    }
    /// The timer: is the screen there, and is the panel on it?
    pub(super) fn look(&self) {
        let now = screens::again(&self.home.borrow(), &screens::all());
        match (now, away()) {
            (Some(now), None) if now != *self.home.borrow() => drop(self.move_to(now)),
            (Some(now), Some(Away::NoScreen)) => drop(self.move_to(now)),
            (None, None) => self.hide(Away::NoScreen),
            _ => {}
        }
        match self.soon.get() {
            0 | 1 if away() == Some(Away::NoScreen) => self.look_every(NOW_AND_THEN),
            // SAFETY: as above.
            0 | 1 => drop(unsafe { KillTimer(self.panel, LOOK) }),
            _ => {}
        }
        self.soon.set(self.soon.get().saturating_sub(1));
    }
}

/// Whether the change takes the window off its screen.
fn leaves(home: &Screen, change: &WINDOWPOS) -> bool {
    let moves = change.flags & SWP_NOMOVE == 0 && (change.x, change.y) != (home.x, home.y);
    let grows = change.flags & SWP_NOSIZE == 0 && (change.cx, change.cy) != (home.width as i32, home.height as i32);
    moves || grows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_change_of_place_or_size_leaves_the_screen() {
        let home = Screen { id: "panel".into(), touch: true, x: -4864, y: 996, width: 1024, height: 600 };
        let change = |x, y, cx, cy, flags| WINDOWPOS { x, y, cx, cy, flags, ..Default::default() };
        assert!(!leaves(&home, &change(-4864, 996, 1024, 600, 0)));
        assert!(!leaves(&home, &change(0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE)), "raised, or its frame drawn again");
        assert!(leaves(&home, &change(0, 0, 1024, 600, 0)), "over the game");
        assert!(leaves(&home, &change(0, 0, 0, 0, SWP_NOSIZE)));
        assert!(leaves(&home, &change(-4864, 996, 1536, 900, 0)), "another scale");
    }
}
