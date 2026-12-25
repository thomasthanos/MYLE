//! COM on this program's threads, and the one thread that does file work through the Windows shell.
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, Sender, channel};
use windows::Win32::System::Com::{
    COINIT, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize,
};
/// COM set up on this thread, and undone with it: a borrowed thread goes back as it was.
pub struct Com {
    ours: bool,
    // Undone on the thread that set it up, so it must not leave it.
    _here: std::marker::PhantomData<*const ()>,
}
impl Com {
    /// For what the shell wants on a thread of its own kind (apartment-threaded).
    pub fn apartment() -> Result<Self, String> {
        let com = Self::set_up(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        if com.ours { Ok(com) } else { Err("Windows could not prepare this work (COM is set up another way).".into()) }
    }
    /// For parts of Windows that work on any thread: how it is set up already is fine too.
    pub fn any() -> Self {
        Self::set_up(COINIT_MULTITHREADED)
    }
    fn set_up(kind: COINIT) -> Self {
        // SAFETY: paired with CoUninitialize in Drop when it succeeded.
        let ours = unsafe { CoInitializeEx(None, kind) }.is_ok();
        Self { ours, _here: std::marker::PhantomData }
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.ours {
            // SAFETY: this thread's own successful CoInitializeEx.
            unsafe { CoUninitialize() };
        }
    }
}
type Job = Box<dyn FnOnce() + Send>;
struct ShellThread {
    jobs: Sender<Job>,
    id: u32,
}
/// Runs `work` on the one thread MYLE keeps for the shell's file operations, and waits for it: call it
/// from a blocking thread. Other programs hook into those operations (Dropbox, for one), and Windows
/// keeps their hooks tied to the thread that first deleted something. When each deletion had a thread
/// of its own, the hooks went with it, and the next deletion fell inside shell32.dll.
pub fn on_shell_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};
    const GONE: &str = "Windows stopped while it worked on this file.";
    static THREAD: OnceLock<Option<ShellThread>> = OnceLock::new();
    let thread = THREAD.get_or_init(start).as_ref().ok_or("Windows could not start its file work.")?;
    let (answer, answered) = channel();
    thread
        .jobs
        .send(Box::new(move || {
            // A panic is logged where it happens; it must not end the thread every later deletion needs.
            let _ = answer.send(std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)));
        }))
        .map_err(|_| GONE)?;
    // SAFETY: wakes a thread of this program that never ends; the message itself says nothing.
    unsafe { PostThreadMessageW(thread.id, WM_APP, 0, 0) };
    answered.recv().map_err(|_| GONE)?.map_err(|_| GONE.to_string())
}
fn start() -> Option<ShellThread> {
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{MSG, PM_NOREMOVE, PeekMessageW};
    let (jobs, waiting) = channel::<Job>();
    let (ready, started) = channel();
    std::thread::Builder::new()
        .name("shell-files".into())
        .spawn(move || {
            let Ok(_com) = Com::apartment() else { return };
            // SAFETY: gives this thread its message queue, so a wake-up sent from now on waits in it.
            let id = unsafe {
                let mut message: MSG = std::mem::zeroed();
                PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
                GetCurrentThreadId()
            };
            if ready.send(id).is_ok() {
                work(&waiting);
            }
        })
        .ok()?;
    started.recv().ok().map(|id| ShellThread { jobs, id })
}
/// The thread's life: what it was asked, then the messages of the windows that hooks may have opened on it.
fn work(waiting: &Receiver<Job>) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetMessageW, MSG, TranslateMessage};
    loop {
        for job in waiting.try_iter() {
            job();
        }
        // SAFETY: a message of this thread, valid for the calls below.
        unsafe {
            let mut message: MSG = std::mem::zeroed();
            if GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    #[test]
    fn every_shell_job_runs_on_one_thread_that_stays() {
        let workers: Vec<_> =
            (0..6).map(|_| std::thread::spawn(|| on_shell_thread(|| std::thread::current().id()).unwrap())).collect();
        let ids: HashSet<_> = workers.into_iter().map(|worker| worker.join().unwrap()).collect();
        assert_eq!(ids.len(), 1);
        assert!(!ids.contains(&std::thread::current().id()));
    }
    #[test]
    fn a_job_that_panics_is_an_error_and_the_next_one_still_runs() {
        assert!(on_shell_thread(|| -> u32 { panic!("made for the test") }).is_err());
        assert_eq!(on_shell_thread(|| 7).unwrap(), 7);
    }
    #[test]
    fn com_is_undone_and_a_thread_set_up_another_way_is_refused() {
        std::thread::spawn(|| {
            drop(Com::any());
            // Back as it was: the other kind can be set up now.
            let apartment = Com::apartment().unwrap();
            assert!(!Com::any().ours, "already set up another way, and used as it is");
            drop(apartment);
            let _any = Com::any();
            assert!(Com::apartment().is_err());
        })
        .join()
        .unwrap();
    }
}
