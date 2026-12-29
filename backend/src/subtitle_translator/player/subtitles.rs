//! Which subtitle file belongs to an episode that is about to play.

use std::cmp::Reverse;
use std::path::{Path, PathBuf};

use super::super::{episodes, media};

/// How well a file fits, best last: its kind (untagged, Greek, reviewed), the
/// very name of the video before another name of the same episode, its number,
/// and ASS before SRT.
type Rank = (u8, bool, u32, bool);

/// The names a video's subtitles can have.
struct Names {
    /// Its own, that of the episode an export was made from, and the short one.
    exact: Vec<String>,
    episode: Option<episodes::Episode>,
}

impl Names {
    fn of(video: &Path) -> Option<Self> {
        let own = video.file_stem()?.to_str()?;
        // The subtitles are already in its picture.
        if episodes::is_burned(own) {
            return None;
        }
        let source = episodes::source_stem(own);
        let short = episodes::short_path(&video.with_file_name(format!("{source}.mkv")));
        let short = short
            .as_deref()
            .and_then(Path::file_stem)
            .and_then(|stem| stem.to_str());
        Some(Self {
            exact: [Some(own), Some(source), short]
                .into_iter()
                .flatten()
                .map(str::to_lowercase)
                .collect(),
            episode: episodes::episode_of(source),
        })
    }

    fn rank(&self, path: &Path) -> Option<Rank> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        let ass = matches!(extension.as_str(), "ass" | "ssa");
        if !ass && extension != "srt" {
            return None;
        }
        let name = path.file_stem()?.to_str()?.to_lowercase();
        let (stem, kind, number) = greek(&name).unwrap_or((&name, 1, 0));
        let exact = self.exact.iter().any(|own| own == stem);
        let same_episode = || {
            (kind > 1 || !names_another_language(stem))
                && self.episode.is_some()
                && episodes::episode_of(stem) == self.episode
        };
        (exact || same_episode()).then_some((kind, exact, number, ass))
    }
}

/// `show - 01.el.reviewed.2` is the second review of `show - 01`: what comes
/// before the language, the kind and the number. `name` is lowercase.
fn greek(name: &str) -> Option<(&str, u8, u32)> {
    name.rmatch_indices('.').find_map(|(at, _)| {
        let mut fields = name[at + 1..].split('.');
        if !matches!(
            fields.next()?,
            "el" | "ell" | "gre" | "gr" | "greek" | "el-gr"
        ) {
            return None;
        }
        let (kind, number) = match fields.next() {
            Some("reviewed") => (3, fields.next().map_or(Some(1), |n| n.parse().ok())?),
            // Made from the newest of the others, with the look that was chosen.
            Some("styled") => (4, 1),
            Some(number) => (2, number.parse().ok()?),
            None => (2, 1),
        };
        fields
            .next()
            .is_none()
            .then_some((&name[..at], kind, number))
    })
}

/// Whether the name says it is something else than the Greek dialogue.
fn names_another_language(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, tag)| {
        matches!(tag.len(), 2 | 3) && tag.bytes().all(|c| c.is_ascii_alphabetic())
    }) || name.split(|c: char| !c.is_alphanumeric()).any(|word| {
        matches!(
            word,
            "eng"
                | "english"
                | "rus"
                | "russian"
                | "jpn"
                | "japanese"
                | "german"
                | "french"
                | "spanish"
                | "italian"
                | "portuguese"
                | "turkish"
                | "forced"
                | "signs"
                | "songs"
                | "commentary"
        )
    })
}

/// The best subtitles for `video`: among MYLE's own, beside it, and in `also`,
/// the folder the user last took some from.
pub(super) fn find(video: &Path, also: Option<&Path>) -> Option<PathBuf> {
    best(video, also, |_| true)
}

/// MYLE's newest translation of `video`, without a look: what the look is given to.
pub(in super::super) fn plain(video: &Path) -> Option<PathBuf> {
    let own = |path: &Path| path.parent().and_then(Path::parent).is_some_and(media::is_output_folder);
    best(video, None, |(kind, ..)| matches!(kind, 2 | 3)).filter(|path| own(path))
}

