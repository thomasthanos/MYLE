//! Everything behind one button: finds the words, takes the old subtitles out
//! or cleans the picture if that is wanted, translates, looks it over, and makes
//! the video. For one video or for the episodes of a folder. What a step has
//! done stays when a later one stops.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::State;
use tokio::sync::watch;

use super::media::{self, Quality, Track, Video};
use super::queue::Stage;
use super::resume::{self, Making};
use super::style::{Card, Look};
use super::words::Words;
use super::{Encoding, JobOptions, Output, Progress, SubtitleTranslator, View, burned, check_budget, heard, root};

/// What the user chose on the page, for everything that is started there.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Choices {
    pub(super) budget_cents: u32,
    pub(super) off_peak_only: bool,
    /// Groq, which is free, before DeepSeek.
    pub(super) groq_first: bool,
    /// A second look at every line.
    pub(super) double_check: bool,
    pub(super) russian_fallback: bool,
    /// Take English subtitles out of the picture.
    pub(super) remove: bool,
    pub(super) clean: bool,
    /// Listen to videos that have no subtitles anywhere.
    pub(super) listen: bool,
    pub(super) result: Made,
    pub(super) look: Look,
    #[serde(default)]
    pub(super) card: Option<Card>,
    pub(super) quality: Quality,
    /// Burn with the graphics card.
    pub(super) gpu: bool,
}

/// What comes out at the end, beside the plain file.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Made {
    /// The subtitle file alone.
    File,
    /// A video with a Greek track that can be turned off.
    Track,
    /// A video that always shows them.
    Burned,
}

/// The steps on the page.
pub(super) const WORDS: u8 = 0;
pub(super) const PICTURE: u8 = 1;
pub(super) const GREEK: u8 = 2;
pub(super) const VIDEO: u8 = 3;

/// How a video without words is told, for the page to offer to listen.
pub(super) const NOWHERE: &str = "This video has no written subtitles, in the file or in the picture. MYLE can listen to it instead.";
/// Room that is left on a drive for everything else.
const SPARE: u64 = 3 << 30;

#[tauri::command(async)]
pub(crate) fn subtitle_translator_make(
    state: State<'_, SubtitleTranslator>,
    choices: Choices,
    track: Option<u32>,
    selected: Option<Vec<usize>>,
    agreed: bool,
) -> Result<View, String> {
    start(&state, choices, track, selected, agreed)
}

pub(super) fn start(state: &SubtitleTranslator, choices: Choices, track: Option<u32>, selected: Option<Vec<usize>>, agreed: bool) -> Result<View, String> {
    check_budget(choices.budget_cents)?;
    let root = root()?;
    let (indices, making, stop) = {
        let mut session = state.lock();
        if session.active.is_some() {
            return Err("Something is running already. Wait for it, or stop it first.".into());
        }
        let (path, episodes);
        let indices = if let Some(selected) = &selected {
            session.remember_episode();
            let folder = session.folder.as_ref().ok_or("Choose a folder first.")?;
            let indices = folder.unfinished(folder.choose_indices(Some(selected))?);
            if indices.is_empty() {
                return Err("The checked episodes have Greek subtitles already.".into());
            }
            path = folder.path().to_owned();
            episodes = Some(folder.names(&indices));
            Some(indices)
        } else {
            let video = session.video.as_ref().ok_or("Choose a video first.")?;
            video.spoken.check(agreed)?;
            path = video.path.clone();
            episodes = None;
            None
        };
        let making = Making { path, choices: choices.clone(), track, episodes, agreed };
        session.unfinished = Some(making.clone());
        (indices, making, session.begin("Getting ready…")?)
    };
    resume::save_making(&root, Some(&making));
    let job = state.clone();
    tauri::async_runtime::spawn(async move {
        let options = JobOptions { root: &root, choices: &choices, resume: indices.is_some() };
        let error = match indices {
            Some(indices) => {
                let result = job.make_folder(indices, stop, &options, agreed).await;
                if result.is_ok() {
                    job.lock().notice = Some("Finished. The list says how each episode went.".into());
                }
                result.err()
            }
            None => {
                let video = job.lock().video.clone();
                match video {
                    Some(video) => job.make_one(video, track, stop, &options).await.err(),
                    None => Some("Choose a video first.".into()),
                }
            }
        };
        // What was stopped can be gone on with; what is done or went wrong is started by its own button.
        if error.is_none() || !job.stopping() {
            job.lock().unfinished = None;
            resume::save_making(&root, None);
        }
        job.finish(error);
    });
    Ok(state.view())
}

