use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncSeekExt, BufReader};
use tokio::process::Command;
use tokio::sync::watch;
use uuid::Uuid;
use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW};

use super::{Encoding, audio::Spoken, SourceLanguage, document::Format, worker};
use crate::apps::process::hidden;

const PROBE_FIELDS: &str = "format=duration:stream=index,codec_type,codec_name,extradata_size,width,height:stream_tags=language,title:stream_disposition=default,forced,attached_pic";

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Track {
    pub index: u32,
    pub title: String,
    pub language: String,
    pub codec: String,
    pub format: Option<Format>,
    pub forced: bool,
    default: bool,
}

impl Track {
    pub fn source_language(&self) -> Option<SourceLanguage> {
        let tag = self.language.trim().to_ascii_lowercase();
        match tag.split(['-', '_']).next()? {
            "en" | "eng" => Some(SourceLanguage::English),
            "ru" | "rus" => Some(SourceLanguage::Russian),
            "" | "und" => {
                let title = self.title.to_lowercase();
                if title.contains("english") {
                    Some(SourceLanguage::English)
                } else {
                    title
                        .split(|c: char| !c.is_alphabetic())
                        .any(|word| {
                            matches!(word, "ru" | "rus" | "russian") || word.starts_with("русск")
                        })
                        .then_some(SourceLanguage::Russian)
                }
            }
            _ => None,
        }
    }

    fn preference(&self) -> Option<(SourceLanguage, bool, bool, u32)> {
        let language = self.source_language()?;
        let title = self.title.to_lowercase();
        (self.format.is_some()
            && !self.forced
            && ![
                "signs",
                "songs",
                "commentary",
                "forced",
                "opening",
                "ending",
                "karaoke",
                "караоке",
                "опенинг",
                "эндинг",
                "заставка",
                "песни",
                "надписи",
                "комментарии",
            ]
            .iter()
            .any(|label| title.contains(label)))
        .then_some((language, title.contains("sdh"), !self.default, self.index))
    }
}

