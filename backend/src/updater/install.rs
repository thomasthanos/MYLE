//! Putting a checked setup in place, and handing over to the new version.
use std::path::Path;
use std::time::Duration;
use tauri::AppHandle;
use super::stage::Checked;
use super::state::Step;
use super::{JUST_UPDATED_ARG, log};
use crate::apps::JobHandle;
use crate::download::err;
use crate::shown_window;

/// How an installation ended when MYLE is still here.
#[derive(Debug, PartialEq)]
pub(super) enum Failure {
    /// Windows' administrator approval was declined.
    Declined,
    /// Nothing changed: the same setup can be tried again.
    NotInstalled(String),
    /// The setup still works on the files, longer than it should.
    StillRunning,
    /// The new version is in place, but it did not open.
    NotOpened(String),
}

/// Puts `setup` in place and hands over. On success this copy is on its way
/// out. `exclusive`: nothing else that installs or cleans runs meanwhile.
pub(super) async fn run(app: &AppHandle, setup: Checked, exclusive: JobHandle, on: impl Fn(Step)) -> Result<(), Failure> {
    approve(&setup, &on).await?;
    on(Step::Installing);
    // The folder this copy runs from, not whichever install the registry names: with two installs the one that was running would be restarted as "updated" without being touched.
    let exe = installed_exe();
    let folder = exe.as_deref().and_then(Path::parent).map(Path::to_path_buf);
    // The seamless way: everything slow happens while MYLE is still on screen. The setup swaps the files in place while it runs (Windows lets a running program be renamed), the new version starts, and this one closes once its window is up.
    if let (Some(exe), Some(folder)) = (exe, &folder) {
        match live_install(&setup, folder).await.map_err(Failure::NotInstalled)? {
            LiveInstall::Installed => {
                on(Step::Restarting);
                return hand_over(app, &exe).await.map_err(Failure::NotOpened);
            }
            LiveInstall::NeedsSetup => {}
            LiveInstall::Pending { child, error } => {
                log(&format!("live setup still owned after wait failure: {error}"));
                // A live file swap must finish or roll back itself. Keep the lane even after returning control to the page.
                let app = app.clone();
                tokio::spawn(async move {
                    let _setup = setup;
                    let (status, _exclusive) = owned_setup_exit(*child, exclusive).await;
                    let result = if status.success() {
                        hand_over(&app, &exe).await.map_err(Failure::NotOpened)
                    } else {
                        Err(Failure::NotInstalled(format!("The setup could not put the new version in place ({status}).")))
                    };
                    super::state::ended_late(&app, result);
                });
                return Err(Failure::StillRunning);
            }
        }
    }
    // Its own window instead. `/P` shows the setup's progress, which starts at once, waits for this app to quit, and opens the new version just before it closes. `/UPDATE` keeps shortcuts as the user left them; `/R` asks for the relaunch.
    let mut child = spawn(&setup, &["/P", "/UPDATE", "/R"], folder.as_deref()).map_err(Failure::NotInstalled)?;
    // Stay on screen until it is there, so there is never a moment with neither.
    wait_for_setup_window(&mut child, Duration::from_secs(10)).await.map_err(Failure::NotInstalled)?;
    app.exit(0);
    Ok(())
}
/// Windows has to trust MYLE's publisher before a setup may run unseen: asked
/// once per PC, with the checked file held meanwhile.
async fn approve(setup: &Checked, on: &impl Fn(Step)) -> Result<(), Failure> {
    use crate::publisher_offer::{requires_machine_trust, trust_machine};
    let path = setup.path().to_path_buf();
    let blocking = |work: Box<dyn FnOnce() -> Result<bool, String> + Send>| async move {
        tauri::async_runtime::spawn_blocking(work).await.map_err(err).and_then(|done| done).map_err(Failure::NotInstalled)
    };
    if !blocking(Box::new(move || Ok(requires_machine_trust(&path)))).await? {
        return Ok(());
    }
    on(Step::Authorizing);
    if blocking(Box::new(trust_machine)).await? { Ok(()) } else { Err(Failure::Declined) }
}
/// `/D=` goes last, as the setup reads it.
fn spawn(setup: &Checked, arguments: &[&str], folder: Option<&Path>) -> Result<tokio::process::Child, String> {
    let mut command = tokio::process::Command::new(setup.path());
    command.args(arguments);
    if let Some(folder) = folder {
        command.arg(format!("/D={}", folder.display()));
    }
    command.spawn().map_err(|error| format!("The setup could not be started: {error}"))
}

