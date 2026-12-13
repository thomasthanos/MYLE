use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::sync::watch;

use super::{
    Delivery, Stream, engine, hidden, infer, media, message, probe_stream, save_video,
    validate_stream, verify_delivery,
};

const GPU_NAME: &str = "NVIDIA GeForce RTX 5060 Ti";

/// The two-worker pipeline was measured on the 16 GB 5060 Ti with SD inputs.
pub(super) async fn available(
    engine: &engine::Engine,
    stream: &Stream,
    stop: &mut watch::Receiver<bool>,
) -> bool {
    if engine.name != GPU_NAME
        || stream.width > 960
        || stream.height > 540
        || stream.pts.len() < 720
    {
        return false;
    }
    let mut command = hidden("nvidia-smi.exe");
    command.args([
        "--query-gpu=name,memory.total,memory.free",
        "--format=csv,noheader,nounits",
    ]);
    let inventory = tokio::select! {
        biased;
        _ = stop.wait_for(|cancel| *cancel) => return false,
        result = media::capture(command, 4096, "Checking available GPU memory") => result,
    };
    let Ok(inventory) = inventory else {
        return false;
    };
    let inventory = String::from_utf8_lossy(&inventory);
    let mut cards = inventory
        .lines()
        .map(|line| line.split(',').map(str::trim))
        .filter_map(|mut row| (row.next()? == GPU_NAME).then_some((row.next()?, row.next()?)))
        .peekable();
    cards.peek().is_some()
        && cards.all(|(total, free)| {
            total.parse::<u32>().is_ok_and(|mib| mib >= 15000)
                && free.parse::<u32>().is_ok_and(|mib| mib >= 4096)
        })
}

pub(super) struct PreparedInput<'a> {
    pub path: &'a Path,
    pub stream: &'a Stream,
    /// Of the episode, in seconds.
    pub duration: f64,
}

pub(super) async fn render(
    engine: &engine::Engine,
    input: PreparedInput<'_>,
    model: &[String],
    source_pts: &[i64],
    delivery: Delivery<'_>,
    stop: &mut watch::Receiver<bool>,
    progress: impl Fn(&str, f64),
) -> Result<(), String> {
    let PreparedInput {
        path: prepared,
        stream: unique,
        duration,
    } = input;
    let parent = delivery
        .output
        .parent()
        .ok_or("Missing enhancement directory.")?;
    let scratch = media::Scratch::directory(parent).map_err(message)?;
    let directory = &scratch.path;
    let first = directory.join("source-0.mkv");
    let second = directory.join("source-1.mkv");
    split(delivery.ffmpeg, prepared, directory, unique, stop).await?;
    let a = probe_stream(&first, stop).await?;
    let b = probe_stream(&second, stop).await?;
    let counts = [a.pts.len(), b.pts.len()];
    if !a.pts.iter().chain(&b.pts).eq(&unique.pts)
        || a.reorder_depth != 0
        || b.reorder_depth != 0
        || counts[0].min(counts[1]) < unique.pts.len() / 3
    {
        return Err("The prepared video could not be split into two balanced parts.".into());
    }
    let first_video = directory.join("first.mkv");
    let second_video = directory.join("second.mkv");
    let manifest = directory.join("enhanced.ffconcat");
    let result_file = directory.join("finished.mkv");
    let span = b.pts[0] - a.pts[0];
    tokio::fs::write(
        &manifest,
        format!(
            "ffconcat version 1.0\nfile 'first.mkv'\nduration {}\nfile 'second.mkv'\n",
            seconds(span)
        ),
    )
    .await
    .map_err(message)?;

    let mut second_stop = stop.clone();
    let label = format!("Enhancing video on {} · 2 parallel parts", engine.name);
    let done = [AtomicU64::new(0), AtomicU64::new(0)];
    let report = |slot: usize, fraction: f64| {
        done[slot].store(
            (fraction * counts[slot] as f64).round() as u64,
            Ordering::Relaxed,
        );
        let total_done = done[0].load(Ordering::Relaxed) + done[1].load(Ordering::Relaxed);
        progress(&label, 0.88 * total_done as f64 / unique.pts.len() as f64);
    };
    progress(&label, 0.0);
    tokio::try_join!(
        infer(
            engine,
            &first,
            &first_video,
            model,
            counts[0] as u64,
            stop,
            |fraction| report(0, fraction),
        ),
        infer(
            engine,
            &second,
            &second_video,
            model,
            counts[1] as u64,
            &mut second_stop,
            |fraction| report(1, fraction),
        ),
    )?;
    validate_stream(&first_video, delivery.native, counts[0], stop).await?;
    validate_stream(&second_video, delivery.native, counts[1], stop).await?;
    // Only now that both parts are complete: FFmpeg reads the original alongside, and
    // while it waited for new frames it kept the whole episode uncompressed in memory.
    let delivery_of_parts = Delivery {
        generated: &manifest,
        in_parts: true,
        output: &result_file,
        timestamps: Some(&unique.pts),
        ..delivery
    };
    progress("Saving enhanced video…", 0.88);
    save_video(delivery_of_parts, stop, |time| {
        if duration > 0.0 {
            progress(
                "Saving enhanced video…",
                0.88 + 0.11 * (time / duration).clamp(0.0, 1.0),
            );
        }
    })
    .await?;
    verify_delivery(delivery_of_parts, source_pts, stop).await?;
    tokio::fs::rename(&result_file, delivery.output)
        .await
        .map_err(message)
}

async fn split(
    ffmpeg: &Path,
    prepared: &Path,
    directory: &Path,
    stream: &Stream,
    stop: &mut watch::Receiver<bool>,
) -> Result<(), String> {
    let middle = stream.pts[stream.pts.len() / 2];
    if middle <= 0 {
        return Err("The midpoint has no positive video timestamp.".into());
    }
    let mut command = hidden(ffmpeg);
    // Stream copy starts the second part on a keyframe and keeps the model's input lossless.
    command
        .current_dir(directory)
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-copyts",
            "-i",
        ])
        .arg(prepared)
        .args([
            "-map",
            "0:V:0",
            "-c",
            "copy",
            "-avoid_negative_ts",
            "disabled",
            "-f",
            "segment",
            "-segment_times",
            &seconds(middle),
            "-n",
            "source-%d.mkv",
        ]);
    let status = engine::run(command, stop, |_| {}).await?;
    if status.exit.success() {
        Ok(())
    } else {
        Err(format!(
            "Could not split the prepared video. {}",
            status.reason
        ))
    }
}

fn seconds(milliseconds: i64) -> String {
    format!("{}.{:03}", milliseconds / 1000, milliseconds % 1000)
}
