//! Leaves the mouse cursor as it was before a touch.
//!
//! There is one cursor for all screens, and a touch on the panel does three
//! things to it: Windows hides it, takes it to the panel, and WebView2 gives
//! it another shape, or none, wherever it is. That stays until the mouse
//! moves. So for as long as somebody touches, a thread of its own looks every
//! millisecond: it takes the cursor back to its place, and makes a small move
//! there, which gives it back to the program under it.
//!
//! A game that hides the cursor, or has the whole screen, gets no such move.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::thread::{JoinHandle, park, park_timeout, sleep};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT, SendInput};
use windows_sys::Win32::UI::WindowsAndMessaging::{CURSOR_SHOWING, CURSORINFO, GetCursorInfo, GetWindowRect, SetCursorPos};
use super::trace;

/// How often it looks while somebody touches, and otherwise: just enough to know how the cursor was before.
const TOUCHED: Duration = Duration::from_millis(1);
const UNTOUCHED: Duration = Duration::from_millis(50);
/// Windows and WebView2 may do something a little after the finger has left.
const SETTLED: Duration = Duration::from_millis(250);
/// The small moves, in pixels: one while the finger is down, and then further until it helps. The two halves of a move
/// must not come at once, or Windows takes them for none.
const UNDER_THE_FINGER: (i32, Duration) = (1, Duration::from_millis(3));
const AFTERWARDS: [i32; 6] = [1, 2, 4, 8, 8, 8];
const HALF_AFTERWARDS: Duration = Duration::from_millis(16);
/// Between a move and the next.
const PAUSE: Duration = Duration::from_millis(4);
/// A cursor that nobody touched and that is hidden this long is hidden by a program.
const HIDDEN_BY_A_PROGRAM: Duration = Duration::from_secs(1);

/// What the guard on the UI thread tells the thread below.
struct Told {
    panel: usize,
    begun: Instant,
    in_sight: AtomicBool,
    /// In edit: the cursor may be on the panel.
    free: AtomicBool,
    fingers: AtomicU32,
    /// The last sign of a finger, in milliseconds since `begun`; 0 before the first.
    touched: AtomicU64,
    end: AtomicBool,
}
pub(super) struct Keeper {
    told: Arc<Told>,
    thread: Option<JoinHandle<()>>,
}
impl Keeper {
    pub(super) fn new(panel: HWND) -> Self {
        let told = Arc::new(Told {
            panel: panel as usize,
            begun: Instant::now(),
            in_sight: AtomicBool::new(false),
            free: AtomicBool::new(false),
            fingers: AtomicU32::new(0),
            touched: AtomicU64::new(0),
            end: AtomicBool::new(false),
        });
        let theirs = told.clone();
        // Without it the dashboard works, and the cursor stays where a touch takes it.
        let thread = std::thread::Builder::new().name("touch-cursor".into()).spawn(move || keep(&theirs)).ok();
        Self { told, thread }
    }
    fn wake(&self) {
        if let Some(thread) = &self.thread {
            thread.thread().unpark();
        }
    }
    pub(super) fn in_sight(&self, seen: bool) {
        if self.told.in_sight.swap(seen, Ordering::SeqCst) != seen {
            self.told.fingers.store(0, Ordering::SeqCst);
            self.wake();
        }
    }
    pub(super) fn free(&self, free: bool) {
        self.told.free.store(free, Ordering::SeqCst);
    }
    /// A finger went down (`1`), left (`-1`) or moved.
    pub(super) fn touched(&self, fingers: i32) {
        // Only the UI thread counts them.
        let now = self.told.fingers.load(Ordering::SeqCst);
        self.told.fingers.store(now.saturating_add_signed(fingers), Ordering::SeqCst);
        self.told.touched.store((self.told.begun.elapsed().as_millis() as u64).max(1), Ordering::SeqCst);
        self.wake();
    }
}
impl Drop for Keeper {
    fn drop(&mut self) {
        // It ends by itself: the UI thread does not wait for it.
        self.told.end.store(true, Ordering::SeqCst);
        self.wake();
    }
}

