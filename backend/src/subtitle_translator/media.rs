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

use super::{Encoding, audio::Spoken, SourceLanguage, document::Format, style::Look, worker};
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
    /// A file beside the video, and not a part of it.
    pub file: Option<PathBuf>,
}

/// Files beside a video are counted from here on: no video has so many streams.
const FILES_FROM: u32 = 1000;

/// What a track is called that was read from a picture.
pub(super) const READ_TITLE: &str = "English, read from the picture";

impl Track {
    pub fn was_read(&self) -> bool {
        self.title == READ_TITLE
    }

    /// Whether it has a look that its makers gave it.
    pub fn has_own_look(&self) -> bool {
        self.format == Some(Format::Ass) && !self.was_read()
    }

    pub fn source_language(&self) -> Option<SourceLanguage> {
        let tag = self.language.trim().to_ascii_lowercase();
        match tag.split(['-', '_']).next()? {
            "en" | "eng" => Some(SourceLanguage::English),
            "ru" | "rus" => Some(SourceLanguage::Russian),
            "ja" | "jpn" | "jp" => Some(SourceLanguage::Japanese),
            "" | "und" => {
                let title = self.title.to_lowercase();
                if title.contains("english") {
                    Some(SourceLanguage::English)
                } else if title.contains("japanese") || title.contains("日本") {
                    Some(SourceLanguage::Japanese)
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
    /// The sound to listen to, as its number in the file: Japanese if there is any.
    pub sound: Option<(u32, Spoken)>,
    fonts: Vec<(u32, &'static str)>,
    /// Everything that is attached, fonts or not.
    fonts_count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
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

pub(super) async fn fingerprint(path: &Path) -> Result<String, String> {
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

/// The subtitle files that belong to a video: beside it, or among those MYLE made for it.
pub(super) fn beside(video: &Path) -> Vec<Track> {
    let Some((folder, stem)) = video.parent().zip(video.file_stem().and_then(|stem| stem.to_str())) else { return Vec::new() };
    let stem = stem.to_lowercase();
    let folders = std::iter::once(folder.to_owned()).chain(output_locations(folder).map(|folder| folder.join("Subtitles")));
    let mut files: Vec<PathBuf> = folders
        .filter_map(|folder| std::fs::read_dir(folder).ok())
        .flat_map(|entries| entries.flatten().map(|entry| entry.path()))
        .filter(|path| {
            let name = path.file_stem().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
            path.is_file() && name.strip_prefix(&stem).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        })
        .collect();
    files.sort();
    files.dedup();
    files.into_iter().filter_map(|path| side_file(&stem, path)).enumerate().map(|(at, track)| Track { index: FILES_FROM + at as u32, ..track }).collect()
}

/// A subtitle file as a track, unless it is Greek already or of no use.
fn side_file(stem: &str, path: PathBuf) -> Option<Track> {
    let format = match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "srt" => Format::Srt,
        "ass" | "ssa" => Format::Ass,
        _ => return None,
    };
    let name = path.file_stem()?.to_str()?.to_lowercase();
    let said: Vec<&str> = name.get(stem.len()..)?.split('.').filter(|part| !part.is_empty()).collect();
    if said.iter().any(|part| matches!(*part, "el" | "ell" | "gre" | "gr" | "greek")) {
        return None;
    }
    let language = said
        .iter()
        .find_map(|part| match *part {
            "en" | "eng" | "english" => Some("eng"),
            "ru" | "rus" | "russian" => Some("rus"),
            "ja" | "jpn" | "jp" | "japanese" => Some("jpn"),
            _ => None,
        })
        .map_or_else(|| language_of(&read_text(&path).ok()?), Some)?;
    Some(Track {
        index: FILES_FROM,
        title: if said == ["read"] { READ_TITLE.into() } else { path.file_name()?.to_string_lossy().into_owned() },
        language: language.into(),
        codec: "file".into(),
        format: Some(format),
        forced: said.contains(&"forced"),
        default: false,
        file: Some(path),
    })
}

/// The language a text is written in, by its letters. None for Greek: there is nothing to do.
fn language_of(text: &str) -> Option<&'static str> {
    let count = |of: fn(&char) -> bool| text.chars().take(200_000).filter(of).count();
    let greek = count(|c| matches!(c, '\u{370}'..='\u{3ff}' | '\u{1f00}'..='\u{1fff}'));
    let kana = count(|c| matches!(c, '\u{3040}'..='\u{30ff}'));
    let cyrillic = count(|c| matches!(c, '\u{400}'..='\u{4ff}'));
    let latin = count(char::is_ascii_alphabetic);
    [("", greek), ("jpn", kana * 3), ("rus", cyrillic), ("eng", latin)].into_iter().max_by_key(|(_, count)| *count).filter(|(language, count)| *count > 20 && !language.is_empty()).map(|(language, _)| language)
}

/// Reads a text file as whoever wrote it meant it: UTF-8, UTF-16, or the old Western and Cyrillic pages.
pub(super) fn read_text(path: &Path) -> Result<String, String> {
    const LIMIT: u64 = 8 * 1024 * 1024;
    if std::fs::metadata(path).map_err(error)?.len() > LIMIT {
        return Err("This subtitle file is too large.".into());
    }
    let bytes = std::fs::read(path).map_err(error)?;
    let wide = |of: fn([u8; 2]) -> u16| String::from_utf16_lossy(&bytes[2..].as_chunks::<2>().0.iter().map(|pair| of(*pair)).collect::<Vec<u16>>());
    Ok(match bytes.as_slice() {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8(bytes).unwrap_or_else(|wrong| {
            let bytes = wrong.into_bytes();
            let letters = bytes.iter().filter(|byte| byte.is_ascii_alphabetic()).count();
            let cyrillic = bytes.iter().filter(|byte| **byte >= 0xc0).count() > letters;
            bytes
                .into_iter()
                .map(|byte| match byte {
                    0xc0.. if cyrillic => char::from_u32(0x410 + u32::from(byte) - 0xc0).unwrap_or('?'),
                    0xa8 if cyrillic => 'Ё',
                    0xb8 if cyrillic => 'ё',
                    0x91 | 0x92 => '’',
                    0x93 | 0x94 => '"',
                    0x85 => '…',
                    0x96 | 0x97 => '–',
                    _ => char::from(byte),
                })
                .collect()
        }),
    })
}

/// The language a video is spoken in, without the rest of what `probe` reads.
pub(super) async fn spoken(path: &Path) -> Result<Spoken, String> {
    Ok(inspect(path).await?.spoken())
}

async fn inspect(path: &Path) -> Result<Probe, String> {
    let ffprobe = ffmpeg_tool("ffprobe.exe")
        .ok_or("ffprobe was not found. Install FFmpeg from Install & Update Apps.")?;
    let path = super::local_video(path.to_owned())?;
    let mut command = hidden(ffprobe);
    command.args(["-v", "error"]).args(container(&path));
    command
        .args([
            "-protocol_whitelist",
            "file",
            "-show_entries",
            PROBE_FIELDS,
            "-of",
            "json",
            "-i",
        ])
        .arg(path);
    let bytes = capture(command, 1024 * 1024, "Inspecting this video").await?;
    serde_json::from_slice(&bytes).map_err(error)
}

/// An MKV is only ever read as one; for the other kinds FFmpeg looks what they are.
fn container(path: &Path) -> &'static [&'static str] {
    if path.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("mkv")) { &["-f", "matroska"] } else { &[] }
}

pub(super) async fn probe(path: PathBuf) -> Result<Video, String> {
    ffmpeg()?;
    let probe = inspect(&path).await?;
    let fingerprint = fingerprint(&path).await?;
    let spoken = probe.spoken();
    let sounds = probe.streams.iter().filter(|stream| stream.codec_type == "audio");
    let sound = sounds.map(|stream| (stream.index, Spoken::of(std::iter::once((stream.tags.language.as_str(), stream.tags.title.as_str()))))).min_by_key(|(index, spoken)| (*spoken != Spoken::Japanese, *index));
    let stream = probe
        .streams
        .iter()
        .find(|stream| stream.codec_type == "video" && stream.disposition.attached_pic == 0)
        .ok_or("This file has no video in it.")?;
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
    let fonts_count = probe.streams.iter().filter(|stream| stream.codec_type == "attachment").count();
    for stream in probe.streams {
        if stream.codec_type == "subtitle" {
            let format = match stream.codec_name.as_str() {
                "ass" | "ssa" => Some(Format::Ass),
                // Those of an MP4 and of the web are made into SubRip on the way out.
                "subrip" | "mov_text" | "webvtt" => Some(Format::Srt),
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
                file: None,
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
    tracks.extend(beside(&path));
    Ok(Video {
        path,
        fingerprint,
        duration,
        size,
        tracks,
        spoken,
        sound,
        fonts,
        fonts_count,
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
            return Err("This video has changed since it was opened. Choose it again.".into());
        }
        Ok(())
    }
}

/// The text of a track, as its format has it.
pub(super) async fn extract(video: &Video, track: &Track, work: &Path) -> Result<String, String> {
    let format = track.format.ok_or("This track has no text in it.")?;
    video.verify().await?;
    let mut command = hidden(ffmpeg()?);
    command.args(["-nostdin", "-v", "error", "-protocol_whitelist", "file,pipe"]);
    let _written;
    if let Some(file) = &track.file {
        let text = read_text(file)?;
        if format == Format::Ass {
            return Ok(text);
        }
        // Files from anywhere are not always as strict as FFmpeg writes them.
        let scratch = Scratch::directory(work).map_err(error)?;
        let plain = scratch.path.join("beside.srt");
        std::fs::write(&plain, text).map_err(error)?;
        command.args(["-f", "srt", "-i"]).arg(plain);
        _written = scratch;
    } else {
        command.args(container(&video.path)).args(["-copyts", "-start_at_zero", "-i"]).arg(&video.path);
        command.args(["-map", &format!("0:{}", track.index)]);
    }
    let native = track.file.is_none() && !matches!(track.codec.as_str(), "mov_text" | "webvtt");
    command.args(["-c:s", if native { "copy" } else { "srt" }, "-f", format.extension(), "pipe:1"]);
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
        &source_name(video),
        if reviewed { ".el.reviewed" } else { ".el" },
        format.extension(),
    )
}

/// A video as it was called before MYLE worked on its picture: subtitles are the same for both.
fn source_name(video: &Path) -> PathBuf {
    let stem = video.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    video.with_file_name(format!("{}.mkv", super::episodes::source_stem(&stem)))
}

/// Saves what was read from a picture, where it is found as a track of the video.
pub(super) fn save_read(video: &Path, text: &str) -> Result<PathBuf, String> {
    let folder = subtitles_folder(video_folder(video)?);
    std::fs::create_dir_all(&folder).map_err(error)?;
    let path = folder.join(format!("{}.read.ass", video.file_stem().unwrap_or_default().to_string_lossy()));
    crate::game_saves::atomic::write(&path, text.as_bytes())?;
    Ok(path)
}

pub(super) fn styled_path(video: &Path) -> Result<PathBuf, String> {
    let name = source_name(video);
    Ok(subtitles_folder(video_folder(video)?).join(format!("{}.el.styled.ass", name.file_stem().unwrap_or_default().to_string_lossy())))
}

/// Saves the lines with their look, in place of what was there: it can be made again from the plain file.
pub(super) fn save_styled(video: &Path, text: &str) -> Result<PathBuf, String> {
    let path = styled_path(video)?;
    std::fs::create_dir_all(video_folder(&path)?).map_err(error)?;
    // Its time tells whether a video was made of it as it is.
    if std::fs::read(&path).map_or(true, |there| there != text.as_bytes()) {
        crate::game_saves::atomic::write(&path, text.as_bytes())?;
    }
    Ok(path)
}

/// The newest video that was made of `video` with the lines as they are in `styled`.
pub(super) fn made_with(video: &Path, suffix: &str, styled: &Path) -> Option<PathBuf> {
    let since = styled.metadata().ok()?.modified().ok()?;
    let start = format!("{}{suffix}.", video.file_stem()?.to_str()?);
    let numbered = |name: &str| name.strip_prefix(&start).and_then(|rest| rest.strip_suffix("mkv")).is_some_and(|number| number.is_empty() || number.strip_suffix('.').is_some_and(|number| number.bytes().all(|c| c.is_ascii_digit())));
    std::fs::read_dir(output_folder(video.parent()?))
        .ok()?
        .flatten()
        .filter(|entry| entry.file_name().to_str().is_some_and(numbered))
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .filter(|(made, _)| *made >= since)
        .max()
        .map(|(_, path)| path)
}

/// How well a burned video is kept.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Quality {
    /// Smaller files.
    Small,
    #[default]
    Good,
    /// As good as cannot be told from the original, and large.
    Best,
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
    /// What does not depend on the quality.
    args: &'static [&'static str],
    /// Whose value says how much may be lost, for each quality: small, good, best.
    loss: &'static [(&'static str, [&'static str; 3])],
}

impl Encoder {
    fn arguments(&self, quality: Quality) -> impl Iterator<Item = &'static str> {
        let loss = self.loss.iter().flat_map(move |(name, values)| [*name, values[quality as usize]]);
        self.args.iter().copied().chain(loss)
    }
}

const CPU: Encoder = Encoder { name: "libx264", args: &["-preset", "medium"], loss: &[("-crf", ["23", "18", "14"])] };
const GPU: [Encoder; 3] = [
    // Flat colours of drawings show steps first, so they get more of the bits.
    Encoder { name: "h264_nvenc", args: &["-preset", "p5", "-tune", "hq", "-rc", "vbr", "-b:v", "0", "-spatial-aq", "1", "-aq-strength", "8"], loss: &[("-cq", ["27", "21", "16"])] },
    Encoder { name: "h264_qsv", args: &["-preset", "medium", "-pix_fmt", "nv12"], loss: &[("-global_quality", ["28", "23", "18"])] },
    Encoder { name: "h264_amf", args: &["-quality", "balanced", "-rc", "cqp"], loss: &[("-qp_i", ["26", "21", "16"]), ("-qp_p", ["28", "23", "18"]), ("-qp_b", ["30", "25", "20"])] },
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
            .args(candidate.arguments(Quality::Good))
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
    quality: Quality,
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
        ])
        .args(container(&input.video.path))
        .args(["-copyts", "-start_at_zero", "-i"])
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
        .args(encoder.arguments(quality))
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
                progress(encoder.name, (us.max(0) as f64) / 1_000_000.0);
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
            return Err(("Stopped. The video was not made.".into(), false));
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
        format!("The video could not be made. {}", reason.trim().chars().take(300).collect::<String>()),
        encoder_failure,
    ))
}

