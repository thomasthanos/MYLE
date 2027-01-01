//! Gives the touches on the panel to the page.
//!
//! WebView2 would take them itself. But the engine in it hides the mouse
//! cursor when it is touched, on every screen, and does not listen to the
//! mouse for a while after; and it asks for the focus. So `guard` keeps the
//! touches to itself, and from here they go to the page by the DevTools
//! protocol: real touches for the page, and none for the engine around it.
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};
use serde::Serialize;
use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2, ICoreWebView2Controller};
use windows::core::{HSTRING, w};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::Pointer::{GetPointerInfo, POINTER_FLAG_CANCELED, POINTER_INFO};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowRect, WM_POINTERDOWN, WM_POINTERUP};
use super::screens::Screen;

/// A page that was loaded anew, say, never says that it got the last one.
const PATIENCE: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    Down,
    Move,
    Up,
    /// Windows took it back: a palm, or the screen went away.
    Cancel,
}

pub(super) struct Fingers {
    view: ICoreWebView2,
    controller: ICoreWebView2Controller,
    zoom: Cell<f64>,
    contacts: RefCell<Contacts>,
    /// One is on its way since then. The next waits, so that a slow page gets the last place of a finger, not all of them.
    sent: Cell<Option<Instant>>,
    failed: Cell<bool>,
}
impl Fingers {
    pub(super) fn new(controller: ICoreWebView2Controller) -> windows::core::Result<Rc<Self>> {
        // SAFETY: the web view's own thread.
        let view = unsafe { controller.CoreWebView2()? };
        Ok(Rc::new(Self { view, controller, zoom: Cell::new(1.0), contacts: RefCell::default(), sent: Cell::new(None), failed: Cell::new(false) }))
    }
    /// The panel has this size now, in physical pixels.
    pub(super) fn fit(&self, width: i32, height: i32, scale: f64) {
        let zoom = zoom(width, height, scale);
        // SAFETY: the web view's own thread. A page that stays as large as it was still works.
        if unsafe { self.controller.SetZoomFactor(zoom) }.is_ok() {
            self.zoom.set(zoom);
        }
    }

    /// Whether the touch is taken care of. Otherwise WebView2 has to take it, as it would have.
    pub(super) fn take(self: &Rc<Self>, panel: HWND, message: u32, pointer: u32) -> bool {
        let mut info = POINTER_INFO::default();
        // SAFETY: the pointer's number came with the message, and the result is a local.
        if self.failed.get() || unsafe { GetPointerInfo(pointer, &mut info) } == 0 {
            return false;
        }
        let kind = match message {
            _ if info.pointerFlags & POINTER_FLAG_CANCELED != 0 => Kind::Cancel,
            WM_POINTERDOWN => Kind::Down,
            WM_POINTERUP => Kind::Up,
            _ => Kind::Move,
        };
        self.finger(panel, kind, pointer, info.ptPixelLocation);
        true
    }
    /// `at`: on the whole desktop, in physical pixels.
    pub(super) fn finger(self: &Rc<Self>, panel: HWND, kind: Kind, id: u32, at: POINT) {
        let mut area = RECT::default();
        // SAFETY: the panel is a window of this thread, and the result is a local.
        let scale = unsafe {
            GetWindowRect(panel, &mut area);
            f64::from(GetDpiForWindow(panel).max(96)) / 96.0 * self.zoom.get()
        };
        let on_page = (f64::from(at.x - area.left) / scale, f64::from(at.y - area.top) / scale);
        self.contacts.borrow_mut().finger(kind, id, on_page);
        self.send();
    }
    fn send(self: &Rc<Self>) {
        if self.sent.get().is_some_and(|since| since.elapsed() < PATIENCE) {
            return;
        }
        let Some(event) = self.contacts.borrow_mut().waiting.pop_front() else {
            self.sent.set(None);
            return;
        };
        let Ok(event) = serde_json::to_string(&event) else { return };
        self.sent.set(Some(Instant::now()));
        let ours = Rc::downgrade(self);
        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, _| {
            if let Some(ours) = ours.upgrade() {
                ours.sent.set(None);
                match result {
                    Ok(()) => ours.send(),
                    Err(error) => ours.give_up(&error.to_string()),
                }
            }
            Ok(())
        }));
        // SAFETY: the web view's own thread; the texts outlive the call.
        let called = unsafe { self.view.CallDevToolsProtocolMethod(w!("Input.dispatchTouchEvent"), &HSTRING::from(event), &done) };
        if let Err(error) = called {
            self.give_up(&error.to_string());
        }
    }
    /// From the next touch on WebView2 takes them itself: the dashboard has to work, with or without the cursor.
    fn give_up(&self, why: &str) {
        self.contacts.take();
        self.sent.set(None);
        if !self.failed.replace(true) {
            let why = why.to_string();
            std::thread::spawn(move || crate::crash_log::note("Touch Dashboard", &format!("Its page does not take touches from MYLE: {why}")));
        }
    }
}

