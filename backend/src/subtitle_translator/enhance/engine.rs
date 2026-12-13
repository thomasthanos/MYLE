use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::process::{ChildStdin, Command};
use tokio::sync::oneshot;
use tokio::sync::watch;

use crate::apps::process::hidden;
use crate::game_saves::atomic;

use super::super::media;

pub(super) const CANCELLED: &str = "Video enhancement canceled.";

pub(super) struct Engine {
    pub path: PathBuf,
    pub device: u32,
    pub name: String,
}

fn usable(path: &Path) -> bool {
    path.is_absolute()
        && path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("video2x.exe"))
        && path.is_file()
        && path.parent().is_some_and(|folder| {
            let models = folder.join("models/realcugan/models-se");
            ["up2x-denoise1x", "up2x-no-denoise"]
                .into_iter()
                .all(|model| {
                    ["bin", "param"]
                        .into_iter()
                        .all(|ext| models.join(format!("{model}.{ext}")).is_file())
                })
        })
}

pub(super) fn find(root: &Path) -> Option<PathBuf> {
    std::fs::read(root.join("video2x.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<PathBuf>(&bytes).ok())
        .filter(|path| usable(path))
        .or_else(|| {
            let local = std::env::var_os("LOCALAPPDATA")
                .map(|path| PathBuf::from(path).join("Programs/video2x/video2x.exe"));
            media::locate("video2x.exe", local.as_slice()).filter(|path| usable(path))
        })
}

pub(super) async fn save(root: &Path, path: PathBuf) -> Result<Engine, String> {
    let engine = inspect(path).await?;
    let bytes = serde_json::to_vec(&engine.path).map_err(|error| error.to_string())?;
    atomic::write(&root.join("video2x.json"), &bytes)?;
    Ok(engine)
}

pub(super) async fn inspect(path: PathBuf) -> Result<Engine, String> {
    if !usable(&path) {
        return Err("Choose video2x.exe in the extracted Windows CLI package, with its Real-CUGAN models beside it.".into());
    }
    let folder = path.parent().ok_or("Video2X has no local folder.")?;
    let mut command = hidden(&path);
    command.current_dir(folder).arg("-l");
    let list = media::capture(command, 64 * 1024, "Checking Vulkan devices for Video2X").await?;
    let (device, name) = preferred_device(&String::from_utf8_lossy(&list))
        .ok_or("Video2X could not find a Vulkan GPU. Check your graphics driver.")?;
    Ok(Engine { path, device, name })
}

fn preferred_device(list: &str) -> Option<(u32, String)> {
    let mut devices = Vec::new();
    for line in list.lines() {
        if let Some((id, name)) = line.trim().split_once(". ")
            && let Ok(id) = id.parse()
        {
            devices.push((id, name.to_owned(), 1_u8));
        } else if let Some((_, _, score)) = devices.last_mut()
            && let Some(kind) = line.trim().strip_prefix("Type: ")
        {
            *score = match kind {
                "Discrete GPU" => 3,
                "Integrated GPU" | "Virtual GPU" => 2,
                "CPU" => 0,
                _ => 1,
            };
        }
    }
    devices
        .into_iter()
        .filter(|(_, _, score)| *score > 0)
        .max_by_key(|(id, _, score)| (*score, std::cmp::Reverse(*id)))
        .map(|(id, name, _)| (id, name))
}

pub(super) struct Status {
    pub exit: std::process::ExitStatus,
    pub complete: bool,
    pub reason: String,
}

pub(super) struct VideoPipe {
    pipe: NamedPipeServer,
    capture: PathBuf,
    next_part: oneshot::Receiver<()>,
}

impl VideoPipe {
    pub fn create(
        capture: PathBuf,
        next_part: oneshot::Receiver<()>,
    ) -> io::Result<(PathBuf, Self)> {
        let endpoint = PathBuf::from(format!(
            r"\\.\pipe\myle-enhance-{}.mkv",
            uuid::Uuid::new_v4()
        ));
        let pipe = ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .access_outbound(false)
            .create(&endpoint)?;
        Ok((
            endpoint,
            Self {
                pipe,
                capture,
                next_part,
            },
        ))
    }

    async fn forward(mut self, mut stdin: ChildStdin) -> io::Result<()> {
        tokio::time::timeout(Duration::from_secs(30), self.pipe.connect()).await??;
        // Keep a copy to verify the first worker's dimensions and frame count.
        let mut capture = tokio::fs::File::create_new(self.capture).await?;
        let mut buffer = vec![0; 128 * 1024];
        loop {
            let read = match self.pipe.read(&mut buffer).await {
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => 0,
                result => result?,
            };
            if read == 0 {
                break;
            }
            capture.write_all(&buffer[..read]).await?;
            stdin.write_all(&buffer[..read]).await?;
        }
        capture.flush().await?;
        // EOF advances FFmpeg's concat reader to the second worker's file.
        self.next_part.await.map_err(io::Error::other)?;
        stdin.shutdown().await
    }
}

pub(super) async fn run(
    command: Command,
    stop: &mut watch::Receiver<bool>,
    report: impl Fn(&str),
) -> Result<Status, String> {
    run_with_input(command, stop, report, None).await
}

pub(super) async fn run_with_input(
    mut command: Command,
    stop: &mut watch::Receiver<bool>,
    report: impl Fn(&str),
    input: Option<VideoPipe>,
) -> Result<Status, String> {
    let stdin = if input.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    };
    let mut child = command
        .kill_on_drop(true)
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or("Process output is unavailable.")?;
    let stderr = child
        .stderr
        .take()
        .ok_or("Process diagnostics are unavailable.")?;
    let stdin = child.stdin.take();
    let feed = async move {
        if let (Some(input), Some(stdin)) = (input, stdin) {
            input.forward(stdin).await?;
        }
        Ok(())
    };
    let finished = tokio::select! {
        biased;
        _ = stop.wait_for(|cancel| *cancel) => None,
        result = async { tokio::try_join!(child.wait(), read_output(stdout, &report), read_output(stderr, &report), feed) } => Some(result),
    };
    let Some(finished) = finished else {
        let _ = child.kill().await;
        return Err(CANCELLED.into());
    };
    let (exit, out, err, ()) = finished.map_err(|error| error.to_string())?;
    Ok(Status {
        exit,
        complete: out.complete || err.complete,
        reason: if err.reason.is_empty() {
            out.reason
        } else {
            err.reason
        },
    })
}

#[derive(Default)]
struct Log {
    complete: bool,
    reason: String,
}

async fn read_output(
    mut reader: impl AsyncRead + Unpin,
    report: &impl Fn(&str),
) -> io::Result<Log> {
    let mut result = Log::default();
    let mut chunk = [0; 4096];
    let mut line = Vec::new();
    loop {
        let read = reader.read(&mut chunk).await?;
        for &byte in chunk[..read].iter().chain((read == 0).then_some(&b'\n')) {
            if matches!(byte, b'\r' | b'\n') {
                let value = String::from_utf8_lossy(&line);
                result.complete |= value.contains("Video processed successfully");
                report(&value);
                let lower = value.to_ascii_lowercase();
                if lower.contains("error") || lower.contains("failed") || lower.contains("critical")
                {
                    result.reason = value.chars().take(360).collect();
                }
                line.clear();
            } else if line.len() < 8192 {
                line.push(byte);
            }
        }
        if read == 0 {
            return Ok(result);
        }
    }
}
