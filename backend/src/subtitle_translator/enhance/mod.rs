mod engine;
mod parallel;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::watch;

use crate::apps::process::hidden;

use super::media::{self, ImageSize, Video};
use super::resume::Enhancing;
use super::{Progress, SubtitleTranslator, View, root};

const PREVIEW_SECONDS: f64 = 15.0;
/// Drops a frame only when it matches the last one kept, block by block, apart from
/// compression noise. These limits are a third of FFmpeg's own, so that a blink or a
/// mouth movement in a still shot stays a new drawing.
const REPEATED_FRAMES: &str = "mpdecimate=hi=256:lo=128:frac=0.02";

#[derive(Clone, Default, Serialize)]
pub(super) struct Exports {
    preview: Option<PathBuf>,
    pub(super) video: Option<PathBuf>,
}

impl Exports {
    pub(super) fn path(&self, kind: ExportKind) -> Option<&Path> {
        match kind {
            ExportKind::Preview => self.preview.as_deref(),
            ExportKind::Video => self.video.as_deref(),
        }
    }

    pub fn rename(&mut self, moves: &[(PathBuf, PathBuf)]) {
        for path in [&mut self.preview, &mut self.video].into_iter().flatten() {
            if let Some((_, renamed)) = moves.iter().find(|(old, _)| old == path) {
                path.clone_from(renamed);
            }
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ExportKind {
    Preview,
    Video,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Plan {
    source: ImageSize,
    duration: f64,
    options: Vec<ImageSize>,
    recommended_height: Option<u32>,
    engine_path: Option<PathBuf>,
    device: Option<String>,
    engine_error: Option<String>,
}

fn resolutions(source: ImageSize) -> Vec<ImageSize> {
    // Keep the 2× model and offer downsized delivery presets with the source aspect ratio.
    let height_limit = u64::from(source.height) * 3840 / u64::from(source.width);
    let max = (u64::from(source.height) * 2).min(height_limit).min(2160) as u32 & !1;
    let mut heights = vec![720, 1080, 1440, 2160, max];
    heights.sort_unstable();
    heights.dedup();
    heights
        .into_iter()
        .filter(|&height| height > source.height && height <= max)
        .map(|height| {
            let width = ((u64::from(source.width) * u64::from(height) + u64::from(source.height))
                / (u64::from(source.height) * 2)
                * 2) as u32;
            ImageSize {
                width: width.max(2),
                height,
            }
        })
        .collect()
}

async fn plan(video: &Video, root: &Path) -> Result<Plan, String> {
    let source = video
        .size
        .ok_or("This video's resolution could not be read.")?;
    let options = resolutions(source);
    let preferred = match source.height {
        0..=540 => u32::MAX,
        541..=899 => 1080,
        _ => 1440,
    };
    let recommended_height = options
        .iter()
        .rev()
        .find(|size| size.height <= preferred)
        .or_else(|| options.first())
        .map(|size| size.height);
    let engine_path = engine::find(root);
    let (device, engine_error) = match &engine_path {
        Some(path) => match engine::inspect(path.clone()).await {
            Ok(engine) => (Some(engine.name), None),
            Err(error) => (None, Some(error)),
        },
        None => (None, None),
    };
    Ok(Plan {
        source,
        duration: video.duration,
        options,
        recommended_height,
        engine_path,
        device,
        engine_error,
    })
}

#[tauri::command]
pub(crate) async fn subtitle_translator_enhance_plan(
    state: State<'_, SubtitleTranslator>,
    selected: Option<Vec<usize>>,
) -> Result<Plan, String> {
    let video = plan_video(&state, selected.as_deref()).await?;
    plan(&video, &root()?).await
}

async fn plan_video(
    state: &SubtitleTranslator,
    selected: Option<&[usize]>,
) -> Result<Video, String> {
    let path = {
        let session = state.lock();
        if let Some(selected) = selected {
            let folder = session.folder.as_ref().ok_or("Import a folder first.")?;
            let indices = folder.choose_indices(Some(selected))?;
            folder.playback().0[indices[0]].clone()
        } else {
            return session
                .video
                .clone()
                .ok_or("Choose an episode first.".into());
        }
    };
    media::probe(path).await
}

#[tauri::command]
pub(crate) async fn subtitle_translator_locate_video2x(
    app: AppHandle,
    state: State<'_, SubtitleTranslator>,
    selected: Option<Vec<usize>>,
) -> Result<Plan, String> {
    let video = plan_video(&state, selected.as_deref()).await?;
    let root = root()?;
    let path = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Choose video2x.exe")
            .add_filter("Windows executable", &["exe"])
            .blocking_pick_file()
    })
    .await
    .map_err(message)?;
    if let Some(path) = path {
        engine::save(&root, path.into_path().map_err(message)?).await?;
    }
    plan(&video, &root).await
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Options {
    height: u32,
    low_denoise: bool,
    protect_details: bool,
    preview_start: Option<f64>,
    model: Model,
    /// The user agreed to videos that are not Japanese. Kept with the run, so
    /// that going on with it does not ask again.
    #[serde(default)]
    agreed: bool,
}

/// What Video2X upscales with.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Model {
    /// The neural model: the most detail, and the slowest.
    RealCugan,
    /// Anime4K's line and edge shaders: several times faster, simpler backgrounds.
    Anime4k,
}

impl Model {
    /// Video2X's own options for a 2× upscale to `native`.
    fn arguments(self, native: ImageSize, denoise: bool) -> Vec<String> {
        match self {
            Model::RealCugan => [
                "-p",
                "realcugan",
                "-s",
                "2",
                "-n",
                if denoise { "1" } else { "0" },
                "--realcugan-model",
                "models-se",
            ]
            .map(str::to_owned)
            .into(),
            Model::Anime4k => vec![
                "-p".into(),
                "libplacebo".into(),
                "-w".into(),
                native.width.to_string(),
                "-h".into(),
                native.height.to_string(),
                "--libplacebo-shader".into(),
                "anime4k-v4-a+a".into(),
            ],
        }
    }
}

#[tauri::command]
pub(crate) fn subtitle_translator_enhance(
    state: State<'_, SubtitleTranslator>,
    options: Options,
    selected: Option<Vec<usize>>,
) -> Result<View, String> {
    if let Some(selected) = selected {
        return enhance_folder(&state, options, &selected);
    }
    let engine_path = engine::find(&root()?).ok_or("Locate Video2X to enable enhancement.")?;
    let (video, size, mut stop) = {
        let mut session = state.lock();
        let video = session.video.clone().ok_or("Choose an episode first.")?;
        video.spoken.check(options.agreed)?;
        let source = video
            .size
            .ok_or("This video's resolution could not be read.")?;
        let size = resolutions(source)
            .into_iter()
            .find(|size| size.height == options.height)
            .ok_or("Choose one of the suggested output resolutions.")?;
        if options.preview_start.is_some_and(|start| {
            !start.is_finite() || start < 0.0 || start > (video.duration - PREVIEW_SECONDS).max(0.0)
        }) {
            return Err("Choose a preview start within the episode.".into());
        }
        let stop = session.begin("Preparing video enhancement…")?;
        (video, size, stop)
    };
    let job = state.inner().clone();
    tauri::async_runtime::spawn(async move {
        let progress = |label: &str, value: f64| {
            job.progress(
                Progress {
                    done: value,
                    total: Some(1.0),
                    ..Progress::new(label)
                },
                None,
            );
        };
        let result = render(&video, size, &options, engine_path, &mut stop, progress).await;
        let error = match result {
            Ok(path) => {
                let mut session = job.lock();
                if options.preview_start.is_some() {
                    session.enhancements.preview = Some(path);
                    session.notice = Some("Enhancement preview ready.".into());
                } else {
                    session.finish_enhancement(&Ok(path));
                    session.notice = Some("Enhanced video ready.".into());
                }
                None
            }
            Err(error) => Some(error),
        };
        job.finish(error);
    });
    Ok(state.view())
}

/// Enhances the `selected` episodes of the open folder, one after the other.
pub(super) fn enhance_folder(
    state: &SubtitleTranslator,
    options: Options,
    selected: &[usize],
) -> Result<View, String> {
    let root = root()?;
    let engine_path = engine::find(&root).ok_or("Locate Video2X to enable enhancement.")?;
    if options.preview_start.is_some() {
        return Err("Choose one episode to render a preview.".into());
    }
    let (indices, stop) = {
        let mut session = state.lock();
        let folder = session.folder.as_ref().ok_or("Import a folder first.")?;
        let indices = folder.choose_indices(Some(selected))?;
        let episodes = folder.names(&indices);
        let stop = session.begin("Preparing video enhancement…")?;
        session.interrupted = Some(Enhancing {
            options: options.clone(),
            episodes,
        });
        (indices, stop)
    };
    // It stays there until the run ends, so it is found after one that could not.
    state.save_open_folder(&root);
    let job = state.clone();
    tauri::async_runtime::spawn(async move {
        let result = enhance_episodes(&job, indices, &options, engine_path, stop).await;
        if !job.lock().closing {
            job.lock().interrupted = None;
            job.save_open_folder(&root);
        }
        job.finish(result.err());
    });
    Ok(state.view())
}

async fn enhance_episodes(
    job: &SubtitleTranslator,
    indices: Vec<usize>,
    options: &Options,
    engine_path: PathBuf,
    mut stop: watch::Receiver<bool>,
) -> Result<(), String> {
    let count = indices.len();
    let mut complete = 0;
    for (number, index) in indices.into_iter().enumerate() {
        if *stop.borrow() {
            return Err("Video enhancement canceled.".into());
        }
        let path = {
            let mut session = job.lock();
            session.remember_episode();
            session.select_episode(index)?
        };
        let progress = |label: &str, value: f64| {
            job.progress(
                Progress {
                    done: number as f64 + value,
                    total: Some(count as f64),
                    ..Progress::new(format!("{label} · {} of {count}", number + 1))
                },
                None,
            );
        };
        progress("Inspecting episode", 0.0);
        let run = async {
            let video = tokio::select! {
                biased;
                _ = stop.wait_for(|cancel| *cancel) => return Err("Video enhancement canceled.".into()),
                result = media::probe(path) => result?,
            };
            job.lock().video = Some(video.clone());
            video.spoken.check(options.agreed)?;
            let size = video
                .size
                .and_then(|source| {
                    resolutions(source)
                        .into_iter()
                        .rev()
                        .find(|size| size.height <= options.height)
                })
                .ok_or("No compatible upscale at the chosen resolution.")?;
            render(
                &video,
                size,
                options,
                engine_path.clone(),
                &mut stop,
                progress,
            )
            .await
        }
        .await;
        let cancelled = *stop.borrow();
        if run.is_ok() || !cancelled {
            complete += usize::from(run.is_ok());
            job.lock().finish_enhancement(&run);
        }
        if cancelled {
            return Err("Video enhancement canceled.".into());
        }
    }
    job.lock().notice = Some(format!(
        "Enhanced {complete} of {count} selected episodes. See the episode list for results."
    ));
    Ok(())
}

#[tauri::command]
pub(crate) fn subtitle_translator_open_enhancement(
    state: State<'_, SubtitleTranslator>,
    kind: ExportKind,
    reveal: Option<bool>,
) -> Result<(), String> {
    let path = state
        .lock()
        .enhancements
        .path(kind)
        .map(Path::to_owned)
        .filter(|path| path.is_file())
        .ok_or("This enhancement file is unavailable.")?;
    if reveal == Some(true) {
        tauri_plugin_opener::reveal_item_in_dir(path).map_err(message)
    } else {
        tauri_plugin_opener::open_path(path, None::<&str>).map_err(message)
    }
}

async fn render(
    video: &Video,
    output_size: ImageSize,
    settings: &Options,
    engine_path: PathBuf,
    stop: &mut watch::Receiver<bool>,
    progress: impl Fn(&str, f64),
) -> Result<PathBuf, String> {
    let engine = tokio::select! {
        biased;
        _ = stop.wait_for(|cancel| *cancel) => return Err(engine::CANCELLED.into()),
        result = engine::inspect(engine_path) => result?,
    };
    video.verify().await?;
    let ffmpeg = media::ffmpeg()?;
    let folder = media::output_folder(media::video_folder(&video.path)?);
    let scratch = media::Scratch::directory(&folder).map_err(message)?;
    let preview = scratch.path.join("preview.mkv");
    let preview_start = settings.preview_start;
    let duration = if let Some(start) = preview_start {
        create_preview(&ffmpeg, &video.path, start, &preview, stop).await?;
        (video.duration - start).clamp(0.0, PREVIEW_SECONDS)
    } else {
        video.duration
    };
    let input = preview_start.map_or(video.path.as_path(), |_| preview.as_path());
    let source = probe_stream(input, stop).await?;
    // Anime holds each drawing for several frames. The model sees every drawing once,
    // and the delivery pass puts it back under all of the frames that showed it.
    let prepared = scratch.path.join("model-input.mkv");
    progress("Preparing source frames…", 0.0);
    prepare_for_engine(&ffmpeg, input, &prepared, source.matrix, stop).await?;
    let unique = probe_stream(&prepared, stop).await?;
    if unique.reorder_depth > 0
        || unique.pts.first() != source.pts.first()
        || unique
            .pts
            .iter()
            .any(|time| source.pts.binary_search(time).is_err())
    {
        return Err("The video could not be prepared with its original frame timestamps.".into());
    }
    let native = ImageSize {
        width: source.width * 2,
        height: source.height * 2,
    };
    let generated = scratch.path.join("upscaled.mkv");
    let model = settings.model.arguments(native, settings.low_denoise);
    let finished = scratch.path.join("finished.mkv");
    let delivery = Delivery {
        ffmpeg: &ffmpeg,
        generated: &generated,
        in_parts: false,
        original: input,
        native,
        output_size,
        protect: settings.protect_details,
        output: &finished,
        timestamps: None,
        repeats: unique.pts.len() < source.pts.len(),
        matrix: source.matrix,
    };
    let accelerated = if settings.model == Model::RealCugan
        && preview_start.is_none()
        && delivery.needs_encode()
        && parallel::available(&engine, &unique, stop).await
    {
        let result = parallel::render(
            &engine,
            parallel::PreparedInput {
                path: &prepared,
                stream: &unique,
                duration,
            },
            &model,
            &source.pts,
            delivery,
            stop,
            &progress,
        )
        .await;
        if *stop.borrow() {
            return Err(engine::CANCELLED.into());
        }
        if let Err(error) = &result {
            eprintln!("Parallel Real-CUGAN fell back to a single process: {error}");
            progress("Retrying Real-CUGAN in a single process…", 0.0);
        }
        result.is_ok()
    } else {
        false
    };
    if !accelerated {
        let label = format!("Enhancing video on {}", engine.name);
        progress(&label, 0.0);
        infer(
            &engine,
            &prepared,
            &generated,
            &model,
            unique.pts.len() as u64,
            stop,
            |fraction| progress(&label, 0.88 * fraction),
        )
        .await?;
        let upscaled = validate_stream(&generated, native, unique.pts.len(), stop).await?;
        let _ = tokio::fs::remove_file(&prepared).await;
        progress("Saving enhanced video…", 0.88);
        save_video(
            Delivery {
                timestamps: (upscaled.pts != unique.pts).then_some(unique.pts.as_slice()),
                ..delivery
            },
            stop,
            |time| {
                if duration > 0.0 {
                    progress(
                        "Saving enhanced video…",
                        0.88 + 0.11 * (time / duration).clamp(0.0, 1.0),
                    );
                }
            },
        )
        .await?;
        verify_delivery(delivery, &source.pts, stop).await?;
    }
    if *stop.borrow() {
        return Err(engine::CANCELLED.into());
    }
    video.verify().await?;
    if *stop.borrow() {
        return Err(engine::CANCELLED.into());
    }
    let suffix = format!(".enhanced.{}p", output_size.height);
    let destination = if preview_start.is_some() {
        let previews = folder.join("Previews");
        std::fs::create_dir_all(&previews).map_err(message)?;
        previews
    } else {
        folder
    };
    media::publish(&finished, &destination, &video.path, &suffix, "mkv")
}

async fn create_preview(
    ffmpeg: &Path,
    video: &Path,
    start: f64,
    output: &Path,
    stop: &mut watch::Receiver<bool>,
) -> Result<(), String> {
    let mut command = hidden(ffmpeg);
    command
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-ss",
            &format!("{start:.3}"),
            "-i",
        ])
        .arg(video)
        .args([
            "-t",
            "15",
            "-map",
            "0:V:0",
            "-map",
            "0:a?",
            "-map_chapters",
            "-1",
            "-c:v",
            "libx264",
            "-qp",
            "0",
            "-bf",
            "0",
            "-preset",
            "veryfast",
            "-pix_fmt",
            "yuv420p",
            "-fps_mode",
            "passthrough",
            "-enc_time_base",
            "1/1000",
            "-c:a",
            "copy",
            "-n",
        ])
        .arg(output);
    let status = engine::run(command, stop, |_| {}).await?;
    if !status.exit.success() {
        return Err(format!(
            "Could not prepare the 15-second preview. {}",
            status.reason
        ));
    }
    Ok(())
}

