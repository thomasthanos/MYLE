//! Keeps a touch on the dashboard from reaching into the game.
//!
//! - The focus: Windows is told that the panel, and everything WebView2 puts
//!   in it, is not activated: not by a touch or a click, not by being shown,
//!   and not when WebView2 asks for the focus itself, as it does once.
//! - The touches themselves go to the page past WebView2 (`fingers`), which
//!   would hide the mouse cursor; `cursor` puts right what Windows does to it.
//!
//! Only while something is typed or dragged ("edit") is the panel a window
//! like any other; then the focus goes back to whoever had it.
//!
//! Everything here lives on the UI thread. Where the panel is, is for `stay`.
use std::cell::{Cell, RefCell};
use std::ptr::null_mut;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;
use tauri::{Manager, WebviewWindow};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::Controls::{
    FEEDBACK_TOUCH_CONTACTVISUALIZATION, FEEDBACK_TOUCH_PRESSANDHOLD, FEEDBACK_TOUCH_RIGHTTAP, FEEDBACK_TOUCH_TAP, SetWindowFeedbackSetting,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::Pointer::GetPointerType;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use super::cursor::Keeper;
use super::fingers::Fingers;
use super::screens::Screen;
use super::stay::{self, Stay};
use super::window::{handle, text};
use super::{Dashboard, life, trace};

const SUBCLASS: usize = 0x4D59_4C45;
const TOUCH_OVER: usize = SUBCLASS + 1;
const EDIT_ENDS: usize = SUBCLASS + 2;
/// So long after the last sign of a finger, a touch is over.
const SETTLED: u32 = 250;
/// Edit does not stay on when it is forgotten.
const EDIT_FOR: u32 = 5 * 60 * 1000;
const PATIENCE: Duration = Duration::from_secs(5);
/// On windows whose style we changed, so that only those are changed back.
const MARK: *const u16 = windows_sys::w!("MYLE.TouchDashboard");
/// Tells the shell that this window over a whole screen is no game or film
/// (`ITaskbarList2::MarkFullscreenWindow`): it would hold back everybody's
/// notifications, and MYLE's own background work.
const NOT_FULL_SCREEN: *const u16 = windows_sys::w!("NonRudeHWND");

static INSTALLED: AtomicBool = AtomicBool::new(false);
static EDITING: AtomicBool = AtomicBool::new(false);
/// The game lost the focus to the panel although that was not in edit: a later WebView2 may work differently, and then the page says so.
static TOOK_FOCUS: AtomicBool = AtomicBool::new(false);

/// Whether the dashboard is on a touch screen. Otherwise it is an ordinary window, and none of this applies.
pub(super) fn installed() -> bool {
    INSTALLED.load(Ordering::SeqCst)
}
pub(super) fn editing() -> bool {
    EDITING.load(Ordering::SeqCst)
}
pub(super) fn took_focus() -> bool {
    TOOK_FOCUS.load(Ordering::SeqCst)
}

thread_local! {
    static GUARD: RefCell<Option<Rc<Guard>>> = const { RefCell::new(None) };
    /// The way to the page, from `browser_process` to `install`: it cannot leave this thread.
    static PAGE: RefCell<Option<Rc<Fingers>>> = const { RefCell::new(None) };
}
fn current() -> Option<Rc<Guard>> {
    GUARD.with(|guard| guard.borrow().clone())
}

struct Guard {
    window: WebviewWindow,
    panel: HWND,
    /// Tell when a window appears in this process or in WebView2's.
    events: [HWINEVENTHOOK; 2],
    /// Who had the focus before edit.
    before: Cell<Option<Foreground>>,
    page: Rc<Fingers>,
    /// The size and the DPI the page was made to fit.
    fits: Cell<(i32, i32, u32)>,
    cursor: Keeper,
    /// Who had the focus as the touch began that is going on.
    touched: Cell<Option<HWND>>,
    stay: Stay,
    /// Asks about every window of this thread that is to be activated.
    asked: HHOOK,
}

/// Runs `action` on the UI thread and waits for it. Not from the UI thread.
fn on_ui<R: Send + 'static>(window: &WebviewWindow, action: impl FnOnce(&WebviewWindow) -> Result<R, String> + Send + 'static) -> Result<R, String> {
    let (tell, told) = mpsc::channel();
    let own = window.clone();
    window.run_on_main_thread(move || drop(tell.send(action(&own)))).map_err(text)?;
    told.recv_timeout(PATIENCE).map_err(|_| "The dashboard did not answer.".to_string())?
}