#[derive(Clone)]
pub(super) struct Video {
    pub path: PathBuf,
    pub fingerprint: String,
    pub duration: f64,
    pub size: Option<ImageSize>,
    pub tracks: Vec<Track>,
    pub spoken: Spoken,
    fonts: Vec<(u32, &'static str)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
pub(super) struct ImageSize {
    pub width: u32,
    pub height: u32,
}

#[derive(Deserialize)]
struct Probe {
    streams: Vec<Stream>,
    format: Option<Container>,
}

impl Probe {
    fn spoken(&self) -> Spoken {
        Spoken::of(
            self.streams
                .iter()
                .filter(|stream| stream.codec_type == "audio")
                .map(|stream| (stream.tags.language.as_str(), stream.tags.title.as_str())),
        )
    }
}

#[derive(Deserialize)]
struct Container {
    duration: Option<String>,
}

#[derive(Deserialize)]
struct Stream {
    index: u32,
    codec_type: String,
    #[serde(default)]
    codec_name: String,
    width: Option<u32>,
    height: Option<u32>,
    extradata_size: Option<usize>,
    #[serde(default)]
    tags: Tags,
    #[serde(default)]
    disposition: Disposition,
}

#[derive(Default, Deserialize)]
struct Tags {
    #[serde(default)]
    title: String,
    #[serde(default)]
    language: String,
}

#[derive(Default, Deserialize)]
struct Disposition {
    #[serde(default)]
    default: u8,
    #[serde(default)]
    forced: u8,
    #[serde(default)]
    attached_pic: u8,
}

pub(super) fn locate(name: &str, paths: &[PathBuf]) -> Option<PathBuf> {
    // Resolve only absolute executables. The import directory is never a search location.
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .filter(|path| path.is_absolute())
        .map(|path| path.join(name))
        .chain(paths.iter().cloned())
        .find(|path| path.is_file())
}

pub(super) fn ffmpeg_tool(name: &str) -> Option<PathBuf> {
    let candidates: Vec<_> = [
        ("LOCALAPPDATA", r"Microsoft\WinGet\Links"),
        ("LOCALAPPDATA", r"Microsoft\WindowsApps"),
        ("ProgramFiles", r"FFmpeg\bin"),
        ("ProgramW6432", r"FFmpeg\bin"),
    ]
    .into_iter()
    .filter_map(|(var, suffix)| {
        Some(
            PathBuf::from(std::env::var_os(var)?)
                .join(suffix)
                .join(name),
        )
    })
    .collect();
    locate(name, &candidates)
}

pub(super) fn ffmpeg() -> Result<PathBuf, String> {
    ffmpeg_tool("ffmpeg.exe").ok_or_else(|| {
        "FFmpeg was not found. Install FFmpeg from Install & Update Apps, then import again.".into()
    })
}

async fn fingerprint(path: &Path) -> Result<String, String> {
    let mut file = tokio::fs::File::open(path).await.map_err(error)?;
    let size = file.metadata().await.map_err(error)?.len();
    let sample = size.min(65536);
    let mut hash = Sha256::new();
    hash.update(size.to_le_bytes());
    let mut bytes = vec![0; sample as usize];
    for offset in [0, (size - sample) / 2, size - sample] {
        file.seek(io::SeekFrom::Start(offset))
            .await
            .map_err(error)?;
        file.read_exact(&mut bytes).await.map_err(error)?;
        hash.update(&bytes);
    }
    Ok(crate::download::to_hex(&hash.finalize()))
}

/// The language a video is spoken in, without the rest of what `probe` reads.
pub(super) async fn spoken(path: &Path) -> Result<Spoken, String> {
    Ok(inspect(path).await?.spoken())
}

async fn inspect(path: &Path) -> Result<Probe, String> {
    let ffprobe = ffmpeg_tool("ffprobe.exe")
        .ok_or("ffprobe was not found. Install FFmpeg from Install & Update Apps.")?;
    if !path.is_absolute()
        || !path.is_file()
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("mkv"))
    {
        return Err("Choose a local MKV video.".into());
    }
    let mut command = hidden(ffprobe);
    command
        .args([
            "-v",
            "error",
            "-f",
            "matroska",
            "-protocol_whitelist",
            "file",
            "-show_entries",
            PROBE_FIELDS,
            "-of",
            "json",
            "-i",
        ])
        .arg(path);
    let bytes = capture(command, 1024 * 1024, "Inspecting this MKV").await?;
    serde_json::from_slice(&bytes).map_err(error)
}

/// Whether this is a video FFmpeg can read, of any kind.
pub(super) async fn has_picture(path: &Path) -> Result<(), String> {
    ffmpeg()?;
    let mut command = hidden(ffmpeg_tool("ffprobe.exe").ok_or("ffprobe was not found. Install FFmpeg from Install & Update Apps.")?);
    command.args(["-v", "error", "-protocol_whitelist", "file", "-select_streams", "V:0", "-show_entries", "stream=codec_type", "-of", "csv=p=0", "-i"]).arg(path);
    let bytes = capture(command, 64 * 1024, "Inspecting this video").await?;
    if bytes.starts_with(b"video") { Ok(()) } else { Err("This file has no video in it.".into()) }
}

pub(super) async fn probe(path: PathBuf) -> Result<Video, String> {
    ffmpeg()?;
    let probe = inspect(&path).await?;
    let fingerprint = fingerprint(&path).await?;
    let spoken = probe.spoken();
    let stream = probe
        .streams
        .iter()
        .find(|stream| stream.codec_type == "video" && stream.disposition.attached_pic == 0)
        .ok_or("This MKV has no video stream.")?;
    let size = stream
        .width
        .zip(stream.height)
        .filter(|&(width, height)| width > 0 && height > 0)
        .map(|(width, height)| ImageSize { width, height });
    let duration = probe
        .format
        .and_then(|format| format.duration)
        .and_then(|duration| duration.parse::<f64>().ok())
        .filter(|n| n.is_finite() && *n > 0.0)
        .unwrap_or_default();
    let mut tracks = Vec::new();
    let mut fonts = Vec::new();
    for stream in probe.streams {
        if stream.codec_type == "subtitle" {
            let format = match stream.codec_name.as_str() {
                "ass" | "ssa" => Some(Format::Ass),
                "subrip" => Some(Format::Srt),
                _ => None,
            };
            tracks.push(Track {
                index: stream.index,
                title: stream.tags.title,
                language: stream.tags.language,
                codec: stream.codec_name,
                format,
                forced: stream.disposition.forced != 0,
                default: stream.disposition.default != 0,
            });
        } else if stream.codec_type == "attachment"
            && stream.extradata_size.is_some_and(|n| n <= 8 * 1024 * 1024)
            && fonts.len() < 24
        {
            match stream.codec_name.as_str() {
                "ttf" => fonts.push((stream.index, "ttf")),
                "otf" => fonts.push((stream.index, "otf")),
                _ => {}
            }
        }
    }
    Ok(Video {
        path,
        fingerprint,
        duration,
        size,
        tracks,
        spoken,
        fonts,
    })
}

impl Video {
    pub fn preferred_track(&self, allow_russian: bool) -> Option<&Track> {
        self.tracks
            .iter()
            .filter_map(|track| Some((track.preference()?, track)))
            .filter(|(rank, _)| allow_russian || rank.0 == SourceLanguage::English)
            .min_by_key(|(rank, _)| *rank)
            .map(|(_, track)| track)
    }