fn keep(told: &Told) {
    let mut cursor = Cursor::default();
    let mut full_screen = false;
    let mut before = false;
    while !told.end.load(Ordering::SeqCst) {
        if !told.in_sight.load(Ordering::SeqCst) {
            cursor = Cursor::default();
            park();
            continue;
        }
        let now = told.begun.elapsed();
        let last = told.touched.load(Ordering::SeqCst);
        let touched = last != 0 && now.saturating_sub(Duration::from_millis(last)) < SETTLED;
        if !touched {
            // Whatever was missed of the fingers, they are gone.
            told.fingers.store(0, Ordering::SeqCst);
        } else if !before {
            full_screen = crate::game_saves::watch::full_screen();
        }
        before = touched;
        let touch = match (touched, told.fingers.load(Ordering::SeqCst)) {
            (false, _) => Touch::None,
            (true, 0) => Touch::Over,
            (true, _) => Touch::Down,
        };
        if let (Some(seen), Some(panel)) = (seen(), area(told.panel as HWND)) {
            let panel = (!told.free.load(Ordering::SeqCst)).then_some(panel);
            match cursor.step(seen, panel, touch, !full_screen, now) {
                Do::Nothing => {}
                // SAFETY: a plain call.
                Do::Place(at) => drop(unsafe { SetCursorPos(at.x, at.y) }),
                Do::Move(by) => move_by(by),
            }
        }
        if touched || cursor.busy() { sleep(TOUCHED) } else { park_timeout(UNTOUCHED) }
    }
}