/// Shows the panel on its screen for the first time, with everything in place that keeps the focus where it is.
pub(super) fn install(window: &WebviewWindow, screen: Screen) -> Result<(), String> {
    let browser = browser_process(window)?;
    on_ui(window, move |window| {
        let panel = handle(window)?;
        let page = PAGE.take().ok_or("The dashboard's page is not there.")?;
        // SAFETY: this is the thread of the window, and of the callbacks. The events come from two processes only, not from the whole desktop.
        let (events, asked) = unsafe {
            if SetWindowSubclass(panel, Some(messages), SUBCLASS, 0) == 0 {
                return Err("The dashboard's touch guard could not start.".into());
            }
            SetPropW(panel, NOT_FULL_SCREEN, 1 as _);
            plain_touches(panel);
            let events = [std::process::id(), browser].map(|process| {
                SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW, null_mut(), Some(window_appeared), process, 0, WINEVENT_OUTOFCONTEXT)
            });
            (events, SetWindowsHookExW(WH_CBT, Some(may_activate), null_mut(), GetCurrentThreadId()))
        };
        let guard = Rc::new(Guard {
            window: window.clone(),
            panel,
            events,
            before: Cell::new(None),
            page,
            fits: Cell::default(),
            cursor: Keeper::new(panel),
            touched: Cell::new(None),
            stay: Stay::new(panel, screen),
            asked,
        });
        if asked.is_null() {
            return Err("Windows did not let the dashboard be shown beside a game.".into());
        }
        EDITING.store(false, Ordering::SeqCst);
        TOOK_FOCUS.store(false, Ordering::SeqCst);
        INSTALLED.store(true, Ordering::SeqCst);
        GUARD.with(|slot| *slot.borrow_mut() = Some(guard.clone()));
        guard.settle_children();
        guard.stay.place(false)?;
        // By the window library itself: it hides a window again that was shown behind its back.
        window.show().map_err(text)
    })
}
/// Windows asks before it activates a window, whoever wants it: not the panel, unless it is in edit.
unsafe extern "system" fn may_activate(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HCBT_ACTIVATE as i32 && !editing() && current().is_some_and(|guard| guard.panel == wparam as HWND) {
        trace::refused_focus();
        return 1;
    }
    // SAFETY: everything else goes on as it came.
    unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) }
}

/// The process whose windows WebView2 puts into ours. Keeps the way to the page as well.
fn browser_process(window: &WebviewWindow) -> Result<u32, String> {
    let (tell, told) = mpsc::channel();
    window
        .with_webview(move |webview| {
            let mut process = 0;
            // SAFETY: Tauri runs this on the web view's UI thread, and the number is a local.
            let asked = unsafe {
                let controller = webview.controller();
                controller.CoreWebView2().and_then(|view| {
                    view.BrowserProcessId(&mut process)?;
                    PAGE.set(Some(Fingers::new(controller)?));
                    Ok(())
                })
            };
            let _ = tell.send(asked.map(|()| process));
        })
        .map_err(text)?;
    told.recv_timeout(PATIENCE).map_err(|_| "The dashboard did not answer.".to_string())?.map_err(|error| error.to_string())
}

/// Gives the panel the keyboard, or gives it back. Not from the UI thread.
pub(super) fn set_edit(window: &WebviewWindow, edit: bool) -> Result<(), String> {
    on_ui(window, move |_| match current() {
        Some(guard) if edit => guard.enter_edit(),
        Some(guard) => {
            guard.leave_edit();
            Ok(())
        }
        // An ordinary window is always ready for typing.
        None => Ok(()),
    })
}

/// Puts the panel away, or calls it back to the front. Not from the UI thread.
pub(super) fn put_away(window: &WebviewWindow) -> Result<(), String> {
    on_ui(window, |_| {
        if let Some(guard) = current() {
            guard.leave_edit();
            guard.stay.put_away();
        }
        Ok(())
    })
}
pub(super) fn call(window: &WebviewWindow) -> Result<(), String> {
    on_ui(window, |_| current().map_or(Ok(()), |guard| guard.stay.come()))
}

