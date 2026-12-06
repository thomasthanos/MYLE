//! User-controlled real-time Windows tracing. Events are retained only for
//! recognized installer processes and their observed descendants.
use super::{
    UninstallState,
    cleanup::Candidate,
    history,
    inventory::{self, Record},
    lock,
};
use crate::elevated_pipe::{self, Helper, Session};
use ferrisetw::{
    EventRecord,
    parser::{Parser, Pointer},
    provider::{
        Provider,
        kernel_providers::{
            DISK_FILE_IO_PROVIDER, FILE_INIT_IO_PROVIDER, FILE_IO_PROVIDER, PROCESS_PROVIDER,
            REGISTRY_PROVIDER, THREAD_PROVIDER,
        },
    },
    schema_locator::SchemaLocator,
    trace::{KernelTrace, TraceError, TraceTrait, stop_trace_by_name},
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::oneshot;
use windows_sys::Win32::System::Diagnostics::Etw::{
    CONTROLTRACE_HANDLE, CloseTrace, ControlTraceW, EVENT_TRACE_CONTROL_QUERY,
    EVENT_TRACE_PROPERTIES, PROCESSTRACE_HANDLE,
};

#[derive(Default)]
pub struct Monitor {
    worker: Mutex<Option<Worker>>,
    status: Arc<Mutex<MonitorStatus>>,
}

struct Worker {
    stop: Option<oneshot::Sender<()>>,
    handle: std::thread::JoinHandle<()>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
enum Mode {
    Automatic,
    Manual(PathBuf),
}

impl Mode {
    fn label(&self) -> &'static str {
        match self {
            Self::Automatic => "automatic",
            Self::Manual(_) => "manual",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
enum Kind {
    File,
    Registry,
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
struct Event {
    kind: Kind,
    path: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallLog {
    id: String,
    name: String,
    at: u64,
    incomplete: bool,
    app_id: Option<String>,
    events: Vec<Event>,
}

struct Install {
    log: InstallLog,
    completed_at: Option<Instant>,
}

#[derive(Default)]
struct Recorder {
    mode: Option<Mode>,
    started: bool,
    processes: HashMap<u32, String>,
    threads: HashMap<u32, (u32, i64)>,
    installs: HashMap<String, Install>,
    open_files: HashMap<(u32, usize), String>,
    pending_writes: HashMap<usize, (u32, String, bool)>,
    incomplete: bool,
    error: Option<String>,
    manual_claimed: bool,
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorStatus {
    active: bool,
    starting: bool,
    awaiting_approval: bool,
    cancelled: bool,
    mode: Option<&'static str>,
    tracking: usize,
    incomplete: bool,
    error: Option<String>,
}

const HELPER: Helper = Helper {
    flag: "--install-monitor-helper",
    pipe_prefix: r"\\.\pipe\myle-install-monitor-",
    what: "Install Monitor helper",
};

#[derive(Serialize, Deserialize)]
enum Request {
    Start(Mode),
    Poll,
    Stop,
}

#[derive(Default, Serialize, Deserialize)]
struct CaptureReport {
    active: bool,
    starting: bool,
    tracking: usize,
    incomplete: bool,
    error: Option<String>,
    logs: Vec<InstallLog>,
}

impl CaptureReport {
    fn error(message: &str) -> Self {
        Self {
            incomplete: true,
            error: Some(message.to_owned()),
            ..Self::default()
        }
    }
}

fn log_file() -> Result<PathBuf, String> {
    Ok(crate::storage::local_dir()?
        .join("uninstall-apps")
        .join("install-monitor.json"))
}

fn logs() -> Result<Vec<InstallLog>, String> {
    match std::fs::read(log_file()?) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|_| "Install Monitor history is unreadable.".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error.to_string()),
    }
}

fn automatic_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    if name == "msiexec.exe" {
        return true;
    }
    let Some(stem) = name.strip_suffix(".exe") else {
        return false;
    };
    let tokens = stem.split(|c: char| !c.is_ascii_alphanumeric());
    !stem.contains("uninstall")
        && !stem.contains("unins")
        && (stem.starts_with("setup")
            || tokens
                .into_iter()
                .any(|p| matches!(p, "setup" | "installer" | "install")))
}

fn manual_match(path: &Path, command: &str) -> bool {
    let Some((exe, args)) = inventory::parse_command(command) else {
        return false;
    };
    let same = |other: &Path| inventory::within(other, path) && inventory::within(path, other);
    same(&exe)
        || (exe
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("msiexec.exe"))
            && args.iter().any(|arg| same(Path::new(arg))))
}

impl Recorder {
    fn process_start(&mut self, pid: u32, parent: u32, name: &str, command: &str) {
        self.process_end(pid);
        if pid == 0 || pid == std::process::id() {
            return;
        }
        if let Some(id) = self.processes.get(&parent).cloned() {
            if self.processes.len() < 2048 {
                self.processes.insert(pid, id);
            } else {
                self.incomplete = true;
            }
            return;
        }
        let track = match &self.mode {
            Some(Mode::Automatic) => automatic_name(name),
            Some(Mode::Manual(path)) => !self.manual_claimed && manual_match(path, command),
            None => false,
        };
        if !track {
            return;
        }
        if self.installs.len() >= 25 {
            self.incomplete = true;
            return;
        }
        if matches!(self.mode, Some(Mode::Manual(_))) {
            self.manual_claimed = true;
        }
        let id = uuid::Uuid::new_v4().simple().to_string();
        self.processes.insert(pid, id.clone());
        self.installs.insert(
            id.clone(),
            Install {
                log: InstallLog {
                    id,
                    name: name.chars().take(160).collect(),
                    at: history::now(),
                    incomplete: self.incomplete,
                    app_id: None,
                    events: Vec::new(),
                },
                completed_at: None,
            },
        );
    }

    fn process_end(&mut self, pid: u32) {
        if !self.processes.contains_key(&pid) {
            return;
        }
        self.threads.retain(|_, (owner, _)| *owner != pid);
        self.open_files.retain(|(owner, _), _| *owner != pid);
        let before = self.pending_writes.len();
        self.pending_writes.retain(|_, (owner, _, _)| *owner != pid);
        if before != self.pending_writes.len() {
            self.event(pid, Kind::File, None);
        }
        if let Some(id) = self.processes.remove(&pid)
            && !self.processes.values().any(|p| *p == id)
            && let Some(install) = self.installs.get_mut(&id)
        {
            install.completed_at = Some(Instant::now());
        }
    }

    fn thread_owner(&self, id: u32, at: i64) -> Option<u32> {
        self.threads
            .get(&id)
            .filter(|(pid, created)| *created <= at && self.processes.contains_key(pid))
            .map(|(pid, _)| *pid)
    }

    fn event(&mut self, pid: u32, kind: Kind, path: Option<String>) {
        let Some(id) = self.processes.get(&pid) else {
            return;
        };
        let Some(install) = self.installs.get_mut(id) else {
            return;
        };
        let Some(path) = path.filter(|p| !p.is_empty() && p.len() <= 4096) else {
            install.log.incomplete = true;
            return;
        };
        if install.log.events.len() >= 512 {
            install.log.incomplete = true;
        } else {
            let entry = Event { kind, path };
            if !install.log.events.contains(&entry) {
                install.log.events.push(entry);
            }
        }
    }

    fn take_logs(&mut self, stopping: bool) -> Vec<InstallLog> {
        let ready: Vec<_> = self
            .installs
            .iter()
            .filter(|(_, install)| {
                stopping
                    || install
                        .completed_at
                        .is_some_and(|at| at.elapsed() >= Duration::from_secs(2))
            })
            .map(|(id, _)| id.clone())
            .collect();
        ready
            .into_iter()
            .filter_map(|id| {
                let mut install = self.installs.remove(&id)?;
                self.processes.retain(|_, owner| *owner != id);
                install.log.incomplete |= self.incomplete || install.completed_at.is_none();
                Some(install.log)
            })
            .collect()
    }
}

// Ownership checks and the journal write run exclusively in the app's process.
fn persist(baseline: &HashSet<String>, captures: Vec<InstallLog>) -> Result<(), String> {
    if captures.is_empty() {
        return Ok(());
    }
    let present = inventory::desktop();
    let mut stored = logs()?;
    for mut log in captures {
        let mut owners = present.iter().flatten().filter(|record| {
            !baseline.contains(&record.identity.id())
                && record.location.as_ref().is_some_and(|root| {
                    log.events.iter().any(|event| {
                        event.kind == Kind::File && inventory::within(Path::new(&event.path), root)
                    })
                })
        });
        log.app_id = owners
            .next()
            .filter(|_| owners.next().is_none())
            .map(super::revision);
        if log.app_id.is_none() {
            log.incomplete = true;
            log.events.clear();
        }
        log.events.sort();
        stored.insert(0, log);
    }
    stored.truncate(50);
    let bytes = serde_json::to_vec(&stored).map_err(|e| e.to_string())?;
    crate::game_saves::atomic::write(&log_file()?, &bytes)
}

fn lost_events(name: &[u16]) -> Option<u32> {
    // The Windows query may append two strings after the aligned properties.
    #[repr(C)]
    struct Query {
        properties: EVENT_TRACE_PROPERTIES,
        names: [u16; 2048],
    }
    let mut query = Query {
        properties: EVENT_TRACE_PROPERTIES::default(),
        names: [0; 2048],
    };
    query.properties.Wnode.BufferSize = std::mem::size_of::<Query>() as u32;
    query.properties.LoggerNameOffset = std::mem::size_of::<EVENT_TRACE_PROPERTIES>() as u32;
    query.properties.LogFileNameOffset = query.properties.LoggerNameOffset + 2048;
    let result = unsafe {
        ControlTraceW(
            CONTROLTRACE_HANDLE { Value: 0 },
            name.as_ptr(),
            &mut query.properties,
            EVENT_TRACE_CONTROL_QUERY,
        )
    };
    (result == 0).then(|| {
        query
            .properties
            .EventsLost
            .saturating_add(query.properties.RealTimeBuffersLost)
    })
}

fn trace_error_code(error: &TraceError) -> Option<u32> {
    use ferrisetw::native::EvntraceNativeError::IoError;
    let TraceError::EtwNativeError(IoError(error)) = error else {
        return None;
    };
    let raw = error.raw_os_error()? as u32;
    Some(if raw & 0xffff_0000 == 0x8007_0000 {
        raw & 0xffff
    } else {
        raw
    })
}

fn startup_message(error: &TraceError) -> &'static str {
    use ferrisetw::native::EvntraceNativeError::AlreadyExist;
    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_NO_SYSTEM_RESOURCES, ERROR_PRIVILEGE_NOT_HELD,
    };
    match error {
        TraceError::EtwNativeError(AlreadyExist) => {
            "Windows already has an installation trace running."
        }
        _ => match trace_error_code(error) {
            Some(ERROR_ACCESS_DENIED | ERROR_PRIVILEGE_NOT_HELD) => {
                "Windows denied the approved helper access to system tracing."
            }
            Some(ERROR_NO_SYSTEM_RESOURCES) => {
                "Windows has no free system tracing sessions. Close a monitoring tool and try again."
            }
            _ => "Windows could not start the installation trace.",
        },
    }
}

fn trace(
    shared: Arc<Mutex<Recorder>>,
    stop: mpsc::Receiver<()>,
    owner: String,
) -> Result<(), String> {
    let process_state = shared.clone();
    let process = Provider::kernel(&PROCESS_PROVIDER)
        .add_callback(move |e: &EventRecord, schemas: &SchemaLocator| {
            if !matches!(e.opcode(), 1 | 2) {
                return;
            }
            let Ok(schema) = schemas.event_schema(e) else {
                lock(&process_state).incomplete = true;
                return;
            };
            let p = Parser::create(e, &schema);
            let Ok(pid) = p.try_parse::<u32>("ProcessId") else {
                lock(&process_state).incomplete = true;
                return;
            };
            let mut state = lock(&process_state);
            if e.opcode() == 2 {
                state.process_end(pid);
            } else {
                state.process_end(pid);
                let parent = p.try_parse::<u32>("ParentId").unwrap_or_default();
                let name = p.try_parse::<String>("ImageFileName").unwrap_or_default();
                let cmd = if matches!(state.mode, Some(Mode::Manual(_))) {
                    p.try_parse::<String>("CommandLine").unwrap_or_default()
                } else {
                    String::new()
                };
                if !state.processes.contains_key(&parent) {
                    let matches = match &state.mode {
                        Some(Mode::Automatic) => automatic_name(&name),
                        Some(Mode::Manual(path)) => manual_match(path, &cmd),
                        None => false,
                    };
                    if !matches {
                        return;
                    }
                    let sid = p.try_parse::<String>("UserSID").ok().or_else(|| {
                        let event_time = u64::try_from(e.raw_timestamp()).ok()?;
                        elevated_pipe::process_account_for_event(pid, Some(event_time))
                    });
                    match sid.as_deref() {
                        Some(sid) if sid == owner => {}
                        Some(_) => return,
                        None => {
                            state.incomplete = true;
                            return;
                        }
                    }
                }
                state.process_start(pid, parent, &name, &cmd);
            }
        })
        .build();
    let thread_state = shared.clone();
    let threads = Provider::kernel(&THREAD_PROVIDER)
        .add_callback(move |e: &EventRecord, schemas: &SchemaLocator| {
            if !matches!(e.opcode(), 1 | 2) {
                return;
            }
            let Ok(schema) = schemas.event_schema(e) else {
                return;
            };
            let p = Parser::create(e, &schema);
            let Ok(thread) = p
                .try_parse::<u32>("TThreadId")
                .or_else(|_| p.try_parse::<u32>("ThreadId"))
            else {
                return;
            };
            let mut state = lock(&thread_state);
            if state
                .threads
                .get(&thread)
                .is_some_and(|(_, at)| *at > e.raw_timestamp())
            {
                return;
            }
            state.threads.remove(&thread);
            if e.opcode() == 1
                && let Ok(pid) = p.try_parse::<u32>("ProcessId")
            {
                if state.threads.len() < 8192 {
                    state.threads.insert(thread, (pid, e.raw_timestamp()));
                } else if state.processes.contains_key(&pid) {
                    state.incomplete = true;
                }
            }
        })
        .build();
    let file_state = shared.clone();
    let mappings = super::paths::drive_mappings();
    let file = Provider::kernel(&FILE_INIT_IO_PROVIDER)
        .add_callback(move |e: &EventRecord, schemas: &SchemaLocator| {
            let opcode = e.opcode();
            if !matches!(opcode, 64 | 66 | 68 | 70 | 71 | 76) {
                return;
            }
            let mut pid = e.process_id();
            let mut state = lock(&file_state);
            if opcode != 76
                && (state.processes.is_empty()
                    || pid != u32::MAX && !state.processes.contains_key(&pid))
            {
                return;
            }
            let Ok(schema) = schemas.event_schema(e) else {
                state.event(pid, Kind::File, None);
                return;
            };
            let p = Parser::create(e, &schema);
            if opcode != 76 && pid == u32::MAX {
                let issuing = p
                    .try_parse::<Pointer>("TTID")
                    .ok()
                    .and_then(|thread| u32::try_from(*thread).ok())
                    .or_else(|| p.try_parse::<u32>("TTID").ok())
                    .unwrap_or_else(|| e.thread_id());
                let Some(owner) = state.thread_owner(issuing, e.raw_timestamp()) else {
                    return;
                };
                pid = owner;
            }
            let irp = p.try_parse::<Pointer>("IrpPtr").ok().map(|ptr| *ptr);
            if opcode == 76 {
                if let Some((owner, path, may_open_existing)) =
                    irp.and_then(|ptr| state.pending_writes.remove(&ptr))
                {
                    match p.try_parse::<u32>("NtStatus") {
                        Ok(0) => {
                            if !may_open_existing
                                || p.try_parse::<Pointer>("ExtraInfo").is_ok_and(|n| *n == 2)
                            {
                                state.event(owner, Kind::File, Some(path));
                            }
                        }
                        Ok(_) => {}
                        Err(_) => state.event(owner, Kind::File, None),
                    }
                }
                return;
            }
            let object = p
                .try_parse::<Pointer>("FileObject")
                .ok()
                .map(|ptr| (pid, *ptr));
            if opcode == 66 {
                if let Some(object) = object {
                    state.open_files.remove(&object);
                }
                return;
            }
            let (path, may_open_existing) = if opcode == 64 {
                let path = p
                    .try_parse::<String>("OpenPath")
                    .ok()
                    .and_then(|p| super::paths::normalize(&p, &mappings))
                    .and_then(|p| p.into_os_string().into_string().ok());
                if let Some(object) = object {
                    state.open_files.remove(&object);
                    if let Some(path) = &path
                        && state.open_files.len() < 8192
                    {
                        state.open_files.insert(object, path.clone());
                    }
                }
                let Ok(options) = p.try_parse::<u32>("CreateOptions") else {
                    state.event(pid, Kind::File, None);
                    return;
                };
                let disposition = options >> 24;
                // FILE_OPEN does not change the file. FILE_OPEN_IF can return FILE_OPENED.
                if disposition == 1 {
                    return;
                }
                (path, disposition == 3)
            } else {
                (
                    object.and_then(|key| state.open_files.get(&key).cloned()),
                    false,
                )
            };
            match (irp, path) {
                (Some(irp), Some(path)) if state.pending_writes.len() < 8192 => {
                    state
                        .pending_writes
                        .insert(irp, (pid, path, may_open_existing));
                }
                _ => state.event(pid, Kind::File, None),
            }
        })
        .build();
    let reg_state = shared.clone();
    let registry = Provider::kernel(&REGISTRY_PROVIDER)
        .add_callback(move |e: &EventRecord, schemas: &SchemaLocator| {
            if !matches!(e.opcode(), 10 | 12 | 14 | 15) {
                return;
            }
            let pid = e.process_id();
            let mut state = lock(&reg_state);
            if !state.processes.contains_key(&pid) {
                return;
            }
            let Ok(schema) = schemas.event_schema(e) else {
                state.event(pid, Kind::Registry, None);
                return;
            };
            let parser = Parser::create(e, &schema);
            match parser
                .try_parse::<Pointer>("Status")
                .map(|p| *p as u32)
                .or_else(|_| parser.try_parse::<u32>("Status"))
            {
                Ok(0) => {}
                Ok(_) => return,
                Err(_) => {
                    state.event(pid, Kind::Registry, None);
                    return;
                }
            }
            let path = parser
                .try_parse::<String>("KeyName")
                .ok()
                .filter(|path| path.to_ascii_lowercase().starts_with(r"\registry\"));
            state.event(pid, Kind::Registry, path);
        })
        .build();
    let name = format!("MYLE-Installation-{}", uuid::Uuid::new_v4().simple());
    let wide: Vec<_> = name.encode_utf16().chain(Some(0)).collect();
    let (kernel, trace_handle) = KernelTrace::new()
        .named(name.clone())
        .enable(process)
        .enable(threads)
        .enable(file)
        .enable(Provider::kernel(&FILE_IO_PROVIDER).build())
        .enable(Provider::kernel(&DISK_FILE_IO_PROVIDER).build())
        .enable(registry)
        .start()
        .map_err(|e| {
            let _ = stop_trace_by_name(&name);
            eprintln!("Install Monitor ETW startup: {e:?}");
            startup_message(&e).to_owned()
        })?;
    let consumer = std::thread::spawn(move || KernelTrace::process_from_handle(trace_handle));
    lock(&shared).started = true;
    let ended_unexpectedly = loop {
        let stopping = !matches!(
            stop.recv_timeout(Duration::from_secs(1)),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
        let consumer_exited = consumer.is_finished();
        {
            let mut state = lock(&shared);
            state.incomplete |= consumer_exited || lost_events(&wide) != Some(0);
        }
        if stopping || consumer_exited {
            break !stopping;
        }
    };
    // Stopping the producer first flushes its buffers while the callback
    // context is still alive. Drop the trace only after its consumer returns.
    let stopped = stop_trace_by_name(&name).or_else(|error| {
        if trace_error_code(&error)
            == Some(windows_sys::Win32::Foundation::ERROR_WMI_INSTANCE_NOT_FOUND)
        {
            return Ok(());
        }
        // Unblock ProcessTrace after a controller failure without dropping
        // the callback context while Windows is still using it.
        unsafe {
            CloseTrace(PROCESSTRACE_HANDLE {
                Value: trace_handle.Value,
            })
        };
        eprintln!("Install Monitor ETW shutdown: {error:?}");
        Err("Windows could not confirm that the installation trace stopped.".to_owned())
    });
    let consumed = consumer
        .join()
        .map_err(|_| "Windows trace processing stopped unexpectedly.".to_owned())?
        .or_else(|e| {
            if !ended_unexpectedly
                && trace_error_code(&e) == Some(windows_sys::Win32::Foundation::ERROR_CANCELLED)
            {
                return Ok(());
            }
            eprintln!("Install Monitor ETW processing: {e:?}");
            Err("Windows stopped sending installation events.".to_owned())
        });
    drop(kernel);
    let mut state = lock(&shared);
    state.incomplete |= stopped.is_err() || consumed.is_err() || ended_unexpectedly;
    stopped.and(consumed).and(if ended_unexpectedly {
        Err("Windows stopped sending installation events.".into())
    } else {
        Ok(())
    })
}

struct Capture {
    recorder: Arc<Mutex<Recorder>>,
    stop: mpsc::Sender<()>,
    task: Option<std::thread::JoinHandle<()>>,
}

impl Capture {
    fn start(mode: Mode, owner: String) -> Result<Self, String> {
        let recorder = Arc::new(Mutex::new(Recorder {
            mode: Some(mode),
            ..Recorder::default()
        }));
        let thread_recorder = recorder.clone();
        let (stop, rx) = mpsc::channel();
        let task = std::thread::Builder::new()
            .name("myle-install-etw".into())
            .spawn(move || {
                let result = trace(thread_recorder.clone(), rx, owner);
                let mut state = lock(&thread_recorder);
                if let Err(e) = result {
                    state.error = Some(e);
                    state.incomplete = true;
                }
                state.mode = None;
                state.started = false;
            })
            .map_err(|_| "Install Monitor could not start its capture thread.".to_owned())?;
        Ok(Self {
            recorder,
            stop,
            task: Some(task),
        })
    }

    fn stop(&mut self) {
        if let Some(task) = self.task.take() {
            let _ = self.stop.send(());
            if task.join().is_err() {
                let mut state = lock(&self.recorder);
                state.incomplete = true;
                state.started = false;
                state.mode = None;
                state.error = Some("The installation capture stopped unexpectedly.".into());
            }
        }
    }

    fn report(&self) -> CaptureReport {
        let mut recorder = lock(&self.recorder);
        let finished = recorder.mode.is_none();
        let logs = recorder.take_logs(finished);
        CaptureReport {
            active: recorder.started,
            starting: !finished && !recorder.started,
            tracking: recorder.installs.len(),
            incomplete: recorder.incomplete,
            error: recorder.error.clone(),
            logs,
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop();
    }
}

pub(crate) fn run_helper() -> Option<i32> {
    let args = elevated_pipe::helper_args(&HELPER)?;
    let result = elevated_pipe::parse_serve_args(&HELPER, &args)
        .and_then(|(pipe, app_pid)| serve_capture(&pipe, app_pid));
    Some(match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("Install Monitor helper: {error}");
            2
        }
    })
}

fn serve_capture(pipe: &str, app_pid: u32) -> Result<(), String> {
    let mut capture: Option<Capture> = None;
    let mut used = false;
    elevated_pipe::serve_lifetime(
        &HELPER,
        pipe,
        app_pid,
        |request: Request, owner| match request {
            Request::Start(mode) if !used => {
                used = true;
                match Capture::start(mode, owner.to_owned()) {
                    Ok(started) => {
                        let report = started.report();
                        capture = Some(started);
                        report
                    }
                    Err(error) => CaptureReport::error(&error),
                }
            }
            Request::Start(_) => CaptureReport::error("This approval was used to start a capture."),
            Request::Poll => capture
                .as_ref()
                .map_or_else(CaptureReport::default, Capture::report),
            Request::Stop => capture
                .take()
                .map_or_else(CaptureReport::default, |mut capture| {
                    capture.stop();
                    capture.report()
                }),
        },
        || CaptureReport::error("Install Monitor received an invalid request."),
    )
}

async fn helper_request(session: &mut Session, request: Request) -> Result<CaptureReport, String> {
    tokio::time::timeout(Duration::from_secs(8), session.ask(&request))
        .await
        .map_err(|_| "Install Monitor did not respond in time.".to_owned())?
        .map_err(|_| "The Install Monitor helper disconnected.".to_owned())
}

enum Collector {
    Direct(Capture),
    Remote(Session),
}

impl Collector {
    async fn report(&mut self, stop: bool) -> Result<CaptureReport, String> {
        match self {
            Self::Direct(capture) => {
                if stop {
                    capture.stop();
                }
                Ok(capture.report())
            }
            Self::Remote(session) => {
                helper_request(session, if stop { Request::Stop } else { Request::Poll }).await
            }
        }
    }
}

fn receive_report(
    status: &Mutex<MonitorStatus>,
    baseline: &HashSet<String>,
    report: CaptureReport,
) -> Result<bool, String> {
    persist(baseline, report.logs)?;
    let mut view = lock(status);
    view.active = report.active;
    view.starting = report.starting;
    view.awaiting_approval = false;
    view.tracking = report.tracking;
    view.incomplete = report.incomplete;
    if let Some(error) = report.error {
        return Err(error);
    }
    Ok(report.active || report.starting)
}

async fn capture_session(
    mode: Mode,
    status: &Mutex<MonitorStatus>,
    mut stop: oneshot::Receiver<()>,
) -> Result<bool, String> {
    let baseline = inventory::desktop()?
        .into_iter()
        .map(|record| record.identity.id())
        .collect();
    let mut collector = if elevated_pipe::is_elevated(std::process::id()) {
        let owner = elevated_pipe::process_account(std::process::id())
            .ok_or("Windows could not verify the MYLE user's account.")?;
        Collector::Direct(Capture::start(mode, owner)?)
    } else {
        lock(status).awaiting_approval = true;
        let result = tokio::select! {
            biased;
            _ = &mut stop => return Ok(true),
            result = Session::start_lifetime(&HELPER) => result,
        };
        lock(status).awaiting_approval = false;
        let mut session = match result {
            Ok(session) => session,
            Err(error) if error == elevated_pipe::DECLINED => return Ok(true),
            Err(error) => return Err(error),
        };
        let started = tokio::select! {
            biased;
            _ = &mut stop => return Ok(true),
            report = helper_request(&mut session, Request::Start(mode)) => report,
        };
        if !receive_report(status, &baseline, started?)? {
            return Ok(false);
        }
        Collector::Remote(session)
    };
    loop {
        if !receive_report(status, &baseline, collector.report(false).await?)? {
            return Ok(false);
        }
        tokio::select! {
            _ = &mut stop => {
                receive_report(status, &baseline, collector.report(true).await?)?;
                return Ok(false);
            }
            _ = tokio::time::sleep(Duration::from_millis(750)) => {}
        }
    }
}

impl Monitor {
    fn start(&self, mode: Mode) -> Result<(), String> {
        logs()?;
        let mut worker = lock(&self.worker);
        if worker.as_ref().is_some_and(|w| !w.handle.is_finished()) {
            return Err("Install Monitor is already active.".into());
        }
        *lock(&self.status) = MonitorStatus {
            starting: true,
            mode: Some(mode.label()),
            ..MonitorStatus::default()
        };
        let status = self.status.clone();
        let (tx, rx) = oneshot::channel();
        let spawn = std::thread::Builder::new()
            .name("myle-install-monitor".into())
            .spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|_| "Install Monitor could not start.".to_owned())
                    .and_then(|runtime| runtime.block_on(capture_session(mode, &status, rx)));
                let mut status = lock(&status);
                status.active = false;
                status.starting = false;
                status.awaiting_approval = false;
                status.mode = None;
                status.tracking = 0;
                match result {
                    Ok(cancelled) => status.cancelled = cancelled,
                    Err(error) => {
                        status.incomplete = true;
                        status.error = Some(error);
                    }
                }
            });
        let handle = match spawn {
            Ok(handle) => handle,
            Err(_) => {
                *lock(&self.status) = MonitorStatus::default();
                return Err("Install Monitor could not start its session.".into());
            }
        };
        *worker = Some(Worker {
            stop: Some(tx),
            handle,
        });
        Ok(())
    }

    pub fn stop(&self) {
        if let Some(stop) = lock(&self.worker)
            .as_mut()
            .and_then(|worker| worker.stop.take())
        {
            let _ = stop.send(());
        }
    }

    pub fn shutdown(&self) {
        let worker = lock(&self.worker).take();
        if let Some(worker) = worker {
            if let Some(stop) = worker.stop {
                let _ = stop.send(());
            }
            let _ = worker.handle.join();
        }
    }

    fn status(&self) -> MonitorStatus {
        lock(&self.status).clone()
    }

    pub fn findings(&self, record: &Record) -> Vec<Candidate> {
        let id = super::revision(record);
        logs()
            .unwrap_or_default()
            .into_iter()
            .filter(|log| log.app_id.as_ref() == Some(&id))
            .flat_map(|log| {
                log.events.into_iter().map(move |event| {
                Candidate::new(event.path, if log.incomplete {
                    "Install Monitor recorded this item. The capture was incomplete; review only."
                } else { "Install Monitor recorded this item. Review only." }, None)
            })
            })
            .take(100)
            .collect()
    }
}