    pub async fn verify(&self) -> Result<(), String> {
        if fingerprint(&self.path).await? != self.fingerprint {
            return Err("The video has changed since import. Import it again.".into());
        }
        Ok(())
    }
}

pub(super) async fn extract(video: &Video, track: u32, format: Format) -> Result<String, String> {
    video.verify().await?;
    let mut command = hidden(ffmpeg()?);
    command
        .args([
            "-nostdin",
            "-v",
            "error",
            "-protocol_whitelist",
            "file,pipe",
            "-f",
            "matroska",
            "-copyts",
            "-start_at_zero",
            "-i",
        ])
        .arg(&video.path)
        .args([
            "-map",
            &format!("0:{track}"),
            "-c:s",
            "copy",
            "-f",
            format.extension(),
            "pipe:1",
        ]);
    let bytes = capture(command, 8 * 1024 * 1024, "Extracting the subtitle track").await?;
    String::from_utf8(bytes).map_err(error)
}

async fn limited(mut read: impl AsyncRead + Unpin, limit: usize) -> io::Result<Vec<u8>> {
    let mut buffer = Vec::new();
    (&mut read)
        .take(limit as u64 + 1)
        .read_to_end(&mut buffer)
        .await?;
    if buffer.len() > limit {
        return Err(io::Error::other("FFmpeg output exceeded its size limit."));
    }
    Ok(buffer)
}

pub(super) async fn capture(
    mut command: Command,
    limit: usize,
    operation: &str,
) -> Result<Vec<u8>, String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = worker::spawn(&mut command).map_err(error)?;
    let stdout = child.stdout.take().ok_or("FFmpeg output is unavailable.")?;
    let stderr = child
        .stderr
        .take()
        .ok_or("FFmpeg diagnostics are unavailable.")?;
    let (stdout, stderr, status) = tokio::time::timeout(Duration::from_secs(90), async {
        tokio::try_join!(
            limited(stdout, limit),
            limited(stderr, 64 * 1024),
            child.wait()
        )
    })
    .await
    .map_err(|_| format!("{operation} timed out."))?
    .map_err(error)?;
    if !status.success() {
        return Err(format!(
            "{operation} failed. {}",
            String::from_utf8_lossy(&stderr).trim()
        ));
    }
    Ok(stdout)
}

fn error(value: impl std::fmt::Display) -> String {
    value.to_string()
}

pub(super) struct Scratch {
    pub path: PathBuf,
    directory: bool,
}