impl Guard {
    fn enter_edit(&self) -> Result<(), String> {
        if EDITING.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        self.before.set(Foreground::now(self.panel));
        self.refresh();
        self.settle_children();
        trace::edit(true);
        // SAFETY: a window of this process. Windows allows it to whoever got the last input, which was the touch.
        unsafe { SetForegroundWindow(self.panel) };
        if !self.has_focus() {
            let _ = self.window.set_focus();
        }
        if !self.has_focus() {
            self.leave_edit();
            return Err("Windows did not let the dashboard take the keyboard. Tap once more.".into());
        }
        self.focus_moved();
        self.keep_editing();
        Ok(())
    }

    fn leave_edit(&self) {
        if !EDITING.swap(false, Ordering::SeqCst) {
            return;
        }
        // SAFETY: a timer of our own window.
        unsafe { KillTimer(self.panel, EDIT_ENDS) };
        self.settle_children();
        // If somebody else has the focus by now, the user went there.
        if let Some(before) = self.before.take()
            && self.has_focus()
        {
            before.give_back();
        }
        self.focus_moved();
        trace::edit(false);
        self.refresh();
        self.window.state::<Dashboard>().feed.say_now();
    }

    /// Five more minutes from here.
    fn keep_editing(&self) {
        // SAFETY: a timer of our own window; the same number replaces the one before.
        unsafe { SetTimer(self.panel, EDIT_ENDS, EDIT_FOR, None) };
    }

    /// The focus went where it should, with a tap that may not be over yet: that is no loss.
    fn focus_moved(&self) {
        // SAFETY: a plain query.
        self.touched.set(self.touched.get().map(|_| unsafe { GetForegroundWindow() }));
    }

    fn has_focus(&self) -> bool {
        // SAFETY: a plain query.
        unsafe { GetForegroundWindow() == self.panel }
    }

    /// The page fills the panel, whatever scale its screen has.
    fn fit(&self) {
        let mut area = RECT::default();
        // SAFETY: the panel is a window of this thread, and the result is a local.
        let dpi = unsafe {
            GetClientRect(self.panel, &mut area);
            GetDpiForWindow(self.panel)
        };
        let now = (area.right, area.bottom, dpi.max(96));
        if area.right > 0 && self.fits.replace(now) != now {
            self.page.fit(now.0, now.1, f64::from(now.2) / 96.0);
        }
    }

    fn refresh(&self) {
        self.cursor.free(editing());
        self.cursor.in_sight(on_screen(self.panel));
    }

    /// A finger or a pen went down, moved or left.
    fn touch(&self, message: u32) {
        self.cursor.touched(match message {
            WM_POINTERDOWN => 1,
            WM_POINTERUP => -1,
            _ => 0,
        });
        // SAFETY: a plain query, and a timer of our own window: the same number begins it anew.
        let foreground = unsafe {
            SetTimer(self.panel, TOUCH_OVER, SETTLED, None);
            GetForegroundWindow()
        };
        if self.touched.get().is_none() {
            self.touched.set(Some(foreground));
        }
        if message == WM_POINTERDOWN {
            trace::touched(foreground, self.panel);
        }
    }
    fn touch_over(&self) {
        // SAFETY: as above.
        let foreground = unsafe {
            KillTimer(self.panel, TOUCH_OVER);
            GetForegroundWindow()
        };
        if let Some(before) = self.touched.take() {
            trace::settled(foreground == before);
        }
    }

    /// WebView2's windows decide for themselves whether they are activated, so they are told as well.
    fn settle_children(&self) {
        let quiet = !editing();
        // SAFETY: a window of this thread, whose own style this is; then its children, before the call returns.
        unsafe {
            let style = GetWindowLongPtrW(self.panel, GWL_EXSTYLE);
            let no_activate = WS_EX_NOACTIVATE as isize;
            SetWindowLongPtrW(self.panel, GWL_EXSTYLE, if quiet { style | no_activate } else { style & !no_activate });
            EnumChildWindows(self.panel, Some(settle_child), quiet as LPARAM);
        }
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        for events in self.events {
            // SAFETY: made on this thread in `install`; one that was never made is refused.
            unsafe { UnhookWinEvent(events) };
        }
        // SAFETY: as above.
        unsafe { UnhookWindowsHookEx(self.asked) };
    }
}

