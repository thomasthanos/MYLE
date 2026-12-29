//! Reads the frames of any video with FFmpeg and writes them back with their
//! own times, its sound and its chapters.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::thread::JoinHandle;

use serde::Deserialize;

use myle_burned::Size;
use myle_burned::picture::{Colours, Frame};

use super::{media, worker};
use crate::apps::process::hidden;

/// A light cleaning: evens out what flickers from frame to frame in places that
/// stay the same, smooths steps and blocks in plain colours, and then makes
/// lines a little sharper.
const CLEANED: &str = "atadenoise=0a=0.02:0b=0.04:1a=0.02:1b=0.04:2a=0.02:2b=0.04:s=9,deband=1thr=0.012:2thr=0.012:3thr=0.012:range=14:blur=1,cas=strength=0.45:planes=1,";

/// The kinds of files that can be chosen, besides MKV.
pub(crate) const OTHER_KINDS: [&str; 7] = ["mp4", "m4v", "mov", "webm", "avi", "ts", "wmv"];

pub(super) struct Source {
    pub path: PathBuf,
    pub size: Size,
    /// When each frame is shown, in milliseconds.
    pub times: Vec<i64>,
    /// What the file says about that: some have frames one place early.
    pub stamps: Vec<i64>,
    /// Where the file's own clock begins, in milliseconds.
    start: f64,
    matrix: String,
    full_range: bool,
    primaries: Option<String>,
    transfer: Option<String>,
}

/// Some frames of a video, one after the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Part {
    pub from: usize,
    pub count: usize,
}

#[derive(Deserialize)]
struct Probe {
    streams: Vec<Stream>,
    format: Container,
}

#[derive(Deserialize)]
struct Container {
    start_time: Option<String>,
}

#[derive(Deserialize)]
struct Stream {
    width: usize,
    height: usize,
    color_space: Option<String>,
    color_range: Option<String>,
    color_primaries: Option<String>,
    color_transfer: Option<String>,
}

