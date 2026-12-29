//! The names and terms of a series, so that a hero is called the same in every
//! episode, and the lines somebody wrote by hand, which no new run may undo.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::State;

use super::document::{Cue, Document};
use super::translate::{TERMS, Term, Translation};
use super::{SubtitleTranslator, episodes, root};
use crate::game_saves::atomic;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct Name {
    source: String,
    greek: String,
    /// The user wrote it: it is never changed by a translation.
    #[serde(default)]
    own: bool,
}

fn digest(text: &str) -> String {
    crate::download::to_hex(&Sha256::digest(text.as_bytes()))
}

/// One file for each series; a film is a series of its own.
fn file(root: &Path, video: &Path) -> PathBuf {
    let stem = video.file_stem().unwrap_or_default().to_string_lossy();
    let stem = episodes::source_stem(&stem);
    let series = episodes::episode_of(stem).map_or_else(|| stem.to_lowercase(), |(series, ..)| series);
    root.join("series").join(format!("{}.json", digest(&series)))
}

fn read<T: serde::de::DeserializeOwned + Default>(file: &Path) -> T {
    std::fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

fn write(file: &Path, value: &impl Serialize) -> Result<(), String> {
    atomic::write(file, &serde_json::to_vec(value).map_err(|error| error.to_string())?)
}

/// What is settled for the series a video belongs to, the user's own first.
pub(super) fn terms(root: &Path, video: &Path) -> Vec<Term> {
    let mut names: Vec<Name> = read(&file(root, video));
    names.sort_by_key(|name| !name.own);
    names.into_iter().map(|Name { source, greek, .. }| Term { source, greek }).collect()
}

/// Takes over what a translation settled. What is there already stays as it is.
pub(super) fn learn(root: &Path, video: &Path, terms: &[Term]) {
    let file = file(root, video);
    let mut names: Vec<Name> = read(&file);
    let before = names.len();
    for Term { source, greek } in terms {
        if names.len() < TERMS && !names.iter().any(|name| name.source.eq_ignore_ascii_case(source)) {
            names.push(Name { source: source.clone(), greek: greek.clone(), own: false });
        }
    }
    if names.len() > before {
        let _ = write(&file, &names);
    }
}

/// Names from the page: what was changed or added there is the user's own from now on.
fn taken_over(before: &[Name], names: Vec<Name>) -> Result<Vec<Name>, String> {
    let mut kept: Vec<Name> = Vec::new();
    for name in names {
        let tidy = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let (source, greek) = (tidy(&name.source), tidy(&name.greek));
        if source.is_empty() && greek.is_empty() {
            continue;
        }
        if source.is_empty() || greek.is_empty() {
            return Err("Write each name in both languages.".into());
        }
        if source.len() > 80 || greek.len() > 120 {
            return Err(format!("“{}” is too long for a name.", source.chars().take(30).collect::<String>()));
        }
        if kept.iter().any(|other| other.source.eq_ignore_ascii_case(&source)) {
            return Err(format!("“{source}” is there twice."));
        }
        let own = before.iter().find(|name| name.source == source && name.greek == greek).is_none_or(|name| name.own);
        kept.push(Name { source, greek, own });
    }
    if kept.len() > TERMS {
        return Err(format!("A series can have up to {TERMS} names."));
    }
    Ok(kept)
}

fn open_video(state: &SubtitleTranslator) -> Result<PathBuf, String> {
    let session = state.lock();
    session.path().or_else(|| session.folder.as_ref()?.first()).map(Path::to_owned).ok_or_else(|| "Choose a video first.".into())
}

#[tauri::command(async)]
pub(crate) fn subtitle_translator_names(state: State<'_, SubtitleTranslator>) -> Result<Vec<Name>, String> {
    Ok(read(&file(&root()?, &open_video(&state)?)))
}

#[tauri::command(async)]
pub(crate) fn subtitle_translator_set_names(state: State<'_, SubtitleTranslator>, names: Vec<Name>) -> Result<Vec<Name>, String> {
    let file = file(&root()?, &open_video(&state)?);
    let names = taken_over(&read::<Vec<Name>>(&file), names)?;
    write(&file, &names)?;
    Ok(names)
}

/// Lines written by hand, by what they stand for: the time and the words of the source.
#[derive(Default, Deserialize, Serialize)]
#[serde(transparent)]
pub(super) struct Edits(BTreeMap<String, String>);

impl Edits {
    fn file(root: &Path, fingerprint: &str) -> PathBuf {
        root.join("edits").join(format!("{fingerprint}.json"))
    }

    fn key(cue: &Cue) -> String {
        digest(&format!("{}\n{}", cue.time, cue.masked))
    }

    pub(super) fn load(root: &Path, fingerprint: &str) -> Self {
        read(&Self::file(root, fingerprint))
    }

    pub(super) fn save(&self, root: &Path, fingerprint: &str) -> Result<(), String> {
        write(&Self::file(root, fingerprint), self)
    }

    pub(super) fn set(&mut self, cue: &Cue, text: Option<String>) {
        match text {
            Some(text) => self.0.insert(Self::key(cue), text),
            None => self.0.remove(&Self::key(cue)),
        };
    }

    pub(super) fn has(&self, cue: &Cue) -> bool {
        !self.0.is_empty() && self.0.contains_key(&Self::key(cue))
    }

    /// Puts them into a translation. None if there is nothing to put.
    pub(super) fn applied(&self, document: &Document, translation: &Translation) -> Option<Translation> {
        if self.0.is_empty() {
            return None;
        }
        let mut edited = translation.clone();
        let mut any = false;
        for (id, cue) in document.cues.iter().enumerate() {
            if let Some(text) = self.0.get(&Self::key(cue)).filter(|text| cue.restore(document.format, text).is_ok()) {
                edited.texts[id].clone_from(text);
                edited.unfinished.remove(&id);
                any = true;
            }
        }
        any.then_some(edited)
    }
}

#[cfg(test)]
mod tests {
    use super::super::document::Format;
    use super::*;

    fn name(source: &str, greek: &str, own: bool) -> Name {
        Name { source: source.into(), greek: greek.into(), own }
    }

    #[test]
    fn a_series_keeps_its_names_and_the_users_are_not_changed() {
        let root = crate::test_dirs::temp_dir("subtitle-series");
        let (first, second) = (Path::new(r"C:\Anime\Show - 01.mkv"), Path::new(r"D:\Else\Show - 02.clean.mkv"));
        let term = |source: &str, greek: &str| Term { source: source.into(), greek: greek.into() };
        learn(&root, first, &[term("Tanjiro", "Τανζίρο")]);
        learn(&root, second, &[term("tanjiro", "Τάντζιρο"), term("Hashira", "Χασίρα")]);
        assert_eq!(terms(&root, first), [term("Tanjiro", "Τανζίρο"), term("Hashira", "Χασίρα")]);
        assert!(terms(&root, Path::new(r"C:\Anime\Other - 01.mkv")).is_empty());
        let before: Vec<Name> = read(&file(&root, first));
        let names = taken_over(&before, vec![name("Tanjiro", "Τανζίρο", false), name(" Hashira ", "Στύλος", false), name("", " ", false)]).unwrap();
        assert_eq!(names, [name("Tanjiro", "Τανζίρο", false), name("Hashira", "Στύλος", true)]);
        write(&file(&root, first), &names).unwrap();
        learn(&root, first, &[term("Hashira", "Χασίρα")]);
        assert_eq!(terms(&root, second)[0], term("Hashira", "Στύλος"), "the user's own comes first and stays");
        for wrong in [vec![name("A", "", false)], vec![name("A", "Α", false), name("a", "Β", false)], vec![name(&"x".repeat(90), "Α", false)]] {
            assert!(taken_over(&before, wrong).is_err());
        }
    }

    #[test]
    fn lines_written_by_hand_come_back_after_a_new_run() {
        let root = crate::test_dirs::temp_dir("subtitle-edits");
        let text = "1\n00:00:01,000 --> 00:00:02,000\n<i>One</i>\n\n2\n00:00:03,000 --> 00:00:04,000\nTwo\n";
        let document = Document::parse(Format::Srt, text.into()).unwrap();
        let translation = super::super::translate::restore_texts(vec!["[[M0]]Ένα[[M1]]".into(), "Δύο".into()]);
        let mut edits = Edits::load(&root, "film");
        assert!(edits.applied(&document, &translation).is_none());
        edits.set(&document.cues[0], document.cues[0].format_plain(Format::Srt, "Ο ένας"));
        edits.save(&root, "film").unwrap();
        let edits = Edits::load(&root, "film");
        let edited = edits.applied(&document, &translation).unwrap();
        assert_eq!(edited.texts, ["[[M0]]Ο ένας[[M1]]", "Δύο"]);
        assert!(edits.has(&document.cues[0]) && !edits.has(&document.cues[1]));
    }
}