pub(super) async fn burn(
    video: &Video,
    styled: &Path,
    mode: Encoding,
    quality: Quality,
    work: &Path,
    stop: &mut watch::Receiver<bool>,
    progress: impl Fn(&str, f64),
) -> Result<PathBuf, String> {
    video.verify().await?;
    let exe = ffmpeg()?;
    can_draw(&exe).await?;
    let scratch = Scratch::directory(work).map_err(error)?;
    std::fs::copy(styled, scratch.path.join("subtitle.ass")).map_err(error)?;
    stage_fonts(&exe, video, &scratch.path).await?;
    let fonts = if video.fonts.is_empty() { "" } else { ":fontsdir=fonts" };
    let filter = format!("subtitles=filename=subtitle.ass{fonts}:charenc=UTF-8");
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
        _ = stop.wait_for(|cancel| *cancel) => return Err("Stopped. The video was not made.".into()),
        choice = encoder(&exe, mode) => choice,
    };
    progress(choice.name, 0.0);
    match encode(&input, choice, quality, &progress, stop).await {
        Err((_, true)) if choice.name != CPU.name => {
            progress(CPU.name, 0.0);
            encode(&input, CPU, quality, &progress, stop)
                .await
                .map_err(|(message, _)| message)?;
        }
        result => result.map_err(|(message, _)| message)?,
    }
    if *stop.borrow() {
        return Err("Stopped. The video was not made.".into());
    }
    publish(&stage.path, &folder, &video.path, ".el.burned", "mkv")
}