/// A lossless, video-only copy for Video2X, without the frames that repeat the one
/// before them. It has no B-frames: Video2X 6.4.0 can drop the decoder's delayed frames
/// on reordered inputs.
async fn prepare_for_engine(
    ffmpeg: &Path,
    input: &Path,
    output: &Path,
    matrix: &str,
    stop: &mut watch::Receiver<bool>,
) -> Result<(), String> {
    let mut command = hidden(ffmpeg);
    command
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-copyts",
            "-i",
        ])
        .arg(input)
        .args([
            "-map",
            "0:V:0",
            "-vf",
            &format!("{REPEATED_FRAMES},setparams=colorspace={matrix}"),
            "-map_chapters",
            "-1",
            "-c:v",
            "libx264",
            "-qp",
            "0",
            "-bf",
            "0",
            "-preset",
            "veryfast",
            "-fps_mode",
            "passthrough",
            "-enc_time_base",
            "1/1000",
            "-avoid_negative_ts",
            "disabled",
            "-n",
        ])
        .arg(output);
    let status = engine::run(command, stop, |_| {}).await?;
    if !status.exit.success() {
        return Err(format!(
            "Could not prepare the original frames for Video2X. {}",
            status.reason
        ));
    }
    Ok(())
}

struct Stream {
    width: u32,
    height: u32,
    reorder_depth: u32,
    /// FFmpeg's name for how the colors are stored, see [`color_matrix`].
    matrix: &'static str,
    pts: Vec<i64>,
}