fn known(value: Option<String>) -> Option<String> {
    value.filter(|value| !matches!(value.as_str(), "unknown" | "reserved" | "") && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
}

impl Source {
    pub async fn open(path: PathBuf) -> Result<Self, String> {
        let kind = path.extension().and_then(|kind| kind.to_str()).unwrap_or_default().to_ascii_lowercase();
        if !path.is_absolute() || !path.is_file() || !(kind == "mkv" || OTHER_KINDS.contains(&kind.as_str())) {
            return Err("Choose a video on this PC.".into());
        }
        let ffprobe = media::ffmpeg_tool("ffprobe.exe").ok_or("ffprobe was not found. Install FFmpeg from Install & Update Apps.")?;
        let ask = |entries: &str, form: &str| {
            let mut command = hidden(&ffprobe);
            command.args(["-v", "error", "-protocol_whitelist", "file", "-select_streams", "V:0", "-show_entries", entries, "-of", form, "-i"]).arg(&path);
            command
        };
        let about = media::capture(ask("format=start_time:stream=width,height,color_space,color_range,color_primaries,color_transfer", "json"), 64 * 1024, "Inspecting this video").await?;
        let probe: Probe = serde_json::from_slice(&about).map_err(|error| error.to_string())?;
        let stream = probe.streams.into_iter().next().ok_or("This file has no video in it.")?;
        if stream.width < 64 || stream.height < 64 {
            return Err("This video is too small.".into());
        }
        let packets = media::capture(ask("packet=pts_time,flags", "csv=p=0"), 32 * 1024 * 1024, "Reading the video's timestamps").await?;
        let stamps = stamps(&String::from_utf8_lossy(&packets))?;
        let times = steadied(&stamps)?;
        let matrix = known(stream.color_space).filter(|matrix| ["bt709", "smpte170m", "bt470bg", "smpte240m", "fcc", "bt2020nc"].contains(&matrix.as_str()));
        Ok(Self {
            path,
            size: Size { width: stream.width, height: stream.height },
            times,
            stamps,
            start: probe.format.start_time.and_then(|time| time.parse::<f64>().ok()).filter(|time| time.is_finite()).unwrap_or(0.0) * 1000.0,
            matrix: matrix.unwrap_or_else(|| if stream.height > 576 { "bt709" } else { "smpte170m" }.into()),
            full_range: stream.color_range.as_deref() == Some("pc"),
            primaries: known(stream.color_primaries),
            transfer: known(stream.color_transfer),
        })
    }

    pub fn whole(&self) -> Part {
        Part { from: 0, count: self.times.len() }
    }

    /// How far into the video a frame is.
    pub fn seconds(&self, frame: usize) -> f64 {
        (self.times[frame.min(self.times.len() - 1)] - self.times[0]) as f64 / 1000.0
    }

    /// A made-up video with a steady rate.
    #[cfg(test)]
    pub fn steady(rate: i64, seconds: i64) -> Self {
        let times: Vec<i64> = (0..rate * seconds).map(|frame| frame * 1000 / rate).collect();
        Self { path: "steady.mp4".into(), size: Size { width: 1920, height: 1080 }, stamps: times.clone(), times, start: 0.0, matrix: "bt709".into(), full_range: false, primaries: None, transfer: None }
    }

    pub fn colours(&self) -> Colours {
        Colours::new(&self.matrix, self.full_range)
    }

    /// The part of `seconds` from a time on.
    pub fn part(&self, start: f64, seconds: f64) -> Part {
        let first = self.times[0];
        let index = |at: f64| self.times.partition_point(|&time| ((time - first) as f64) < at * 1000.0);
        let from = self.reachable(index(start).min(self.times.len() - 1));
        Part { from, count: index(start + seconds).saturating_sub(from).max(1) }
    }

    /// This frame, or the next one that FFmpeg can begin at: one whose stamp is later than all before it.
    pub fn reachable(&self, frame: usize) -> usize {
        (frame..self.stamps.len()).find(|&at| at == 0 || self.stamps[at] > self.stamps[at - 1]).unwrap_or(0)
    }

    /// Halfway between a frame and the one before it, on FFmpeg's clock for `-ss`.
    fn before(&self, frame: usize) -> f64 {
        let time = match frame.checked_sub(1) {
            Some(last) => (self.stamps[last] + self.stamps[frame]) as f64 / 2.0,
            None => self.start,
        };
        ((time - self.start) / 1000.0).max(0.0)
    }

    /// The frames of a part through FFmpeg's `filter`, `bytes` for each.
    pub fn frames(&self, part: Part, filter: &str, bytes: usize) -> Result<Frames, String> {
        let mut command = hidden(media::ffmpeg()?);
        command.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-protocol_whitelist", "file"]);
        if part.from > 0 {
            command.args(["-ss", &format!("{:.4}", self.before(part.from))]);
        }
        command
            .arg("-i")
            .arg(&self.path)
            .args(["-map", "0:V:0", "-an", "-sn", "-vf", filter, "-fps_mode", "passthrough", "-frames:v", &part.count.to_string(), "-f", "rawvideo", "pipe:1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            // It says a lot about timestamps that do not matter to raw frames.
            .stderr(Stdio::null());
        let mut child = worker::spawn_frames(command).map_err(|error| error.to_string())?;
        let out = child.stdout.take().ok_or("FFmpeg output is unavailable.")?;
        Ok(Frames { child, out, bytes })
    }

    /// Starts writing a part of the video with other pictures: its frames go to the sink. With
    /// `subtitles` it is a video by itself, with its sound; without, a piece that is joined later.
    pub fn write(&self, part: Part, clean: bool, subtitles: Option<&Path>, output: &Path) -> Result<Sink, String> {
        let times = &self.times[part.from..part.from + part.count];
        // A part by itself begins at 0.
        let times: Vec<i64> = times.iter().map(|time| time - times[0]).collect();
        let tags = [("color_primaries", &self.primaries), ("color_trc", &self.transfer)]
            .into_iter()
            .filter_map(|(name, value)| Some(format!(":{name}={}", value.as_ref()?)))
            .collect::<String>();
        let range = if self.full_range { "pc" } else { "tv" };
        let graph = format!("[0:v]settb=1/1000,setpts='{}',{}setparams=range={range}:colorspace={}{tags}[out]", clock(&times), if clean { CLEANED } else { "" }, self.matrix);
        let script = output.with_extension("ffgraph");
        std::fs::write(&script, graph).map_err(|error| error.to_string())?;
        let mut command = hidden(media::ffmpeg()?);
        command.args(["-hide_banner", "-loglevel", "error"]);
        command.args(["-f", "rawvideo", "-pix_fmt", "yuv420p", "-video_size", &format!("{}x{}", self.size.width, self.size.height), "-framerate", "25", "-i", "pipe:0"]);
        if let Some(subtitles) = subtitles {
            let seconds = (times[times.len() - 1] + 40) as f64 / 1000.0;
            command.args(["-ss", &format!("{:.4}", self.before(part.from)), "-t", &format!("{seconds:.3}")]);
            command.arg("-i").arg(&self.path).arg("-i").arg(subtitles);
        }
        command.arg("-/filter_complex").arg(script).args(["-map", "[out]"]);
        if subtitles.is_some() {
            self.rest(&mut command, 1, Some(2));
            // Copied sound begins where the file can be entered, up to seconds before the first frame.
            command.args(["-c:a", "aac", "-b:a", "192k"]);
        }
        command
            .args(["-c:v", "libx264", "-crf", "15", "-preset", "fast", "-pix_fmt", "yuv420p", "-fps_mode", "passthrough", "-enc_time_base", "1/1000", "-n"])
            .arg(output)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let mut child = worker::spawn_frames(command).map_err(|error| error.to_string())?;
        let into = child.stdin.take().ok_or("FFmpeg input is unavailable.")?;
        let mut said = child.stderr.take().ok_or("FFmpeg diagnostics are unavailable.")?;
        let said = std::thread::spawn(move || {
            let mut text = Vec::new();
            let mut chunk = [0; 4096];
            while let Ok(read @ 1..) = said.read(&mut chunk) {
                text.extend_from_slice(&chunk[..read]);
                let extra = text.len().saturating_sub(8192);
                text.drain(..extra);
            }
            String::from_utf8_lossy(&text).trim().chars().take(400).collect()
        });
        Ok(Sink { child, into: Some(into), said: Some(said) })
    }

    /// The pieces of a new picture as one video, with everything the old one has besides.
    pub fn joined(&self, pieces: &Path, subtitles: Option<&Path>, output: &Path) -> Result<tokio::process::Command, String> {
        let mut command = hidden(media::ffmpeg()?);
        command.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-nostats", "-progress", "pipe:1", "-copyts"]);
        command.args(["-itsoffset", &format!("{:.3}", self.times[0] as f64 / 1000.0), "-f", "concat", "-i"]).arg(pieces).arg("-i").arg(&self.path);
        if let Some(subtitles) = subtitles {
            command.arg("-i").arg(subtitles);
        }
        command.args(["-map", "0:v:0"]);
        self.rest(&mut command, 1, subtitles.map(|_| 2));
        command.args(["-c:v", "copy", "-n"]).arg(output);
        Ok(command)
    }

    /// Everything but the picture: sound, the new subtitles first, chapters, and what an MKV had besides.
    /// A video that was cut can hold sound from before its beginning, marked for players to skip: it
    /// has to come along, or they skip as much of what follows.
    fn rest(&self, command: &mut tokio::process::Command, original: u32, subtitles: Option<u32>) {
        command.args(["-map", &format!("{original}:a?")]);
        if let Some(subtitles) = subtitles {
            command.args(["-map", &format!("{subtitles}:s:0")]);
        }
        if self.path.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("mkv")) {
            command.args(["-map", &format!("{original}:s?"), "-map", &format!("{original}:t?")]);
        }
        command.args([
            "-map_metadata",
            &original.to_string(),
            "-map_chapters",
            &original.to_string(),
            "-c",
            "copy",
            "-avoid_negative_ts",
            "disabled",
        ]);
        if subtitles.is_some() {
            command.args(["-metadata:s:s:0", "language=eng", "-metadata:s:s:0", &format!("title={}", media::READ_TITLE), "-disposition:s:0", "default"]);
        }
    }
}

/// The times of the frames as an expression of FFmpeg's `N`. Most videos have one
/// rate, which rounding to milliseconds hides.
fn clock(times: &[i64]) -> String {
    let first = times[0];
    let step = (times[times.len() - 1] - first) as f64 / (times.len() - 1).max(1) as f64;
    let steady = times.iter().enumerate().all(|(frame, &time)| ((first as f64 + frame as f64 * step).round() as i64).abs_diff(time) <= 1);
    if steady { format!("round({first}+N*{step:.9})") } else { super::super::enhance::timestamp_expression(times, 0) }
}

/// Every packet that is shown, as `time,flags` on a line of its own.
fn stamps(packets: &str) -> Result<Vec<i64>, String> {
    let mut stamps = Vec::new();
    for line in packets.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let (time, flags) = line.split_once(',').unwrap_or((line, ""));
        // Kept in the file for the frames after it, and never shown.
        if flags.contains('D') {
            continue;
        }
        let time = time.parse::<f64>().ok().filter(|time| time.is_finite()).ok_or("This video has frames without a time. Convert it to MKV first.")?;
        stamps.push((time * 1000.0).round() as i64);
    }
    stamps.sort_unstable();
    if stamps.is_empty() { Err("This video has no readable frames.".into()) } else { Ok(stamps) }
}

/// The times without the slips some files have: frames at the time of the one
/// before them. A video that has a steady rate otherwise gets it back; in another
/// one they share the time until the next frame.
fn steadied(stamps: &[i64]) -> Result<Vec<i64>, String> {
    if stamps.windows(2).all(|pair| pair[0] < pair[1]) {
        return Ok(stamps.to_vec());
    }
    let first = stamps[0] as f64;
    let step = (stamps[stamps.len() - 1] as f64 - first) / (stamps.len() - 1) as f64;
    let steady: Vec<i64> = (0..stamps.len()).map(|frame| (first + frame as f64 * step).round() as i64).collect();
    let slipped = steady.iter().zip(stamps).all(|(steady, stamp)| (steady - stamp).abs() as f64 <= 2.5 * step);
    if step >= 4.0 && slipped {
        return Ok(steady);
    }
    let mut spread = stamps.to_vec();
    let mut at = 0;
    while at < stamps.len() {
        let alike = stamps[at..].iter().take_while(|time| **time == stamps[at]).count();
        let next = stamps.get(at + alike).copied().unwrap_or(stamps[at] + (step.round() as i64).max(1) * alike as i64);
        for i in 0..alike {
            spread[at + i] = stamps[at] + (next - stamps[at]) * i as i64 / alike as i64;
        }
        at += alike;
    }
    if spread.windows(2).all(|pair| pair[0] < pair[1]) { Ok(spread) } else { Err("This video has too many frames at the same time to be read.".into()) }
}

pub(super) struct Frames {
    child: Child,
    out: ChildStdout,
    bytes: usize,
}

impl Frames {
    /// The next frame in `into`; false once there are no more.
    pub fn next(&mut self, into: &mut Vec<u8>) -> bool {
        into.resize(self.bytes, 0);
        self.out.read_exact(into).is_ok()
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub(super) struct Sink {
    child: Child,
    into: Option<ChildStdin>,
    said: Option<JoinHandle<String>>,
}

impl Sink {
    pub fn put(&mut self, frame: &Frame) -> Result<(), String> {
        match self.into.as_mut().map(|into| into.write_all(&frame.data)) {
            Some(Ok(())) => Ok(()),
            _ => Err(format!("The video could not be saved. {}", self.reason())),
        }
    }

    /// Ends the file. It is complete only after this.
    pub fn finish(mut self) -> Result<(), String> {
        drop(self.into.take());
        let ended = self.child.wait().map_err(|error| error.to_string())?;
        if ended.success() { Ok(()) } else { Err(format!("The video could not be saved. {}", self.reason())) }
    }

    fn reason(&mut self) -> String {
        drop(self.into.take());
        let _ = self.child.kill();
        self.said.take().and_then(|said| said.join().ok()).unwrap_or_default()
    }
}

impl Drop for Sink {
    fn drop(&mut self) {
        drop(self.into.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_that_are_never_shown_do_not_count() {
        assert_eq!(stamps("0.000000,K__\n0.083000,___\n0.042000,___\n0.125000,_D_\n").unwrap(), [0, 42, 83]);
        assert!(stamps("N/A,K__\n").is_err() && stamps("").is_err());
    }

    #[test]
    fn frames_that_slipped_go_back_to_their_place() {
        assert_eq!(steadied(&[0, 0, 83, 125, 125, 208]).unwrap(), [0, 42, 83, 125, 166, 208]);
        assert_eq!(steadied(&[0, 40, 400, 440]).unwrap(), [0, 40, 400, 440], "a rate that changes stays");
        assert_eq!(steadied(&[0, 0, 0, 0, 0, 0, 0, 0, 400, 402]).unwrap(), [0, 50, 100, 150, 200, 250, 300, 350, 400, 402]);
        assert!(steadied(&[0, 0, 0, 0, 0, 2, 900]).is_err());
    }

    #[test]
    fn a_steady_video_needs_no_list_of_times() {
        let steady: Vec<i64> = (0..100_000).map(|frame| 80 + (frame as f64 * 1000.0 / 23.976).round() as i64).collect();
        assert!(clock(&steady).starts_with("round(80+N*41.70"), "{}", clock(&steady));
        assert_eq!(clock(&[0, 40, 80, 400]), "if(lt(N,2),0+(N-0)*40,80+(N-2)*320)");
        assert_eq!(clock(&[7]), "round(7+N*0.000000000)");
    }

    #[test]
    fn a_part_begins_between_two_frames() {
        let source = Source {
            path: "x.mp4".into(),
            size: Size { width: 640, height: 360 },
            times: (0..240).map(|frame| 500 + frame * 1000 / 24).collect(),
            stamps: (0..240).map(|frame| 500 + if frame == 100 { 99 } else { frame } * 1000 / 24).collect(),
            start: 500.0,
            matrix: "bt709".into(),
            full_range: false,
            primaries: None,
            transfer: None,
        };
        let part = source.part(2.0, 3.0);
        assert_eq!(part, Part { from: 48, count: 72 });
        assert!((source.before(48) - 1.979).abs() < 0.001 && source.before(0) == 0.0);
        assert_eq!(source.part(9.9, 15.0), Part { from: 238, count: 2 });
        assert_eq!((source.reachable(99), source.reachable(100)), (99, 101), "FFmpeg would begin a frame late at 100");
    }
}
