//! The programs an uninstaller leaves running when it ends itself.
//!
//! An NSIS uninstaller copies itself to the temporary folder, starts the copy
//! and ends at once: the window the user answers belongs to the copy. Waiting
//! for the registered program alone said "still installed" while that window
//! was open, and a queue went on to the next app.
use std::collections::HashMap;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const POLL: Duration = Duration::from_millis(650);
/// Once the app is gone, how long a program that stays open (a closing page,
/// a survey in the browser) may still hold up the cleanup.
const AFTER_REMOVAL: Duration = Duration::from_secs(15);
/// An uninstaller left open is not waited for longer than this.
const LIMIT: Duration = Duration::from_secs(30 * 60);

/// A process is named by its id and when it started: ids are used again.
#[derive(Clone, Copy)]
struct Parent {
    started: u64,
    ended: u64,
}

pub(super) struct Successors {
    root: u32,
    root_process: OwnedHandle,
    parent: Parent,
    alive: HashMap<u32, u64>,
}

impl Successors {
    /// Call while the uninstaller `root` is running, or right after it ended.
    pub(super) fn of(root: u32) -> Option<Self> {
        let root_process = open_process(root)?;
        let parent = process_times(&root_process)?;
        // Keep the process object alive so Windows cannot reuse this PID
        // while we are still matching descendants to the uninstaller.
        Some(Self {
            root,
            root_process,
            parent,
            alive: HashMap::new(),
        })
    }

    /// Only programs created before the uninstaller exited can be its children.
    pub(super) fn root_ended(&mut self) {
        self.parent.ended = process_times(&self.root_process)
            .map(|times| times.ended)
            .filter(|&ended| ended != u64::MAX)
            .unwrap_or_else(now);
    }

    /// Whether a program it started, or one of those started, still runs.
    pub(super) fn running(&mut self) -> bool {
        let processes = processes();
        self.alive
            .retain(|pid, at| processes.contains_key(pid) && started_at(*pid) == Some(*at));
        loop {
            let found: Vec<_> = processes
                .iter()
                .filter(|(pid, _)| **pid != self.root && !self.alive.contains_key(pid))
                .filter_map(|(pid, parent)| {
                    let started = started_at(*pid)?;
                    let ours = if *parent == self.root {
                        (self.parent.started..=self.parent.ended).contains(&started)
                    } else {
                        self.alive.get(parent).is_some_and(|at| *at <= started)
                    };
                    ours.then_some((*pid, started))
                })
                .collect();
            if found.is_empty() {
                break;
            }
            self.alive.extend(found);
        }
        !self.alive.is_empty()
    }
}

/// Waits until the uninstaller's programs have ended, `stop` says so, or the
/// app has been gone for a while. Returns whether there was anything to wait for.
pub(super) async fn wait<F: Future<Output = bool>>(
    mut successors: Successors,
    gone: impl Fn() -> F,
    stop: impl Fn() -> bool,
) -> bool {
    let begun = tokio::time::Instant::now();
    let mut gone_since = None;
    let mut waited = false;
    loop {
        let looked = tauri::async_runtime::spawn_blocking(move || {
            let running = successors.running();
            (successors, running)
        })
        .await;
        let Ok((back, running)) = looked else {
            return waited;
        };
        successors = back;
        if !running || stop() || begun.elapsed() >= LIMIT {
            return waited;
        }
        waited = true;
        if gone().await {
            let since = *gone_since.get_or_insert_with(tokio::time::Instant::now);
            if since.elapsed() >= AFTER_REMOVAL {
                return waited;
            }
        } else {
            gone_since = None;
        }
        tokio::time::sleep(POLL).await;
    }
}

/// Now, as Windows counts it: 100-nanosecond steps since 1601.
fn now() -> u64 {
    const UNIX_EPOCH_1601: u64 = 116_444_736_000_000_000;
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    UNIX_EPOCH_1601 + (since.as_nanos() / 100) as u64
}

fn open_process(pid: u32) -> Option<OwnedHandle> {
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: the non-inheritable handle, when returned, has one owner.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        (!process.is_null()).then(|| OwnedHandle::from_raw_handle(process))
    }
}

fn process_times(process: &OwnedHandle) -> Option<Parent> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetProcessTimes;
    let whole =
        |time: &FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    // SAFETY: the handle is owned by the caller and each output is a live local.
    unsafe {
        let mut times = [FILETIME::default(); 4];
        let [created, exited, kernel, user] = &mut times;
        let read = GetProcessTimes(process.as_raw_handle(), created, exited, kernel, user) != 0;
        read.then(|| Parent {
            started: whole(created),
            ended: match whole(exited) {
                0 => u64::MAX,
                time => time,
            },
        })
    }
}

/// When `pid` started, if it is still running.
fn started_at(pid: u32) -> Option<u64> {
    let times = process_times(&open_process(pid)?)?;
    (times.ended == u64::MAX).then_some(times.started)
}

/// Every process and the one that started it.
fn processes() -> HashMap<u32, u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    let mut found = HashMap::new();
    // SAFETY: the snapshot is closed below; `entry` has its size set.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return found;
        }
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more {
            found.insert(entry.th32ProcessID, entry.th32ParentProcessID);
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::process::{CREATE_NO_WINDOW, system32};
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command, Stdio};

    /// A program that starts another, which runs for `seconds`, and ends.
    fn hands_over(seconds: u32) -> Child {
        Command::new(system32("cmd.exe"))
            .raw_arg(format!(
                "/d /c start \"\" /b ping.exe -n {} 127.0.0.1",
                seconds + 1
            ))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .unwrap()
    }

    fn after(child: &mut Child) -> Successors {
        let mut successors = Successors::of(child.id()).unwrap();
        assert!(child.wait().unwrap().success());
        successors.root_ended();
        successors
    }

    #[tokio::test]
    async fn an_uninstaller_that_hands_over_to_a_copy_is_waited_for() {
        let begun = std::time::Instant::now();
        let successors = after(&mut hands_over(3));
        assert!(
            begun.elapsed() < Duration::from_secs(2),
            "the first program ends at once"
        );
        assert!(wait(successors, || async { false }, || false).await);
        assert!(
            begun.elapsed() >= Duration::from_secs(2),
            "its successor was waited for"
        );
    }

    #[tokio::test]
    async fn a_cancelled_queue_and_a_plain_uninstaller_do_not_wait() {
        let begun = std::time::Instant::now();
        // Keep the cancelled fixture's PID reserved while its ping is still running.
        let mut cancelled = hands_over(4);
        assert!(!wait(after(&mut cancelled), || async { false }, || true).await);
        let mut plain = Command::new(system32("cmd.exe"))
            .args(["/d", "/c", "exit 0"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .unwrap();
        let successors = after(&mut plain);
        assert_eq!(
            successors.parent.ended,
            process_times(&successors.root_process).unwrap().ended
        );
        assert!(!wait(successors, || async { false }, || false).await);
        assert!(begun.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn programs_started_by_others_are_not_successors() {
        // A program of this test, not of the process that ended.
        let mut other = hands_over(2);
        let mut unrelated = Successors::of(other.id()).unwrap();
        unrelated.root = u32::MAX;
        assert!(!unrelated.running());
        // Nor one started under the same id after the uninstaller ended.
        let mut reused = Successors::of(other.id()).unwrap();
        other.wait().unwrap();
        reused.parent.ended = reused.parent.started.saturating_sub(1);
        assert!(!reused.running());
    }
}
