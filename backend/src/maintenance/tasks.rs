// ! Everything the System Maintenance page can run, fixed at compile time. ! ! The page sends an action id and nothing else: no command, no arguments, no ! path. Programs are named by file name only and resolved under the real ! `%SystemRoot%\System32`, so nothing on `PATH` can stand in for them.
use std::path::PathBuf;
use serde::Serialize;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Section {
    Quick,
    Repair,
    Setup,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Elevation {
    /// Try without a prompt first; ask, in the same run, only if Windows refuses.
    IfNeeded,
    Yes,
}
pub struct Step {
    /// File name inside System32, never a path.
    pub exe: &'static str,
    /// The argument tail, passed through verbatim.
    pub args: &'static str,
    /// A non-zero exit here does not fail the action.
    pub allow_failure: bool,
}
pub enum Run {
    /// Runs the steps in order; when elevated, all of them share one UAC prompt.
    Batch(&'static [Step]),
    /// Once Winsock is reset, Windows needs a restart even if the IP reset fails.
    NetworkReset(&'static [Step]),
    /// Restarts the Bluetooth service after waiting for its pending transitions.
    BluetoothRestart,
    /// One long-running program whose output is streamed while it runs.
    Stream(Step),
    /// Windows Storage's online check, independent of the chkdsk executable.
    DiskScan,
    /// Chris Titus Tech's WinUtil: one of its presets, or its own window (`winutil.rs`).
    WinUtil(Option<&'static str>),
}
pub struct Action {
    pub id: &'static str,
    /// On the button.
    pub label: &'static str,
    /// In messages: "SFC finished."
    pub name: &'static str,
    /// Kept, with the card's others of the same name, in a menu under this button.
    pub menu: Option<&'static str>,
    pub run: Run,
    pub cancellable: bool,
    /// Shown by the page before starting; `None` runs straight away.
    pub confirm: Option<&'static str>,
    /// Shown by the page before cancelling a run in progress.
    pub cancel_confirm: Option<&'static str>,
    /// Success always means "restart to finish".
    pub reboot: bool,
}
pub struct Card {
    pub id: &'static str,
    pub section: Section,
    pub title: &'static str,
    /// A few words under the title; the description is its tooltip.
    pub summary: &'static str,
    pub description: &'static str,
    pub icon: &'static str,
    pub elevation: Elevation,
    /// Its summary is a warning, and its confirmation a dangerous one.
    pub caution: bool,
    /// Show its output in the page's output panel.
    pub console: bool,
    pub actions: &'static [Action],
}
impl Card {
    pub fn needs_admin(&self) -> bool {
        self.elevation == Elevation::Yes
    }
}
const NO_ACTION_EXTRAS: Action = Action {
    id: "",
    label: "",
    name: "",
    menu: None,
    run: Run::Batch(&[]),
    cancellable: false,
    confirm: None,
    cancel_confirm: None,
    reboot: false,
};
pub const CARDS: &[Card] = &[
    // -- Quick fixes ----------------------------------------------------------
    Card {
        id: "flush-dns",
        section: Section::Quick,
        title: "Flush DNS",
        summary: "Forget old addresses",
        description: "Clears the DNS resolver cache. Fixes sites that will not load because Windows remembers an old address.",
        icon: "dns",
        elevation: Elevation::Yes,
        caution: false,
        console: false,
        actions: &[Action {
            id: "flush-dns",
            label: "Flush",
            name: "DNS flush",
            run: Run::Batch(&[Step {
                exe: "ipconfig.exe",
                args: "/flushdns",
                allow_failure: false,
            }]),
            ..NO_ACTION_EXTRAS
        }],
    },
    Card {
        id: "ip-renew",
        section: Section::Quick,
        title: "Renew IP",
        summary: "Ask the router again",
        description: "Drops the current local address and asks the router for a fresh one. Asks for administrator approval only if Windows refuses without it.",
        icon: "ip",
        elevation: Elevation::IfNeeded,
        caution: false,
        console: false,
        actions: &[Action {
            id: "ip-renew",
            label: "Renew",
            name: "IP renewal",
            run: Run::Batch(&[
                Step {
                    exe: "ipconfig.exe",
                    args: "/release",
                    allow_failure: true,
                },
                Step {
                    exe: "ipconfig.exe",
                    args: "/renew",
                    allow_failure: false,
                },
            ]),
            confirm: Some(
                "Your network drops for a few seconds while Windows asks the router for a new address. Anything downloading right now will be interrupted.",
            ),
            ..NO_ACTION_EXTRAS
        }],
    },
    Card {
        id: "bluetooth-fix",
        section: Section::Quick,
        title: "Bluetooth",
        summary: "Restart its service",
        description: "Restarts the Bluetooth Support Service, which usually brings back devices that keep dropping out.",
        icon: "bluetooth",
        elevation: Elevation::Yes,
        caution: false,
        console: false,
        actions: &[Action {
            id: "bluetooth-fix",
            label: "Restart",
            name: "Bluetooth restart",
            run: Run::BluetoothRestart,
            ..NO_ACTION_EXTRAS
        }],
    },
    Card {
        id: "audio-restart",
        section: Section::Quick,
        title: "Audio",
        summary: "Bring sound back",
        description: "Restarts the Windows audio services. Brings sound back without rebooting.",
        icon: "audio",
        elevation: Elevation::Yes,
        caution: false,
        console: false,
        actions: &[Action {
            id: "audio-restart",
            label: "Restart",
            name: "Audio restart",
            run: Run::Batch(&[
                Step {
                    exe: "net.exe",
                    args: "stop AudioEndpointBuilder /y",
                    allow_failure: true,
                },
                Step {
                    exe: "net.exe",
                    args: "start AudioEndpointBuilder",
                    allow_failure: false,
                },
                Step {
                    exe: "net.exe",
                    args: "start Audiosrv",
                    allow_failure: true,
                },
            ]),
            confirm: Some(
                "Sound cuts out for a second or two. Apps that are playing audio may need restarting.",
            ),
            ..NO_ACTION_EXTRAS
        }],
    },
    // -- Repair ---------------------------------------------------------------
    Card {
        id: "system-repair",
        section: Section::Repair,
        title: "System files",
        summary: "Check and repair Windows",
        description: "SFC checks and repairs Windows' own files. DISM repairs the component store SFC restores from, so run it if SFC cannot fix everything.",
        icon: "repair",
        elevation: Elevation::Yes,
        caution: false,
        console: true,
        actions: &[
            Action {
                id: "sfc",
                label: "SFC",
                name: "SFC",
                run: Run::Stream(Step {
                    exe: "sfc.exe",
                    args: "/scannow",
                    allow_failure: false,
                }),
                cancellable: true,
                ..NO_ACTION_EXTRAS
            },
            Action {
                id: "dism",
                label: "DISM",
                name: "DISM",
                run: Run::Stream(Step {
                    exe: "Dism.exe",
                    args: "/Online /Cleanup-Image /RestoreHealth",
                    allow_failure: false,
                }),
                cancellable: true,
                cancel_confirm: Some(
                    "Stopping DISM part-way can leave pending actions in the component store. You should run it again afterwards.",
                ),
                ..NO_ACTION_EXTRAS
            },
        ],
    },
    Card {
        id: "chkdsk",
        section: Section::Repair,
        title: "Check disk",
        summary: "Online scan, no restart",
        description: "Checks the Windows system drive online and reports file-system problems. No offline repair or restart is requested. Let the scan finish once started.",
        icon: "disk",
        elevation: Elevation::Yes,
        caution: false,
        console: true,
        actions: &[Action {
            id: "chkdsk",
            label: "Check",
            name: "Disk check",
            run: Run::DiskScan,
            // The Storage service owns the scan: killing its PowerShell client does not reliably cancel it, so retain the task lock.
            ..NO_ACTION_EXTRAS
        }],
    },
    Card {
        id: "net-reset",
        section: Section::Repair,
        title: "Network reset",
        summary: "Needs a restart",
        description: "Resets Winsock and the IP stack to their defaults. The last resort when nothing else fixes connectivity.",
        icon: "network",
        elevation: Elevation::Yes,
        caution: true,
        console: true,
        actions: &[Action {
            id: "net-reset",
            label: "Reset",
            name: "Network reset",
            run: Run::NetworkReset(&[
                Step {
                    exe: "netsh.exe",
                    args: "winsock reset",
                    allow_failure: false,
                },
                Step {
                    exe: "netsh.exe",
                    args: "int ip reset",
                    allow_failure: false,
                },
                Step {
                    exe: "netsh.exe",
                    args: "int ipv6 reset",
                    allow_failure: true,
                },
            ]),
            confirm: Some(
                "This resets Winsock and the IP stack. VPN and antivirus network drivers are removed and may need reinstalling, and you must restart the PC afterwards.",
            ),
            reboot: true,
            ..NO_ACTION_EXTRAS
        }],
    },
    // -- Windows setup (the page adds BIOS / UEFI and Auto login) -------------
    Card {
        id: "winutil",
        section: Section::Setup,
        title: "WinUtil",
        summary: "By Chris Titus",
        description: "The latest WinUtil from GitHub. A preset runs here from start to finish; Open shows WinUtil's own window to choose from.",
        icon: "tweaks",
        elevation: Elevation::Yes,
        caution: false,
        console: true,
        actions: &[
            Action {
                id: "winutil-minimal",
                label: "Minimal",
                name: "WinUtil Minimal",
                menu: Some("Preset"),
                run: Run::WinUtil(Some("Minimal")),
                cancellable: true,
                confirm: Some(
                    "WinUtil's Minimal preset turns off telemetry and consumer features and sets some Windows services to start only when needed. It makes no restore point, and MYLE cannot undo it; WinUtil's own window can undo most tweaks.",
                ),
                cancel_confirm: Some(WINUTIL_STOP),
                ..NO_ACTION_EXTRAS
            },
            Action {
                id: "winutil-standard",
                label: "Standard",
                name: "WinUtil Standard",
                menu: Some("Preset"),
                run: Run::WinUtil(Some("Standard")),
                cancellable: true,
                confirm: Some(
                    "WinUtil's Standard preset makes a restore point, then does what Minimal does and also turns off activity history and location, deletes temporary files and runs Disk Cleanup, which also removes old Windows update files. It can take several minutes. MYLE cannot undo it; WinUtil's own window can undo most tweaks.",
                ),
                cancel_confirm: Some(WINUTIL_STOP),
                ..NO_ACTION_EXTRAS
            },
            Action {
                id: "winutil",
                label: "Open",
                name: "WinUtil",
                run: Run::WinUtil(None),
                cancellable: true,
                confirm: Some(
                    "WinUtil opens in its own window, as administrator. What you apply there changes Windows settings and services, and MYLE cannot undo it; WinUtil itself can undo most tweaks.",
                ),
                cancel_confirm: Some(WINUTIL_STOP),
                ..NO_ACTION_EXTRAS
            },
        ],
    },
];
const WINUTIL_STOP: &str = "WinUtil closes at once. A change it is making right now can be left half done.";
pub fn find(id: &str) -> Option<(&'static Card, &'static Action)> {
    CARDS
        .iter()
        .flat_map(|card| card.actions.iter().map(move |action| (card, action)))
        .find(|(_, action)| action.id == id)
}
/// `System32\<exe>` where Windows says it is (`apps::process::system32`), never
/// resolved through `PATH` or `%SystemRoot%`: these tools run as administrator.
pub fn system32(exe: &str) -> PathBuf {
    // A 32-bit build would be redirected to SysWOW64, where sfc and chkdsk do not exist; `Sysnative` would be the escape hatch. We only ship x64.
    crate::apps::process::system32(exe)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn steps(action: &Action) -> Vec<&Step> {
        match &action.run {
            Run::Batch(list) | Run::NetworkReset(list) => list.iter().collect(),
            Run::Stream(step) => vec![step],
            Run::BluetoothRestart | Run::DiskScan | Run::WinUtil(_) => Vec::new(),
        }
    }
    fn actions() -> impl Iterator<Item = (&'static Card, &'static Action)> {
        CARDS
            .iter()
            .flat_map(|card| card.actions.iter().map(move |action| (card, action)))
    }
    fn all_distinct(ids: &[&str]) -> bool {
        let mut unique = ids.to_vec();
        unique.sort_unstable();
        unique.dedup();
        unique.len() == ids.len()
    }
    #[test]
    fn every_card_and_action_is_described_and_uniquely_named() {
        for card in CARDS {
            assert!(
                !card.title.is_empty() && !card.summary.is_empty() && !card.description.is_empty(),
                "{}",
                card.id
            );
            assert!(!card.icon.is_empty(), "{}", card.id);
            assert!(!card.actions.is_empty(), "{}", card.id);
        }
        for (_, action) in actions() {
            assert!(!action.label.is_empty() && !action.name.is_empty(), "{}", action.id);
        }
        // A one-action card shares its id with that action on purpose; what must not repeat is an id within either list.
        assert!(all_distinct(
            &CARDS.iter().map(|c| c.id).collect::<Vec<_>>()
        ));
        assert!(all_distinct(
            &actions().map(|(_, a)| a.id).collect::<Vec<_>>()
        ));
    }
    /// The reason the argument tails can be passed through verbatim: nothing in
    /// the table can end a quoted string or start a new command.
    #[test]
    fn no_argument_can_escape_its_quoting() {
        let safe = |text: &str| {
            text.chars()
                .all(|c| c.is_ascii_alphanumeric() || " /:\\.,=+_-".contains(c))
        };
        for (_, action) in actions() {
            for step in steps(action) {
                assert!(
                    safe(step.args),
                    "unsafe args for {}: {}",
                    action.id,
                    step.args
                );
                assert!(
                    step.exe.ends_with(".exe")
                        && safe(step.exe)
                        && !step.exe.contains(['\\', '/', ' ']),
                    "{} is not a plain System32 file name",
                    step.exe
                );
            }
        }
    }
    #[test]
    fn every_program_exists_on_this_machine() {
        for (_, action) in actions() {
            for step in steps(action) {
                let path = system32(step.exe);
                assert!(path.is_file(), "missing: {}", path.display());
            }
        }
    }
    /// The Storage scan must keep its lane until the service has returned.
    #[test]
    fn check_disk_uses_the_online_scan_and_does_not_offer_false_cancellation() {
        let (_, action) = find("chkdsk").unwrap();
        assert!(matches!(action.run, Run::DiskScan));
        assert!(!action.cancellable);
        assert!(!action.reboot);
    }
    #[test]
    fn only_streaming_actions_get_a_console() {
        for card in CARDS.iter().filter(|c| c.console) {
            for action in card.actions {
                assert!(
                    matches!(action.run, Run::Stream(_) | Run::DiskScan | Run::NetworkReset(_) | Run::WinUtil(_)),
                    "{} has a console but produces no live output",
                    action.id
                );
            }
        }
        for (_, action) in actions().filter(|(_, a)| a.cancellable) {
            assert!(
                matches!(action.run, Run::Stream(_) | Run::WinUtil(_)),
                "{} claims to be cancellable but runs as one batch",
                action.id
            );
        }
    }
    #[test]
    fn the_disruptive_actions_ask_first() {
        for id in ["net-reset", "ip-renew", "audio-restart", "winutil-minimal", "winutil-standard", "winutil"] {
            assert!(
                find(id).unwrap().1.confirm.is_some(),
                "{id} must confirm first"
            );
        }
        assert!(find("dism").unwrap().1.cancel_confirm.is_some());
        assert!(
            find("flush-dns").unwrap().1.confirm.is_none(),
            "harmless, no dialog"
        );
    }
    /// Windows refuses these without administrator rights; the page marks their buttons.
    #[test]
    fn only_the_ip_renewal_is_tried_without_administrator_rights_first() {
        let tried: Vec<&str> = CARDS.iter().filter(|c| !c.needs_admin()).map(|c| c.id).collect();
        assert_eq!(tried, ["ip-renew"]);
    }
    #[test]
    fn unknown_ids_are_dropped_rather_than_guessed() {
        assert!(find("nope").is_none());
        assert!(find(r"..\..\Windows").is_none());
        assert!(find("").is_none(), "the empty id must not match");
    }
    #[test]
    fn network_reset_is_the_only_one_that_always_needs_a_restart() {
        let reboot: Vec<&str> = actions()
            .filter(|(_, a)| a.reboot)
            .map(|(_, a)| a.id)
            .collect();
        assert_eq!(reboot, ["net-reset"]);
    }
}