impl SubtitleTranslator {
    fn stopping(&self) -> bool {
        self.lock().active.as_ref().is_some_and(|sender| *sender.borrow())
    }

    fn step(&self, step: u8) {
        self.lock().step = Some(step);
    }

    /// All steps for one video. The session has the video and what came of it.
    async fn make_one(&self, video: Video, track: Option<u32>, stop: watch::Receiver<bool>, options: &JobOptions<'_>) -> Result<(), String> {
        let choices = options.choices;
        let stopped = || *stop.borrow();
        self.step(WORDS);
        room(&video, choices)?;
        let previous = self.lock().output.clone();
        let mut video = video;
        let wanted = |video: &Video| track.and_then(|index| video.tracks.iter().find(|item| item.index == index && item.format.is_some())).or_else(|| video.preferred_track(choices.russian_fallback)).cloned();
        let mut chosen = wanted(&video);
        // Read before, and left in the picture: to take them out it begins with the original.
        if choices.remove && let Some(read) = chosen.as_ref().filter(|track| track.was_read() && !video.cleaned()) {
            let original = if read.file.is_some() { Some(video.path.clone()) } else { video.original() };
            if let Some(original) = original {
                video = media::probe(original).await?;
                chosen = None;
                self.lock().looked.insert(video.fingerprint.clone(), Words::Picture);
            }
        }
        if chosen.is_none() {
            let known = self.lock().looked.get(&video.fingerprint).copied();
            let words = if let Some(words) = known { words } else { self.look_for_words(&video, stop.clone()).await };
            self.lock().words = words;
            if stopped() {
                return Err("Stopped. Nothing was changed.".into());
            }
            if words == Words::Picture || (words == Words::Unknown && !choices.listen) {
                video = self.picture(&video, burned::Options::of(choices.remove, choices.clean), &stop, options.root).await?;
            } else if choices.listen {
                heard::listen(self, &video, options.root, stop.clone()).await?;
                video.tracks = media::probe(video.path.clone()).await?.tracks;
                self.lock().video = Some(video.clone());
            } else {
                return Err(NOWHERE.into());
            }
            chosen = video.preferred_track(true).cloned();
        }
        let mut chosen = chosen.ok_or("No subtitles with text were found in this video.")?;
        if choices.clean && !video.cleaned() {
            let was = chosen.clone();
            video = self.picture(&video, burned::Options::cleaning(), &stop, options.root).await?;
            // A file beside the video belongs to the new one just as well.
            chosen = if was.file.is_some() { was } else { video.like(&was).ok_or("The cleaned video lost its subtitles.")? };
        }
        self.step(GREEK);
        let mut stopping = stop.clone();
        let run = self.translate_episode(&video, &chosen, previous.filter(|output| output.track == chosen.index), options);
        let output = tokio::select! {
            biased;
            _ = stopping.wait_for(|stop| *stop) => Err("Stopped. The lines that are translated are kept, and it goes on from there.".into()),
            output = run => output,
        };
        self.record_usage(options.root, &video, choices.budget_cents);
        let mut output = output?;
        output.dress(&video, choices)?;
        self.lock().output = Some(output.clone());
        let ready = choices.result == Made::Track && output.carried.is_some();
        if choices.result != Made::File && !ready {
            self.step(VIDEO);
            self.export(&video, &mut output, choices, choices.result, options.root, stop).await?;
        }
        Ok(())
    }

    /// Reads, clears or cleans the picture, and opens the video that came of it.
    async fn picture(&self, video: &Video, options: burned::Options, stop: &watch::Receiver<bool>, root: &Path) -> Result<Video, String> {
        self.step(PICTURE);
        let progress = |label: &str, done: f64| {
            self.progress(Progress { done: done.clamp(0.0, 1.0), total: Some(1.0), ..Progress::new(label) }, None);
        };
        let done = burned::run(video.path.clone(), options, root, stop.clone(), &progress).await?;
        let made = media::probe(done.path).await?;
        let mut session = self.lock();
        session.words = Words::of(&made);
        session.video = Some(made.clone());
        Ok(made)
    }

