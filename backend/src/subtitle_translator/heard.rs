//! Subtitles for a video that has none anywhere: what is said is listened to on
//! this PC, by OpenAI's Whisper through FFmpeg, and written down in the language
//! it is said in. The sound never leaves the PC. The file goes beside the other
//! subtitles MYLE makes, and is translated like any other.

use std::path::{Path, PathBuf};

use tokio::sync::watch;

use super::audio::Spoken;
use super::burned::models::EAR;
use super::document::{Document, Format};
use super::media::{self, Video};
use super::{Progress, SubtitleTranslator};
use crate::apps::process::hidden;

/// So much sound is listened to at once, in seconds: what Whisper was made for. FFmpeg can cut it at
/// silences instead, but that takes twenty times as long, and the times come out no better.
const AT_ONCE: u32 = 30;

struct Line {
    start: f64,
    end: f64,
    text: String,
}

pub(super) async fn listen(job: &SubtitleTranslator, video: &Video, root: &Path, mut stop: watch::Receiver<bool>) -> Result<PathBuf, String> {
    let tell = |label: &str, done: f64| {
        job.progress(Progress { done: done.clamp(0.0, 1.0), total: Some(1.0), ..Progress::new(label) }, None);
    };
    let (sound, spoken) = video.sound.clone().ok_or("This video has no sound to listen to.")?;
    let exe = media::ffmpeg()?;
    let mut ask = hidden(&exe);
    ask.args(["-hide_banner", "-h", "filter=whisper"]);
    let about = media::capture(ask, 64 * 1024, "Checking whether FFmpeg can listen").await?;
    if !String::from_utf8_lossy(&about).contains("whisper.cpp") {
        return Err("This FFmpeg cannot listen to speech. Update FFmpeg from Install & Update Apps.".into());
    }
    let ear = EAR.get(root, &stop, |done| tell("Downloading what listens…", done)).await?;
    let scratch = media::Scratch::directory(root).map_err(|error| error.to_string())?;
    // The filter's options cannot hold a drive's colon: everything is named from the folder it works in.
    let language = match spoken {
        Spoken::Japanese => "ja",
        Spoken::English => "en",
        _ => "auto",
    };
    let filter = format!(
        "aresample=16000,aformat=channel_layouts=mono,whisper=model=../models/{}:language={language}:queue={AT_ONCE}:use_gpu=true:destination=heard.srt:format=srt",
        ear.file_name().unwrap_or_default().to_string_lossy()
    );
    let mut command = hidden(&exe);
    command.current_dir(&scratch.path).args(["-y", "-nostdin", "-v", "error", "-nostats", "-progress", "pipe:1", "-protocol_whitelist", "file,pipe", "-i"]).arg(&video.path);
    command.args(["-map", &format!("0:{sound}"), "-vn", "-af", &filter, "-f", "null", "NUL"]);
    let label = "Listening to the voices…";
    tell(label, 0.0);
    let total = video.duration.max(1.0);
    media::run_told(command, &mut stop, |seconds| tell(label, seconds / total)).await?;
    let heard = std::fs::read_to_string(scratch.path.join("heard.srt")).unwrap_or_default();
    let lines = tidy(lines(&heard));
    if lines.is_empty() {
        return Err("Nobody speaks in this video, as far as MYLE can hear.".into());
    }
    let folder = media::subtitles_folder(media::video_folder(&video.path)?);
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let stem = video.path.file_stem().unwrap_or_default().to_string_lossy();
    let path = folder.join(format!("{stem}.heard.srt"));
    crate::game_saves::atomic::write(&path, written(&lines).as_bytes())?;
    Ok(path)
}

/// The lines of what Whisper wrote. It repeats itself where nothing is said, and what is not a cue is left out.
fn lines(text: &str) -> Vec<Line> {
    let Ok(document) = Document::parse(Format::Srt, text.trim_start_matches('\u{feff}').into()) else { return Vec::new() };
    document
        .cues
        .iter()
        .map(|cue| Line { start: cue.begin, end: cue.begin + cue.seconds, text: cue.original(Format::Srt).split_whitespace().collect::<Vec<_>>().join(" ") })
        .collect()
}