/// What the page is made for, in its own pixels.
const MADE_FOR: (f64, f64) = (1024.0, 600.0);
/// A scale of 125 or 150% is for reading a large screen. A small one has no pixel to give away: there the page gets them
/// back, as far as it needs them. Never smaller than the screen's own pixels, which is what its sizes were chosen in.
fn zoom(width: i32, height: i32, scale: f64) -> f64 {
    // An upright screen shows the same, one below the other.
    let (long, short) = (width.max(height), width.min(height));
    let room = (f64::from(long) / scale / MADE_FOR.0).min(f64::from(short) / scale / MADE_FOR.1);
    room.min(1.0).max(1.0 / scale.max(1.0))
}
/// What the page gets of a whole screen, in its own pixels.
fn page(width: i32, height: i32, scale: f64) -> (f64, f64) {
    let zoom = zoom(width, height, scale);
    ((f64::from(width) / scale / zoom).round(), (f64::from(height) / scale / zoom).round())
}
/// The same for a screen that is there, whether or not the dashboard is on it.
pub(super) fn page_on(screen: &Screen) -> (f64, f64) {
    let (mut dpi, mut same) = (96, 96);
    // SAFETY: Windows finds the screen by its place, and fills in two numbers.
    unsafe { GetDpiForMonitor(MonitorFromPoint(POINT { x: screen.x, y: screen.y }, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &mut dpi, &mut same) };
    page(screen.width.cast_signed(), screen.height.cast_signed(), f64::from(dpi.max(96)) / 96.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
struct Point {
    x: f64,
    y: f64,
}
/// `Input.dispatchTouchEvent`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    r#type: &'static str,
    touch_points: Vec<Point>,
}
struct Finger {
    id: u32,
    at: Point,
    /// It was down before and another came between: as it leaves, that is no tap.
    again: bool,
}
/// The page is told of one finger at a time, the last that went down. The
/// protocol cannot lift one of two; and this way a button can be tapped while
/// another finger holds a slider, which goes on after that.
#[derive(Default)]
struct Contacts {
    /// The last one is the one that counts.
    down: Vec<Finger>,
    waiting: VecDeque<Event>,
}
impl Contacts {
    fn finger(&mut self, kind: Kind, id: u32, (x, y): (f64, f64)) {
        let at = Point { x, y };
        if kind == Kind::Down {
            self.down.retain(|finger| finger.id != id);
            if !self.down.is_empty() {
                self.tell("touchCancel", None);
            }
            self.down.push(Finger { id, at, again: false });
            return self.tell("touchStart", Some(at));
        }
        // One that went down before the page was there is not known.
        let Some(place) = self.down.iter().position(|finger| finger.id == id) else { return };
        let counts = place + 1 == self.down.len();
        if kind == Kind::Move {
            let moved = std::mem::replace(&mut self.down[place].at, at) != at;
            if counts && moved {
                self.tell("touchMove", Some(at));
            }
            return;
        }
        let gone = self.down.remove(place);
        if !counts {
            return;
        }
        self.tell(if kind == Kind::Up && !gone.again { "touchEnd" } else { "touchCancel" }, None);
        if let Some(finger) = self.down.last_mut() {
            finger.again = true;
            let at = finger.at;
            self.tell("touchStart", Some(at));
        }
    }
    fn tell(&mut self, r#type: &'static str, at: Option<Point>) {
        let event = Event { r#type, touch_points: at.into_iter().collect() };
        // Only where the finger is now matters.
        match self.waiting.back_mut() {
            Some(last) if r#type == "touchMove" && last.r#type == "touchMove" => *last = event,
            _ => self.waiting.push_back(event),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(contacts: &mut Contacts) -> Vec<(&'static str, Option<f64>)> {
        contacts.waiting.drain(..).map(|event| (event.r#type, event.touch_points.first().map(|point| point.x))).collect()
    }

    #[test]
    fn a_small_screen_gives_all_its_pixels_to_the_page() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            assert_eq!(page(1024, 600, scale), (1024.0, 600.0), "the same at every scale");
            assert_eq!(page(600, 1024, scale), (600.0, 1024.0), "upright");
            assert_eq!(page(800, 480, scale), (800.0, 480.0), "it has no more");
        }
        assert_eq!(page(1920, 1080, 1.5), (1280.0, 720.0), "with room enough, Windows' scale stays");
        assert_eq!(page(1280, 800, 1.5), (1024.0, 640.0), "and is taken back only as far as it has to be");
    }
    #[test]
    fn a_tap_and_a_drag_arrive_as_they_were_made() {
        let mut contacts = Contacts::default();
        contacts.finger(Kind::Down, 7, (100.0, 50.0));
        contacts.finger(Kind::Move, 7, (100.0, 50.0));
        contacts.finger(Kind::Up, 7, (100.0, 50.0));
        assert_eq!(sent(&mut contacts), [("touchStart", Some(100.0)), ("touchEnd", None)], "a finger that rests moves nothing");
        contacts.finger(Kind::Down, 8, (100.0, 50.0));
        for x in [110.0, 120.0, 130.0] {
            contacts.finger(Kind::Move, 8, (x, 50.0));
        }
        contacts.finger(Kind::Up, 8, (130.0, 50.0));
        assert_eq!(sent(&mut contacts), [("touchStart", Some(100.0)), ("touchMove", Some(130.0)), ("touchEnd", None)], "a page that is behind gets the last place");
    }

    #[test]
    fn a_second_finger_taps_while_the_first_one_drags() {
        let mut contacts = Contacts::default();
        contacts.finger(Kind::Down, 1, (10.0, 0.0));
        contacts.finger(Kind::Move, 1, (11.0, 0.0));
        contacts.finger(Kind::Down, 2, (20.0, 0.0));
        contacts.finger(Kind::Move, 1, (12.0, 0.0));
        contacts.finger(Kind::Up, 2, (20.0, 0.0));
        contacts.finger(Kind::Move, 1, (13.0, 0.0));
        contacts.finger(Kind::Up, 1, (13.0, 0.0));
        assert_eq!(sent(&mut contacts), [
            ("touchStart", Some(10.0)), ("touchMove", Some(11.0)), ("touchCancel", None),
            ("touchStart", Some(20.0)), ("touchEnd", None),
            // The first goes on from where it is by now, and is no tap as it leaves.
            ("touchStart", Some(12.0)), ("touchMove", Some(13.0)), ("touchCancel", None),
        ]);
        assert!(contacts.down.is_empty());
    }

    #[test]
    fn a_finger_that_no_longer_counts_leaves_unnoticed() {
        let mut contacts = Contacts::default();
        contacts.finger(Kind::Down, 1, (10.0, 0.0));
        contacts.finger(Kind::Down, 2, (20.0, 0.0));
        contacts.waiting.clear();
        contacts.finger(Kind::Up, 1, (10.0, 0.0));
        assert!(contacts.waiting.is_empty());
        contacts.finger(Kind::Up, 2, (20.0, 0.0));
        assert_eq!(sent(&mut contacts), [("touchEnd", None)]);
    }

    #[test]
    fn a_touch_that_windows_takes_back_ends() {
        let mut contacts = Contacts::default();
        contacts.finger(Kind::Move, 3, (1.0, 1.0));
        contacts.finger(Kind::Up, 3, (1.0, 1.0));
        assert!(contacts.waiting.is_empty(), "it never began here");
        contacts.finger(Kind::Down, 3, (1.0, 1.0));
        contacts.finger(Kind::Cancel, 3, (1.0, 1.0));
        contacts.finger(Kind::Up, 3, (1.0, 1.0));
        assert_eq!(sent(&mut contacts), [("touchStart", Some(1.0)), ("touchCancel", None)]);
    }

    #[test]
    fn the_page_gets_what_the_protocol_asks_for() {
        let mut contacts = Contacts::default();
        contacts.finger(Kind::Down, 5, (12.5, 8.0));
        contacts.finger(Kind::Up, 5, (12.5, 8.0));
        let sent = serde_json::to_value(&contacts.waiting).unwrap();
        assert_eq!(sent, serde_json::json!([{ "type": "touchStart", "touchPoints": [{ "x": 12.5, "y": 8.0 }] }, { "type": "touchEnd", "touchPoints": [] }]));
    }
}