    /// Makes the video at the end.
    pub(super) async fn export(&self, video: &Video, output: &mut Output, choices: &Choices, made: Made, root: &Path, mut stop: watch::Receiver<bool>) -> Result<(), String> {
        let styled = output.dress(video, choices)?;
        match made {
            Made::File => {}
            Made::Track => {
                self.progress(Progress::new("Putting the subtitles into the video…"), None);
                let total = video.duration;
                output.carried = Some(
                    media::carry(video, &styled, &choices.look, &mut stop, |done| {
                        self.progress(Progress { done, total: (total > 0.0).then_some(total), ..Progress::new("Putting the subtitles into the video…") }, None);
                    })
                    .await?,
                );
            }
            Made::Burned => {
                let encoding = if choices.gpu { Encoding::Auto } else { Encoding::Cpu };
                output.burned = Some(
                    media::burn(video, &styled, encoding, choices.quality, root, &mut stop, |_, done| {
                        self.progress(Progress { done, total: (video.duration > 0.0).then_some(video.duration), ..Progress::new("Drawing the subtitles into the picture…") }, None);
                    })
                    .await?,
                );
            }
        }
        self.lock().output = Some(output.clone());
        Ok(())
    }

    async fn make_folder(&self, indices: Vec<usize>, stop: watch::Receiver<bool>, options: &JobOptions<'_>, agreed: bool) -> Result<(), String> {
        for index in indices {
            let path = {
                let mut session = self.lock();
                let path = session.select_episode(index)?;
                session.progress = Some(Progress::new("Looking at the video…"));
                session.set_stage(Stage::Running, None);
                path
            };
            let mut stopping = stop.clone();
            let video = tokio::select! {
                biased;
                _ = stopping.wait_for(|stop| *stop) => return self.cancel_folder_episode(),
                video = media::probe(path) => video,
            };
            let result = match video {
                Ok(video) => match video.spoken.check(agreed) {
                    Err(detail) => {
                        self.finish_episode(Stage::Skipped, Some(detail));
                        continue;
                    }
                    Ok(()) => {
                        {
                            let mut session = self.lock();
                            session.words = Words::of(&video);
                            session.video = Some(video.clone());
                        }
                        self.make_one(video, None, stop.clone(), options).await
                    }
                },
                Err(error) => Err(error),
            };
            if *stop.borrow() {
                return self.cancel_folder_episode();
            }
            match result {
                Ok(()) => self.finish_episode(Stage::Done, None),
                Err(error) if error == NOWHERE => self.finish_episode(Stage::Skipped, Some("No subtitles in the file or in the picture. Turn on “Listen when there are no subtitles” to do it anyway.".into())),
                Err(error) => {
                    self.finish_episode(Stage::Failed, Some(error.clone()));
                    // It would be the same for all that follow.
                    if ["Add a DeepSeek key", "DeepSeek rejected", "Couldn't reach", "DeepSeek is", "Groq", "There is not enough room"].iter().any(|start| error.starts_with(start)) || error.contains("insufficient credit") {
                        return Err(error);
                    }
                }
            }
        }
        Ok(())
    }
}

/// Whether what will be made fits beside the video, told before hours of work.
fn room(video: &Video, choices: &Choices) -> Result<(), String> {
    let size = std::fs::metadata(&video.path).map_or(0, |file| file.len());
    // A new picture is written nearly without loss, a burned one with a little.
    let hours = video.duration / 3600.0;
    let picture = if choices.remove || choices.clean { ((hours * 7.0 * f64::from(1 << 30)) as u64).max(size) } else { 0 };
    let end = match choices.result {
        Made::File => 0,
        Made::Track => picture.max(size),
        Made::Burned => ((hours * 5.0 * f64::from(1 << 30)) as u64).max(size),
    };
    let needed = picture + end;
    let folder = video.path.parent().unwrap_or(Path::new("."));
    match crate::game_saves::safety::free_space(folder) {
        Some(free) if needed > 0 && free < needed + SPARE => Err(format!("There is not enough room on this drive: it takes up to {} GB, and {} GB are free.", (needed + SPARE) >> 30, free >> 30)),
        _ => Ok(()),
    }
}

