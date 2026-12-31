//! Make Your Life Easier's own setup and uninstaller.
//!
//! One crate, two programs sharing everything but the payload:
//! - `setup.exe` carries the app (see `payload`) and installs it per user,
//!   with a window (`ui`), a progress-only window (`/P`, which the in-app
//!   updater uses as `/P /UPDATE /R`) or none (`/S`);
//! - `uninstall.exe` is installed next to the app and removes it again,
//!   running from a copy of itself in %TEMP% (see `relocate`).

mod cache;
mod cleanup;
mod cli;
mod engine;
pub mod payload;
mod processes;
mod product;
mod publisher;
mod registry;
mod relocate;
mod sensors;
mod shell;
#[path = "../../src/shell_identity.rs"]
mod shell_identity;
#[path = "../../src/shortcut_preferences.rs"]
mod shortcut_preferences;
#[path = "../../src/shown_window.rs"]
mod shown_window;
mod ui;
mod webview2;
#[path = "../../src/webview_policy.rs"]
mod webview_policy;
#[path = "../../src/window_placement.rs"]
mod window_placement;

use std::path::{Path, PathBuf};
use std::time::Duration;

use cleanup::AfterExit;
use cli::Cli;

/// Exit codes reported to the program that started setup or uninstall.
const FAILED: i32 = 1;
const DECLINED: i32 = 2;
const ALREADY_RUNNING: i32 = 3;
const STILL_RUNNING: i32 = 4;

pub fn setup_main(payload: &'static [u8]) -> i32 {
    let cli = cli::parse(std::env::args_os().skip(1).map(|argument| argument.to_string_lossy().into_owned()));
    let Some(_lock) = shell::SingleInstance::acquire() else {
        return already_running(cli.silent);
    };
    if payload.is_empty() {
        if !cli.silent {
            if webview2::installed() {
                let (_code, after_exit) = ui::run(
                    ui::Mode::Notice {
                        title: format!("{} Setup", product::NAME),
                        message: "This setup was built without the app inside.".into(),
                        kind: "error",
                        action_label: Some("OK".into()),
                    },
                    Cli::default(),
                );
                finish_and_report(after_exit, cli.silent);
            } else {
                shell::message(
                    product::NAME,
                    "This setup was built without the app inside.",
                    true,
                );
            }
        }
        return FAILED;
    }
    if cli.silent {
        return silent_install(payload, &cli);
    }
    if !webview2::installed() {
        let ok = shell::ask(
            &format!("{} Setup", product::NAME),
            &format!(
                "{} needs the Microsoft Edge WebView2 Runtime, which is not on this PC yet.\n\n\
                 Download and install it from Microsoft now?",
                product::NAME
            ),
        );
        if !ok {
            return DECLINED;
        }
        if let Err(error) = webview2::install(false) {
            shell::message(product::NAME, &error, true);
            return FAILED;
        }
    }
    let silent = cli.silent;
    let (code, after_exit) = ui::run(ui::Mode::Install { payload }, cli);
    finish_and_report(after_exit, silent);
    code
}

/// `/S`: no setup window. The exit code reports whether the install proceeded.
fn silent_install(payload: &'static [u8], cli: &Cli) -> i32 {
    let fresh_install = registry::install_dir().is_none();
    let dir = cli
        .dir
        .clone()
        .or_else(registry::install_dir)
        .unwrap_or_else(engine::default_dir);
    if engine::check_dir(&dir).is_err() {
        return FAILED;
    }
    let Ok(exe) = std::env::current_exe() else {
        return FAILED;
    };
    // The updater obtains approval before it starts a silent update.
    // Older updaters can use the interactive setup fallback.
    match publisher::approve_setup(&exe, !cli.update, || {}) {
        Ok(true) => {}
        Ok(false) => return DECLINED,
        Err(_) => return FAILED,
    }
    // `/LIVE`: the app stays open and restarts itself once we are done.
    let live = cli.live && cli.update;
    // Otherwise the updater quits the app right after starting us: give it time.
    let grace = if cli.update {
        Duration::from_secs(20)
    } else {
        Duration::from_secs(3)
    };
    if !live && engine::close_running(&dir, grace).is_err() {
        return STILL_RUNNING;
    }
    if !cli.update && !webview2::installed() && webview2::install(true).is_err() {
        return FAILED;
    }
    let shortcuts = if cli.no_shortcuts {
        engine::ShortcutMode::RefreshOnly
    } else if cli.update || !fresh_install {
        engine::ShortcutMode::Keep
    } else {
        engine::ShortcutMode::Choose(engine::ShortcutChoice::NEW_INSTALL)
    };
    let options = engine::InstallOptions {
        dir,
        shortcuts,
        live,
    };
    // A shortcut Windows refused does not fail a silent install: the app is
    // in place, and the updater could do nothing about it anyway.
    match engine::install(payload, &options, &mut |_| {}) {
        Ok(installed) => {
            if fresh_install && !cli.update && !cli.no_shortcuts {
                let _ = registry::remember_taskbar_choice(true);
            }
            if cli.relaunch && !live {
                let _ = shell::launch(&installed.exe, cli.update);
            }
            0
        }
        Err(_) => FAILED,
    }
}