/// What Whisper says it hears in music, silence and credits.
fn imagined(text: &str) -> bool {
    let plain: String = text.to_lowercase().chars().filter(|c| c.is_alphanumeric() || c.is_whitespace()).collect();
    let plain = plain.trim();
    let whole = ["thanks for watching", "thank you for watching", "thank you so much for watching", "please subscribe", "dont forget to subscribe", "ご視聴ありがとうございました", "ご視聴ありがとうございます", "チャンネル登録お願いします", "チャンネル登録をお願いいたします", "次回もお楽しみに", "おやすみなさい", "字幕視聴ありがとうございました", "最後までご視聴ありがとうございました"];
    let begins = ["subtitles by", "subs by", "translated by", "transcribed by", "copyright", "チャンネル登録", "字幕", "提供"];
    // A sound is named, not said.
    let sound = matches!((text.chars().next(), text.chars().last()), (Some('(' | '[' | '（' | '【' | '*' | '♪'), Some(')' | ']' | '）' | '】' | '*' | '♪')));
    plain.is_empty() || sound || whole.contains(&plain) || begins.iter().any(|start| plain.starts_with(start))
}

fn tidy(lines: Vec<Line>) -> Vec<Line> {
    let mut kept: Vec<Line> = Vec::new();
    let mut again = 0;
    for mut line in lines {
        if imagined(&line.text) || line.text.len() > 600 {
            continue;
        }
        if let Some(last) = kept.last_mut() {
            if last.text == line.text && line.start - last.end < 2.0 {
                again += 1;
                // Somebody may say a word twice. More is a loop.
                if again >= 2 {
                    last.end = last.end.max(line.end);
                    continue;
                }
            } else {
                again = 0;
            }
            if line.start < last.end {
                if line.start - last.start >= 0.2 { last.end = line.start } else { line.start = last.end }
            }
        }
        line.end = line.end.clamp(line.start + 0.3, line.start + 9.0);
        kept.push(line);
    }
    kept
}

fn written(lines: &[Line]) -> String {
    let clock = |seconds: f64| {
        let all = (seconds.max(0.0) * 1000.0).round() as u64;
        format!("{:02}:{:02}:{:02},{:03}", all / 3_600_000, all / 60_000 % 60, all / 1000 % 60, all % 1000)
    };
    lines.iter().enumerate().map(|(at, line)| format!("{}\n{} --> {}\n{}\n\n", at + 1, clock(line.start), clock(line.end), line.text)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_only_imagined_goes_and_loops_become_one_line() {
        let text = "1\n00:00:01,000 --> 00:00:03,000\n待て！\n\n2\n00:00:02,500 --> 00:00:04,000\n行くな！\n\n3\n00:00:10,000 --> 00:00:11,000\nご視聴ありがとうございました\n\n4\n00:00:12,000 --> 00:00:13,000\nああ\n\n5\n00:00:13,000 --> 00:00:14,000\nああ\n\n6\n00:00:14,000 --> 00:00:15,000\nああ\n\n7\n00:00:15,000 --> 00:00:16,000\nああ\n\n8\n00:00:20,000 --> 00:00:50,000\n(拍手)\n\n9\n00:00:51,000 --> 00:01:30,000\n終わりだ。\n";
        let tidied = tidy(lines(text));
        let told: Vec<(f64, f64, &str)> = tidied.iter().map(|line| (line.start, line.end, line.text.as_str())).collect();
        assert_eq!(told, [(1.0, 2.5, "待て！"), (2.5, 4.0, "行くな！"), (12.0, 13.0, "ああ"), (13.0, 16.0, "ああ"), (51.0, 60.0, "終わりだ。")]);
        assert!(Document::parse(Format::Srt, written(&tidied)).is_ok_and(|document| document.cues.len() == 5));
        assert!(!imagined("Thank you.") && imagined("Thank you for watching!") && imagined("[Music]"));
    }

    /// `MYLE_TEST_VIDEO=<file>` and `MYLE_TEST_MODELS=<folder with models/>`. It writes beside the video.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "listens to a video of your own with the downloaded model"]
    async fn a_real_video_is_listened_to() {
        let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name}"));
        let video = media::probe(var("MYLE_TEST_VIDEO").into()).await.unwrap();
        let (_sender, stop) = watch::channel(false);
        let begun = std::time::Instant::now();
        let path = listen(&SubtitleTranslator::default(), &video, Path::new(&var("MYLE_TEST_MODELS")), stop).await.unwrap();
        let tracks = media::beside(&video.path);
        println!("{:.0} s, {}: {:?}", begun.elapsed().as_secs_f64(), path.display(), tracks.iter().map(|track| (&track.language, &track.title)).collect::<Vec<_>>());
        println!("{}", std::fs::read_to_string(path).unwrap().chars().take(500).collect::<String>());
    }
}