impl Video {
    /// The user's own video that one of MYLE's was made from, beside the folder it is in.
    fn original(&self) -> Option<PathBuf> {
        let output = self.path.parent().filter(|folder| media::is_output_folder(folder))?;
        let stem = self.path.file_stem()?.to_str()?;
        let source = super::episodes::source_stem(stem).to_lowercase();
        std::fs::read_dir(output.parent()?).ok()?.flatten().map(|entry| entry.path()).find(|path| super::known_kind(path) && path.file_stem().is_some_and(|name| name.to_string_lossy().to_lowercase() == source))
    }

    /// Made by an earlier cleaning.
    fn cleaned(&self) -> bool {
        self.path.file_stem().is_some_and(|stem| {
            let stem = stem.to_string_lossy().to_lowercase();
            stem.split('.').rev().take(2).any(|part| part == "clean")
        })
    }

    /// The track of this video that is the same as one of the video it was made from.
    fn like(&self, track: &Track) -> Option<Track> {
        self.tracks.iter().filter(|own| own.file.is_none() && own.format.is_some()).find(|own| own.language == track.language && own.title == track.title).or_else(|| self.preferred_track(true)).cloned()
    }
}

/// A picture of the open video, or of a folder's first one, with a line in Greek on it as the chosen look has it.
#[tauri::command]
pub(crate) async fn subtitle_translator_still(state: State<'_, SubtitleTranslator>, look: Look, line: String) -> Result<Option<String>, String> {
    let (open, first) = {
        let session = state.lock();
        (session.video.as_ref().map(|video| (video.path.clone(), video.duration, video.size)), session.folder.as_ref().and_then(|folder| folder.first().map(Path::to_owned)))
    };
    let (path, duration, size) = match (open, first) {
        (Some(video), _) => video,
        (None, Some(path)) => {
            let video = media::probe(path).await?;
            (video.path, video.duration, video.size)
        }
        (None, None) => return Ok(None),
    };
    let line: String = line.chars().take(120).collect();
    media::still(&path, duration, size, Some((&look, &line)), 960, &root()?).await.map(Some)
}

/// A small picture of an episode of the folder, for the list.
#[tauri::command]
pub(crate) async fn subtitle_translator_frame(state: State<'_, SubtitleTranslator>, index: usize) -> Result<String, String> {
    let path = state.lock().folder.as_ref().and_then(|folder| folder.playback().0.get(index).cloned()).ok_or("This episode is not in the folder list.")?;
    let video = media::probe(path).await?;
    media::still(&video.path, video.duration, video.size, None, 176, &root()?).await
}

/// What translating the open video costs, before it is started.
#[derive(Serialize)]
pub(crate) struct Cost {
    lines: usize,
    likely: f64,
    /// The least limit that lets it be finished.
    limit: f64,
    /// Nothing is known of its lines yet: worked out from how long it is.
    rough: bool,
}

#[tauri::command]
pub(crate) async fn subtitle_translator_cost(state: State<'_, SubtitleTranslator>, track: Option<u32>) -> Result<Option<Cost>, String> {
    let root = root()?;
    let Some(video) = state.lock().video.clone() else { return Ok(None) };
    let chosen = track.and_then(|index| video.tracks.iter().find(|item| item.index == index)).or_else(|| video.preferred_track(true)).filter(|track| track.format.is_some());
    let Some((track, format)) = chosen.and_then(|track| Some((track, track.format?))) else {
        // A film has about eleven lines a minute, and a line has cost this much so far.
        let lines = (video.duration / 60.0 * 11.0) as usize;
        let likely = lines as f64 * 0.000_028;
        return Ok(Some(Cost { lines, likely, limit: likely * 1.6 + 0.01, rough: true }));
    };
    let document = super::Document::parse(format, media::extract(&video, track, &root).await?)?;
    let language = track.source_language().unwrap_or(super::SourceLanguage::English);
    let (likely, limit) = super::translate::cost(&document, language, track.was_read(), &root);
    Ok(Some(Cost { lines: document.cues.len(), likely, limit, rough: false }))
}

#[cfg(test)]
mod tests {
    use super::super::document::{Document, Format};
    use super::super::{SourceLanguage, episodes, queue, translate};
    use super::*;

    fn choices(result: Made) -> Choices {
        Choices {
            budget_cents: 0,
            off_peak_only: false,
            groq_first: false,
            double_check: false,
            russian_fallback: true,
            remove: false,
            clean: false,
            listen: false,
            result,
            look: Look::default(),
            card: None,
            quality: Quality::Small,
            gpu: false,
        }
    }