unsafe extern "system" fn window_appeared(_: HWINEVENTHOOK, event: u32, window: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object == OBJID_WINDOW
        && matches!(event, EVENT_OBJECT_CREATE | EVENT_OBJECT_SHOW)
        && let Some(guard) = current()
        // SAFETY: a query; a window that is gone by now is nobody's child.
        && unsafe { IsChild(guard.panel, window) } != 0
    {
        // SAFETY: one of the panel's own.
        unsafe { settle_child(window, !editing() as LPARAM) };
    }
}

/// `quiet`: not to be activated. Otherwise as WebView2 made it.
unsafe extern "system" fn settle_child(window: HWND, quiet: LPARAM) -> i32 {
    // SAFETY: a child of the panel. Its style may be changed from here also where it belongs to WebView2's process; a
    // window of another thread is not subclassed.
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
        let no_activate = WS_EX_NOACTIVATE as isize;
        if quiet != 0 && style & no_activate == 0 {
            if SetPropW(window, MARK, 1 as _) != 0 {
                SetWindowLongPtrW(window, GWL_EXSTYLE, style | no_activate);
            }
        } else if quiet == 0 && !GetPropW(window, MARK).is_null() {
            SetWindowLongPtrW(window, GWL_EXSTYLE, style & !no_activate);
            RemovePropW(window, MARK);
        }
        if GetWindowThreadProcessId(window, null_mut()) == GetCurrentThreadId() {
            SetWindowSubclass(window, Some(messages), SUBCLASS, 0);
            plain_touches(window);
        }
    }
    1
}

/// Without the marks Windows draws under a finger, and the ring of a long press: that is no right click here.
fn plain_touches(window: HWND) {
    let off = 0;
    for mark in [FEEDBACK_TOUCH_PRESSANDHOLD, FEEDBACK_TOUCH_RIGHTTAP, FEEDBACK_TOUCH_CONTACTVISUALIZATION, FEEDBACK_TOUCH_TAP] {
        // SAFETY: a window of this process, and a BOOL of the size it is said to have.
        unsafe { SetWindowFeedbackSetting(window, mark, 0, size_of::<i32>() as u32, (&raw const off).cast()) };
    }
}

/// What Windows is told when it asks whether a touch or a click activates the window: no, but it still gets the touch.
fn answer(message: u32) -> Option<LRESULT> {
    match message {
        WM_MOUSEACTIVATE => Some(MA_NOACTIVATE as LRESULT),
        WM_POINTERACTIVATE => Some(PA_NOACTIVATE as LRESULT),
        _ => None,
    }
}

/// Debug copies (`MYLE_COPY`): a finger from another program, to try the way to the page without a touch screen.
/// Down, move or up in the low bits, its number above them, and its place.
#[cfg(debug_assertions)]
const MADE_UP: u32 = WM_APP + 0x54;