impl Scratch {
    pub fn directory(root: &Path) -> io::Result<Self> {
        std::fs::create_dir_all(root)?;
        let path = root.join(format!(".myle-video-{}", Uuid::new_v4()));
        std::fs::create_dir(&path)?;
        Ok(Self {
            path,
            directory: true,
        })
    }

    fn file(parent: &Path) -> io::Result<(Self, std::fs::File)> {
        let path = parent.join(format!(".myle-subtitle-{}.tmp", Uuid::new_v4()));
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        Ok((
            Self {
                path,
                directory: false,
            },
            file,
        ))
    }
}

/// How long nothing may have touched a working folder before it counts as one
/// MYLE left behind (it closed or crashed in the middle of an export).
const SCRATCH_AGE: Duration = Duration::from_secs(10 * 60);

/// Deletes working files an earlier run left in `folder`: several gigabytes
/// after an interrupted enhancement. Only MYLE's own names, never through a
/// link, and nothing a process may still be writing.
pub(super) fn sweep_scratch(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let untouched = |metadata: &std::fs::Metadata| {
        metadata
            .modified()
            .ok()
            .and_then(|at| at.elapsed().ok())
            .is_some_and(|age| age >= SCRATCH_AGE)
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let Ok(metadata) = entry.metadata() else { continue };
        let own = |id: &str| Uuid::parse_str(id).is_ok();
        if metadata.is_dir() && name.strip_prefix(".myle-video-").is_some_and(own) {
            let idle = std::fs::read_dir(entry.path()).is_ok_and(|files| {
                files
                    .flatten()
                    .all(|file| file.metadata().is_ok_and(|metadata| untouched(&metadata)))
            });
            if idle && untouched(&metadata) {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        } else if metadata.is_file()
            && name
                .strip_prefix(".myle-subtitle-")
                .and_then(|name| name.strip_suffix(".tmp"))
                .is_some_and(own)
            && untouched(&metadata)
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if self.directory {
            let _ = std::fs::remove_dir_all(&self.path);
        } else {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

pub(super) fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    let wide = |path: &Path| {
        path.as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>()
    };
    // Both names are on the same volume. Do not replace an existing destination.
    let success = unsafe {
        MoveFileExW(
            wide(from).as_ptr(),
            wide(to).as_ptr(),
            MOVEFILE_WRITE_THROUGH,
        )
    };
    if success == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

const OUTPUT_FOLDER_NAME: &str = "MYLE Output";

pub(super) fn is_output_folder(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(OUTPUT_FOLDER_NAME))
}

pub(super) fn output_folder(source: &Path) -> PathBuf {
    if is_output_folder(source) {
        source.to_path_buf()
    } else {
        source.join(OUTPUT_FOLDER_NAME)
    }
}

pub(super) fn output_locations(source: &Path) -> impl Iterator<Item = PathBuf> {
    let output = output_folder(source);
    // Older versions saved exports from imported exports one folder deeper.
    let previous = (output == source).then(|| source.join(OUTPUT_FOLDER_NAME));
    std::iter::once(output).chain(previous)
}

pub(super) fn subtitles_folder(source: &Path) -> PathBuf {
    output_folder(source).join("Subtitles")
}

pub(super) fn video_folder(video: &Path) -> Result<&Path, String> {
    video
        .parent()
        .ok_or_else(|| "The video has no parent folder.".into())
}

pub(super) fn publish(
    from: &Path,
    folder: &Path,
    video: &Path,
    suffix: &str,
    extension: &str,
) -> Result<PathBuf, String> {
    let stem = video.file_stem().ok_or("The video has no filename.")?;
    for sequence in 1..=999 {
        let mut name = stem.to_os_string();
        name.push(suffix);
        if sequence > 1 {
            name.push(format!(".{sequence}"));
        }
        name.push(format!(".{extension}"));
        let path = folder.join(name);
        let failure = match move_new(from, &path) {
            Ok(()) => return Ok(path),
            Err(error) => error,
        };
        if failure.kind() != io::ErrorKind::AlreadyExists && !path.exists() {
            return Err(format!("Couldn't save to the output folder. {failure}"));
        }
    }
    Err("No available filename was found in the output folder.".into())
}

pub(super) fn save_subtitles(
    video: &Path,
    format: Format,
    reviewed: bool,
    text: &str,
) -> Result<PathBuf, String> {
    let folder = subtitles_folder(video_folder(video)?);
    std::fs::create_dir_all(&folder).map_err(error)?;
    let (stage, mut file) = Scratch::file(&folder).map_err(error)?;
    file.write_all(text.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(error)?;
    drop(file);
    publish(
        &stage.path,
        &folder,
        video,
        if reviewed { ".el.reviewed" } else { ".el" },
        format.extension(),
    )
}

pub(super) fn published_subtitle_paths(
    video: &Path,
    format: Format,
) -> impl Iterator<Item = PathBuf> {
    // An enhanced export shares the translation of the episode it was made from.
    let own = video.file_stem().map(ToOwned::to_owned);
    let source = own
        .as_ref()
        .and_then(|stem| stem.to_str())
        .map(|stem| (stem, super::episodes::source_stem(stem)))
        .filter(|(stem, source)| stem != source)
        .map(|(_, source)| source.into());
    let names: Vec<std::ffi::OsString> = own
        .into_iter()
        .chain(source)
        .map(|mut name| {
            name.push(".el.");
            name.push(format.extension());
            name
        })
        .collect();
    video
        .parent()
        .into_iter()
        .flat_map(output_locations)
        .flat_map(move |folder| {
            let folder = folder.join("Subtitles");
            names.clone().into_iter().map(move |name| folder.join(name))
        })
}

/// Whether MYLE has saved a finished translation of `video`, in any session.
/// Unfinished ones are never under this name.
pub(super) fn is_translated(video: &Path) -> bool {
    [Format::Ass, Format::Srt]
        .into_iter()
        .flat_map(|format| published_subtitle_paths(video, format))
        .filter_map(|path| path.metadata().ok())
        .any(|file| file.is_file() && file.len() > 0)
}

#[derive(Clone, Copy)]
struct Encoder {
    name: &'static str,
    args: &'static [&'static str],
    label: &'static str,
}

const CPU: Encoder = Encoder {
    name: "libx264",
    args: &["-preset", "medium", "-crf", "18"],
    label: "CPU · x264",
};
const GPU: [Encoder; 3] = [
    Encoder {
        name: "h264_nvenc",
        args: &[
            "-preset", "p4", "-tune", "hq", "-rc", "vbr", "-cq", "21", "-b:v", "0",
        ],
        label: "NVIDIA NVENC",
    },
    Encoder {
        name: "h264_qsv",
        args: &[
            "-preset",
            "medium",
            "-global_quality",
            "23",
            "-pix_fmt",
            "nv12",
        ],
        label: "Intel Quick Sync",
    },
    Encoder {
        name: "h264_amf",
        args: &[
            "-quality", "balanced", "-rc", "cqp", "-qp_i", "21", "-qp_p", "23", "-qp_b", "25",
        ],
        label: "AMD AMF",
    },
];

async fn encoder(exe: &Path, mode: Encoding) -> Encoder {
    if matches!(mode, Encoding::Cpu) {
        return CPU;
    }
    for candidate in GPU {
        let mut command = hidden(exe);
        command
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=s=640x360:r=25",
                "-frames:v",
                "2",
                "-c:v",
                candidate.name,
            ])
            .args(candidate.args)
            .args(["-f", "null", "NUL"]);
        if capture(command, 1024, "Checking the GPU encoder")
            .await
            .is_ok()
        {
            return candidate;
        }
    }
    CPU
}

async fn stage_fonts(exe: &Path, video: &Video, scratch: &Path) -> Result<(), String> {
    if video.fonts.is_empty() {
        return Ok(());
    }
    std::fs::create_dir(scratch.join("fonts")).map_err(error)?;
    let mut command = hidden(exe);
    command.current_dir(scratch).args([
        "-nostdin",
        "-v",
        "error",
        "-protocol_whitelist",
        "file,pipe",
        "-f",
        "matroska",
    ]);
    for (index, extension) in &video.fonts {
        command.args([
            format!("-dump_attachment:{index}"),
            format!("fonts/font-{index}.{extension}"),
        ]);
    }
    command.arg("-i").arg(&video.path).args([
        "-map", "0:V:0", "-c", "copy", "-t", "0", "-f", "null", "NUL",
    ]);
    capture(command, 1024, "Extracting the subtitle fonts").await?;
    Ok(())
}

struct BurnInput<'a> {
    exe: &'a Path,
    video: &'a Video,
    work: &'a Path,
    filter: &'a str,
    output: &'a Path,
}