    async fn ffmpeg(work: &Path, args: &[&str]) {
        let mut command = crate::apps::process::hidden(media::ffmpeg().unwrap());
        command.current_dir(work).args(["-y", "-nostdin", "-v", "error"]).args(args);
        media::capture(command, 4096, "Making a video for the test").await.unwrap();
    }

    #[test]
    fn the_page_and_this_speak_of_the_same_choices() {
        let said = r##"{"budgetCents":50,"offPeakOnly":false,"groqFirst":true,"doubleCheck":false,"russianFallback":true,"remove":true,"clean":false,"listen":false,"result":"track","look":{"kind":"anime","colour":"#D4537E","size":100,"height":5,"keepOwn":true},"card":null,"quality":"good","gpu":true}"##;
        let choices: Choices = serde_json::from_str(said).unwrap();
        assert!(choices.remove && !choices.clean && choices.result == Made::Track && choices.look == Look::default());
        assert_eq!(serde_json::to_string(&choices).unwrap(), said);
    }

    /// Every kind of source at once: a track of an MKV, one of an MP4, and a file beside a video.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "uses the installed FFmpeg"]
    async fn a_folder_of_every_kind_gets_greek_tracks_and_is_known_again() {
        let work = crate::test_dirs::temp_dir("subtitle-make");
        let folder = work.join("Show");
        std::fs::create_dir(&folder).unwrap();
        let srt = "1\n00:00:01,000 --> 00:00:01,500\nHello there, my old friend.\n\n2\n00:00:04,000 --> 00:00:05,000\n<i>Goodbye.</i>\n\n";
        std::fs::write(folder.join("words.srt"), srt).unwrap();
        let picture = ["-f", "lavfi", "-i", "testsrc2=s=640x360:r=24:d=6", "-f", "lavfi", "-i", "sine=d=6"];
        let sound = ["-metadata:s:a:0", "language=jpn", "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac"];
        ffmpeg(&folder, &[&picture[..], &["-i", "words.srt", "-map", "0", "-map", "1", "-map", "2", "-metadata:s:s:0", "language=eng", "-c:s", "srt"], &sound, &["Show - 01.mkv"]].concat()).await;
        ffmpeg(&folder, &[&picture[..], &["-i", "words.srt", "-map", "0", "-map", "1", "-map", "2", "-metadata:s:s:0", "language=eng", "-c:s", "mov_text"], &sound, &["Show - 02.mp4"]].concat()).await;
        ffmpeg(&folder, &[&picture[..], &["-map", "0", "-map", "1"], &sound, &["Show - 03.mp4"]].concat()).await;
        std::fs::rename(folder.join("words.srt"), folder.join("Show - 03.en.srt")).unwrap();
        let paths = episodes::scan(&folder).unwrap();
        assert_eq!(paths.len(), 3);
        for path in &paths {
            let video = media::probe(path.clone()).await.unwrap();
            let track = video.preferred_track(false).unwrap_or_else(|| panic!("no words for {}", path.display()));
            let document = Document::parse(Format::Srt, media::extract(&video, track, &work).await.unwrap()).unwrap();
            assert_eq!(document.cues.len(), 2);
            translate::seed_test_cues(&work, &document, SourceLanguage::English);
        }
        let job = SubtitleTranslator::default();
        let stop = {
            let mut session = job.lock();
            session.folder = Some(queue::Folder::new(folder.clone(), paths.clone()));
            session.begin("Looking at the video…").unwrap()
        };
        let choices = choices(Made::Track);
        let options = JobOptions { root: &work, choices: &choices, resume: true };
        job.make_folder(vec![0, 1, 2], stop, &options, false).await.unwrap();
        job.finish(None);
        assert_eq!(job.lock().error, None);
        for path in &paths {
            let stem = path.file_stem().unwrap().to_string_lossy();
            let made = media::probe(folder.join(format!("MYLE Output/{stem}.greek.mkv"))).await.unwrap();
            let greek = &made.tracks[0];
            assert_eq!((greek.language.as_str(), greek.title.as_str(), greek.codec.as_str()), ("ell", "Ελληνικά", "ass"));
            // The one of the MKV and the one of the MP4 come along.
            assert_eq!(made.tracks.iter().filter(|track| track.file.is_none()).count(), if stem.ends_with('3') { 1 } else { 2 });
            assert!((made.duration - 6.0).abs() < 0.2);
            let text = media::extract(&made, greek, &work).await.unwrap();
            // It has time to be read, and the fonts are in the video.
            assert!(text.contains("MYLE rim") && text.contains("0:00:01.00,0:00:02."), "{text}");
            assert!(media::is_translated(path));
        }
        assert_eq!(episodes::scan(&folder).unwrap(), paths, "what was made is no episode");
        let burned = {
            let mut session = job.lock();
            let path = session.select_episode(1).unwrap();
            assert_eq!(path, paths[1]);
            (session.video.clone().unwrap(), session.output.clone().unwrap(), session.begin("Again").unwrap())
        };
        let (video, mut output, stop) = burned;
        job.export(&video, &mut output, &choices, Made::Burned, &work, stop).await.unwrap();
        assert!(output.burned.unwrap().ends_with("MYLE Output/Show - 02.el.burned.mkv"));
        let still = media::still(&video.path, video.duration, video.size, Some((&choices.look, "Γεια σου")), 960, &work).await.unwrap();
        assert!(still.starts_with("data:image/jpeg;base64,") && still.len() > 5000);
    }