/// Sees the messages of the panel and of its children on this thread first.
unsafe extern "system" fn messages(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize) -> LRESULT {
    // SAFETY: passes on the message as it came.
    let pass_on = || unsafe { DefSubclassProc(window, message, wparam, lparam) };
    let Some(guard) = current() else { return pass_on() };
    let is_panel = window == guard.panel;
    if message == WM_NCDESTROY {
        if is_panel {
            INSTALLED.store(false, Ordering::SeqCst);
            EDITING.store(false, Ordering::SeqCst);
            stay::set_away(None);
            GUARD.with(|slot| slot.borrow_mut().take());
            trace::closed();
        }
        // SAFETY: ours, on a window that is going.
        unsafe { RemoveWindowSubclass(window, Some(messages), SUBCLASS) };
        return pass_on();
    }
    let edit = editing();
    if !edit && let Some(answer) = answer(message) {
        return answer;
    }
    match message {
        WM_WINDOWPOSCHANGING if is_panel => {
            // SAFETY: with this message Windows gives a WINDOWPOS that may be changed.
            if let Some(change) = unsafe { (lparam as *mut WINDOWPOS).as_mut() } {
                guard.stay.about_to_move(change);
            }
        }
        WM_WINDOWPOSCHANGED if is_panel => {
            let result = pass_on();
            guard.fit();
            let seen = on_screen(guard.panel);
            if !seen {
                guard.leave_edit();
            }
            guard.refresh();
            life::in_sight(&guard.window, seen);
            return result;
        }
        WM_DISPLAYCHANGE if is_panel => guard.stay.look_soon(),
        // It did not ask, and is active: only a game that lost the focus over it matters.
        WM_ACTIVATE if is_panel && !edit && wparam as u16 != WA_INACTIVE as u16 && guard.has_focus() => {
            trace::took_focus();
            if !TOOK_FOCUS.swap(true, Ordering::SeqCst) {
                std::thread::spawn(|| crate::crash_log::note("Touch Dashboard", "It took the focus without being in edit."));
            }
        }
        WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP if is_touch(wparam) => {
            if edit {
                guard.keep_editing();
            }
            guard.touch(message);
            // Not passed on: Windows would make a mouse out of it, too.
            if guard.page.take(guard.panel, message, wparam as u16 as u32) {
                return 0;
            }
        }
        #[cfg(debug_assertions)]
        MADE_UP if is_panel && crate::one_copy::trial().is_some() => {
            use super::fingers::Kind;
            let kind = [Kind::Down, Kind::Move, Kind::Up][(wparam & 0xF).min(2)];
            let at = windows_sys::Win32::Foundation::POINT { x: lparam as i32 as i16 as i32, y: (lparam >> 16) as i16 as i32 };
            guard.page.finger(guard.panel, kind, (wparam >> 4) as u32, at);
            return 0;
        }
        WM_KEYDOWN if edit => guard.keep_editing(),
        WM_TIMER if is_panel && wparam == TOUCH_OVER => {
            guard.touch_over();
            return 0;
        }
        WM_TIMER if is_panel && wparam == stay::LOOK => {
            guard.stay.look();
            return 0;
        }
        WM_TIMER if is_panel && wparam == EDIT_ENDS => {
            guard.leave_edit();
            return 0;
        }
        _ => {}
    }
    pass_on()
}

fn is_touch(wparam: WPARAM) -> bool {
    let mut kind = 0;
    // SAFETY: the pointer's number is in the low word; the answer is a local.
    unsafe { GetPointerType(wparam as u16 as u32, &mut kind) != 0 && matches!(kind, PT_TOUCH | PT_PEN) }
}
fn on_screen(panel: HWND) -> bool {
    // SAFETY: plain queries.
    unsafe { IsWindowVisible(panel) != 0 && IsIconic(panel) == 0 }
}
/// Another program's window that had the focus.
#[derive(Clone, Copy)]
struct Foreground {
    window: HWND,
    process: u32,
}
impl Foreground {
    fn now(panel: HWND) -> Option<Self> {
        // SAFETY: a plain query.
        let window = unsafe { GetForegroundWindow() };
        (!window.is_null() && window != panel).then(|| Self { window, process: process_of(window) })
    }
    fn give_back(self) {
        // Windows gives a closed window's number to a new one some day.
        if process_of(self.window) == self.process {
            // SAFETY: asks for it; a window that has just gone is refused.
            unsafe { SetForegroundWindow(self.window) };
        }
    }
}
/// 0 for a window that is gone.
fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    // SAFETY: the result is a local.
    unsafe { GetWindowThreadProcessId(window, &mut process) };
    process
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_touch_does_not_activate_but_arrives() {
        // Not the ones "AND EAT", which would swallow the first touch.
        assert_eq!(answer(WM_MOUSEACTIVATE), Some(MA_NOACTIVATE as LRESULT));
        assert_eq!(answer(WM_POINTERACTIVATE), Some(PA_NOACTIVATE as LRESULT));
        assert_eq!(answer(WM_POINTERDOWN), None);
    }

    #[test]
    fn edit_puts_back_only_the_style_that_was_changed() {
        for made_with in [WS_EX_TOOLWINDOW, WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE] {
            // SAFETY: a hidden window of this test, on its own thread, gone at the end.
            unsafe {
                let window = CreateWindowExW(
                    made_with, windows_sys::w!("STATIC"), std::ptr::null(), WS_POPUP, 0, 0, 1, 1,
                    null_mut(), null_mut(), null_mut(), std::ptr::null(),
                );
                assert!(!window.is_null());
                let style = || GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE);
                settle_child(window, 1);
                settle_child(window, 1);
                assert_eq!(style(), WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE);
                settle_child(window, 0);
                assert_eq!(style(), made_with);
                DestroyWindow(window);
            }
        }
    }
}
