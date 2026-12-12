mod engine;

use std::path::{Path, PathBuf};
use tokio::process::Command;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::watch;

use crate::apps::process::hidden;

use super::media::{self, ImageSize, Video};
use super::{Progress, SubtitleTranslator, View, root};

const PREVIEW_SECONDS: f64 = 15.0;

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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Options {
    height: u32,
    low_denoise: bool,
    protect_details: bool,
    preview_start: Option<f64>,
    /// Deliver with the GPU's own encoder (NVENC) by filtering on CUDA.
    /// `None` asks the engine's GPU: NVIDIA, whose NVENC is the one encoder
    /// Video2X builds for on Windows.
    #[serde(default)]
    nvenc: Option<bool>,
}

/// Whether this render offloads the hardware that can do it: decoding,
/// filtering and the final encode go to the NVIDIA GPU instead of the CPU.
pub(super) fn gpu_pipeline(nvenc: Option<bool>, device: &str) -> bool {
    nvenc.unwrap_or_else(|| device.to_ascii_lowercase().contains("nvidia"))
}
#[tauri::command]
pub(crate) fn subtitle_translator_enhance(
    state: State<'_, SubtitleTranslator>,
    options: Options,
    selected: Option<Vec<usize>>,
) -> Result<View, String> {
    let engine_path = engine::find(&root()?).ok_or("Locate Video2X to enable enhancement.")?;
    if let Some(selected) = selected {
        if options.preview_start.is_some() {
            return Err("Choose one episode to render a preview.".into());
        }
        let (indices, stop) = {
            let mut session = state.lock();
            let folder = session.folder.as_ref().ok_or("Import a folder first.")?;
            let indices = folder.choose_indices(Some(&selected))?;
            let stop = session.begin("Preparing video enhancement…")?;
            (indices, stop)
        };
        let job = state.inner().clone();
        tauri::async_runtime::spawn(async move {
            let result = enhance_episodes(&job, indices, &options, engine_path, stop).await;
            job.finish(result.err());
        });
        return Ok(state.view());
    }
    let (video, size, mut stop) = {
        let mut session = state.lock();
        let video = session.video.clone().ok_or("Choose an episode first.")?;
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
    // The GPU path, when this render was asked for it and Windows' FFmpeg can
    // take it. Everything it cannot do stays on the CPU, as before.
    let hardware = gpu_pipeline(settings.nvenc, &engine.name);
    let hardware = if hardware { Nvenc::for_source(&ffmpeg, input, stop).await } else { None };
    let prepared = scratch.path.join("model-input.mkv");
    let model_input = if source.reorder_depth > 0 {
        // Video2X 6.4.0 can drop the decoder's delayed frames on reordered inputs.
        // Use a lossless, video-only input with no B-frames in that case.
        progress("Preparing source frames…", 0.0);
        normalize_for_engine(&ffmpeg, input, &prepared, hardware.as_ref(), stop).await?;
        let prepared_info = probe_stream(&prepared, stop).await?;
        if prepared_info.pts != source.pts || prepared_info.reorder_depth > 0 {
            return Err(
                "The video could not be prepared with all original frame timestamps.".into(),
            );
        }
        prepared.as_path()
    } else {
        input
    };
    let native = ImageSize {
        width: source.width * 2,
        height: source.height * 2,
    };
    let generated = scratch.path.join("upscaled.mkv");
    let label = format!("Enhancing video on {}", engine.name);
    progress(&label, 0.0);
    let status = infer(
        &engine,
        model_input,
        &generated,
        settings.low_denoise,
        source.pts.len() as u64,
        stop,
        |fraction| {
            progress(&label, 0.88 * fraction);
        },
    )
    .await?;
    // Video2X 6.4.0 can report success and then hit a Windows exit-time access violation.
    // The packet and dimension checks below also apply to this case.
    if !(status.exit.success() || (status.exit.code() == Some(-1073741819) && status.complete)) {
        return Err(format!(
            "Video2X could not finish the enhancement. {}",
            status.reason
        ));
    }
    let upscaled = validate_stream(&generated, native, source.pts.len(), stop).await?;
    if model_input == prepared {
        let _ = tokio::fs::remove_file(&prepared).await;
    }
    progress("Saving enhanced video…", 0.88);
    let finished = scratch.path.join("finished.mkv");
    save_video(
        Delivery {
            ffmpeg: &ffmpeg,
            generated: &generated,
            original: input,
            native,
            output_size,
            protect: settings.protect_details,
            output: &finished,
            timestamps: (upscaled.pts != source.pts).then_some(source.pts.as_slice()),
            hardware: hardware.as_ref(),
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
    let exported = validate_stream(&finished, output_size, source.pts.len(), stop).await?;
    if exported.pts != source.pts {
        return Err("The enhanced video could not preserve the source frame timestamps.".into());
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

async fn normalize_for_engine(
    ffmpeg: &Path,
    input: &Path,
    output: &Path,
    hardware: Option<&Nvenc>,
    stop: &mut watch::Receiver<bool>,
) -> Result<(), String> {
    let mut command = hidden(ffmpeg);
    if let Some(hardware) = hardware {
        hardware.decoder(&mut command);
    }
    command
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-copyts",
            "-i",
        ])
        .arg(input);
    if let Some(hardware) = hardware {
        hardware.intermediate(&mut command);
    }
    command
        .args([
            "-map",
            "0:V:0",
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
    pts: Vec<i64>,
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
            "stream=width,height,has_b_frames:packet=pts_time",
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
    denoise: bool,
    frames: u64,
    stop: &mut watch::Receiver<bool>,
    progress: impl Fn(f64),
) -> Result<engine::Status, String> {
    let mut command = hidden(&engine.path);
    command
        .current_dir(engine.path.parent().ok_or("Video2X has no local folder.")?)
        .arg("-i")
        .arg(input)
        .arg("-o")
        .arg(output)
        .args([
            "-p",
            "realcugan",
            "-s",
            "2",
            "-n",
            if denoise { "1" } else { "0" },
            "--realcugan-model",
            "models-se",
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
    engine::run(command, stop, |line| {
        if let Some((done, _)) = line
            .split_once("frame=")
            .and_then(|(_, tail)| tail.split_once('/'))
            && let Ok(done) = done.trim().parse::<u64>()
        {
            progress((done as f64 / frames as f64).clamp(0.0, 1.0));
        }
    })
    .await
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
            "geq=lum='255*max(clip((lum(X,Y)-126)/45,0,1)*",
            "clip((lum(X,Y)-(lum(X-8,Y)+lum(X+8,Y)+lum(X,Y-8)+lum(X,Y+8))/4-8)/28,0,1),",
            "clip((124-cb(X,Y))/5,0,1)*clip((122-cr(X,Y))/6,0,1)*clip((lum(X,Y)-36)/16,0,1))':cb=128:cr=128,",
            "extractplanes=y,dilation,dilation,dilation,boxblur=3:2,scale={width}:{height}:flags=bilinear,split[luma][chroma];",
            "[chroma]scale={half_width}:{half_height}:flags=area,split[u][v];",
            "[luma][u][v]mergeplanes=format=yuv420p:map0s=0:map1s=1:map2s=2[mask];",
            "[original]format=yuv420p,atadenoise=s=5:0a=0.010:0b=0.018:1a=0.009:1b=0.015:2a=0.009:2b=0.015,",
            "scale={width}:{height}:flags=lanczos[base];",
            "[ai][base][mask]maskedmerge[out]"
        ),
        width = width,
        height = height,
        half_width = half_width,
        half_height = half_height
    )
}

// --------------------------------------------------------------------------- The GPU path
/// How much of the render the GPU takes on. What this FFmpeg build offers
/// decides each part, and what it cannot take stays on the CPU path exactly
/// as before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Nvenc {
    /// The NVDEC decoder (`-hwaccel cuda`), which reads the GPU's own surfaces.
    decode: bool,
    /// `hwupload_cuda` + `scale_cuda`: the rescale runs on the GPU.
    upload: bool,
    /// `-c:v h264_nvenc` / `hevc_nvenc` for the saved file.
    encode: bool,
    /// A 10-bit source stays 10-bit, in HEVC; 8-bit stays H.264.
    ten_bit: bool,
}

impl Nvenc {
    /// The parts this FFmpeg has, read from its own lists. `None` when it has
    /// none of them.
    async fn detect(ffmpeg: &Path) -> Option<Nvenc> {
        let listing = async |args: &[&str], limit: usize| {
            let mut command = hidden(ffmpeg);
            command.args(["-hide_banner"]).args(args);
            media::capture(command, limit, "Checking the GPU pipeline").await.ok()
        };
        let accelerators = listing(&["-hwaccels"], 64 * 1024).await?;
        let accelerators = String::from_utf8_lossy(&accelerators).to_ascii_lowercase();
        let encoders = listing(&["-encoders"], 256 * 1024).await?;
        let encoders = String::from_utf8_lossy(&encoders).to_ascii_lowercase();
        let filters = listing(&["-filters"], 512 * 1024).await?;
        let filters = String::from_utf8_lossy(&filters).to_ascii_lowercase();
        // A filter line is "<flags> <name> <in>-><out> <description>"; the
        // flags say if it works on hardware surfaces ("H").
        let has = |name: &str| filters.split('\n').any(|line| line.split_whitespace().any(|word| word == name));
        let pipeline = Nvenc {
            decode: accelerators.lines().any(|line| line.trim() == "cuda"),
            upload: has("hwupload_cuda"),
            encode: encoders.lines().any(|line| line.split_whitespace().any(|word| word == "h264_nvenc")),
            ten_bit: false,
        };
        (pipeline.decode || pipeline.upload || pipeline.encode).then_some(pipeline)
    }

    /// `detect`, keeping the source's bit depth.
    async fn for_source(ffmpeg: &Path, input: &Path, stop: &mut watch::Receiver<bool>) -> Option<Nvenc> {
        let ten_bit = media::pixel_format(input, stop).await.ok().is_some_and(|format| bit_depth(&format) > 8);
        Self::detect(ffmpeg).await.map(|pipeline| Nvenc { ten_bit, ..pipeline })
    }

    /// The hardware decoder, before `-i`.
    fn decoder(&self, command: &mut Command) {
        if self.decode {
            command.args([
                "-hwaccel",
                "cuda",
                "-hwaccel_output_format",
                if self.ten_bit { "p010le" } else { "nv12" },
            ]);
        }
    }

    /// After `-i`: the GPU decoder brings its frames back to the CPU, where the
    /// delivery pass works on ordinary surfaces; the CPU pipeline uploads every
    /// frame for the GPU's own tests.
    fn intermediate(&self, command: &mut Command) {
        if self.decode {
            if self.upload {
                command.args(["-vf", "hwdownload,format=nv12+"]);
            }
        } else {
            command.args(["-vf", "hwupload_cuda"]);
        }
    }

    /// The graph that moves input `index` of the delivery filter back to the
    /// CPU when its work runs there: `[label]`.
    fn download(&self, label: usize) -> String {
        if self.decode && !self.upload {
            format!("[{label}]hwdownload,format=nv12+[{label}]")
        } else {
            String::new()
        }
    }

    /// The video encoder for the delivery file.
    fn encoder(&self) -> Vec<&'static str> {
        if self.ten_bit {
            vec!["-c:v", "hevc_nvenc", "-preset", "p5", "-tune", "hq", "-rc", "vbr", "-cq", "19", "-b:v", "0", "-profile:v", "main10"]
        } else {
            vec!["-c:v", "h264_nvenc", "-preset", "p5", "-tune", "hq", "-rc", "vbr", "-cq", "19", "-b:v", "0", "-profile:v", "high"]
        }
    }
}

/// How many bits a pixel format keeps: `10` for 10-bit and deeper formats
/// (`yuv420p10le`, `p010le`, `yuv444p12le`), `8` for 8-bit ones and for a
/// format that cannot be read.
pub(super) fn bit_depth(pixel_format: &str) -> u8 {
    let format = pixel_format.trim().to_ascii_lowercase();
    let deep = format.starts_with("p010") || format.starts_with("p012") || format.starts_with("p016") || format.ends_with("p10le") || format.ends_with("p12le") || format.ends_with("p16le") || format.ends_with("p10be") || format.ends_with("p12be") || format.ends_with("p16be");
    if deep { 10 } else { 8 }
}

struct Delivery<'a> {
    ffmpeg: &'a Path,
    generated: &'a Path,
    original: &'a Path,
    native: ImageSize,
    output_size: ImageSize,
    protect: bool,
    output: &'a Path,
    timestamps: Option<&'a [i64]>,
    /// The GPU pipeline, when this render can use it.
    hardware: Option<&'a Nvenc>,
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
    let Delivery {
        ffmpeg,
        generated,
        original,
        native,
        output_size,
        protect,
        output,
        timestamps,
        hardware,
    } = delivery;
    let mut command = hidden(ffmpeg);
    if let Some(hardware) = hardware {
        hardware.decoder(&mut command);
    }
    command
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-progress",
            "pipe:1",
            "-nostats",
            "-copyts",
            "-i",
        ])
        .arg(generated)
        .arg("-i")
        .arg(original);
    let recode = protect || native != output_size || timestamps.is_some();
    // NVENC saves the file when this FFmpeg has it; otherwise the CPU encoder
    // does, whatever else of the render runs on the GPU.
    let nvenc = recode.then_some(hardware).flatten().filter(|pipeline| pipeline.encode);
    if recode {
        let clock = timestamps
            .map(|pts| format!("settb=1/1000,setpts='{}',", timestamp_expression(pts, 0)))
            .unwrap_or_default();
        let ImageSize { width, height } = output_size;
        let resized = format!("[0:V:0]{clock}scale={width}:{height}:flags=lanczos,format=yuv420p");
        let graph = if protect {
            format!("{resized}[ai];{}", protection_graph(output_size))
        } else {
            format!("{resized}[out]")
        };
        // GPU surfaces the graph cannot read come back to the CPU first.
        let graph = match hardware {
            Some(pipeline) if pipeline.decode => {
                let (generated, original) = (pipeline.download(0), pipeline.download(1));
                format!("{generated}{original}{graph}")
            }
            _ => graph,
        };
        // A variable-rate episode can require a timestamp expression longer than the
        // Windows command line. Keep it with the temporary video files instead.
        let script = output.with_extension("ffgraph");
        tokio::fs::write(&script, graph).await.map_err(message)?;
        command
            .args(["-filter_complex_threads", "3", "-/filter_complex"])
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
        if let Some(nvenc) = nvenc {
            command.args(nvenc.encoder());
        } else {
            command.args([
                "-c:v",
                "libx264",
                "-crf",
                "17",
                "-preset",
                "fast",
            ]);
        }
        command.args([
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
    fn only_an_nvidia_engine_offers_the_gpu_pipeline_by_default() {
        assert!(gpu_pipeline(None, "NVIDIA GeForce RTX 5060 Ti"));
        assert!(!gpu_pipeline(None, "Intel(R) UHD Graphics 770"));
        // What the dialog remembers wins over the engine's name.
        assert!(gpu_pipeline(Some(true), "Intel(R) UHD Graphics 770"));
        assert!(!gpu_pipeline(Some(false), "NVIDIA GeForce RTX 5060 Ti"));
    }

    #[test]
    fn a_ten_bit_source_stays_ten_bit_and_eight_bit_stays_eight() {
        assert_eq!(bit_depth("yuv420p10le"), 10);
        assert_eq!(bit_depth("p010"), 10);
        assert_eq!(bit_depth("p010le"), 10);
        assert_eq!(bit_depth("yuv444p12le"), 10);
        assert_eq!(bit_depth("p012"), 10);
        assert_eq!(bit_depth("yuv420p"), 8);
        assert_eq!(bit_depth("nv12"), 8);
        assert_eq!(bit_depth(""), 8);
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
            nvenc: Some(false),
        };
        let preview = render(&video, size, &options, engine.clone(), &mut stop, |_, _| {})
            .await
            .unwrap();
        assert!(preview.starts_with(root.join("MYLE Output/Previews")));
        options.preview_start = None;
        let export = render(&video, size, &options, engine, &mut stop, |_, _| {})
            .await
            .unwrap();
        assert!(export.ends_with("Wangan Midnight.enhanced.960p.mkv"));
        let rendered = media::probe(export).await.unwrap();
        assert!(rendered.size == Some(size));
        assert_eq!(rendered.tracks.len(), video.tracks.len());
    }
}