async fn encode(
    input: &BurnInput<'_>,
    encoder: Encoder,
    progress: &impl Fn(&str, f64),
    stop: &mut watch::Receiver<bool>,
) -> Result<(), (String, bool)> {
    let ordinary = |failure: io::Error| (failure.to_string(), false);
    let mut command = hidden(input.exe);
    command
        .current_dir(input.work)
        .args([
            "-y",
            "-nostdin",
            "-v",
            "error",
            "-xerror",
            "-nostats",
            "-progress",
            "pipe:1",
            "-protocol_whitelist",
            "file,pipe",
            "-f",
            "matroska",
            "-copyts",
            "-start_at_zero",
            "-i",
        ])
        .arg(&input.video.path)
        .args([
            "-vf",
            input.filter,
            "-map",
            "0:V:0",
            "-map",
            "0:a?",
            "-map_metadata",
            "0",
            "-map_chapters",
            "0",
            "-fps_mode",
            "passthrough",
            "-enc_time_base:v",
            "demux",
            "-c:v",
            encoder.name,
        ])
        .args(encoder.args)
        .args(["-c:a", "copy", "-f", "matroska"])
        .arg(input.output);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = worker::spawn_export(&mut command).map_err(ordinary)?;
    let mut lines = BufReader::new(child.stdout.take().expect("piped progress")).lines();
    let stderr = child.stderr.take().expect("piped diagnostics");
    let watch = async {
        while let Some(line) = lines.next_line().await? {
            if let Some(us) = line
                .strip_prefix("out_time_us=")
                .and_then(|value| value.parse::<i64>().ok())
            {
                progress(encoder.label, (us.max(0) as f64) / 1_000_000.0);
            }
        }
        Ok(())
    };
    let result = tokio::select! {
        biased;
        _ = stop.wait_for(|cancel| *cancel) => None,
        result = async { tokio::try_join!(watch, limited(stderr, 64 * 1024), child.wait()) } => Some(result),
    };
    let ((), stderr, status) = match result {
        Some(Ok(output)) => output,
        Some(Err(failure)) => {
            let _ = child.kill().await;
            return Err(ordinary(failure));
        }
        None => {
            let _ = child.kill().await;
            return Err(("Burn-in cancelled.".into(), false));
        }
    };
    if status.success() {
        return Ok(());
    }
    let reason = String::from_utf8_lossy(&stderr);
    let lower = reason.to_ascii_lowercase();
    let encoder_failure = [encoder.name, "encoder", "cuda", "mfx", "amf", "d3d11va"]
        .iter()
        .any(|text| lower.contains(text));
    Err((
        format!("Burn-in failed. {}", reason.trim()),
        encoder_failure,
    ))
}