/// The matrix a video declares, or the one players assume for its height. A 2× upscale
/// can cross from SD to HD, so leaving it undeclared changes the colors: Anime4K's
/// shaders convert to the HD matrix, and players read the export with it.
fn color_matrix(declared: Option<&str>, height: u32) -> &'static str {
    [
        "bt709",
        "smpte170m",
        "bt470bg",
        "smpte240m",
        "fcc",
        "bt2020nc",
    ]
    .into_iter()
    .find(|known| declared == Some(*known))
    .unwrap_or(if height > 576 { "bt709" } else { "smpte170m" })
}

async fn probe_stream(path: &Path, stop: &mut watch::Receiver<bool>) -> Result<Stream, String> {
    let ffprobe = media::ffmpeg_tool("ffprobe.exe").ok_or("FFprobe is unavailable.")?;
    let mut command = hidden(ffprobe);
    command
        .args([
            "-v",
            "error",
            "-select_streams",
            "V:0",
            "-show_packets",
            "-show_entries",
            "stream=width,height,has_b_frames,color_space:packet=pts_time",
            "-of",
            "json",
            "-i",
        ])
        .arg(path);
    let bytes = tokio::select! {
        biased;
        _ = stop.wait_for(|cancel| *cancel) => return Err(engine::CANCELLED.into()),
        result = media::capture(command, 16 * 1024 * 1024, "Checking video timestamps") => result?,
    };
    #[derive(Deserialize)]
    struct Probe {
        streams: Vec<ProbeStream>,
        packets: Vec<Packet>,
    }
    #[derive(Deserialize)]
    struct ProbeStream {
        width: u32,
        height: u32,
        #[serde(default)]
        has_b_frames: u32,
        color_space: Option<String>,
    }
    #[derive(Deserialize)]
    struct Packet {
        pts_time: Option<String>,
    }
    let data: Probe = serde_json::from_slice(&bytes).map_err(message)?;
    let v = data
        .streams
        .into_iter()
        .next()
        .ok_or("The enhancement file has no video stream.")?;
    let mut pts: Vec<_> = data
        .packets
        .into_iter()
        .map(|packet| {
            packet
                .pts_time
                .and_then(|time| time.parse::<f64>().ok())
                .filter(|time| time.is_finite())
                .map(|time| (time * 1000.0).round() as i64)
                .ok_or("The MKV has missing or unreadable video timestamps.")
        })
        .collect::<Result<_, _>>()?;
    if pts.is_empty() {
        return Err("The video contains no readable frames.".into());
    }
    pts.sort_unstable();
    if pts.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(
            "The MKV has duplicate video timestamps. Remux the episode before enhancing it.".into(),
        );
    }
    Ok(Stream {
        width: v.width,
        height: v.height,
        reorder_depth: v.has_b_frames,
        matrix: color_matrix(v.color_space.as_deref(), v.height),
        pts,
    })
}