    /// `MYLE_TEST_VIDEO=<file>` with English in its picture, and `MYLE_TEST_MODELS=<folder with models>`.
    /// All steps on a video of your own; the lines are made up. It writes beside the video.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "makes a video of your own Greek, with the downloaded models"]
    async fn a_real_video_goes_through_all_the_steps() {
        let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name}"));
        let root = root().unwrap();
        std::fs::create_dir_all(root.join("models")).unwrap();
        for model in std::fs::read_dir(Path::new(&var("MYLE_TEST_MODELS")).join("models")).unwrap().flatten() {
            std::fs::copy(model.path(), root.join("models").join(model.file_name())).unwrap();
        }
        let begun = std::time::Instant::now();
        let say = |what: &str| println!("{:6.1}s {what}", begun.elapsed().as_secs_f64());
        let job = SubtitleTranslator::default();
        let original = media::probe(var("MYLE_TEST_VIDEO").into()).await.unwrap();
        let look: Look = std::env::var("MYLE_TEST_LOOK").map_or_else(|_| Look::default(), |look| serde_json::from_str(&look).unwrap());
        let choices = Choices { remove: std::env::var("MYLE_TEST_KEEP").is_err(), look, card: Some(serde_json::from_str(r#"{"text":"Μετάφραση: δοκιμή","at":2,"seconds":4}"#).unwrap()), ..choices(Made::Track) };
        let options = JobOptions { root: &root, choices: &choices, resume: false };
        let mut stop = {
            let mut session = job.lock();
            session.open(original.clone());
            session.begin("Getting ready…").unwrap()
        };
        let words = job.look_for_words(&original, stop.clone()).await;
        say(&format!("words: {words:?}"));
        assert_eq!(words, Words::Picture);
        // Without a key it comes as far as the translation, and keeps the new picture.
        let error = job.make_one(original.clone(), None, stop.clone(), &options).await.unwrap_err();
        say(&error);
        assert!(error.starts_with("Add a DeepSeek key"), "{error}");
        let made = job.lock().video.clone().unwrap();
        let track = made.preferred_track(false).unwrap();
        assert!(track.was_read());
        let document = Document::parse(Format::Ass, media::extract(&made, track, &root).await.unwrap()).unwrap();
        translate::seed_test_lines(&root, &document, SourceLanguage::English, true);
        job.finish(Some(error));
        stop = {
            let mut session = job.lock();
            session.open(original.clone());
            session.begin("Getting ready…").unwrap()
        };
        job.make_one(original, None, stop, &options).await.unwrap();
        job.finish(None);
        let output = job.lock().output.clone().unwrap();
        say(&format!("{} lines, {}", output.document.cues.len(), output.carried.as_ref().unwrap().display()));
        let video = job.lock().video.clone().unwrap();
        let stop = job.lock().begin("Again").unwrap();
        let mut output = output;
        job.export(&video, &mut output, &choices, Made::Burned, &root, stop).await.unwrap();
        say(&output.burned.unwrap().display().to_string());
    }
}