fn best(video: &Path, also: Option<&Path>, wanted: impl Fn(&Rank) -> bool) -> Option<PathBuf> {
    let folder = video.parent()?;
    let names = Names::of(video)?;
    let original = folder.parent().filter(|_| media::is_output_folder(folder));
    media::output_locations(folder)
        .map(|output| output.join("Subtitles"))
        .chain(std::iter::once(folder).chain(original).flat_map(|folder| {
            [
                folder.to_owned(),
                folder.join("Subs"),
                folder.join("Subtitles"),
            ]
        }))
        .chain(also.map(Path::to_owned))
        .enumerate()
        .filter_map(|(priority, folder)| Some((priority, std::fs::read_dir(folder).ok()?)))
        .flat_map(|(priority, entries)| {
            entries.flatten().map(move |entry| (priority, entry.path()))
        })
        .filter_map(|(priority, path)| {
            let rank = names.rank(&path).filter(&wanted)?;
            path.is_file().then_some(((rank, Reverse(priority)), path))
        })
        .max()
        .map(|(_, path)| path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: PathBuf) -> PathBuf {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "subtitle").unwrap();
        path
    }

    #[test]
    fn finds_reviewed_greek_exports_for_only_the_matching_episode() {
        let root = crate::test_dirs::temp_dir("player-subtitles");
        let nested = media::subtitles_folder(&root);
        let reviewed = write(nested.join("Wangan Midnight - 07.el.reviewed.2.ass"));
        write(nested.join("Wangan Midnight - 07.el.reviewed.ass"));
        write(nested.join("Wangan Midnight - 07.el.ass"));
        write(nested.join("Wangan Midnight - 08.el.reviewed.3.ass"));
        write(root.join("Wangan Midnight - 07 - Highway.srt"));
        let video = root.join("Wangan Midnight - 07 - Highway.mkv");
        assert_eq!(find(&video, None), Some(reviewed.clone()));
        let styled = write(nested.join("Wangan Midnight - 07.el.styled.ass"));
        assert_eq!((find(&video, None), plain(&video)), (Some(styled), Some(reviewed)));
        assert_eq!(find(&root.join("Wangan Midnight - 09.mkv"), None), None);
    }

    #[test]
    fn an_enhanced_export_has_the_subtitles_of_its_episode() {
        let root = crate::test_dirs::temp_dir("player-export-subtitles");
        let output = media::output_folder(&root);
        let greek = write(media::subtitles_folder(&root).join("Σειρά - 01 - Αρχή.el.ass"));
        let beside = write(root.join("Film.el.srt"));
        // The folder of the exports opened by itself.
        assert_eq!(
            find(&output.join("ΣΕΙΡΆ - 01 - Αρχή.enhanced.1080p.2.mkv"), None),
            Some(greek)
        );
        assert_eq!(
            find(&output.join("Film.enhanced.1440p.mkv"), None),
            Some(beside)
        );
        assert_eq!(
            find(&output.join("Σειρά - 02.enhanced.1080p.mkv"), None),
            None
        );
        // Greek is already in this picture.
        assert_eq!(
            find(&output.join("Σειρά - 01 - Αρχή.el.burned.mkv"), None),
            None
        );
    }

    #[test]
    fn another_name_of_the_same_episode_is_enough_but_never_another_language() {
        let root = crate::test_dirs::temp_dir("player-other-names");
        let video = root.join("The.Show.S01E02.1080p.WEB.x264-ONE.mkv");
        write(root.join("The Show S01E02 [English].srt"));
        write(root.join("The.Show.S01E02.720p.en.srt"));
        write(root.join("The.Show.S01E02.el.forced.srt"));
        write(root.join("The.Show.S02E02.el.srt"));
        write(root.join("Other.Show.S01E02.el.srt"));
        assert_eq!(find(&video, None), None);
        let plain = write(root.join("Subs").join("The.Show.S01E02.720p.HDTV-TWO.srt"));
        assert_eq!(find(&video, None), Some(plain));
        let greek = write(root.join("the_show - S01E02.el.srt"));
        assert_eq!(find(&video, None), Some(greek));
        let own = write(root.join("The.Show.S01E02.1080p.WEB.x264-ONE.el.srt"));
        assert_eq!(find(&video, None), Some(own));
    }

    #[test]
    fn the_folder_subtitles_were_taken_from_serves_the_other_episodes_too() {
        let root = crate::test_dirs::temp_dir("player-chosen-folder");
        let elsewhere = root.join("Downloads");
        let greek = write(elsewhere.join("Show - 02 - Title.gr.srt"));
        let video = root.join("Videos").join("Show - 02.mkv");
        assert_eq!(find(&video, None), None);
        assert_eq!(find(&video, Some(&elsewhere)), Some(greek));
    }
}