async fn validate_stream(
    path: &Path,
    size: ImageSize,
    packets: usize,
    stop: &mut watch::Receiver<bool>,
) -> Result<Stream, String> {
    let stream = probe_stream(path, stop).await?;
    if stream.width != size.width || stream.height != size.height || stream.pts.len() != packets {
        return Err(format!(
            "The export is incomplete or has unexpected dimensions ({} × {}, {} of {} video packets).",
            stream.width,
            stream.height,
            stream.pts.len(),
            packets
        ));
    }
    Ok(stream)
}

async fn infer(
    engine: &engine::Engine,
    input: &Path,
    output: &Path,
    model: &[String],
    frames: u64,
    stop: &mut watch::Receiver<bool>,
    progress: impl Fn(f64),
) -> Result<(), String> {
    let mut command = hidden(&engine.path);
    command
        .current_dir(engine.path.parent().ok_or("Video2X has no local folder.")?)
        .arg("-i")
        .arg(input)
        .arg("-o")
        .arg(output)
        .args(model)
        .args([
            "-d",
            &engine.device.to_string(),
            "--no-copy-streams",
            "-c",
            "libx264",
            "--pix-fmt",
            "yuv420p",
            "-e",
            "crf=16",
            "-e",
            "preset=fast",
        ]);
    let status = engine::run(command, stop, |line| {
        if let Some((done, _)) = line
            .split_once("frame=")
            .and_then(|(_, tail)| tail.split_once('/'))
            && let Ok(done) = done.trim().parse::<u64>()
        {
            progress((done as f64 / frames as f64).clamp(0.0, 1.0));
        }
    })
    .await?;
    // Video2X 6.4.0 can report success and then hit a Windows exit-time access violation.
    // The callers validate the output dimensions and packet count in either case.
    if !(status.exit.success() || (status.exit.code() == Some(-1073741819) && status.complete)) {
        return Err(format!(
            "Video2X could not finish the enhancement. {}",
            status.reason
        ));
    }
    Ok(())
}

