//! What the touches did, for the trials on the real screen: whether the focus
//! stayed, how soon the cursor was back, how soon the page answered. Debug
//! builds show it on the dashboard, and with `MYLE_TOUCH_TRACE=<file>` also
//! write each step down. In a release build all of this is empty.
use std::time::Duration;
use windows_sys::Win32::Foundation::HWND;
use super::cursor::Look;

/// Milliseconds, except the counts.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Trial {
    touches: u32,
    /// Another window had the focus after a touch than before it.
    focus_changed: u32,
    /// The panel itself got it.
    took_focus: u32,
    /// WebView2 asked for it, and was refused.
    refused: u32,
    /// The longest that the cursor was not as it was before the touch.
    cursor_wrong: Option<u32>,
    /// From the touch to the first picture after it, for 95 of 100 touches.
    answered: Option<u32>,
}

#[cfg(not(debug_assertions))]
mod kept {
    use super::*;
    pub(in super::super) fn touched(_: HWND, _: HWND) {}
    pub(in super::super) fn settled(_: bool) {}
    pub(in super::super) fn took_focus() {}
    pub(in super::super) fn refused_focus() {}
    pub(in super::super) fn edit(_: bool) {}
    pub(in super::super) fn cursor(_: bool, _: Look) {}
    pub(in super::super) fn cursor_wrong(_: Duration) {}
    pub(in super::super) fn drawn() {}
    pub(in super::super) fn closed() {}
    pub(in super::super) fn begin() {}
    pub(in super::super) fn trial() -> Option<Trial> {
        None
    }
}

#[cfg(debug_assertions)]
mod kept {
    use std::io::Write;
    use std::sync::{Mutex, MutexGuard, OnceLock, mpsc};
    use std::time::Instant;
    use super::*;

    struct Kept {
        trial: Trial,
        /// The touch the page has not drawn an answer to yet.
        waiting: Option<Instant>,
        answers: Vec<u32>,
    }
    static KEPT: Mutex<Kept> = Mutex::new(Kept {
        trial: Trial { touches: 0, focus_changed: 0, took_focus: 0, refused: 0, cursor_wrong: None, answered: None },
        waiting: None,
        answers: Vec::new(),
    });
    fn kept() -> MutexGuard<'static, Kept> {
        KEPT.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The file, if one was asked for.
    fn lines() -> Option<&'static (Instant, mpsc::Sender<String>)> {
        static LINES: OnceLock<Option<(Instant, mpsc::Sender<String>)>> = OnceLock::new();
        let lines = LINES.get_or_init(|| {
            let mut file = std::fs::OpenOptions::new().create(true).append(true).open(std::env::var_os("MYLE_TOUCH_TRACE")?).ok()?;
            let (tell, told) = mpsc::channel::<String>();
            std::thread::spawn(move || told.iter().try_for_each(|line| writeln!(file, "{line}")));
            Some((Instant::now(), tell))
        });
        lines.as_ref()
    }
    /// The UI thread only hands the line over: it never waits for the disk.
    fn write(line: String) {
        if let Some((start, lines)) = lines() {
            let _ = lines.send(format!("{:>10.3} {line}", start.elapsed().as_secs_f64()));
        }
    }
    fn millis(time: Duration) -> u32 {
        time.as_millis() as u32
    }
    pub(super) fn slowest_of_most(times: &[u32]) -> Option<u32> {
        let mut times = times.to_vec();
        times.sort_unstable();
        times.get((times.len() * 95).div_ceil(100).checked_sub(1)?).copied()
    }

    pub(in super::super) fn begin() {
        *kept() = Kept { trial: Trial::default(), waiting: None, answers: Vec::new() };
        write("a new trial".into());
    }
    pub(in super::super) fn touched(foreground: HWND, panel: HWND) {
        let mut kept = kept();
        kept.trial.touches += 1;
        kept.waiting = Some(Instant::now());
        if lines().is_some() {
            let who = if foreground == panel { "THE PANEL".into() } else { program(foreground) };
            write(format!("touch {}, {who} has the focus", kept.trial.touches));
        }
    }
    /// A window's program, for the file only: `game.exe`.
    fn program(window: HWND) -> String {
        let mut process = 0;
        // SAFETY: the result is a local.
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(window, &mut process) };
        let program = crate::processes::program_of(process);
        program.and_then(|program| Some(program.file_name()?.to_string_lossy().into_owned())).unwrap_or_else(|| "nobody".into())
    }
    pub(in super::super) fn settled(same_focus: bool) {
        if !same_focus {
            kept().trial.focus_changed += 1;
        }
        write(format!("touch over, the focus stayed: {same_focus}"));
    }
    pub(in super::super) fn took_focus() {
        kept().trial.took_focus += 1;
        // What made it do so is on this thread's stack.
        if lines().is_some() {
            write(format!("THE PANEL TOOK THE FOCUS\n{}", std::backtrace::Backtrace::force_capture()));
        }
    }
    pub(in super::super) fn refused_focus() {
        kept().trial.refused += 1;
        write("WebView2 asked for the focus, and was refused".into());
    }
    pub(in super::super) fn edit(on: bool) {
        write(format!("edit: {on}"));
    }
    /// What the cursor looks like from now on.
    pub(in super::super) fn cursor(on_panel: bool, look: Look) {
        if lines().is_none() {
            return;
        }
        use windows_sys::Win32::UI::WindowsAndMessaging::{IDC_ARROW, IDC_HAND, IDC_IBEAM, IDC_SIZEWE, LoadCursorW};
        let known = [(IDC_ARROW, "arrow"), (IDC_HAND, "hand"), (IDC_IBEAM, "text"), (IDC_SIZEWE, "left-right")];
        // SAFETY: Windows' own shapes, which it keeps.
        let name = known.iter().find(|(id, _)| unsafe { LoadCursorW(std::ptr::null_mut(), *id) } as usize == look.shape);
        let name = if look.shape == 0 { "no shape" } else { name.map_or("another shape", |(_, name)| name) };
        write(format!("  cursor {}, {name}, {}", if look.shows { "shows" } else { "HIDDEN" }, if on_panel { "ON THE PANEL" } else { "in its place" }));
    }
    pub(in super::super) fn cursor_wrong(all: Duration) {
        let mut kept = kept();
        kept.trial.cursor_wrong = kept.trial.cursor_wrong.max(Some(millis(all)));
        write(format!("the cursor was not as before for {} ms in all", millis(all)));
    }
    /// The page has drawn since the last touch.
    pub(in super::super) fn drawn() {
        let mut kept = kept();
        let Some(after) = kept.waiting.take().map(|at| millis(at.elapsed())) else { return };
        kept.answers.push(after);
        kept.trial.answered = slowest_of_most(&kept.answers);
        write(format!("answered after {after} ms"));
    }
    pub(in super::super) fn closed() {
        write(format!("closed: {:?}", kept().trial));
    }
    pub(in super::super) fn trial() -> Option<Trial> {
        Some(kept().trial.clone())
    }
}
pub(super) use kept::*;

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::kept::slowest_of_most;

    #[test]
    fn one_slow_answer_in_twenty_is_let_go() {
        assert_eq!(slowest_of_most(&[]), None);
        assert_eq!(slowest_of_most(&[40]), Some(40));
        let mut times = vec![30; 19];
        times.push(400);
        assert_eq!(slowest_of_most(&times), Some(30));
        times.push(500);
        assert_eq!(slowest_of_most(&times), Some(400));
    }
}