#[tauri::command]
pub async fn uninstall_monitor_start(
    automatic: bool,
    app: AppHandle,
    state: State<'_, UninstallState>,
) -> Result<MonitorStatus, String> {
    let mode = if automatic {
        Mode::Automatic
    } else {
        let path = super::background(move || {
            app.dialog()
                .file()
                .add_filter("Windows installer", &["exe", "msi"])
                .blocking_pick_file()
                .map(|f| f.into_path().map_err(|e| e.to_string()))
                .transpose()
        })
        .await?;
        let Some(path) = path else {
            return Ok(state.monitor.status());
        };
        inventory::plain_path(&path)?;
        Mode::Manual(path)
    };
    state.monitor.start(mode)?;
    Ok(state.monitor.status())
}

#[tauri::command]
pub fn uninstall_monitor_stop(state: State<'_, UninstallState>) {
    state.monitor.stop();
}

#[tauri::command]
pub fn uninstall_monitor_status(state: State<'_, UninstallState>) -> MonitorStatus {
    state.monitor.status()
}

#[tauri::command]
pub fn uninstall_monitor_logs() -> Result<Vec<InstallLog>, String> {
    logs()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn access_denied_and_trace_limit_use_readable_errors() {
        let native_error = |code| {
            TraceError::EtwNativeError(ferrisetw::native::EvntraceNativeError::IoError(
                std::io::Error::from_raw_os_error(code),
            ))
        };
        let denied = startup_message(&native_error(-2147024891));
        assert!(denied.contains("denied"));
        assert!(!denied.contains("EtwNativeError"));
        assert!(startup_message(&native_error(1450)).contains("no free"));
        assert_eq!(
            trace_error_code(&native_error(0x800704c7u32 as i32)),
            Some(1223)
        );
    }

    #[test]
    fn stopping_returns_partial_captures_once() {
        let mut recorder = Recorder {
            mode: Some(Mode::Automatic),
            ..Recorder::default()
        };
        recorder.process_start(50, 20, "example-setup.exe", "");
        assert!(recorder.take_logs(false).is_empty());
        let saved = recorder.take_logs(true);
        assert_eq!(saved.len(), 1);
        assert!(saved[0].incomplete);
        assert!(recorder.take_logs(true).is_empty());
        assert!(recorder.processes.is_empty());
    }

    #[test]
    fn issuing_thread_only_resolves_for_the_tracked_lifetime() {
        let mut recorder = Recorder {
            mode: Some(Mode::Automatic),
            ..Recorder::default()
        };
        recorder.process_start(50, 20, "example-setup.exe", "");
        recorder.threads.insert(60, (50, 100));
        assert_eq!(recorder.thread_owner(60, 99), None);
        assert_eq!(recorder.thread_owner(60, 101), Some(50));
        recorder.process_end(50);
        recorder.threads.insert(60, (51, 102));
        assert_eq!(recorder.thread_owner(60, 103), None);
    }
    #[test]
    fn only_installer_processes_and_their_children_keep_event_metadata() {
        let mut recorder = Recorder {
            mode: Some(Mode::Automatic),
            ..Recorder::default()
        };
        recorder.process_start(40, 20, "uninstall.exe", "");
        recorder.process_start(50, 20, "product-setup-x64.exe", "");
        recorder.process_start(51, 50, "helper.exe", "");
        recorder.event(40, Kind::File, Some(r"C:\unrelated".into()));
        recorder.event(51, Kind::Registry, Some(r"\REGISTRY\example".into()));
        recorder.event(51, Kind::File, None);
        let tracked = recorder.installs.values().next().unwrap();
        assert_eq!(recorder.installs.len(), 1);
        assert_eq!(tracked.log.events.len(), 1);
        assert!(tracked.log.incomplete);
        recorder.process_end(50);
        assert!(
            recorder
                .installs
                .values()
                .next()
                .unwrap()
                .completed_at
                .is_none()
        );
        recorder.process_end(51);
        assert!(
            recorder
                .installs
                .values()
                .next()
                .unwrap()
                .completed_at
                .is_some()
        );
    }
}
