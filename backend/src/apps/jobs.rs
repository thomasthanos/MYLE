//! Registry of running install jobs, so the page can cancel them.
use super::process;
use super::{JobOutcome, winget::Mode};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::watch;

type WinGetResult = Result<JobOutcome, String>;

pub(super) enum WinGetStart {
    New(JobHandle, watch::Sender<Option<WinGetResult>>),
    Running(watch::Receiver<Option<WinGetResult>>),
}

#[derive(Default)]
struct JobState {
    pid: Option<u32>,
    cancelled: bool,
    winget: Option<(Mode, watch::Receiver<Option<WinGetResult>>)>,
}
#[derive(Default)]
struct Registry {
    jobs: HashMap<String, JobState>,
    /// An exclusive owner is used by operations, such as Spotify restore and
    /// purge, which must never overlap an app installer.
    exclusive_owner: Option<String>,
}
#[derive(Clone, Default)]
pub struct Jobs(Arc<Mutex<Registry>>);
impl Jobs {
    /// Registers a job; it is removed again when the handle is dropped.
    pub fn start(&self, id: &str) -> Result<JobHandle, String> {
        let mut registry = self.lock();
        self.start_job(&mut registry, id, JobState::default())
    }

    /// A second request for the same WinGet operation waits for the first result.
    pub(super) fn start_winget(&self, id: &str, mode: Mode) -> Result<WinGetStart, String> {
        let mut registry = self.lock();
        let running = registry
            .jobs
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(id));
        if let Some((running_mode, result)) = running.and_then(|(_, job)| job.winget.as_ref())
            && *running_mode == mode
        {
            return Ok(WinGetStart::Running(result.clone()));
        }