// Analyze the source in a smaller planar image. The mask favors green road boards and
// bright local peaks. The adaptive temporal filter gently averages only similar source
// samples, with low cutoffs so high-motion areas retain their authored blur.
fn protection_graph(size: ImageSize) -> String {
    let ImageSize { width, height } = size;
    let half_width = width / 2;
    let half_height = height / 2;
    format!(
        concat!(
            "[1:V:0]split=2[original][detect];",
            "[detect]scale='min(iw,480)':-2:flags=area,format=yuv444p,",
            // Both weights are zero at luma <= 36. Only the highlight branch
            // needs neighboring samples, and its weight starts above 126.
            "geq=lum='if(lte(st(0,lum(X,Y)),36),0,255*max(",
            "if(gt(ld(0),126),clip((ld(0)-126)/45,0,1)*",
            "clip((ld(0)-(lum(X-8,Y)+lum(X+8,Y)+lum(X,Y-8)+lum(X,Y+8))/4-8)/28,0,1),0),",
            "clip((124-cb(X,Y))/5,0,1)*clip((122-cr(X,Y))/6,0,1)*clip((ld(0)-36)/16,0,1)))':cb=128:cr=128,",
            "extractplanes=y,dilation,dilation,dilation,boxblur=3:2,scale={width}:{height}:flags=bilinear,split[luma][chroma];",
            "[chroma]scale={half_width}:{half_height}:flags=area,split[u][v];",
            "[luma][u][v]mergeplanes=format=yuv420p:map0s=0:map1s=1:map2s=2[mask];",
            "[original]format=yuv420p,atadenoise=s=5:0a=0.010:0b=0.018:1a=0.009:1b=0.015:2a=0.009:2b=0.015,",
            "scale={width}:{height}:flags=lanczos[base];",
            "[ai][base][mask]maskedmerge"
        ),
        width = width,
        height = height,
        half_width = half_width,
        half_height = half_height
    )
}

#[derive(Clone, Copy)]
struct Delivery<'a> {
    ffmpeg: &'a Path,
    generated: &'a Path,
    /// Whether `generated` lists the parts of the video, one after the other.
    in_parts: bool,
    original: &'a Path,
    native: ImageSize,
    output_size: ImageSize,
    protect: bool,
    output: &'a Path,
    timestamps: Option<&'a [i64]>,
    /// Whether `generated` leaves out frames that repeat the one before them.
    repeats: bool,
    /// The source's color matrix, declared in the export.
    matrix: &'a str,
}