pub fn uninstall_main() -> i32 {
    if let Some(code) = sensors::run_from_args() {
        return code;
    }
    let cli = cli::parse(std::env::args_os().skip(1).map(|argument| argument.to_string_lossy().into_owned()));
    // Read before the closure: `cli.parent` is moved out of `cli` further
    // down, which a closure holding `&cli` would make impossible.
    let silent_caller = cli.silent;
    let not_installed = || {
        if webview2::installed() {
            let (_code, after_exit) = ui::run(
                ui::Mode::Notice {
                    title: format!("Uninstall {}", product::NAME),
                    message: format!("{} is not installed.", product::NAME),
                    kind: "warning",
                    action_label: Some("OK".into()),
                },
                Cli::default(),
            );
            finish_and_report(after_exit, silent_caller);
            return FAILED;
        }
        shell::message(
            product::NAME,
            &format!("{} is not installed.", product::NAME),
            false,
        );
        FAILED
    };

    // The copy in %TEMP% (or a caller that asked, as NSIS allows, for no copy).
    if let Some(dir) = cli.in_place.clone() {
        let parent = cli.parent.and_then(|pid| {
            processes::spare(pid);
            processes::Process::open(pid)
        });
        if !has_app(&dir) {
            if parent.is_some() {
                relocate::report(FAILED);
            }
            return not_installed();
        }
        let Some(_lock) = shell::SingleInstance::acquire() else {
            if parent.is_some() {
                relocate::report(ALREADY_RUNNING);
            }
            return already_running(false);
        };
        let (code, after_exit) = uninstall_from(dir);
        if let Some(parent) = parent {
            relocate::report(code);
            // Its file, and so the folder, can only go once it has exited.
            parent.wait(Duration::from_secs(60));
        }
        finish_and_report(after_exit, cli.silent);
        return code;
    }

    let Some(dir) = install_dir_to_remove() else {
        return not_installed();
    };
    if let Some(code) = relocate::run_from_temp(&dir) {
        return code;
    }
    // No copy could be started: uninstall from here, leaving this program
    // (and so its folder) behind.
    let Some(_lock) = shell::SingleInstance::acquire() else {
        return already_running(false);
    };
    let (code, after_exit) = uninstall_from(dir);
    finish_and_report(after_exit, cli.silent);
    code
}

/// Deletes what could only go once the window was closed, and tells the user
/// what Windows would not let go of. A folder left behind without a word is
/// exactly what makes an uninstall feel like it did not work.
fn finish_and_report(after_exit: AfterExit, silent: bool) {
    let left = after_exit.finish();
    if left.is_empty() || silent {
        return;
    }
    let names: Vec<String> = left.paths.iter().map(|path| path.display().to_string()).collect();
    let advice = if left.queued {
        "They are queued for deletion the next time Windows starts: restart to finish removing them."
    } else {
        "Close whatever still uses them and delete them yourself."
    };
    shell::message(
        &format!("Uninstall {}", product::NAME),
        &format!(
            "Some items could not be deleted while they were in use:\n\n{}\n\n{advice}",
            names.join("\n")
        ),
        false,
    );
}

fn already_running(silent: bool) -> i32 {
    if !silent {
        shell::focus_existing_setup();
        if webview2::installed() {
            let (_code, after_exit) = ui::run(
                ui::Mode::Notice {
                    title: format!("{} Setup", product::NAME),
                    message: "Setup is already running.".into(),
                    kind: "warning",
                    action_label: Some("Bring to front".into()),
                },
                Cli::default(),
            );
            finish_and_report(after_exit, silent);
            return ALREADY_RUNNING;
        }
        shell::message(product::NAME, "Setup is already running.", false);
    }
    ALREADY_RUNNING
}

/// The data choice and confirmation come from the uninstall window.
fn uninstall_from(dir: PathBuf) -> (i32, AfterExit) {
    if !webview2::installed() {
        shell::message(
            "Uninstall MYLE",
            "The uninstall window needs Microsoft Edge WebView2 Runtime. Install or repair it, then try uninstalling MYLE again.",
            true,
        );
        return (FAILED, AfterExit::default());
    }
    ui::run(ui::Mode::Uninstall { dir }, Cli::default())
}

fn has_app(dir: &Path) -> bool {
    dir.join(product::exe_name()).is_file()
}

/// The registered install, or the folder this uninstaller sits in if the
/// app is there (an install whose registry entry is already gone).
fn install_dir_to_remove() -> Option<PathBuf> {
    registry::install_dir()
        .filter(|dir| has_app(dir))
        .or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(PathBuf::from))
                .filter(|dir| has_app(dir))
        })
}