        let (finish, result) = watch::channel(None);
        let state = JobState {
            winget: Some((mode, result)),
            ..JobState::default()
        };
        let handle = self.start_job(&mut registry, id, state)?;
        Ok(WinGetStart::New(handle, finish))
    }

    fn start_job(
        &self,
        registry: &mut Registry,
        id: &str,
        state: JobState,
    ) -> Result<JobHandle, String> {
        if let Some(owner) = registry.exclusive_owner.as_deref() {
            return Err(format!(
                "{} is using MYLE right now. Wait for it to finish, then try again.",
                describe(owner)
            ));
        }
        if registry.jobs.keys().any(|key| key.eq_ignore_ascii_case(id)) {
            return Err(format!(
                "{} is already running — wait for it to finish.",
                describe(id)
            ));
        }
        registry.jobs.insert(id.to_string(), state);
        Ok(JobHandle {
            jobs: self.clone(),
            id: id.to_string(),
            exclusive: false,
        })
    }
    /// Atomically reserves the whole registry. This closes the check/start
    /// race that would otherwise let an Install Apps job begin during a
    /// destructive maintenance operation.
    pub fn start_exclusive(&self, id: &str) -> Result<JobHandle, String> {
        let mut registry = self.lock();
        // Say what is in the way, in words a person recognises, instead of
        // "wait for the current app task": nobody can act on that.
        if let Some(running) = registry.jobs.keys().next() {
            return Err(format!(
                "{} is still running. Wait for it to finish, then try again.",
                describe(running)
            ));
        }
        if let Some(owner) = registry.exclusive_owner.as_deref() {
            return Err(format!(
                "{} is still running. Wait for it to finish, then try again.",
                describe(owner)
            ));
        }
        registry.jobs.insert(id.to_string(), JobState::default());
        registry.exclusive_owner = Some(id.to_string());
        Ok(JobHandle {
            jobs: self.clone(),
            id: id.to_string(),
            exclusive: true,
        })
    }
    pub fn cancel(&self, id: &str) {
        let pid = {
            let mut jobs = self.lock();
            let Some((_, job)) = jobs
                .jobs
                .iter_mut()
                .find(|(key, _)| key.eq_ignore_ascii_case(id))
            else {
                return;
            };
            job.cancelled = true;
            job.pid
        };
        if let Some(pid) = pid {
            process::kill_tree(pid);
        }
    }
    #[cfg(test)]
    pub fn is_idle(&self) -> bool {
        self.lock().jobs.is_empty()
    }
    /// What runs, in words, for the question before MYLE closes.
    pub(crate) fn running(&self) -> Vec<String> {
        let mut running: Vec<String> = self.lock().jobs.keys().map(|id| describe(id)).collect();
        running.sort();
        running
    }
    pub fn cancel_all(&self) {
        let ids: Vec<String> = self.lock().jobs.keys().cloned().collect();
        for id in ids {
            self.cancel(&id);
        }
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, Registry> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}
pub struct JobHandle {
    jobs: Jobs,
    id: String,
    exclusive: bool,
}
impl JobHandle {
    /// Remembers the process to kill on cancel (None once it has exited).
    pub fn set_pid(&self, pid: Option<u32>) {
        if let Some(job) = self.jobs.lock().jobs.get_mut(&self.id) {
            job.pid = pid;
        }
    }
    /// The same question for a worker thread; a job that is over counts as
    /// cancelled.
    pub(crate) fn cancel_switch(&self) -> impl Fn() -> bool + Send + 'static {
        let (jobs, id) = (self.jobs.clone(), self.id.clone());
        move || jobs.lock().jobs.get(&id).is_none_or(|job| job.cancelled)
    }
    pub fn is_cancelled(&self) -> bool {
        self.jobs
            .lock()
            .jobs
            .get(&self.id)
            .is_some_and(|job| job.cancelled)
    }
}
impl Drop for JobHandle {
    fn drop(&mut self) {
        let mut registry = self.jobs.lock();
        registry.jobs.remove(&self.id);
        if self.exclusive && registry.exclusive_owner.as_deref() == Some(&self.id) {
            registry.exclusive_owner = None;
        }
    }
}
/// One running job, said the way a person would: "Photoshop 2027", "Spotify
/// Hub", "MYLE's own update". A job id is meaningless on screen.
fn describe(id: &str) -> String {
    if let Some(name) = super::creative::app_name(id) {
        return name;
    }
    if id.starts_with("spotify-hub") {
        return "Spotify Hub".into();
    }
    if id.starts_with("system-cleaner") {
        return "System Cleaner".into();
    }
    if id == "application-update" {
        return "MYLE's own update".into();
    }
    if id == "disk-analyzer-delete" {
        return "Disk Analyzer".into();
    }
    if let Some(name) = super::custom::app_name(id) {
        return name;
    }
    // A package of winget's ("VideoLAN.VLC"): the program after its maker, as words.
    if let Some((_, name)) = id.split_once('.').filter(|(maker, name)| !maker.is_empty() && !name.is_empty()) {
        return words(name);
    }
    "Another MYLE task".into()
}
/// "VisualStudioCode" as "Visual Studio Code"; "FFmpeg" stays as it is.
fn words(name: &str) -> String {
    let mut words = String::with_capacity(name.len() + 4);
    let mut before = ' ';
    for letter in name.chars() {
        if letter == '.' {
            words.push(' ');
        } else {
            if letter.is_uppercase() && before.is_lowercase() {
                words.push(' ');
            }
            words.push(letter);
        }
        before = letter;
    }
    words
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancel_marks_only_that_job_and_handles_are_cleaned_up() {
        let jobs = Jobs::default();
        let a = jobs.start("A").unwrap();
        let b = jobs.start("B").unwrap();
        let stop = a.cancel_switch();
        assert!(!stop());
        jobs.cancel("A");
        assert!(a.is_cancelled() && stop());
        assert!(!b.is_cancelled());
        drop(a);
        assert!(!jobs.lock().jobs.contains_key("A"));
        jobs.cancel("unknown"); // no-op
    }
    #[tokio::test]
    async fn duplicate_winget_requests_share_the_running_job_outcome() {
        let jobs = Jobs::default();
        for outcome in [
            Ok(JobOutcome::Done { note: None }),
            Err("Installer failed.".into()),
        ] {
            let WinGetStart::New(job, finish) =
                jobs.start_winget("Gyan.FFmpeg", Mode::Upgrade).unwrap()
            else {
                panic!("the first request starts the job");
            };
            let WinGetStart::Running(mut receiver) =
                jobs.start_winget("gyan.ffmpeg", Mode::Upgrade).unwrap()
            else {
                panic!("the duplicate request joins the job");
            };
            assert!(receiver.borrow().is_none());
            assert!(jobs.start_winget("Gyan.FFmpeg", Mode::Install).is_err());
            assert!(jobs.start("Gyan.FFmpeg").is_err());
            assert!(jobs.start_exclusive("system-cleaner").is_err());

            drop(job);
            finish.send_replace(Some(outcome.clone()));
            assert_eq!(
                *receiver.wait_for(Option::is_some).await.unwrap(),
                Some(outcome)
            );
            assert!(jobs.is_idle());
        }
    }
    #[test]
    fn a_busy_registry_says_what_is_busy_in_words_a_person_uses() {
        let jobs = Jobs::default();
        let creative = jobs.start("creative.photoshop.2026").unwrap();
        let error = jobs.start_exclusive("purge").err().expect("a busy registry refuses");
        assert!(error.contains("Photoshop 2027"), "names the app, got: {error}");
        assert!(error.contains("Wait for it to finish"), "says what to do, got: {error}");
        drop(creative);

        let spotify = jobs.start_exclusive("spotify-hub-1a2b").unwrap();
        let blocked = jobs.start("installer").err().expect("an exclusive job refuses others");
        assert!(blocked.contains("Spotify Hub"), "got: {blocked}");
        drop(spotify);

        let update = jobs.start_exclusive("application-update").unwrap();
        assert!(jobs.start("installer").err().is_some_and(|error| error.contains("MYLE's own update")));
        drop(update);
        assert!(jobs.start("installer").is_ok());
    }
    #[test]
    fn what_runs_is_named_as_a_person_knows_it() {
        let jobs = Jobs::default();
        let ids = ["Microsoft.VisualStudioCode", "Gyan.FFmpeg", "Mozilla.Firefox.DeveloperEdition", "disk-analyzer-delete", "installer"];
        let handles: Vec<_> = ids.iter().map(|id| jobs.start(id).unwrap()).collect();
        assert_eq!(jobs.running(), ["Another MYLE task", "Disk Analyzer", "FFmpeg", "Firefox Developer Edition", "Visual Studio Code"]);
        drop(handles);
        assert!(jobs.running().is_empty());
    }
    #[test]
    fn exclusive_job_blocks_both_directions_atomically() {
        let jobs = Jobs::default();
        let ordinary = jobs.start("installer").unwrap();
        assert!(jobs.start_exclusive("purge").is_err());
        drop(ordinary);
        let exclusive = jobs.start_exclusive("purge").unwrap();
        assert!(jobs.start("installer").is_err());
        assert!(jobs.start_exclusive("other").is_err());
        drop(exclusive);
        assert!(jobs.start("installer").is_ok());
    }
}