impl Delivery<'_> {
    fn needs_encode(self) -> bool {
        self.protect || self.repeats || self.native != self.output_size || self.timestamps.is_some()
    }
}

async fn verify_delivery(
    delivery: Delivery<'_>,
    expected: &[i64],
    stop: &mut watch::Receiver<bool>,
) -> Result<(), String> {
    let exported =
        validate_stream(delivery.output, delivery.output_size, expected.len(), stop).await?;
    if exported.pts != expected {
        return Err("The enhanced video could not preserve the source frame timestamps.".into());
    }
    Ok(())
}

fn timestamp_expression(pts: &[i64], start: usize) -> String {
    let first = pts[0];
    if pts.len() == 1 {
        return first.to_string();
    }
    let step = pts[1] - first;
    if pts.windows(2).all(|pair| pair[1] - pair[0] == step) {
        return format!("{first}+(N-{start})*{step}");
    }
    let middle = pts.len() / 2;
    let split = start + middle;
    format!(
        "if(lt(N,{split}),{},{})",
        timestamp_expression(&pts[..middle], start),
        timestamp_expression(&pts[middle..], split)
    )
}

async fn save_video(
    delivery: Delivery<'_>,
    stop: &mut watch::Receiver<bool>,
    progress: impl Fn(f64),
) -> Result<(), String> {
    let recode = delivery.needs_encode();
    let Delivery {
        ffmpeg,
        generated,
        in_parts,
        original,
        output_size,
        protect,
        output,
        timestamps,
        repeats,
        matrix,
        ..
    } = delivery;
    let mut command = hidden(ffmpeg);
    command.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-progress",
        "pipe:1",
        "-nostats",
        "-copyts",
    ]);
    if in_parts {
        command.args(["-f", "concat", "-safe", "0"]);
    }
    command.arg("-i").arg(generated).arg("-i").arg(original);
    if recode {
        let clock = timestamps
            .map(|pts| format!("settb=1/1000,setpts='{}',", timestamp_expression(pts, 0)))
            .unwrap_or_default();
        let ImageSize { width, height } = output_size;
        let resized = format!("[0:V:0]{clock}scale={width}:{height}:flags=lanczos,format=yuv420p");
        // Both merges run once per source frame and hold the last drawing between new ones.
        let graph = if protect {
            format!("{resized}[ai];{}[picture]", protection_graph(output_size))
        } else if repeats {
            format!(
                "{resized}[ai];[1:V:0]scale={width}:{height}:flags=neighbor,format=yuv420p[clock];[clock][ai]overlay=format=yuv420[picture]"
            )
        } else {
            format!("{resized}[picture]")
        };
        let graph = format!("{graph};[picture]setparams=colorspace={matrix}[out]");
        // A variable-rate episode can require a timestamp expression longer than the
        // Windows command line. Keep it with the temporary video files instead.
        let script = output.with_extension("ffgraph");
        tokio::fs::write(&script, graph).await.map_err(message)?;
        command
            .arg("-/filter_complex")
            .arg(script)
            .args(["-map", "[out]"]);
    } else {
        command.args(["-map", "0:V:0"]);
    }
    command.args([
        "-map",
        "1:a?",
        "-map",
        "1:s?",
        "-map",
        "1:t?",
        "-map_metadata",
        "1",
        "-map_chapters",
        "1",
        "-c",
        "copy",
        "-avoid_negative_ts",
        "disabled",
    ]);
    if recode {
        command.args([
            "-c:v",
            "libx264",
            "-crf",
            "17",
            "-preset",
            "fast",
            "-pix_fmt",
            "yuv420p",
            "-fps_mode",
            "passthrough",
            "-enc_time_base",
            "1/1000",
        ]);
    }
    command.arg("-n").arg(output);
    let status = engine::run(command, stop, |line| {
        if let Some(micros) = line
            .strip_prefix("out_time_us=")
            .and_then(|n| n.parse::<u64>().ok())
        {
            progress(micros as f64 / 1_000_000.0);
        }
    })
    .await?;
    if !status.exit.success() {
        return Err(format!(
            "Could not save the enhanced video. {}",
            status.reason
        ));
    }
    Ok(())
}

fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolution_choices_preserve_aspect_and_fit_the_model_output() {
        let source = ImageSize {
            width: 852,
            height: 480,
        };
        let options = resolutions(source);
        assert!(
            options
                == [
                    ImageSize {
                        width: 1278,
                        height: 720
                    },
                    ImageSize {
                        width: 1704,
                        height: 960
                    }
                ]
        );
        assert!(
            resolutions(ImageSize {
                width: 3840,
                height: 2160
            })
            .is_empty()
        );
    }

    #[test]
    fn an_undeclared_color_matrix_follows_the_source_resolution() {
        assert_eq!(color_matrix(None, 480), "smpte170m");
        assert_eq!(color_matrix(Some("unknown"), 576), "smpte170m");
        assert_eq!(color_matrix(None, 720), "bt709");
        // What the file says wins over its size.
        assert_eq!(color_matrix(Some("bt709"), 480), "bt709");
        assert_eq!(color_matrix(Some("bt470bg"), 1080), "bt470bg");
    }

    async fn ffmpeg_makes(args: &[&str], output: &Path) {
        let mut command = hidden(media::ffmpeg().unwrap());
        command
            .args(["-hide_banner", "-loglevel", "error", "-nostdin"])
            .args(args)
            .arg(output);
        media::capture(command, 4096, "Making a test video")
            .await
            .unwrap();
    }

    async fn declared_matrix(path: &Path) -> String {
        let mut command = hidden(media::ffmpeg_tool("ffprobe.exe").unwrap());
        command
            .args(["-v", "error", "-select_streams", "V:0"])
            .args(["-show_entries", "stream=color_space", "-of", "csv=p=0"])
            .arg(path);
        let bytes = media::capture(command, 4096, "Reading the color matrix")
            .await
            .unwrap();
        String::from_utf8(bytes).unwrap().trim().to_owned()
    }

    #[tokio::test]
    #[ignore = "uses the local FFmpeg"]
    async fn the_model_sees_each_drawing_once_and_the_export_keeps_every_frame() {
        let root = crate::test_dirs::temp_dir("video-enhancement-repeats");
        // Twelve drawings held for three frames each, as anime is animated, with
        // the B-frames the episodes have.
        let clip = root.join("held.mkv");
        ffmpeg_makes(
            &[
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:rate=10:duration=1.2,fps=30",
                "-c:v",
                "libx264",
                "-crf",
                "10",
                "-bf",
                "2",
                "-pix_fmt",
                "yuv420p",
            ],
            &clip,
        )
        .await;
        let ffmpeg = media::ffmpeg().unwrap();
        let (_sender, mut stop) = watch::channel(false);
        let source = probe_stream(&clip, &mut stop).await.unwrap();
        assert_eq!(source.pts.len(), 36);

        let prepared = root.join("model-input.mkv");
        prepare_for_engine(&ffmpeg, &clip, &prepared, source.matrix, &mut stop)
            .await
            .unwrap();
        let unique = probe_stream(&prepared, &mut stop).await.unwrap();
        assert_eq!(declared_matrix(&prepared).await, "smpte170m");
        assert_eq!(unique.reorder_depth, 0);
        let drawings: Vec<_> = source.pts.iter().copied().step_by(3).collect();
        assert_eq!(unique.pts, drawings);

        // Stands in for the engine: the same frames at twice the size.
        let generated = root.join("upscaled.mkv");
        ffmpeg_makes(
            &[
                "-copyts",
                "-i",
                prepared.to_str().unwrap(),
                "-vf",
                "scale=640:360",
                "-fps_mode",
                "passthrough",
                "-enc_time_base",
                "1/1000",
            ],
            &generated,
        )
        .await;
        let native = ImageSize {
            width: 640,
            height: 360,
        };
        for protect in [true, false] {
            let output = root.join(format!("finished-{protect}.mkv"));
            save_video(
                Delivery {
                    ffmpeg: &ffmpeg,
                    generated: &generated,
                    in_parts: false,
                    original: &clip,
                    native,
                    output_size: native,
                    protect,
                    output: &output,
                    timestamps: None,
                    repeats: true,
                    matrix: source.matrix,
                },
                &mut stop,
                |_| {},
            )
            .await
            .unwrap();
            let saved = validate_stream(&output, native, 36, &mut stop)
                .await
                .unwrap();
            assert_eq!(saved.pts, source.pts, "protect: {protect}");
            assert_eq!(declared_matrix(&output).await, "smpte170m");
        }
    }

    #[tokio::test]
    #[ignore = "uses the local MKV, Video2X and a Vulkan GPU"]
    async fn local_video2x_preview_and_export_with_protection() {
        let sample =
            std::env::var_os("MYLE_TEST_SUBTITLE_VIDEO").expect("path to the sample episode");
        let tool = PathBuf::from(std::env::var_os("MYLE_TEST_VIDEO2X").expect("path to Video2X"));
        let root = crate::test_dirs::temp_dir("video-enhancement");
        let clip = root.join("Wangan Midnight.mkv");
        let mut cut = hidden(media::ffmpeg().unwrap());
        cut.args(["-hide_banner", "-loglevel", "error", "-ss", "314", "-i"])
            .arg(sample)
            .args(["-t", "4", "-map", "0", "-c", "copy"])
            .arg(&clip);
        media::capture(cut, 1024, "Preparing enhancement test clip")
            .await
            .unwrap();
        let video = media::probe(clip).await.unwrap();
        let plan = plan(&video, &root).await.unwrap();
        assert_eq!(plan.recommended_height, Some(960));
        engine::save(&root, tool.clone()).await.unwrap();
        let engine = engine::find(&root).expect("saved portable engine");
        let (_sender, mut stop) = watch::channel(false);
        let size = ImageSize {
            width: 1704,
            height: 960,
        };
        let mut options = Options {
            height: size.height,
            low_denoise: true,
            protect_details: true,
            preview_start: Some(0.0),
            agreed: true,
            model: Model::RealCugan,
        };
        let preview = render(&video, size, &options, engine.clone(), &mut stop, |_, _| {})
            .await
            .unwrap();
        assert!(preview.starts_with(root.join("MYLE Output/Previews")));
        options.preview_start = None;
        for model in [Model::RealCugan, Model::Anime4k] {
            options.model = model;
            let export = render(&video, size, &options, engine.clone(), &mut stop, |_, _| {})
                .await
                .unwrap();
            assert!(export.starts_with(root.join("MYLE Output")), "{model:?}");
            assert_eq!(declared_matrix(&export).await, "smpte170m", "{model:?}");
            let rendered = media::probe(export).await.unwrap();
            assert!(rendered.size == Some(size), "{model:?}");
            assert_eq!(rendered.tracks.len(), video.tracks.len(), "{model:?}");
        }
    }

    #[tokio::test]
    #[ignore = "uses the local MKV, Video2X and a 16 GB RTX 5060 Ti"]
    async fn local_parallel_realcugan_preserves_every_timestamp_and_track() {
        let sample = std::env::var("MYLE_TEST_SUBTITLE_VIDEO").expect("path to the sample episode");
        let tool = std::env::var_os("MYLE_TEST_VIDEO2X").expect("path to Video2X");
        let root = crate::test_dirs::temp_dir("parallel-video-enhancement");
        let clip = root.join("Wangan Midnight.mkv");
        ffmpeg_makes(
            &[
                "-ss", "307", "-i", &sample, "-t", "38", "-map", "0", "-c", "copy",
            ],
            &clip,
        )
        .await;
        let video = media::probe(clip.clone()).await.unwrap();
        let (_sender, mut stop) = watch::channel(false);
        let source = probe_stream(&clip, &mut stop).await.unwrap();
        let size = ImageSize {
            width: 1704,
            height: 960,
        };
        let reached_parallel = std::sync::atomic::AtomicBool::new(false);
        let retried = std::sync::atomic::AtomicBool::new(false);
        let export = render(
            &video,
            size,
            &Options {
                height: size.height,
                low_denoise: true,
                protect_details: true,
                preview_start: None,
                agreed: true,
                model: Model::RealCugan,
            },
            tool.into(),
            &mut stop,
            |label, _| {
                use std::sync::atomic::Ordering::Relaxed;
                if label.contains("2 parallel parts") {
                    reached_parallel.store(true, Relaxed);
                }
                if label.starts_with("Retrying") {
                    retried.store(true, Relaxed);
                }
            },
        )
        .await
        .unwrap();
        assert!(
            reached_parallel.into_inner(),
            "The parallel pipeline did not run"
        );
        assert!(!retried.into_inner(), "The parallel pipeline fell back");
        let exported = validate_stream(&export, size, source.pts.len(), &mut stop)
            .await
            .unwrap();
        assert_eq!(exported.pts, source.pts);
        assert_eq!(declared_matrix(&export).await, "smpte170m");
        assert_eq!(
            media::probe(export).await.unwrap().tracks.len(),
            video.tracks.len()
        );
    }

    #[tokio::test]
    #[ignore = "uses a full local episode and its finished enhancement"]
    async fn saving_a_full_episode_in_parts_needs_little_memory() {
        let original = PathBuf::from(std::env::var_os("MYLE_TEST_SUBTITLE_VIDEO").unwrap());
        let enhanced = PathBuf::from(std::env::var_os("MYLE_TEST_ENHANCED_VIDEO").unwrap());
        let root = crate::test_dirs::temp_dir("video-enhancement-memory");
        let (stopper, mut stop) = watch::channel(false);
        let source = probe_stream(&original, &mut stop).await.unwrap();
        let whole = probe_stream(&enhanced, &mut stop).await.unwrap();
        let half = whole.pts[whole.pts.len() / 2] as f64 / 1000.0;
        let parts = root.join("part-%d.mkv");
        ffmpeg_makes(
            &[
                "-i",
                enhanced.to_str().unwrap(),
                "-map",
                "0:V:0",
                "-c",
                "copy",
                "-f",
                "segment",
                "-segment_times",
                &half.to_string(),
                "-reset_timestamps",
                "1",
            ],
            &parts,
        )
        .await;
        let manifest = root.join("enhanced.ffconcat");
        std::fs::write(
            &manifest,
            "ffconcat version 1.0\nfile 'part-0.mkv'\nfile 'part-1.mkv'\n",
        )
        .unwrap();
        let size = ImageSize {
            width: whole.width,
            height: whole.height,
        };
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(75)).await;
            let _ = stopper.send(true);
        });
        let ffmpeg = media::ffmpeg().unwrap();
        let reached = std::cell::Cell::new(0.0);
        let result = save_video(
            Delivery {
                ffmpeg: &ffmpeg,
                generated: &manifest,
                in_parts: true,
                original: &original,
                native: size,
                output_size: size,
                protect: true,
                output: &root.join("finished.mkv"),
                timestamps: Some(&whole.pts),
                repeats: true,
                matrix: source.matrix,
            },
            &mut stop,
            |time| reached.set(time),
        )
        .await;
        let peak = super::super::worker::peak_memory() as f64 / (1u64 << 30) as f64;
        println!("{result:?} after {:.0} s of video, at most {peak:.2} GB", reached.get());
        assert!(reached.get() > 30.0, "nothing was saved");
        assert!(peak < 4.0, "{peak:.1} GB");
    }
}