pub(super) async fn burn(
    video: &Video,
    subtitle: &Path,
    format: Format,
    mode: Encoding,
    work: &Path,
    stop: &mut watch::Receiver<bool>,
    progress: impl Fn(&str, f64),
) -> Result<PathBuf, String> {
    video.verify().await?;
    let exe = ffmpeg()?;
    let mut filters = hidden(&exe);
    filters.args(["-hide_banner", "-filters"]);
    let filters = capture(filters, 128 * 1024, "Checking FFmpeg subtitle support").await?;
    if !String::from_utf8_lossy(&filters)
        .lines()
        .any(|line| line.split_whitespace().nth(1) == Some("subtitles"))
    {
        return Err(
            "This FFmpeg build needs the libass subtitle filter to burn in subtitles.".into(),
        );
    }
    let scratch = Scratch::directory(work).map_err(error)?;
    let name = format!("subtitle.{}", format.extension());
    std::fs::copy(subtitle, scratch.path.join(&name)).map_err(error)?;
    stage_fonts(&exe, video, &scratch.path).await?;
    let fonts = if video.fonts.is_empty() {
        ""
    } else {
        ":fontsdir=fonts"
    };
    let filter = format!("subtitles=filename={name}{fonts}:charenc=UTF-8");
    let folder = output_folder(video_folder(&video.path)?);
    std::fs::create_dir_all(&folder).map_err(error)?;
    let (stage, file) = Scratch::file(&folder).map_err(error)?;
    drop(file);
    let input = BurnInput {
        exe: &exe,
        video,
        work: &scratch.path,
        filter: &filter,
        output: &stage.path,
    };
    let choice = tokio::select! {
        biased;
        _ = stop.wait_for(|cancel| *cancel) => return Err("Burn-in cancelled.".into()),
        choice = encoder(&exe, mode) => choice,
    };
    progress(choice.label, 0.0);
    match encode(&input, choice, &progress, stop).await {
        Err((_, true)) if choice.name != CPU.name => {
            progress(CPU.label, 0.0);
            encode(&input, CPU, &progress, stop)
                .await
                .map_err(|(message, _)| message)?;
        }
        result => result.map_err(|(message, _)| message)?,
    }
    if *stop.borrow() {
        return Err("Burn-in cancelled.".into());
    }
    publish(&stage.path, &folder, &video.path, ".el.burned", "mkv")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(index: u32, title: &str, forced: bool, default: bool) -> Track {
        Track {
            index,
            title: title.into(),
            language: "eng".into(),
            codec: "ass".into(),
            format: Some(Format::Ass),
            forced,
            default,
        }
    }

    #[test]
    fn full_dialogue_wins_over_default_signs_and_sdh() {
        let tracks = [
            track(1, "Signs & Songs", false, true),
            track(2, "English", false, false),
            track(3, "English forced", true, true),
            track(4, "English SDH", false, true),
        ];
        assert_eq!(
            tracks
                .iter()
                .filter_map(Track::preference)
                .min()
                .map(|rank| rank.3),
            Some(2)
        );
    }

    #[test]
    fn only_myles_own_abandoned_working_files_are_swept() {
        let root = crate::test_dirs::temp_dir("video-scratch-sweep");
        let old = std::time::SystemTime::now() - SCRATCH_AGE * 2;
        let age = |path: &Path| {
            use std::os::windows::fs::OpenOptionsExt;
            // FILE_FLAG_BACKUP_SEMANTICS: a folder opens too.
            std::fs::File::options()
                .write(true)
                .custom_flags(0x0200_0000)
                .open(path)
                .unwrap()
                .set_modified(old)
                .unwrap();
        };
        let folder = |name: String, file_is_old: bool| {
            let folder = root.join(name);
            std::fs::create_dir(&folder).unwrap();
            let file = folder.join("upscaled.mkv");
            std::fs::write(&file, b"frames").unwrap();
            if file_is_old {
                age(&file);
            }
            age(&folder);
            folder
        };
        let abandoned = folder(format!(".myle-video-{}", Uuid::new_v4()), true);
        let still_written = folder(format!(".myle-video-{}", Uuid::new_v4()), false);
        let not_ours = folder(".myle-video-notes".into(), true);
        let episodes = folder("Episodes".into(), true);
        let stage = root.join(format!(".myle-subtitle-{}.tmp", Uuid::new_v4()));
        std::fs::write(&stage, b"half an export").unwrap();
        age(&stage);

        sweep_scratch(&root);
        assert!(!abandoned.exists() && !stage.exists());
        assert!(still_written.exists() && not_ours.exists() && episodes.exists());
        sweep_scratch(&root.join("missing"));
    }

    #[test]
    fn an_enhanced_export_counts_as_translated_with_its_episode() {
        let root = crate::test_dirs::temp_dir("subtitle-export-translated");
        let subtitles = subtitles_folder(&root);
        std::fs::create_dir_all(&subtitles).unwrap();
        std::fs::write(subtitles.join("Σειρά - 01.el.ass"), "subtitles").unwrap();
        let output = output_folder(&root);
        assert!(is_translated(&output.join("Σειρά - 01.enhanced.1080p.mkv")));
        assert!(!is_translated(&output.join("Σειρά - 02.enhanced.1080p.mkv")));
    }

    #[test]
    fn an_existing_subtitle_is_never_replaced() {
        let root = crate::test_dirs::temp_dir("subtitle-output");
        let video = root.join("Episode [1].mkv");
        let first = save_subtitles(&video, Format::Ass, false, "Πρώτο").unwrap();
        let second = save_subtitles(&video, Format::Ass, false, "Δεύτερο").unwrap();
        let reviewed = save_subtitles(&video, Format::Ass, true, "Ελεγμένο").unwrap();
        assert_eq!(
            first.parent(),
            Some(root.join("MYLE Output/Subtitles").as_path())
        );
        assert_eq!(reviewed.parent(), first.parent());
        assert_eq!(std::fs::read_to_string(first).unwrap(), "Πρώτο");
        assert_eq!(second.file_name().unwrap(), "Episode [1].el.2.ass");
        assert_eq!(std::fs::read_to_string(second).unwrap(), "Δεύτερο");
    }

    #[tokio::test]
    #[ignore = "uses a local MKV and the installed FFmpeg tools"]
    async fn local_mkv_gpu_burn_clip() {
        let sample =
            std::env::var_os("MYLE_TEST_SUBTITLE_VIDEO").expect("path to the sample episode");
        let work = crate::test_dirs::temp_dir("burn-sample");
        let clip = work.join("Episode [1's] clip.mkv");
        let mut cut = hidden(ffmpeg().unwrap());
        cut.args(["-nostdin", "-v", "error", "-ss", "180", "-i"])
            .arg(sample)
            .args([
                "-t", "4", "-map", "0:V:0", "-map", "0:a?", "-map", "0:t?", "-c", "copy",
            ])
            .arg(&clip);
        capture(cut, 1024, "Preparing the local four-second test clip")
            .await
            .unwrap();
        let video = probe(clip.clone()).await.unwrap();
        assert!(!video.fonts.is_empty());
        let source = "[Script Info]\nScriptType: v4.00+\nPlayResX: 640\nPlayResY: 360\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,Open Sans Semibold,26,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,1,0,2,10,10,10,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:00.34,0:00:02.30,Default,,0,0,0,,Δοκιμή συγχρονισμού\n";
        let subtitle = save_subtitles(&clip, Format::Ass, false, source).unwrap();
        let (_sender, mut stop) = watch::channel(false);
        let encoder = std::sync::Mutex::new(String::new());
        let burned = burn(
            &video,
            &subtitle,
            Format::Ass,
            Encoding::Auto,
            &work,
            &mut stop,
            |label, _| {
                *encoder.lock().unwrap() = label.to_owned();
            },
        )
        .await
        .unwrap();
        let encoder = encoder.into_inner().unwrap();
        if let Ok(expected) = std::env::var("MYLE_TEST_SUBTITLE_ENCODER") {
            assert_eq!(encoder, expected);
        }
        println!("Burned a clip with {encoder}");
        assert_eq!(burned.parent(), Some(work.join("MYLE Output").as_path()));
        let output = probe(burned).await.unwrap();
        assert!(output.tracks.is_empty());
        assert!((output.duration - video.duration).abs() <= 0.1);
        video.verify().await.unwrap();
    }
}
