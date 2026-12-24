//! Runs one maintenance action and reports what it printed. The elevated worker copies the tool's
//! combined output to a log it creates and holds open for the whole run. MYLE tails that log.
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use super::REBOOT_REQUIRED;
use super::tasks::{Step, system32};
use crate::apps::process::{ERROR_CANCELLED, encode_command, hidden, run_elevated};
use crate::console::{Line, LineSplitter};
use crate::download::err;
use crate::apps::process::ps_quote;
const POLL: Duration = Duration::from_millis(180);
const DISK_SCAN: &str = include_str!("disk_scan.ps1");
const ELEVATED_OUTPUT: &str = include_str!("elevated_output.ps1");
const BLUETOOTH_RESTART: &str = include_str!("bluetooth_restart.ps1");
// Reserved by our Network Reset worker for a failed IP reset after Winsock succeeded.
pub const NETWORK_RESET_PARTIAL: i32 = 0x4D4C0001;
/// Where a run is told about a program starting, as opposed to UAC still being
/// on screen with nothing running yet.
pub enum Phase {
    Waiting,
    Started,
}
/// The temporary files of one run, in a folder of its own that is removed
/// with them when this is dropped.
pub struct Workspace {
    dir: PathBuf,
    pub log: PathBuf,
    pub stop: PathBuf,
    /// Where WinUtil's script is downloaded to.
    pub script: PathBuf,
}
impl Workspace {
    /// The folder is named at random and made here, never reused: nothing can
    /// be waiting in its place (such as a link planted to steer where the
    /// elevated program writes its output).
    pub fn new(action: &str) -> Result<Self, String> {
        let dir = std::env::temp_dir().join(format!(
            "myle-maint-{action}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir(&dir).map_err(err)?;
        Ok(Workspace {
            log: dir.join("output.log"),
            stop: dir.join("stop"),
            script: dir.join("winutil.ps1"),
            dir,
        })
    }
}
impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.log);
        let _ = std::fs::remove_file(&self.stop);
        let _ = std::fs::remove_file(&self.script);
        let _ = std::fs::remove_file(self.dir.join(PIN_FILE));
        let _ = std::fs::remove_dir(&self.dir);
    }
}
// --------------------------------------------------------------------------- Running
/// Runs the steps in order without elevation, reporting what they printed. Any failure ends it,
/// allowed or not: it may be Windows refusing, and the caller runs them all again as administrator.
pub async fn run_plain(
    steps: &[Step],
    on_line: &mut (dyn FnMut(Line) + Send),
) -> Result<i32, String> {
    for step in steps {
        let output = hidden(system32(step.exe))
            .args(step.args.split_whitespace())
            .stdin(Stdio::null())
            .output()
            .await
            .map_err(err)?;
        emit_all(&output.stdout, on_line);
        emit_all(&output.stderr, on_line);
        let code = output.status.code().unwrap_or(-1);
        if code != 0 {
            return Ok(code);
        }
    }
    Ok(0)
}
/// Runs the steps behind a single UAC prompt, then reports everything they
/// printed. Used for the short actions, where live output buys nothing.
pub async fn run_batch_elevated(
    steps: &[Step],
    workspace: &Workspace,
    on_line: &mut (dyn FnMut(Line) + Send),
) -> Result<i32, String> {
    run_logged_elevated(batch_script(steps, &workspace.log), workspace, on_line).await
}
pub async fn run_bluetooth_restart(
    workspace: &Workspace,
    on_phase: &mut (dyn FnMut(Phase) + Send),
    on_line: &mut (dyn FnMut(Line) + Send),
) -> Result<i32, String> {
    watch(bluetooth_script(&workspace.log), workspace, true, on_phase, on_line).await
}
pub async fn run_network_reset(
    steps: &[Step],
    workspace: &Workspace,
    on_phase: &mut (dyn FnMut(Phase) + Send),
    on_line: &mut (dyn FnMut(Line) + Send),
) -> Result<i32, String> {
    watch(network_reset_script(steps, &workspace.log), workspace, true, on_phase, on_line).await
}
async fn run_logged_elevated(
    script: String,
    workspace: &Workspace,
    on_line: &mut (dyn FnMut(Line) + Send),
) -> Result<i32, String> {
    let code = elevate(script).await?;
    if let Ok(bytes) = std::fs::read(&workspace.log) {
        emit_all(&bytes, on_line);
    }
    Ok(code)
}
/// Runs one program behind a UAC prompt, streaming its output as it appears.
pub async fn run_stream_elevated(
    step: &Step,
    workspace: &Workspace,
    on_phase: &mut (dyn FnMut(Phase) + Send),
    on_line: &mut (dyn FnMut(Line) + Send),
) -> Result<i32, String> {
    stream(step, workspace, true, on_phase, on_line).await
}
pub async fn run_disk_scan(
    workspace: &Workspace,
    on_phase: &mut (dyn FnMut(Phase) + Send),
    on_line: &mut (dyn FnMut(Line) + Send),
) -> Result<i32, String> {
    watch(
        disk_script(&workspace.log, &workspace.stop),
        workspace,
        true,
        on_phase,
        on_line,
    )
    .await
}
/// Runs WinUtil's script (`workspace.script`, which the caller keeps locked).
pub async fn run_winutil(
    preset: Option<&str>,
    workspace: &Workspace,
    on_phase: &mut (dyn FnMut(Phase) + Send),
    on_line: &mut (dyn FnMut(Line) + Send),
) -> Result<i32, String> {
    watch(winutil_script(preset, workspace), workspace, true, on_phase, on_line).await
}
fn winutil_script(preset: Option<&str>, workspace: &Workspace) -> String {
    watched_script(
        &crate::apps::process::powershell(),
        &super::winutil::arguments(&workspace.script, preset),
        &workspace.log,
        &workspace.stop,
    )
}
/// The same watch loop with or without the UAC prompt. Only the tests run it
/// unelevated, which is how the redirect and the tailing are exercised without
/// asking for rights or touching the system.
async fn stream(
    step: &Step,
    workspace: &Workspace,
    with_uac: bool,
    on_phase: &mut (dyn FnMut(Phase) + Send),
    on_line: &mut (dyn FnMut(Line) + Send),
) -> Result<i32, String> {
    let script = stream_script(step, &workspace.log, &workspace.stop);
    watch(script, workspace, with_uac, on_phase, on_line).await
}
async fn watch(
    script: String,
    workspace: &Workspace,
    with_uac: bool,
    on_phase: &mut (dyn FnMut(Phase) + Send),
    on_line: &mut (dyn FnMut(Line) + Send),
) -> Result<i32, String> {
    let mut tail = Tail::new(&workspace.log);
    on_phase(Phase::Waiting);
    let mut started = false;
    let mut launched: BoxFuture = if with_uac {
        Box::pin(elevate(script))
    } else {
        Box::pin(run_hidden(script))
    };
    let code = loop {
        tokio::select! {
            code = &mut launched => break code?,
            _ = tokio::time::sleep(POLL) => {
                if tail.drain(on_line).await && !started {
                    started = true;
                    on_phase(Phase::Started);
                }
            }
        }
    };
    // The worker finishes writing before returning the exit code.
    if tail.drain(on_line).await && !started && code != ERROR_CANCELLED {
        on_phase(Phase::Started);
    }
    tail.finish(on_line);
    Ok(code)
}
type BoxFuture = std::pin::Pin<Box<dyn Future<Output = Result<i32, String>> + Send>>;
fn powershell_args(script: &str) -> Vec<String> {
    [
        "-NoProfile",
        "-ExecutionPolicy",
        "Bypass",
        "-EncodedCommand",
    ]
    .into_iter()
    .map(String::from)
    .chain([encode_command(script)])
    .collect()
}
async fn elevate(script: String) -> Result<i32, String> {
    run_elevated(&crate::apps::process::powershell().to_string_lossy(), &powershell_args(&script), true).await
}
async fn run_hidden(script: String) -> Result<i32, String> {
    let status = hidden(crate::apps::process::powershell())
        .args(powershell_args(&script))
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .map_err(err)?;
    Ok(status.code().unwrap_or(-1))
}
// --------------------------------------------------------------------------- Reading the log as it grows
struct Tail {
    path: PathBuf,
    file: Option<tokio::fs::File>,
    splitter: LineSplitter,
    buf: [u8; 8192],
}
impl Tail {
    fn new(path: &Path) -> Self {
        Tail {
            path: path.to_path_buf(),
            file: None,
            splitter: LineSplitter::default(),
            buf: [0; 8192],
        }
    }
    /// Emits everything written since the last call. Returns true once the log
    /// exists, which is the first moment the program is known to be running.
    async fn drain(&mut self, on_line: &mut (dyn FnMut(Line) + Send)) -> bool {
        if self.file.is_none() {
            // Missing until UAC is answered; briefly unreadable if another handle is in the way. Both are worth retrying, never fatal.
            self.file = tokio::fs::File::open(&self.path).await.ok();
        }
        let Some(file) = self.file.as_mut() else {
            return false;
        };
        loop {
            match file.read(&mut self.buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    for line in self.splitter.feed(&self.buf[..n]) {
                        on_line(line);
                    }
                }
            }
        }
        true
    }
    fn finish(&mut self, on_line: &mut (dyn FnMut(Line) + Send)) {
        for line in self.splitter.finish() {
            on_line(line);
        }
    }
}
fn emit_all(bytes: &[u8], on_line: &mut (dyn FnMut(Line) + Send)) {
    let mut splitter = LineSplitter::default();
    for line in splitter.feed(bytes) {
        on_line(line);
    }
    for line in splitter.finish() {
        on_line(line);
    }
}
// --------------------------------------------------------------------------- Script generation
/// Runs one step with stderr merged into stdout. `/d` skips AutoRun scripts
/// and `/s` strips only the outer pair of quotes.
fn cmd_tail(exe: &Path, args: &str) -> String {
    let mut command = format!("\"{}\"", exe.display());
    if !args.is_empty() {
        command.push(' ');
        command.push_str(args);
    }
    format!("/d /s /c \"{command} 2>&1\"")
}
fn step_command(exe: &Path, args: &str, stop: Option<&Path>) -> String {
    let tail = ps_quote(&cmd_tail(exe, args));
    let stop = stop.map_or_else(|| "$null".to_string(), |path| ps_quote(&path.to_string_lossy()));
    format!("Invoke-MyleStep {tail} {stop}")
}
/// The start of every script: runs nothing unless the run's folder is still
/// the plain, empty folder `Workspace::new` made (a link swapped in for it
/// would steer the elevated writes elsewhere).
///
/// Pins the folder, verifies its path through the pin, then exclusively creates
/// the log. Every step writes through the same retained handle.
fn script_start(log: &Path) -> String {
    let dir = log.parent().unwrap_or(log);
    let pin = dir.join(PIN_FILE);
    format!(
        "{ELEVATED_OUTPUT}\n\
         $d = Get-Item -LiteralPath {dir} -Force -ErrorAction SilentlyContinue\n\
         if (-not $d -or -not $d.PSIsContainer -or ($d.Attributes -band [IO.FileAttributes]::ReparsePoint)) {{ exit 5 }}\n\
         try {{\n  \
           $mark = [guid]::NewGuid().ToString('N')\n  \
           $pin = New-MyleFile {pin} 'ReadWrite'\n  \
           $bytes = [Text.Encoding]::ASCII.GetBytes($mark)\n  \
           $pin.Write($bytes, 0, $bytes.Length)\n  \
           $pin.Flush()\n  \
           $back = [IO.File]::Open({pin}, 'Open', 'Read', 'ReadWrite')\n  \
           $read = [byte[]]::new(64)\n  \
           $count = $back.Read($read, 0, $read.Length)\n  \
           $back.Dispose()\n  \
           if ([Text.Encoding]::ASCII.GetString($read, 0, $count) -ne $mark) {{ exit 5 }}\n\
           $d = Get-Item -LiteralPath {dir} -Force\n  \
           if (-not $d.PSIsContainer -or ($d.Attributes -band [IO.FileAttributes]::ReparsePoint)) {{ exit 5 }}\n  \
           $logStream = New-MyleFile {log} 'Write'\n\
         }} catch {{ exit 5 }}\n\
         $commandShell = {shell}\n\
         $taskkill = {taskkill}\n",
        dir = ps_quote(&dir.to_string_lossy()),
        log = ps_quote(&log.to_string_lossy()),
        pin = ps_quote(&pin.to_string_lossy()),
        shell = ps_quote(&system32("cmd.exe").to_string_lossy()),
        taskkill = ps_quote(&system32("taskkill.exe").to_string_lossy()),
    )
}
/// The file `script_start` holds open in the run's folder.
const PIN_FILE: &str = ".pin";
/// Every step in order; the first hard failure ends the script with its code.
fn batch_script(steps: &[Step], log: &Path) -> String {
    let mut script = script_start(log);
    for step in steps {
        let command = step_command(&system32(step.exe), step.args, None);
        script.push_str(&format!("$code = {command}\n"));
        if !step.allow_failure {
            script.push_str("if ($code -ne 0) { exit $code }\n");
        }
    }
    script.push_str("exit 0\n");
    script
}
fn network_reset_script(steps: &[Step], log: &Path) -> String {
    let mut script = script_start(log);
    append_network_reset_steps(&mut script, steps);
    script
}
fn append_network_reset_steps(script: &mut String, steps: &[Step]) {
    script.push_str("$needsRestart = $false\n");
    for step in steps {
        let command = step_command(&system32(step.exe), step.args, None);
        script.push_str(&format!("$code = {command}\n"));
        if !step.allow_failure {
            script.push_str(&format!(
                "if ($code -ne 0 -and $code -ne {REBOOT_REQUIRED}) {{\n  \
                   if ($needsRestart) {{ exit {NETWORK_RESET_PARTIAL} }}\n  \
                   exit $code\n\
                 }}\n\
                 $needsRestart = $true\n"
            ));
        }
    }
    script.push_str("exit 0\n");
}
fn bluetooth_script(log: &Path) -> String {
    let mut script = script_start(log);
    script.push_str(BLUETOOTH_RESTART);
    script.push_str("\nInvoke-MyleBluetoothRestart\n");
    script
}
/// One program, watched so it can be stopped: this process cannot kill an
/// elevated child itself, so it drops a sentinel file and the elevated script
/// does the killing. Cancelling that way needs no second UAC prompt.
fn stream_script(step: &Step, log: &Path, stop: &Path) -> String {
    watched_script(&system32(step.exe), step.args, log, stop)
}
fn disk_script(log: &Path, stop: &Path) -> String {
    watched_script(
        &crate::apps::process::powershell(),
        &powershell_args(DISK_SCAN).join(" "),
        log,
        stop,
    )
}
fn watched_script(exe: &Path, args: &str, log: &Path, stop: &Path) -> String {
    let mut script = script_start(log);
    let command = step_command(exe, args, Some(stop));
    script.push_str(&format!("exit ({command})\n"));
    script
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::maintenance::tasks;
    #[test]
    fn short_tool_output_keeps_separate_lines_in_the_callback() {
        let utf16: Vec<u8> = "a\nb\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
        for bytes in [b"a\nb\n".to_vec(), utf16] {
            let mut lines = Vec::new();
            emit_all(&bytes, &mut |line| lines.push(line.text));
            assert_eq!(lines, ["a", "b"]);
        }
    }
    #[test]
    fn the_cmd_tail_merges_output_into_its_inherited_stream() {
        let tail = cmd_tail(
            Path::new(r"C:\Windows\System32\sfc.exe"),
            "/scannow",
        );
        assert_eq!(
            tail,
            r#"/d /s /c ""C:\Windows\System32\sfc.exe" /scannow 2>&1""#
        );
    }
    #[test]
    fn a_step_without_arguments_has_no_stray_space() {
        let tail = cmd_tail(Path::new(r"C:\x\a.exe"), "");
        assert_eq!(tail, r#"/d /s /c ""C:\x\a.exe" 2>&1""#);
    }
    #[test]
    fn the_network_reset_script_keeps_the_steps_in_order_and_stops_at_the_first_failure() {
        let (_, action) = tasks::find("net-reset").unwrap();
        // A network reset has its own script: a failed IP reset after Winsock
        // succeeded is worth its own exit code, so it is not a plain batch.
        let tasks::Run::NetworkReset(steps) = &action.run else {
            panic!("net-reset is a network reset")
        };
        let script = network_reset_script(steps, Path::new(r"C:\Temp\out.log"));
        let winsock = script.find("winsock reset").expect("winsock step");
        let ip = script.find("int ip reset").expect("ip step");
        let ipv6 = script.find("int ipv6 reset").expect("ipv6 step");
        assert!(winsock < ip && ip < ipv6, "steps must run in table order");
        // Two hard steps guard their exit code; the optional third does not.
        assert_eq!(
            script
                .matches(&format!("if ($code -ne 0 -and $code -ne {}", REBOOT_REQUIRED))
                .count(),
            2,
            "both hard steps guard their exit code"
        );
        assert!(script.ends_with("exit 0\n"));
    }
    #[test]
    fn the_stream_script_can_be_stopped_and_reports_the_real_exit_code() {
        let (_, action) = tasks::find("sfc").unwrap();
        let tasks::Run::Stream(step) = &action.run else {
            panic!("sfc streams")
        };
        let script = stream_script(
            step,
            Path::new(r"C:\Temp\out.log"),
            Path::new(r"C:\Temp\out.stop"),
        );
        assert!(script.contains(r"'C:\Temp\out.stop'"));
        assert!(script.contains("Test-Path"));
        assert!(script.contains("taskkill.exe"));
        assert!(script.contains("exit (Invoke-MyleStep"));
    }
    /// The whole point of the fixed table: nothing else can reach the shell.
    #[test]
    fn scripts_only_ever_name_programs_from_the_table() {
        let known: Vec<String> = tasks::CARDS
            .iter()
            .flat_map(|card| card.actions.iter())
            .flat_map(|action| match &action.run {
                tasks::Run::Batch(steps) => steps.iter().collect::<Vec<_>>(),
                tasks::Run::Stream(step) => vec![step],
                tasks::Run::DiskScan | tasks::Run::BluetoothRestart | tasks::Run::WinUtil(_) => Vec::new(),
                tasks::Run::NetworkReset(steps) => steps.iter().collect(),
            })
            .map(|step| system32(step.exe).to_string_lossy().to_ascii_lowercase())
            .chain([
                system32("cmd.exe").to_string_lossy().to_ascii_lowercase(),
                system32("taskkill.exe")
                    .to_string_lossy()
                    .to_ascii_lowercase(),
                crate::apps::process::powershell().to_string_lossy().to_ascii_lowercase(),
            ])
            .collect();
        let workspace = Workspace::new("selftest-names").unwrap();
        for card in tasks::CARDS {
            for action in card.actions {
                let script = match &action.run {
                    tasks::Run::WinUtil(preset) => winutil_script(*preset, &workspace),
                    tasks::Run::Batch(steps) => batch_script(steps, Path::new(r"C:\Temp\o.log")),
                    tasks::Run::Stream(step) => stream_script(
                        step,
                        Path::new(r"C:\Temp\o.log"),
                        Path::new(r"C:\Temp\o.stop"),
                    ),
                    tasks::Run::DiskScan => disk_script(
                        Path::new(r"C:\Temp\o.log"),
                        Path::new(r"C:\Temp\o.stop"),
                    ),
                    tasks::Run::BluetoothRestart => bluetooth_script(Path::new(r"C:\Temp\o.log")),
                    tasks::Run::NetworkReset(steps) => {
                        network_reset_script(steps, Path::new(r"C:\Temp\o.log"))
                    }
                };
                for exe in script.match_indices(".exe").map(|(at, _)| at) {
                    let start = script[..exe].rfind(['\'', '"']).unwrap() + 1;
                    let named = script[start..exe + 4].to_ascii_lowercase();
                    assert!(
                        known.contains(&named),
                        "unexpected program in {}: {named}",
                        action.id
                    );
                }
            }
        }
    }
    #[test]
    fn every_elevated_command_line_fits_in_a_windows_command_line() {
        // A long profile path, as %TEMP% can be. CreateProcessW takes at most
        // 32,767 characters; Check Disk's once came to about 36,500.
        let dir = format!(r"C:\Users\{}\AppData\Local\Temp\myle-maint-x-0123456789abcdef", "u".repeat(60));
        let (log, stop) = (PathBuf::from(format!(r"{dir}\output.log")), PathBuf::from(format!(r"{dir}\stop")));
        for card in tasks::CARDS {
            for action in card.actions {
                let script = match &action.run {
                    tasks::Run::WinUtil(preset) => watched_script(
                        &crate::apps::process::powershell(),
                        &super::super::winutil::arguments(&PathBuf::from(format!(r"{dir}\winutil.ps1")), *preset),
                        &log,
                        &stop,
                    ),
                    tasks::Run::Batch(steps) => batch_script(steps, &log),
                    tasks::Run::Stream(step) => stream_script(step, &log, &stop),
                    tasks::Run::DiskScan => disk_script(&log, &stop),
                    tasks::Run::BluetoothRestart => bluetooth_script(&log),
                    tasks::Run::NetworkReset(steps) => network_reset_script(steps, &log),
                };
                // What the UAC prompt starts: powershell.exe plus its arguments.
                let program = crate::apps::process::powershell().to_string_lossy().into_owned();
                let line = std::iter::once(program).chain(powershell_args(&script)).collect::<Vec<_>>().join(" ");
                assert!(line.len() < 32_000, "{}: elevated command line is {} characters", action.id, line.len());
            }
        }
    }
    /// An allowed failure may still be Windows refusing: the caller then asks for approval.
    #[tokio::test]
    async fn a_run_without_rights_stops_at_any_failure() {
        let steps = [
            Step { exe: "cmd.exe", args: "/d /c exit 3", allow_failure: true },
            Step { exe: "cmd.exe", args: "/d /c echo second", allow_failure: false },
        ];
        let mut lines = Vec::new();
        assert_eq!(run_plain(&steps, &mut |line| lines.push(line.text)).await.unwrap(), 3);
        assert!(lines.is_empty(), "{lines:?}");
    }
    #[test]
    fn quotes_are_escaped() {
        assert_eq!(ps_quote(r"C:\Users\it's\t.log"), r"'C:\Users\it''s\t.log'");
    }
    /// Execute the real worker and redirect with a stubbed Storage provider:
    /// these tests never scan a volume or ask for elevation.
    #[tokio::test]
    async fn disk_scan_reports_provider_results_and_failures_through_the_live_log() {
        for (result, expected_code, expected_text) in [
            ("0", 0, "No file-system errors were found."),
            ("4", 0, "No file-system errors were found."),
            ("5", 2, "Windows reported online corrections."),
            ("7", 2, "An offline repair may be needed."),
            ("9", 1, "Windows could not complete the disk scan (status 9)."),
            ("$null", 1, "Windows returned no usable disk scan result."),
            ("throw 'Access is denied.'", 1, "Access is denied."),
            ("throw 'Δεν επιτρέπεται η πρόσβαση.'", 1, "Δεν επιτρέπεται η πρόσβαση."),
        ] {
            let worker = format!(
                "function Repair-Volume {{\n\
                    param([char]$DriveLetter, [switch]$Scan)\n\
                    $systemDrive = [IO.Path]::GetPathRoot([Environment]::SystemDirectory)[0]\n\
                    if (-not $Scan -or $DriveLetter -ne $systemDrive) {{ throw 'Unsafe scan arguments.' }}\n\
                    {result}\n\
                }}\n{DISK_SCAN}"
            );
            let workspace = Workspace::new("selftest-disk").unwrap();
            let script = watched_script(
                &crate::apps::process::powershell(),
                &powershell_args(&worker).join(" "),
                &workspace.log,
                &workspace.stop,
            );
            let mut lines = Vec::new();
            let code = watch(script, &workspace, false, &mut |_| {}, &mut |line| {
                lines.push(line.text);
            })
            .await
            .unwrap();
            assert_eq!(code, expected_code, "provider result {result}");
            assert!(lines.join("\n").contains(expected_text), "{lines:?}");
        }
    }
    /// A stand-in for WinUtil, run through the real worker without a prompt: it does to its hidden
    /// console what WinUtil does, and its colours, preset and exit code must still reach MYLE.
    #[tokio::test]
    async fn winutil_runs_without_a_window_and_its_output_reaches_the_console() {
        let workspace = Workspace::new("selftest-winutil").unwrap();
        std::fs::write(
            &workspace.script,
            "param([string]$Preset)\n\
             $Host.UI.RawUI.WindowTitle = 'WinUtil'\n\
             Clear-Host\n\
             Add-Type -Namespace M -Name W -MemberDefinition '[DllImport(\"kernel32.dll\")] public static extern IntPtr GetConsoleWindow(); [DllImport(\"user32.dll\")] public static extern bool IsWindowVisible(IntPtr w);'\n\
             Write-Host \"preset=$Preset visible=$([M.W]::IsWindowVisible([M.W]::GetConsoleWindow()))\" -ForegroundColor Green\n\
             Write-Progress -Activity 'hidden' -PercentComplete 50\n\
             $Host.UI.WriteLine('Cyan', 'Black', 'from the host')\n\
             exit 7\n",
        )
        .unwrap();
        let mut lines = Vec::new();
        let code = watch(winutil_script(Some("Minimal"), &workspace), &workspace, false, &mut |_| {}, &mut |line| {
            lines.push(line.text);
        })
        .await
        .unwrap();
        let text = lines.join("\n");
        assert_eq!(code, 7, "{text}");
        assert!(text.contains("preset=Minimal visible=False") && text.contains("from the host"), "{text}");
        assert!(!text.contains("CLIXML"), "{text}");
    }
    #[test]
    fn disk_scan_requests_only_the_online_check() {
        assert!(DISK_SCAN.contains("Repair-Volume -DriveLetter $drive -Scan -ErrorAction Stop"));
        assert!(DISK_SCAN.contains("[Environment]::SystemDirectory"));
        for forbidden in ["-SpotFix", "-OfflineScanAndFix", "-ForceDismount", "shutdown", "chkdsk.exe"] {
            assert!(!DISK_SCAN.contains(forbidden), "unexpected request: {forbidden}");
        }
    }
    /// The end-to-end proof that the redirect works. `sfc` talks UTF-16LE and
    /// is one of the real streaming tools, and asking it to run without rights
    /// changes nothing, so this exercises the real script, the real `cmd`
    /// redirect and the real decoding without a prompt.
    #[tokio::test]
    async fn a_tools_output_reaches_us_through_the_redirect() {
        let step = Step {
            exe: "sfc.exe",
            args: "/?",
            allow_failure: true,
        };
        let workspace = Workspace::new("selftest-output").unwrap();
        let mut lines: Vec<String> = Vec::new();
        let mut phases = 0;
        stream(
            &step,
            &workspace,
            false,
            &mut |_| phases += 1,
            &mut |line| lines.push(line.text),
        )
        .await
        .expect("the script runs");
        assert!(phases >= 2, "it reports waiting and then started");
        // Asserted on shape, not on words: the message is localized.
        let raw = std::fs::read(&workspace.log).expect("the log was written");
        assert!(
            raw.contains(&0),
            "sfc writes UTF-16LE, so the raw log holds NUL bytes"
        );
        let text = lines.join("\n");
        assert!(
            !text.contains('\u{0}'),
            "…which must not survive decoding: {text:?}"
        );
        assert!(
            lines.len() >= 2,
            "the output is split into lines: {lines:?}"
        );
        assert!(
            text.chars().any(|c| c.is_ascii_alphabetic()),
            "got: {text:?}"
        );
    }
    #[tokio::test]
    async fn both_streams_reach_the_reader_before_the_tool_exits() {
        let workspace = Workspace::new("selftest-live").unwrap();
        let seen_file = ps_quote(&workspace.stop.to_string_lossy());
        let worker = format!(
            "$ProgressPreference = 'SilentlyContinue'\n\
             [Console]::WriteLine('stdout')\n\
             [Console]::Error.WriteLine('stderr')\n\
             $clock = [Diagnostics.Stopwatch]::StartNew()\n\
             while (-not (Test-Path -LiteralPath {seen_file})) {{\n\
               if ($clock.ElapsedMilliseconds -gt 5000) {{ exit 1 }}\n\
               Start-Sleep -Milliseconds 30\n\
             }}\n\
             [Console]::WriteLine('finished')\n\
             exit 7\n"
        );
        let mut script = script_start(&workspace.log);
        let args = powershell_args(&worker).join(" ");
        let command = step_command(&crate::apps::process::powershell(), &args, None);
        script.push_str(&format!("exit ({command})\n"));

        let mut lines = Vec::new();
        let code = watch(script, &workspace, false, &mut |_| {}, &mut |line| {
            if line.text == "stderr" {
                std::fs::write(&workspace.stop, b"").unwrap();
            }
            lines.push(line.text);
        })
        .await
        .unwrap();
        assert_eq!(code, 7);
        assert_eq!(lines, ["stdout", "stderr", "finished"]);
    }
    /// Cancellation goes through the sentinel file, because this process is not
    /// allowed to kill an elevated child.
    #[tokio::test]
    async fn the_stop_file_ends_a_running_program() {
        // ping is the shortest harmless way to hold a process open.
        let step = Step {
            exe: "ping.exe",
            args: "127.0.0.1 -n 30",
            allow_failure: true,
        };
        let workspace = Workspace::new("selftest-stop").unwrap();
        let stop = workspace.stop.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            let _ = std::fs::write(&stop, b"");
        });
        let started = std::time::Instant::now();
        stream(&step, &workspace, false, &mut |_| {}, &mut |_| {})
            .await
            .expect("the script runs");
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "a 30-second ping must be stopped early, took {:?}",
            started.elapsed()
        );
    }
    #[test]
    fn a_workspace_cleans_up_after_itself() {
        let workspace = Workspace::new("test").unwrap();
        std::fs::write(&workspace.log, b"x").unwrap();
        std::fs::write(&workspace.stop, b"").unwrap();
        let (dir, log, stop) = (workspace.dir.clone(), workspace.log.clone(), workspace.stop.clone());
        drop(workspace);
        assert!(!log.exists() && !stop.exists() && !dir.exists());
    }
    #[test]
    fn every_run_gets_a_new_folder_of_its_own() {
        let first = Workspace::new("test").unwrap();
        let second = Workspace::new("test").unwrap();
        assert_ne!(first.dir, second.dir);
        assert_eq!(first.log.parent(), Some(first.dir.as_path()));
        assert_eq!(first.stop.parent(), Some(first.dir.as_path()));
    }
    /// A log already there, or a folder that is gone (or was swapped for a
    /// link), stops the script before it runs anything.
    #[tokio::test]
    async fn nothing_runs_where_the_folder_is_not_ours() {
        let step = Step {
            exe: "sfc.exe",
            args: "/?",
            allow_failure: true,
        };
        let workspace = Workspace::new("selftest-check").unwrap();
        std::fs::write(&workspace.log, b"planted").unwrap();
        let code = stream(&step, &workspace, false, &mut |_| {}, &mut |_| {}).await.unwrap();
        assert_eq!(code, 5);
        assert_eq!(std::fs::read(&workspace.log).unwrap(), b"planted");
    }
}
