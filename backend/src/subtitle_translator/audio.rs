//! Which videos are translated and enhanced, by the language they are spoken
//! in: Japanese ones always, English ones once the user agreed, no others.

use std::path::PathBuf;

use futures_util::{StreamExt, stream};
use serde::Serialize;
use tauri::State;

use super::{SubtitleTranslator, media};

/// How many videos are read at the same time before a run.
const AT_ONCE: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase", tag = "kind", content = "language")]
pub(super) enum Spoken {
    Japanese,
    English,
    /// The file does not say: only the user can tell.
    Unknown,
    /// Another language, as the file names it.
    Other(String),
}

impl Spoken {
    /// Goes by every audio track: a Japanese video with dubs is a Japanese one.
    pub(super) fn of<'a>(tracks: impl Iterator<Item = (&'a str, &'a str)>) -> Self {
        let rank = |spoken: &Self| match spoken {
            Self::Japanese => 0,
            Self::English => 1,
            Self::Unknown => 2,
            Self::Other(_) => 3,
        };
        tracks
            .map(|(language, title)| Self::track(language, title))
            .min_by_key(rank)
            .unwrap_or(Self::Unknown)
    }

    fn track(language: &str, title: &str) -> Self {
        let tag = language.trim().to_ascii_lowercase();
        match tag.split(['-', '_']).next().unwrap_or_default() {
            "ja" | "jpn" | "jp" => Self::Japanese,
            "en" | "eng" => Self::English,
            "" | "und" | "mul" | "mis" | "zxx" => {
                let title = title.to_lowercase();
                let says = |names: &[&str]| {
                    title
                        .split(|c: char| !c.is_alphanumeric())
                        .any(|word| names.contains(&word))
                };
                if says(&["japanese", "jpn", "jap", "японский"]) || title.contains("日本語") {
                    Self::Japanese
                } else if says(&["english", "eng"]) {
                    Self::English
                } else if says(&["russian", "rus"]) || title.contains("русск") {
                    Self::Other("rus".into())
                } else {
                    Self::Unknown
                }
            }
            other => Self::Other(other.into()),
        }
    }

    /// `agreed`: the user was asked about videos that are not Japanese.
    pub(super) fn check(&self, agreed: bool) -> Result<(), String> {
        match self {
            Self::Japanese => Ok(()),
            Self::English | Self::Unknown if agreed => Ok(()),
            Self::English => Err("Skipped: the audio is English. Start it again to confirm.".into()),
            Self::Unknown => {
                Err("Skipped: the file does not say its audio language. Start it again to confirm.".into())
            }
            Self::Other(language) => Err(format!(
                "Skipped: the audio is neither Japanese nor English ({language})."
            )),
        }
    }
}

#[derive(Serialize)]
pub(crate) struct SpokenVideo {
    name: String,
    spoken: Spoken,
}

/// The spoken language of what a run would take: the `selected` episodes of
/// the folder, or the open video. A file that cannot be read is left to the run.
#[tauri::command]
pub(crate) async fn subtitle_translator_spoken(
    state: State<'_, SubtitleTranslator>,
    selected: Option<Vec<usize>>,
) -> Result<Vec<SpokenVideo>, String> {
    let name = |path: &PathBuf| path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let paths: Vec<PathBuf> = {
        let session = state.lock();
        let Some(selected) = selected else {
            let video = session.video.as_ref().ok_or("Import a video first.")?;
            return Ok(vec![SpokenVideo { name: name(&video.path), spoken: video.spoken.clone() }]);
        };
        let folder = session.folder.as_ref().ok_or("Import a folder first.")?;
        let all = folder.playback().0;
        folder
            .choose_indices(Some(&selected))?
            .into_iter()
            .map(|index| all[index].clone())
            .collect()
    };
    let read = stream::iter(paths)
        .map(|path| async move { (name(&path), media::spoken(&path).await) })
        .buffered(AT_ONCE)
        .collect::<Vec<_>>()
        .await;
    Ok(read
        .into_iter()
        .filter_map(|(name, spoken)| Some(SpokenVideo { name, spoken: spoken.ok()? }))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(tracks: &[(&str, &str)]) -> Spoken {
        Spoken::of(tracks.iter().copied())
    }

    #[test]
    fn a_japanese_track_decides_whatever_dubs_there_are() {
        assert_eq!(of(&[("rus", "Dub"), ("eng", ""), ("jpn", "")]), Spoken::Japanese);
        assert_eq!(of(&[("und", "Japanese 2.0")]), Spoken::Japanese);
        assert_eq!(of(&[("ja-JP", "")]), Spoken::Japanese);
        assert_eq!(of(&[("rus", ""), ("eng", "")]), Spoken::English);
        assert_eq!(of(&[("", "English 5.1")]), Spoken::English);
    }

    #[test]
    fn what_the_file_does_not_say_is_unknown_and_another_language_is_named() {
        assert_eq!(of(&[]), Spoken::Unknown);
        assert_eq!(of(&[("und", "Stereo")]), Spoken::Unknown);
        // The untagged one may be the original.
        assert_eq!(of(&[("rus", ""), ("", "")]), Spoken::Unknown);
        assert_eq!(of(&[("ger", "Japanese style")]), Spoken::Other("ger".into()));
        assert_eq!(of(&[("", "Русский")]), Spoken::Other("rus".into()));
    }

    #[test]
    fn only_japanese_runs_without_asking_and_other_languages_never_run() {
        assert!(Spoken::Japanese.check(false).is_ok());
        for asks in [Spoken::English, Spoken::Unknown] {
            assert!(asks.check(false).is_err() && asks.check(true).is_ok());
        }
        assert!(Spoken::Other("ger".into()).check(true).is_err());
        assert_eq!(
            serde_json::to_value([Spoken::English, Spoken::Other("ger".into())]).unwrap(),
            serde_json::json!([{ "kind": "english" }, { "kind": "other", "language": "ger" }])
        );
    }
}