/// Whether this FFmpeg can draw subtitles into a picture.
async fn can_draw(exe: &Path) -> Result<(), String> {
    let mut filters = hidden(exe);
    filters.args(["-hide_banner", "-filters"]);
    let filters = capture(filters, 128 * 1024, "Checking FFmpeg subtitle support").await?;
    let draws = String::from_utf8_lossy(&filters).lines().any(|line| line.split_whitespace().nth(1) == Some("subtitles"));
    if draws { Ok(()) } else { Err("This FFmpeg cannot draw subtitles. Install the full build from Install & Update Apps.".into()) }
}

/// The same video with the Greek subtitles as a track of its own, which players
/// show at once and can turn off. Nothing is encoded anew.
pub(super) async fn carry(video: &Video, styled: &Path, look: &Look, stop: &mut watch::Receiver<bool>, progress: impl Fn(f64)) -> Result<PathBuf, String> {
    video.verify().await?;
    let folder = output_folder(video_folder(&video.path)?);
    std::fs::create_dir_all(&folder).map_err(error)?;
    let scratch = Scratch::directory(&folder).map_err(error)?;
    let made = scratch.path.join("made.mkv");
    let mkv = !container(&video.path).is_empty();
    let mut command = hidden(ffmpeg()?);
    command.current_dir(&scratch.path).args(["-y", "-nostdin", "-v", "error", "-nostats", "-progress", "pipe:1", "-protocol_whitelist", "file,pipe"]);
    command.args(container(&video.path)).args(["-copyts", "-i"]).arg(&video.path).args(["-f", "ass", "-i"]).arg(styled);
    command.args(["-map", "0:V:0", "-map", "0:a?", "-map", "1:s:0"]);
    let old: Vec<&Track> = video.tracks.iter().filter(|track| track.file.is_none()).collect();
    if mkv {
        command.args(["-map", "0:s?", "-map", "0:t?"]);
    } else {
        // An MKV has no place for the subtitles of an MP4 as they are.
        for track in old.iter().filter(|track| track.format.is_some()) {
            command.args(["-map", &format!("0:{}", track.index)]);
        }
    }
    command.args(["-map_metadata", "0", "-map_chapters", "0", "-c", "copy", "-c:s:0", "ass"]);
    if !mkv {
        for at in 1..=old.iter().filter(|track| track.format.is_some()).count() {
            command.args([format!("-c:s:{at}"), "srt".into()]);
        }
    }
    command.args(["-metadata:s:s:0", "language=ell", "-metadata:s:s:0", "title=Ελληνικά", "-disposition:s", "0", "-disposition:s:0", "default"]);
    let written = std::fs::read_to_string(styled).map_err(error)?;
    if written.contains("[Fonts]") {
        // Players look for fonts in the container before they look in a track.
        let (name, data) = look.font();
        std::fs::write(scratch.path.join(name), data).map_err(error)?;
        let kept = if mkv { video.fonts_count } else { 0 };
        command.args(["-attach", name, &format!("-metadata:s:t:{kept}"), "mimetype=application/x-truetype-font", &format!("-metadata:s:t:{kept}"), &format!("filename={name}")]);
    }
    // An MP4 can begin before 0 with frames that are not to be shown. An MKV cannot: all of it moves together.
    command.args(["-avoid_negative_ts", "make_non_negative", "-f", "matroska"]).arg(&made);
    run_told(command, stop, progress).await?;
    publish(&made, &folder, &video.path, ".greek", "mkv")
}

