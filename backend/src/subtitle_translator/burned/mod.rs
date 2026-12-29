//! Videos whose subtitles are part of the picture: reads them into a track the
//! translator can use, and paints over them if the user wants them gone.

pub(super) mod models;
mod net;
pub(super) mod pieces;
mod read;
pub(super) mod video;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::sync_channel;

use serde::{Deserialize, Serialize};
use tauri::State;
use tokio::sync::watch;

use super::{Progress, SubtitleTranslator, View, media, root, worker};
use myle_burned::lines::cover;
use myle_burned::picture::{Frame, Request};
use myle_burned::script::{self, Read};
use myle_burned::{Batch, Cleaner, Cover, Finder, Found, Gatherer, LOOKED_HIGH, LOOKED_PART, Size, looked};
use net::Net;
use read::Reader;
use video::{Part, Source};

const PREVIEW_SECONDS: f64 = 15.0;
/// A preview of a place without subtitles goes on to the next one, this far at most, and begins a little before it.
const SEARCH_SECONDS: f64 = 600.0;
const SEARCH_AT_ONCE: f64 = 60.0;
const LEAD_SECONDS: f64 = 2.0;
/// How long parts that are read at the same time overlap: longer than most subtitles stay.
const OVERLAP_SECONDS: f64 = 12.0;
/// Frames before and after a subtitle in which it may still be fading.
const FADE: u32 = 8;
const CANCELLED: &str = "Stopped. What is done is kept, and it goes on from there.";

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Options {
    /// Read English subtitles in the picture into a track. Without, there are none to read.
    #[serde(default = "yes")]
    read: bool,
    /// Take them out of the picture as well.
    remove: bool,
    /// Clean the picture a little.
    clean: bool,
    /// Only so many seconds from here on, to see how it turns out.
    preview_start: Option<f64>,
}

fn yes() -> bool {
    true
}

impl Options {
    /// For a whole video.
    pub(super) fn of(remove: bool, clean: bool) -> Self {
        Self { read: true, remove, clean, preview_start: None }
    }

    /// Only to clean the picture of a video that has its words elsewhere.
    pub(super) fn cleaning() -> Self {
        Self { read: false, remove: false, clean: true, preview_start: None }
    }