/// What the cursor looks like: whether it shows, and its shape's handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Look {
    pub(super) shows: bool,
    pub(super) shape: usize,
}
#[derive(Clone, Copy)]
struct Seen {
    at: POINT,
    look: Look,
}
fn seen() -> Option<Seen> {
    let mut info = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
    // SAFETY: a local struct that says its own size. It fails while Windows shows its own secure screen.
    (unsafe { GetCursorInfo(&mut info) } != 0).then(|| Seen {
        at: info.ptScreenPos,
        look: Look { shows: info.flags == CURSOR_SHOWING && !info.hCursor.is_null(), shape: info.hCursor as usize },
    })
}
fn area(window: HWND) -> Option<RECT> {
    let mut area = RECT::default();
    // SAFETY: the result is a local; a window that is gone is refused.
    (unsafe { GetWindowRect(window, &mut area) } != 0).then_some(area)
}
fn move_by(dx: i32) {
    let step = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dwFlags: MOUSEEVENTF_MOVE, ..Default::default() } } };
    // SAFETY: one input, of the size it is said to have.
    unsafe { SendInput(1, &step, size_of::<INPUT>() as i32) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Touch {
    None,
    Down,
    /// The finger has just left.
    Over,
}
#[derive(Clone, Copy)]
enum Do {
    Nothing,
    Place(POINT),
    Move(i32),
}
/// A small move that is going on.
#[derive(Clone, Copy)]
struct Nudge {
    by: i32,
    half: Duration,
    since: Duration,
    back: bool,
}
#[derive(Default)]
struct Cursor {
    /// Where the mouse has it.
    home: Option<POINT>,
    /// How it was before the touch.
    before: Option<Look>,
    nudge: Option<Nudge>,
    /// No other move before this.
    rest: Duration,
    tries: usize,
    last_touch: Option<Duration>,
    /// For the trace: since when it has not been as before, and for how long during this touch.
    wrong_since: Option<Duration>,
    wrong_for: Duration,
    told: Option<(bool, Look)>,
}
impl Cursor {
    /// Whether a move is going on, or one more is worth it.
    fn busy(&self) -> bool {
        self.nudge.is_some() || (self.wrong_since.is_some() && self.tries > 0 && self.tries < AFTERWARDS.len())
    }

    /// `panel`: where the cursor does not belong, unless the mouse took it there. `may_move`: no program has the whole screen.
    fn step(&mut self, seen: Seen, panel: Option<RECT>, touch: Touch, may_move: bool, now: Duration) -> Do {
        if touch != Touch::None {
            self.last_touch = Some(now);
        }
        let inside = |at: POINT| panel.is_some_and(|panel| contains(&panel, at));
        self.note(seen, inside(seen.at), touch, now);
        // Taken there by a touch.
        if touch != Touch::None
            && inside(seen.at)
            && let Some(home) = self.home.filter(|&home| !inside(home))
        {
            self.nudge = None;
            return Do::Place(home);
        }
        if let Some(nudge) = self.nudge {
            if now.saturating_sub(nudge.since) < nudge.half {
                return Do::Nothing;
            }
            if !nudge.back {
                self.nudge = Some(Nudge { since: now, half: PAUSE, back: true, ..nudge });
                return Do::Move(-nudge.by);
            }
            self.nudge = None;
            self.rest = now + PAUSE;
            // Windows may make another way of the same step: to the very pixel. Further off, it was the mouse.
            if let Some(home) = self.home
                && (seen.at.x, seen.at.y) != (home.x, home.y)
                && (seen.at.x - home.x).abs() <= nudge.by + 1
                && (seen.at.y - home.y).abs() <= 1
            {
                return Do::Place(home);
            }
        }
        let by_hand = self.home.is_some_and(|home| (home.x, home.y) != (seen.at.x, seen.at.y));
        self.home = Some(seen.at);
        let quiet_for = self.last_touch.map_or(Duration::MAX, |last| now.saturating_sub(last));
        // A real move gives the cursor to whatever is under it now: as it looks there is right.
        if (by_hand || touch == Touch::None) && seen.look.shows || quiet_for > HIDDEN_BY_A_PROGRAM {
            if touch == Touch::None && !by_hand && self.wrong(seen.look) && self.busy() {
                return self.give_back(touch, may_move, now);
            }
            self.before = Some(seen.look);
            self.tries = 0;
            return Do::Nothing;
        }
        if !self.wrong(seen.look) {
            self.tries = 0;
            return Do::Nothing;
        }
        // Its shape can wait until the finger is gone; a cursor that is not there cannot.
        if touch == Touch::Down && seen.look.shows {
            return Do::Nothing;
        }
        self.give_back(touch, may_move, now)
    }
    fn wrong(&self, look: Look) -> bool {
        self.before.is_some_and(|before| before.shows && before != look)
    }
    /// The first half of a small move, if it is time for one.
    fn give_back(&mut self, touch: Touch, may_move: bool, now: Duration) -> Do {
        if !may_move || now < self.rest {
            return Do::Nothing;
        }
        let (by, half) = if touch == Touch::Down {
            UNDER_THE_FINGER
        } else {
            let Some(&by) = AFTERWARDS.get(self.tries) else { return Do::Nothing };
            self.tries += 1;
            (by, HALF_AFTERWARDS)
        };
        self.nudge = Some(Nudge { by, half, since: now, back: false });
        Do::Move(by)
    }

    /// For the trials: every change while it matters, and how long it was not as before.
    fn note(&mut self, seen: Seen, on_panel: bool, touch: Touch, now: Duration) {
        let wrong = self.wrong(seen.look) || on_panel && self.home.is_some_and(|home| (home.x, home.y) != (seen.at.x, seen.at.y));
        if touch == Touch::None && !wrong && self.wrong_since.is_none() {
            if !self.wrong_for.is_zero() {
                trace::cursor_wrong(self.wrong_for);
                self.wrong_for = Duration::ZERO;
            }
            self.told = None;
            return;
        }
        if self.told != Some((on_panel, seen.look)) {
            self.told = Some((on_panel, seen.look));
            trace::cursor(on_panel, seen.look);
        }
        match (wrong, self.wrong_since) {
            (true, None) => self.wrong_since = Some(now),
            (false, Some(since)) => {
                self.wrong_for += now.saturating_sub(since);
                self.wrong_since = None;
            }
            _ => {}
        }
    }
}
fn contains(area: &RECT, at: POINT) -> bool {
    (area.left..area.right).contains(&at.x) && (area.top..area.bottom).contains(&at.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANEL: RECT = RECT { left: -4864, top: 996, right: -3840, bottom: 1596 };
    const ARROW: Look = Look { shows: true, shape: 1 };
    const HAND: Look = Look { shows: true, shape: 2 };
    const GONE: Look = Look { shows: false, shape: 0 };

    /// The cursor as Windows keeps it, a millisecond at a time.
    struct Desk {
        cursor: Cursor,
        at: (i32, i32),
        look: Look,
        /// How far the mouse has to go for the program under it to take the cursor back, with this long between the halves.
        needs: (i32, u64),
        from: Option<(i32, u64)>,
        moves: Vec<i32>,
        now: u64,
        may_move: bool,
    }
    impl Desk {
        fn new() -> Self {
            Self { cursor: Cursor::default(), at: (1442, 1010), look: ARROW, needs: (1, 1), from: None, moves: vec![], now: 0, may_move: true }
        }
        fn run(&mut self, touch: Touch, millis: u64) {
            for _ in 0..millis {
                self.now += 1;
                let seen = Seen { at: POINT { x: self.at.0, y: self.at.1 }, look: self.look };
                match self.cursor.step(seen, Some(PANEL), touch, self.may_move, Duration::from_millis(self.now)) {
                    Do::Nothing => {}
                    Do::Place(to) => self.at = (to.x, to.y),
                    Do::Move(by) => {
                        self.moves.push(by);
                        match self.from.take() {
                            Some((far, since)) if far == -by && far >= self.needs.0 && self.now - since >= self.needs.1 => self.look = ARROW,
                            _ => self.from = Some((by, self.now)),
                        }
                        self.at.0 += by;
                    }
                }
            }
        }
    }

    #[test]
    fn the_panel_ends_where_the_next_screen_begins() {
        assert!(contains(&PANEL, POINT { x: -4864, y: 996 }));
        assert!(contains(&PANEL, POINT { x: -3841, y: 1595 }));
        assert!(!contains(&PANEL, POINT { x: -3840, y: 1200 }));
        assert!(!contains(&PANEL, POINT { x: -4000, y: 1596 }));
    }

    #[test]
    fn a_touch_takes_it_for_a_millisecond() {
        let mut desk = Desk::new();
        desk.run(Touch::None, 60);
        desk.at = (-4500, 1200);
        desk.run(Touch::Down, 1);
        assert_eq!(desk.at, (1442, 1010));
        // The mouse goes on in the game while the finger is still down.
        desk.at = (1460, 1000);
        desk.run(Touch::Down, 1);
        desk.at = (-4500, 1201);
        desk.run(Touch::Down, 1);
        assert_eq!(desk.at, (1460, 1000));
        assert!(desk.moves.is_empty(), "it looked right all along");
    }

    #[test]
    fn a_mouse_on_the_panel_is_left_there() {
        let mut desk = Desk::new();
        desk.run(Touch::None, 60);
        desk.at = (-4000, 1500);
        desk.run(Touch::None, 60);
        desk.at = (-4500, 1200);
        desk.run(Touch::Down, 20);
        assert_eq!(desk.at, (-4500, 1200));
    }

    #[test]
    fn a_hidden_cursor_shows_again_under_the_finger() {
        let mut desk = Desk::new();
        desk.run(Touch::None, 60);
        desk.look = GONE;
        desk.run(Touch::Down, 12);
        assert_eq!((desk.look, desk.at), (ARROW, (1442, 1010)));
    }

    #[test]
    fn it_goes_as_far_as_it_takes_and_back_to_the_pixel() {
        for left_as in [GONE, HAND] {
            let mut desk = Desk::new();
            desk.needs = (8, 10);
            desk.run(Touch::None, 60);
            desk.look = left_as;
            desk.run(Touch::Down, 100);
            assert_eq!(desk.look, left_as, "a small move does not help here");
            desk.run(Touch::Over, 250);
            assert_eq!((desk.look, desk.at), (ARROW, (1442, 1010)), "{left_as:?}: {:?}", desk.moves);
            let moves = desk.moves.len();
            desk.run(Touch::None, 2000);
            assert_eq!(desk.moves.len(), moves, "then it is left alone");
        }
    }

    #[test]
    fn a_game_gets_no_moves() {
        // One that hides the cursor itself.
        let mut desk = Desk::new();
        desk.look = GONE;
        desk.run(Touch::None, 2000);
        desk.run(Touch::Down, 100);
        desk.run(Touch::Over, 250);
        assert!(desk.moves.is_empty());
        // And one that has the whole screen.
        let mut desk = Desk::new();
        desk.may_move = false;
        desk.run(Touch::None, 60);
        desk.look = GONE;
        desk.run(Touch::Down, 100);
        desk.run(Touch::Over, 250);
        assert!(desk.moves.is_empty());
    }

    #[test]
    fn a_cursor_that_does_not_come_back_is_given_up() {
        let mut desk = Desk::new();
        desk.needs = (1000, 0);
        desk.run(Touch::None, 60);
        desk.look = GONE;
        desk.run(Touch::Over, 250);
        desk.run(Touch::None, 3000);
        assert_eq!(desk.moves.len(), 2 * AFTERWARDS.len(), "{:?}", desk.moves);
        assert_eq!(desk.at, (1442, 1010));
    }

    #[test]
    fn the_mouse_itself_ends_it() {
        let mut desk = Desk::new();
        desk.needs = (1000, 0);
        desk.run(Touch::None, 60);
        desk.look = HAND;
        // Moved on by hand, over something that has a hand of its own.
        desk.at = (900, 400);
        desk.run(Touch::Over, 250);
        assert!(desk.moves.is_empty(), "{:?}", desk.moves);
    }
}