/// Runs FFmpeg to its end, and tells how far in the video it is.
pub(super) async fn run_told(mut command: Command, stop: &mut watch::Receiver<bool>, progress: impl Fn(f64)) -> Result<(), String> {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = worker::spawn_export(&mut command).map_err(error)?;
    let mut lines = BufReader::new(child.stdout.take().expect("piped progress")).lines();
    let stderr = child.stderr.take().expect("piped diagnostics");
    let watch = async {
        while let Some(line) = lines.next_line().await? {
            if let Some(us) = line.strip_prefix("out_time_us=").and_then(|value| value.parse::<i64>().ok()) {
                progress(us.max(0) as f64 / 1_000_000.0);
            }
        }
        Ok(())
    };
    let result = tokio::select! {
        biased;
        _ = stop.wait_for(|cancel| *cancel) => None,
        result = async { tokio::try_join!(watch, limited(stderr, 64 * 1024), child.wait()) } => Some(result),
    };
    match result {
        Some(Ok(((), _, status))) if status.success() => Ok(()),
        Some(Ok(((), said, _))) => Err(format!("FFmpeg could not finish. {}", String::from_utf8_lossy(&said).trim().chars().take(300).collect::<String>())),
        Some(Err(failure)) => {
            let _ = child.kill().await;
            Err(error(failure))
        }
        None => {
            let _ = child.kill().await;
            Err("Stopped. Nothing was changed.".into())
        }
    }
}