/// This program, when it runs from its install folder (the setup leaves its
/// file list there). A copy elsewhere, a dev build, would only restart itself.
pub(crate) fn installed_exe() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.parent()?.join("install.json").is_file().then_some(exe)
}
/// The installed MYLE, wherever this copy runs from: the program its setup
/// listed in "Installed apps", while it and its file list are still there.
pub(crate) fn installed_copy() -> Option<std::path::PathBuf> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    let entry = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\MakeYourLifeEasier")
        .ok()?;
    let location: String = entry.get_value("InstallLocation").ok()?;
    let name: String = entry.get_value("MainBinaryName").ok()?;
    // A program in that folder, never a path out of it.
    let plain = std::path::Path::new(&name).file_name() == Some(std::ffi::OsStr::new(&name));
    let dir = std::path::PathBuf::from(location.trim().trim_matches('"'));
    let exe = dir.join(&name);
    (plain && name.to_ascii_lowercase().ends_with(".exe") && exe.is_file() && dir.join("install.json").is_file())
        .then_some(exe)
}
/// Runs the setup silently in live mode and waits for it: it only swaps
/// files, so a minute is far more than it needs.
async fn live_install(setup: &Checked, dir: &Path) -> Result<LiveInstall, String> {
    let mut child = spawn(setup, &["/S", "/UPDATE", "/LIVE"], Some(dir))?;
    let status = match wait_for_setup(&mut child, Duration::from_secs(60)).await {
        Ok(status) => status,
        Err(error) => return Ok(LiveInstall::Pending { child: Box::new(child), error }),
    };
    if status.success() {
        log("live update installed");
        Ok(LiveInstall::Installed)
    } else {
        // Only fall back after a confirmed exit. A wait/termination error must reach the UI instead of starting a second file writer.
        log(&format!("live update exited with {status}, using the setup window"));
        Ok(LiveInstall::NeedsSetup)
    }
}
enum LiveInstall {
    Installed,
    NeedsSetup,
    Pending { child: Box<tokio::process::Child>, error: String },
}
/// Retain maintenance ownership until this exact installer has exited.
/// An OS wait failure is not evidence that it stopped writing files.
async fn owned_setup_exit<Owner: Send>(
    mut child: tokio::process::Child,
    owner: Owner,
) -> (std::process::ExitStatus, Owner) {
    let mut reported = false;
    // Waiting can fail for good (a handle Windows will not wait on): this
    // holds the update lane, so it gives up after a while instead of
    // holding it forever, and reports the setup as failed.
    for _ in 0..600 {
        match child.wait().await {
            Ok(status) => return (status, owner),
            Err(error) => {
                if !reported {
                    log(&format!("waiting for owned setup exit: {error}"));
                    reported = true;
                }
                if let Ok(Some(status)) = child.try_wait() {
                    return (status, owner);
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
    }
    log("gave up waiting for the owned setup after ten minutes");
    use std::os::windows::process::ExitStatusExt;
    (std::process::ExitStatus::from_raw(1), owner)
}
async fn wait_for_setup(
    child: &mut tokio::process::Child,
    limit: Duration,
) -> Result<std::process::ExitStatus, String> {
    match tokio::time::timeout(limit, child.wait()).await {
        Ok(status) => status.map_err(err),
        Err(_) => Err("the setup exceeded its initial wait; retaining it until exit".into()),
    }
}
async fn wait_for_setup_window(
    child: &mut tokio::process::Child,
    limit: Duration,
) -> Result<(), String> {
    let pid = child.id().ok_or("The setup closed before its window opened.")?;
    let waited = tokio::task::spawn_blocking(move || shown_window::wait_for_window(pid, limit))
        .await
        .unwrap_or(shown_window::Wait::TimedOut);
    log(&format!("setup window: {waited:?}"));
    match waited {
        shown_window::Wait::Shown => Ok(()),
        shown_window::Wait::Exited => {
            let status = child.wait().await.map_err(err)?;
            Err(format!("The setup closed before its window opened ({status})."))
        }
        shown_window::Wait::TimedOut => {
            child.kill().await.map_err(err)?;
            Err("The setup did not open in time and was stopped.".into())
        }
    }
}
/// After an update the previous version's files that were still in use stay
/// behind as `*.myle-old`, and its setup may only just be closing. Once they
/// are let go they can go: a few tries, off the main thread.
pub fn sweep_leftovers_later() {
    let folder = installed_exe().and_then(|exe| exe.parent().map(Path::to_path_buf));
    std::thread::spawn(move || {
        for wait in [3, 20, 90] {
            std::thread::sleep(Duration::from_secs(wait));
            if super::just_updated() {
                super::stage::discard();
            }
            if folder.as_deref().is_none_or(|folder| !sweep(folder)) {
                return;
            }
        }
    });
}
/// Deletes `*.myle-old` under `dir`; true if any is still there.
fn sweep(dir: &std::path::Path) -> bool {
    let mut left = false;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        match entry.file_type() {
            // The app's own data lives in the install folder too.
            Ok(kind) if kind.is_dir() && entry.file_name() == "data" => {}
            Ok(kind) if kind.is_dir() => left |= sweep(&path),
            Ok(_) if entry.file_name().to_string_lossy().ends_with(".myle-old") => {
                left |= std::fs::remove_file(&path).is_err();
            }
            _ => {}
        }
    }
    left
}
/// Starts the version that is in place and quits once its window is on screen,
/// so one of the two is always visible. This copy's place (`one_copy`) goes
/// first, or the new version would only hand its arguments over and exit.
///
/// "On screen" means a real, painted window (`shown_window`): not the hidden
/// helper window Tauri makes at once, which used to end this wait before the
/// new version had anything to show. Should it exit without a window, this
/// copy stays, in its place as before.
///
/// The Touch Dashboard goes with this copy; the new version opens it again.
pub(super) async fn hand_over(app: &AppHandle, exe: &Path) -> Result<(), String> {
    crate::one_copy::let_go(app).await?;
    let started = std::time::Instant::now();
    let opened = match std::process::Command::new(exe).arg(JUST_UPDATED_ARG).args(crate::touch_dashboard::reopen_argument(app)).current_dir(exe.parent().unwrap_or(exe)).spawn() {
        Ok(child) => {
            let pid = child.id();
            let waited = tokio::task::spawn_blocking(move || shown_window::wait_for_window(pid, HAND_OVER_WAIT))
                .await
                .unwrap_or(shown_window::Wait::TimedOut);
            log(&format!("hand-over: {waited:?} after {} ms", started.elapsed().as_millis()));
            if waited == shown_window::Wait::Exited { Err("it closed at once".to_string()) } else { Ok(()) }
        }
        Err(error) => Err(error.to_string()),
    };
    if let Err(reason) = opened {
        crate::one_copy::take_back(app).await?;
        return Err(format!("MYLE is updated, but the new version did not open ({reason}). It opens the next time you start MYLE."));
    }
    app.exit(0);
    Ok(())
}
/// How long the previous version waits for the new one's window. A cold
/// WebView2 start on a slow PC takes a few seconds; past this, it quits anyway.
const HAND_OVER_WAIT: Duration = Duration::from_secs(20);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::Jobs;

    fn hidden_command(program: &str) -> tokio::process::Command {
        let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        let mut command = tokio::process::Command::new(
            std::path::PathBuf::from(windows).join("System32").join(program),
        );
        command
            .creation_flags(0x0800_0000)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        command
    }
    #[tokio::test]
    async fn a_slow_live_setup_is_not_killed_mid_transaction() {
        let mut child = hidden_command("ping.exe").args(["-n", "10", "127.0.0.1"]).spawn().unwrap();
        let result = wait_for_setup(&mut child, Duration::from_millis(50)).await;
        let stopped = child.try_wait().unwrap().is_some();
        if !stopped {
            child.kill().await.unwrap();
        }
        assert!(result.is_err());
        assert!(!stopped, "a live setup must finish or roll back its file transaction itself");
    }
    #[tokio::test]
    async fn a_slow_live_setup_blocks_retries_until_its_exact_child_exits() {
        let jobs = Jobs::default();
        let owner = jobs.start_exclusive("application-update").unwrap();
        let mut child = hidden_command("ping.exe").args(["-n", "2", "127.0.0.1"]).spawn().unwrap();
        assert!(wait_for_setup(&mut child, Duration::from_millis(50)).await.is_err());
        let waiting = tokio::spawn(owned_setup_exit(child, owner));
        assert!(jobs.start_exclusive("another-update").is_err());
        assert!(jobs.start("another-install").is_err());
        let (status, owner) = waiting.await.unwrap();
        assert!(status.success());
        assert!(jobs.start_exclusive("handover-race").is_err(), "ownership survives until the caller finishes handover");
        drop(owner);
        assert!(jobs.is_idle(), "maintenance becomes available again after setup and handover finish");
    }
    #[tokio::test]
    async fn a_setup_that_exits_without_a_window_is_an_error() {
        let mut child = hidden_command("cmd.exe").args(["/c", "exit", "1"]).spawn().unwrap();
        let result = wait_for_setup_window(&mut child, Duration::from_secs(2)).await;
        assert!(result.is_err(), "do not quit MYLE after its setup failed to open");
    }
    #[tokio::test]
    async fn a_setup_that_never_shows_a_window_is_stopped_and_reported() {
        let mut child = hidden_command("ping.exe").args(["-n", "10", "127.0.0.1"]).spawn().unwrap();
        let result = wait_for_setup_window(&mut child, Duration::from_millis(50)).await;
        let stopped = child.try_wait().unwrap().is_some();
        if !stopped {
            child.kill().await.unwrap();
        }
        assert!(result.is_err(), "MYLE must stay open when its setup does not show");
        assert!(stopped, "do not leave an invisible setup waiting to close MYLE later");
    }
    #[test]
    fn only_what_an_update_left_behind_is_swept() {
        let folder = crate::test_dirs::temp_dir("update-sweep");
        std::fs::create_dir_all(folder.join("extension")).unwrap();
        std::fs::create_dir_all(folder.join("data")).unwrap();
        for name in ["MYLE.exe", "MYLE.exe.myle-old", "extension/popup.js.myle-old", "data/mine.myle-old"] {
            std::fs::write(folder.join(name), b"x").unwrap();
        }
        assert!(!sweep(&folder), "nothing is left");
        assert!(folder.join("MYLE.exe").is_file() && folder.join("data/mine.myle-old").is_file());
        assert!(!folder.join("MYLE.exe.myle-old").exists() && !folder.join("extension/popup.js.myle-old").exists());
    }
}