    /// Whether the picture changes, and not only what is beside it.
    fn new_picture(self) -> bool {
        self.remove || self.clean
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Plan {
    duration: f64,
    /// Bytes to download before the first run: to read, and also to remove.
    read_download: u64,
    remove_download: u64,
}

fn chosen(state: &SubtitleTranslator) -> Result<PathBuf, String> {
    let session = state.lock();
    session.video.as_ref().map(|video| video.path.clone()).ok_or_else(|| "Choose a video first.".into())
}

#[tauri::command]
pub(crate) async fn subtitle_translator_burned_plan(state: State<'_, SubtitleTranslator>) -> Result<Plan, String> {
    let source = Source::open(chosen(&state)?).await?;
    let root = root()?;
    Ok(Plan {
        duration: (source.times[source.times.len() - 1] - source.times[0]) as f64 / 1000.0,
        read_download: models::READER.missing(&root),
        remove_download: models::PAINTER.missing(&root),
    })
}

#[tauri::command(async)]
pub(crate) fn subtitle_translator_burned(state: State<'_, SubtitleTranslator>, options: Options) -> Result<View, String> {
    if options.preview_start.is_some_and(|start| !start.is_finite() || start < 0.0) {
        return Err("Choose a start within the video.".into());
    }
    let root = root()?;
    let path = chosen(&state)?;
    let stop = state.lock().begin("Looking at the video…")?;
    let job = state.inner().clone();
    tauri::async_runtime::spawn(async move {
        let progress = |label: &str, done: f64| {
            job.progress(Progress { done: done.clamp(0.0, 1.0), total: Some(1.0), ..Progress::new(label) }, None);
        };
        let error = match run(path, options, &root, stop, &progress).await {
            Ok(done) => {
                let opened = if options.preview_start.is_some() { None } else { Some(media::probe(done.path.clone()).await) };
                let mut session = job.lock();
                match opened {
                    None => {
                        session.enhancements.set_preview(done.path);
                        session.notice = Some(format!("Preview ready, from {} on, with {}.", clock(done.start), counted(done.count)));
                        None
                    }
                    Some(Ok(video)) => {
                        session.folder = None;
                        session.open(video);
                        session.notice = Some(format!("Read {} from the picture. They are ready to translate.", counted(done.count)));
                        None
                    }
                    Some(Err(error)) => Some(error),
                }
            }
            // Pieces are only kept of a whole new picture.
            Err(error) if error == CANCELLED && (options.preview_start.is_some() || !options.new_picture()) => Some("Stopped. Nothing was changed.".into()),
            Err(error) => Some(error),
        };
        job.finish(error);
    });
    Ok(state.view())
}

/// How many places of a video are looked at to tell whether it has subtitles in its picture, and for how long.
const GLANCES: usize = 16;
const GLANCE_SECONDS: f64 = 3.0;

/// Whether a video shows English subtitles, by a look at places all over it.
pub(super) async fn glance(path: PathBuf, root: &Path, stop: watch::Receiver<bool>, progress: &(impl Fn(&str, f64) + Sync)) -> Result<bool, String> {
    let label = "Looking for subtitles in the picture…";
    progress(label, 0.0);
    let source = Source::open(path).await?;
    let reader = models::READER.get(root, &stop, |done| progress("Downloading the text reader…", done)).await?;
    let (places, done) = (places(source.seconds(source.times.len() - 1)), AtomicUsize::new(0));
    let size = looked(source.size);
    tokio::task::block_in_place(|| {
        let next = AtomicUsize::new(0);
        let look = || -> Result<usize, String> {
            let mut shown = 0;
            while let Some(&start) = places.get(next.fetch_add(1, Ordering::Relaxed)) {
                let read = read_piece(&source, source.part(start, GLANCE_SECONDS), 0, size, &reader, &|| *stop.borrow(), &|| {})?;
                shown += usize::from(!script::subtitles(&read).is_empty());
                progress(label, (done.fetch_add(1, Ordering::Relaxed) + 1) as f64 / places.len() as f64);
            }
            Ok(shown)
        };
        let threads = std::thread::available_parallelism().map_or(1, |cores| (cores.get() / 4).clamp(1, 4));
        let shown = std::thread::scope(|scope| {
            let looks: Vec<_> = (0..threads).map(|_| scope.spawn(look)).collect();
            looks.into_iter().map(|look| look.join().unwrap_or_else(|_| Err("The picture could not be looked at.".into()))).sum::<Result<usize, String>>()
        })?;
        // One alone is a sign or a title as a rule.
        Ok(shown >= 2 || (places.len() < 4 && shown > 0))
    })
}

/// Where a video of so many seconds is looked at: evenly, without its very beginning and end.
fn places(duration: f64) -> Vec<f64> {
    let count = ((duration / (2.0 * GLANCE_SECONDS)) as usize).clamp(1, GLANCES);
    (0..count).map(|at| ((at as f64 + 0.5) / count as f64 * duration - GLANCE_SECONDS / 2.0).max(0.0)).collect()
}

#[cfg(not(test))]
fn piece_seconds() -> f64 {
    pieces::SECONDS
}

/// A trial of a short video wants short pieces.
#[cfg(test)]
fn piece_seconds() -> f64 {
    std::env::var("MYLE_TEST_PIECE").ok().and_then(|seconds| seconds.parse().ok()).unwrap_or(pieces::SECONDS)
}

fn counted(count: usize) -> String {
    format!("{count} {}", if count == 1 { "subtitle" } else { "subtitles" })
}

#[derive(Debug)]
pub(super) struct Done {
    pub path: PathBuf,
    /// Where it begins in the video, in seconds.
    start: f64,
    count: usize,
}

pub(super) async fn run(path: PathBuf, options: Options, root: &Path, stop: watch::Receiver<bool>, progress: &(impl Fn(&str, f64) + Sync)) -> Result<Done, String> {
    let whole = options.preview_start.is_none();
    let key = pieces::key(&media::fingerprint(&path).await?, options);
    if let Some(path) = pieces::recall(root, &key).filter(|_| whole) {
        return Ok(Done { path, start: 0.0, count: 0 });
    }
    let source = Source::open(path).await?;
    let reader = if options.read { Some(models::READER.get(root, &stop, |done| progress("Downloading the text reader…", done)).await?) } else { None };
    let painter = if options.remove { Some(models::PAINTER.get(root, &stop, |done| progress("Downloading the painter…", done)).await?) } else { None };
    let folder = media::output_folder(media::video_folder(&source.path)?);
    let scratch = media::Scratch::directory(&folder).map_err(|error| error.to_string())?;
    let finished = scratch.path.join("finished.mkv");
    let script = scratch.path.join("subtitles.ass");
    let work = if whole && options.new_picture() { Some(pieces::Work::open(&folder, &key)?) } else { None };
    // The reading and painting block: they get this task's thread for themselves.
    let (count, part, parts) = tokio::task::block_in_place(|| {
        let stopped = || *stop.borrow();
        let share = match options {
            Options { read: false, .. } => 0.0,
            Options { remove: true, .. } => 0.04,
            Options { clean: true, .. } => 0.4,
            _ => 0.95,
        };
        let look = |part: Part, label: &str| -> Result<_, String> {
            let Some(reader) = &reader else { return Ok((Vec::new(), Vec::new())) };
            let read = read_all(&source, part, reader, &stopped, &|done| progress(label, done * share))?;
            let subtitles = script::subtitles(&read);
            Ok((read, subtitles))
        };
        let part = match options.preview_start {
            Some(start) if options.read => place_of_preview(&source, start, |part, label| Ok(look(part, label)?.1.first().map(|subtitle| subtitle.first as usize)))?,
            Some(start) => source.part(start, PREVIEW_SECONDS),
            None => source.whole(),
        };
        let (read, subtitles) = look(part, "Reading the subtitles…")?;
        if options.read && subtitles.is_empty() {
            return Err("No English subtitles were found in the lower part of the picture.".to_string());
        }
        let begins = if whole { 0 } else { source.times[part.from] };
        let times: Vec<i64> = source.times[part.from..part.from + part.count].iter().map(|time| time - begins).collect();
        std::fs::write(&script, script::write(&subtitles, &times, source.size, !options.remove)).map_err(|error| error.to_string())?;
        if options.new_picture() {
            let covers = if options.remove { script::covers(&read, &subtitles) } else { Vec::new() };
            let label = if options.remove { "Taking them out of the picture…" } else { "Cleaning the picture…" };
            let tell = |done: f64| progress(label, share + (0.99 - share) * done);
            let mut net = painter.as_deref().map(|model| Net::load(model, true)).transpose()?;
            let Some(work) = &work else {
                draw(&source, part, options.clean, &covers, &mut net, (Some(&script), &finished), &stopped, &tell)?;
                return Ok((subtitles.len(), part, Vec::new()));
            };
            let parts = pieces::cuts(&source, &covers, piece_seconds());
            for (at, &piece) in parts.iter().enumerate() {
                let (kept, writing) = work.piece(at);
                let done = |more: f64| tell((piece.from as f64 + piece.count as f64 * more) / part.count as f64);
                if !kept.is_file() {
                    let _ = std::fs::remove_file(&writing);
                    draw(&source, piece, options.clean, &pieces::within(&covers, piece), &mut net, (None, &writing), &stopped, &done)?;
                    std::fs::rename(&writing, &kept).map_err(|error| error.to_string())?;
                }
                done(1.0);
            }
            return Ok((subtitles.len(), part, parts));
        }
        Ok((subtitles.len(), part, Vec::new()))
    })?;
    if let Some(work) = &work {
        progress("Saving the video…", 0.99);
        let list = work.list(&source, &parts)?;
        media::run_told(source.joined(&list, options.read.then_some(&*script), &finished)?, &mut stop.clone(), |_| {}).await?;
    }
    if *stop.borrow() {
        return Err(CANCELLED.into());
    }
    if !options.new_picture() {
        if !whole {
            return Err("There is nothing to preview: the picture stays as it is.".into());
        }
        // The video stays the one it is, and what was read goes beside it.
        let text = std::fs::read_to_string(&script).map_err(|error| error.to_string())?;
        media::save_read(&source.path, &text)?;
        return Ok(Done { path: source.path, start: 0.0, count });
    }
    let written = Source::open(finished.clone()).await?;
    let (times, expected) = (&written.stamps, &source.times);
    let expected = &expected[part.from..part.from + part.count];
    let begins = if whole { 0 } else { expected[0] };
    if times.len() != expected.len() || times.iter().zip(expected).any(|(a, b)| a.abs_diff(b - begins) > 2) {
        return Err(format!("The new video is not complete ({} of {} frames). Nothing was kept.", times.len(), expected.len()));
    }
    let (destination, suffix) = if whole { (folder, ".clean") } else { (folder.join("Previews"), ".clean.preview") };
    std::fs::create_dir_all(&destination).map_err(|error| error.to_string())?;
    let path = media::publish(&finished, &destination, &source.path, suffix, "mkv")?;
    if whole {
        pieces::remember(root, &key, &path);
    }
    if let Some(work) = work {
        work.delete();
    }
    Ok(Done { path, start: source.seconds(part.from), count })
}

/// Where a preview from `start` on is made: there if it shows a subtitle, or
/// from the next one on. `first` tells the first frame of a part that has one.
fn place_of_preview(source: &Source, start: f64, first: impl Fn(Part, &str) -> Result<Option<usize>, String>) -> Result<Part, String> {
    let wanted = source.part(start, PREVIEW_SECONDS);
    if first(wanted, "Reading the subtitles…")?.is_some() {
        return Ok(wanted);
    }
    let begun = source.seconds(wanted.from);
    let mut from = wanted.from + wanted.count;
    while from < source.times.len() && source.seconds(from) < begun + SEARCH_SECONDS {
        let part = source.part(source.seconds(from), SEARCH_AT_ONCE);
        if let Some(frame) = first(part, "Looking for the next subtitle…")? {
            let at = source.seconds(part.from + frame) - LEAD_SECONDS;
            return Ok(source.part(at.min(source.seconds(source.times.len() - 1) - PREVIEW_SECONDS).max(0.0), PREVIEW_SECONDS));
        }
        from = part.from + part.count.max(1);
    }
    let until = source.seconds(from.min(source.times.len()) - 1);
    Err(format!("No English subtitles were found from {} to {}. Choose another place.", clock(begun), clock(until)))
}

/// Minutes and seconds, with the hours if there are any.
fn clock(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// Reads a part of a video, in a few pieces at the same time.
fn read_all(source: &Source, part: Part, model: &Path, stopped: &(impl Fn() -> bool + Sync), progress: &(impl Fn(f64) + Sync)) -> Result<Vec<Read>, String> {
    let size = looked(source.size);
    let cores = std::thread::available_parallelism().map_or(4, usize::from);
    let seconds = (source.times[part.from + part.count - 1] - source.times[part.from]) as f64 / 1000.0;
    let pieces = (cores / 4).clamp(1, 4).min((seconds / 120.0) as usize + 1);
    let overlap = if pieces > 1 { (part.count as f64 * OVERLAP_SECONDS / seconds) as usize } else { 0 };
    let length = part.count.div_ceil(pieces);
    let (done, failed) = (AtomicUsize::new(0), AtomicBool::new(false));
    let all = std::thread::scope(|scope| {
        let pieces: Vec<_> = (0..pieces)
            .map(|piece| {
                let from = source.reachable(part.from + piece * length).max(part.from) - part.from;
                let piece = Part { from: part.from + from, count: (length + overlap).min(part.count - from) };
                let (done, failed) = (&done, &failed);
                scope.spawn(move || {
                    let read = read_piece(source, piece, from as u32, size, model, &|| stopped() || failed.load(Ordering::Relaxed), &|| {
                        let done = done.fetch_add(1, Ordering::Relaxed);
                        if done.is_multiple_of(240) {
                            progress(done as f64 / (part.count + (pieces - 1) * overlap) as f64);
                        }
                    });
                    failed.fetch_or(read.is_err(), Ordering::Relaxed);
                    read
                })
            })
            .collect();
        pieces.into_iter().map(|piece| piece.join().unwrap_or_else(|_| Err("Reading the video failed.".into()))).collect::<Result<Vec<_>, _>>()
    });
    if stopped() {
        return Err(CANCELLED.into());
    }
    let mut all: Vec<Read> = all?.into_iter().flatten().collect();
    all.sort_by_key(|read| (read.first, read.last));
    Ok(all)
}

fn read_piece(source: &Source, piece: Part, offset: u32, size: Size, model: &Path, stopped: &impl Fn() -> bool, frame: &impl Fn()) -> Result<Vec<Read>, String> {
    let mut reader = Reader::load(model)?;
    let filter = format!("crop=iw:ih*{LOOKED_PART}/{LOOKED_HIGH}:0:ih-oh,scale={}:{}:flags=area+accurate_rnd,format=gbrp", size.width, size.height);
    let mut frames = source.frames(piece, &filter, 3 * size.pixels())?;
    let mut finder = Finder::new(size);
    let mut picture = Vec::new();
    let mut all = Vec::new();
    let mut take = |found: Vec<Found>| -> Result<(), String> {
        for found in found {
            let lines = reader.read(&found, size)?;
            if lines.is_empty() {
                continue;
            }
            // Most of these are only something thin and bright in the picture, and cover nothing.
            let cover = cover(&found, &script::together(&lines, size), size);
            all.push(Read { first: found.first + offset, last: found.last + offset, cover, lines });
        }
        Ok(())
    };
    let mut count = 0;
    while count < piece.count && frames.next(&mut picture) {
        if stopped() {
            return Err(CANCELLED.into());
        }
        take(finder.next(&picture))?;
        count += 1;
        frame();
    }
    // A file can end a frame or two before it says.
    if count + 3 < piece.count {
        return Err(format!("This video could not be read to its end ({count} of {} frames).", piece.count));
    }
    take(finder.finish())?;
    Ok(all)
}

/// Writes a part of the video again, with everything in `covers` painted over by `model`.
#[allow(clippy::too_many_arguments)]
fn draw(
    source: &Source,
    part: Part,
    clean: bool,
    covers: &[(u32, u32, &Cover)],
    net: &mut Option<Net>,
    (script, output): (Option<&Path>, &Path),
    stopped: &(impl Fn() -> bool + Sync),
    progress: &impl Fn(f64),
) -> Result<(), String> {
    let mut cleaner = Cleaner::new(source.colours(), source.size);
    let mut frames = source.frames(part, "format=yuv420p", Frame::bytes(source.size))?;
    let mut sink = source.write(part, clean, script, output)?;
    // Reading, looking ahead and writing go on while a frame is painted. Used frames go back to be filled again.
    let (read, painting) = sync_channel::<Batch>(1);
    let (painted, writing) = sync_channel::<Frame>(6);
    let (used, empty) = sync_channel::<Frame>(16);
    std::thread::scope(|scope| {
        scope.spawn(move || {
            let mut gatherer = Gatherer::new(source.size);
            let mut covers = covers.iter().peekable();
            let mut now: Vec<&(u32, u32, &Cover)> = Vec::new();
            for at in 0..part.count {
                let mut frame = empty.try_recv().unwrap_or_else(|_| Frame::new(source.size));
                if !frames.next(&mut frame.data) {
                    break;
                }
                while let Some(next) = covers.next_if(|(first, ..)| first.saturating_sub(FADE) as usize <= at) {
                    now.push(next);
                }
                now.retain(|(_, last, _)| (last + FADE) as usize >= at);
                if let Some(batch) = gatherer.push(frame, &now.iter().map(|(.., cover)| *cover).collect::<Vec<_>>())
                    && read.send(batch).is_err()
                {
                    return;
                }
            }
            if let Some(batch) = gatherer.finish() {
                let _ = read.send(batch);
            }
        });
        let saved = scope.spawn(move || {
            let mut count = 0;
            for frame in writing {
                sink.put(&frame)?;
                count += 1;
                let _ = used.try_send(frame);
            }
            Ok::<_, String>((sink, count))
        });
        let paint = || -> Result<(), String> {
            let mut ask = |request: Request| {
                if stopped() {
                    return Err(CANCELLED.to_string());
                }
                let (width, height) = (request.width, request.height);
                let sizes = vec![("batch", 1), ("h", height as u32), ("w", width as u32)];
                let shape = |planes: i64| [1, planes, height as i64, width as i64];
                let net = net.as_mut().ok_or("The painter is missing.")?;
                let painted = net.run(sizes, &[("image", &shape(3), &request.values), ("mask", &shape(1), &request.mask)])?;
                if painted.values.len() == request.values.len() { Ok(painted.values) } else { Err("The model gave a picture of another size.".to_string()) }
            };
            let mut count = 0;
            for batch in painting {
                if stopped() {
                    return Err(CANCELLED.into());
                }
                for frame in cleaner.clean(batch, &mut ask)? {
                    if painted.send(frame).is_err() {
                        return Ok(());
                    }
                    count += 1;
                }
                progress(count as f64 / part.count as f64);
            }
            Ok(())
        };
        let result = paint();
        drop(painted);
        let (sink, count) = saved.join().map_err(|_| "Saving the video failed.")??;
        result?;
        // What FFmpeg could not read at the very end is not in the new video either: it is checked when it is done.
        if count + 3 < part.count {
            return Err(format!("This video could not be read to its end ({count} of {} frames).", part.count));
        }
        sink.finish()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preview_goes_on_to_the_next_subtitle() {
        // 20 minutes; subtitles at 0:52, 1:17 and none after 1:40 before 15:00.
        let source = Source::steady(24, 20 * 60);
        let shown = [(52.0, 57.0), (77.5, 83.0), (90.0, 100.0), (900.0, 905.0)];
        let first = |part: Part, _: &str| {
            let (from, to) = (source.seconds(part.from), source.seconds(part.from + part.count - 1));
            let next = shown.iter().find(|(start, end)| *end > from && *start < to);
            Ok(next.map(|(start, _)| ((start - from).max(0.0) * 24.0).round() as usize))
        };
        let begins = |start: f64| place_of_preview(&source, start, first).map(|part| (source.seconds(part.from).round(), part.count));
        assert_eq!(begins(50.0), Ok((50.0, 360)), "there is one there");
        assert_eq!(begins(60.0), Ok((76.0, 360)), "a little before the next");
        assert_eq!(begins(110.0), Err("No English subtitles were found from 1:50 to 12:04. Choose another place.".into()));
        assert_eq!(begins(1100.0), Err("No English subtitles were found from 18:20 to 19:59. Choose another place.".into()));
    }

    /// A look at a real video: `MYLE_TEST_VIDEO=<file>`, `MYLE_TEST_MODELS=<folder with models>`,
    /// `MYLE_TEST_START=<second>` for a preview from there or nothing for all of it,
    /// `MYLE_TEST_KEEP=1` to leave them in the picture and `MYLE_TEST_CLEAN=1` to clean it.
    /// `MYLE_TEST_PIECE=<seconds>` is how long a piece is, and `MYLE_TEST_STOP=<percent>` stops it there.
    /// It writes beside the video, as MYLE does.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "reads a video of your own with the downloaded models"]
    async fn a_real_video_is_read_and_cleaned() {
        let var = |name: &str| std::env::var(name).ok();
        let options = Options { read: var("MYLE_TEST_ONLY").is_none(), remove: var("MYLE_TEST_KEEP").is_none(), clean: var("MYLE_TEST_CLEAN").is_some(), preview_start: var("MYLE_TEST_START").and_then(|start| start.parse().ok()) };
        let (sender, stop) = watch::channel(false);
        let stops = var("MYLE_TEST_STOP").and_then(|at| at.parse().ok()).unwrap_or(f64::MAX);
        let begun = std::time::Instant::now();
        let last = std::sync::Mutex::new(String::new());
        let progress = |label: &str, done: f64| {
            let line = format!("{label} {:.0}%", done * 100.0);
            let mut last = last.lock().unwrap();
            if done * 100.0 >= stops {
                let _ = sender.send(true);
            }
            if *last != line {
                println!("{:6.1}s {line}", begun.elapsed().as_secs_f64());
                *last = line;
            }
        };
        let done = run(var("MYLE_TEST_VIDEO").expect("MYLE_TEST_VIDEO").into(), options, Path::new(&var("MYLE_TEST_MODELS").expect("MYLE_TEST_MODELS")), stop, &progress).await;
        println!("{:6.1}s {done:?}", begun.elapsed().as_secs_f64());
        assert_eq!(done.is_err(), stops <= 100.0);
    }
}