/// A picture of a video, so many pixels wide, for the page: as a data address, and with a line on it if one is given.
pub(super) async fn still(path: &Path, duration: f64, size: Option<ImageSize>, line: Option<(&Look, &str)>, wide: u32, work: &Path) -> Result<String, String> {
    use base64::Engine as _;
    let size = size.unwrap_or(ImageSize { width: 1920, height: 1080 });
    let scratch = Scratch::directory(work).map_err(error)?;
    let mut filter = String::new();
    if let Some((look, line)) = line {
        std::fs::write(scratch.path.join("line.ass"), super::style::sample(look, line, size)).map_err(error)?;
        filter.push_str("setpts=0,subtitles=filename=line.ass,");
    }
    filter.push_str(&format!("scale={wide}:-2:flags=lanczos"));
    let mut command = hidden(ffmpeg()?);
    // A third into it something is to be seen. The line stands from 0 on, where the picture is moved to.
    command.current_dir(&scratch.path).args(["-nostdin", "-v", "error", "-protocol_whitelist", "file,pipe", "-ss", &format!("{:.2}", (duration * 0.34).max(0.0))]);
    command.args(container(path)).arg("-i").arg(path);
    command.args(["-map", "0:V:0", "-frames:v", "1", "-vf", &filter, "-c:v", "mjpeg", "-q:v", "3", "-pix_fmt", "yuvj420p", "-f", "image2pipe", "pipe:1"]);
    let bytes = capture(command, 4 * 1024 * 1024, "Taking a picture of the video").await?;
    if bytes.is_empty() {
        return Err("No picture could be taken of this video.".into());
    }
    Ok(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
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
            file: None,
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
            Encoding::Auto,
            Quality::Good,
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
