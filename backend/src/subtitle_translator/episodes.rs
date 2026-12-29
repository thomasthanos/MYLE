use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::SystemTime;

use regex_lite::Regex;

use super::media;

struct EpisodeName {
    series: String,
    season: Option<u32>,
    number: u32,
}

static PATTERNS: LazyLock<[Regex; 4]> = LazyLock::new(|| {
    [
        r"(?i)^(?P<title>.+?)[\s_.-]+s(?P<season>\d{1,2})e(?P<number>\d{1,4})(?:[\s_.\[(-]|$)",
        r"(?i)^(?P<title>.+?)\s*[-–—]\s*(?P<number>\d{1,4})(?:\s*[-–—]\s*|\s*\[|\s*$)",
        r"(?i)^(?P<title>.+?)\[(?P<number>\d{1,4})(?:[_ ]of[_ ][^\]]+)?\]",
        r"(?i)^(?P<title>.+?)[\s_.-]+(?:episode|ep)[\s_.-]*(?P<number>\d{1,4})(?:[\s_.\[(-]|$)",
    ]
    .map(|pattern| Regex::new(pattern).expect("episode pattern"))
});

fn episode_name(path: &Path) -> Option<EpisodeName> {
    let stem = path.file_stem()?.to_str()?;
    let stem = stem
        .strip_prefix('[')
        .and_then(|value| value.split_once(']'))
        .map_or(stem, |(_, title)| title.trim_start());
    for pattern in PATTERNS.iter() {
        let Some(parts) = pattern.captures(stem) else {
            continue;
        };
        let title = parts
            .name("title")?
            .as_str()
            .trim_matches([' ', '-', '_', '.']);
        let series = title
            .replace('_', " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if series.is_empty() {
            return None;
        }
        let season = parts
            .name("season")
            .and_then(|value| value.as_str().parse().ok());
        let number = parts.name("number")?.as_str().parse().ok()?;
        return Some(EpisodeName {
            series,
            season,
            number,
        });
    }
    None
}

/// What an episode is known by in the list of watched ones: its series, season
/// and number, so it stays the same one when it is renamed, on another PC, or
/// as an export made from it. Any other video goes by its folder and name.
pub(super) fn watch_key(path: &Path) -> String {
    let stem = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    let source = stem.rsplit_once(".el.burned").map_or(stem.as_str(), |(source, _)| source);
    let source = source_stem(source);
    if let Some(name) = episode_name(Path::new(&format!("{source}.mkv")))
        && !matches!(name.series.as_str(), "episode" | "ep")
    {
        let season = name.season.map(|season| season.to_string()).unwrap_or_default();
        return format!("{}|{season}|{}", name.series, name.number);
    }
    let folder = path
        .parent()
        .filter(|folder| !media::is_output_folder(folder))
        .or_else(|| path.parent()?.parent())
        .and_then(Path::file_name)
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    format!("{folder}/{source}")
}

pub(super) fn short_path(path: &Path) -> Option<PathBuf> {
    let EpisodeName {
        series,
        season,
        number,
    } = episode_name(path)?;
    let kind = path.extension()?.to_str()?;
    let name = match season {
        Some(season) => format!("{series} - S{season:02}E{number:02}.{kind}"),
        None => format!("{series} - {number:02}.{kind}"),
    };
    let output = path.with_file_name(name);
    (!path
        .file_name()?
        .to_str()?
        .eq_ignore_ascii_case(output.file_name()?.to_str()?))
    .then_some(output)
}

fn natural(left: &str, right: &str) -> Ordering {
    let (left, right) = (left.to_lowercase(), right.to_lowercase());
    let parts = |text: &str| {
        text.char_indices()
            .scan(None, |last, (index, c)| {
                let digit = c.is_ascii_digit();
                let start = last.replace(digit) != Some(digit);
                Some(start.then_some(index))
            })
            .flatten()
            .chain(std::iter::once(text.len()))
            .collect::<Vec<_>>()
    };
    let (a, b) = (parts(&left), parts(&right));
    for (a, b) in a.windows(2).zip(b.windows(2)) {
        let (a, b) = (&left[a[0]..a[1]], &right[b[0]..b[1]]);
        let order = match (a.parse::<u64>(), b.parse::<u64>()) {
            (Ok(a), Ok(b)) => a.cmp(&b),
            _ => a.cmp(b),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    a.len().cmp(&b.len()).then_with(|| left.cmp(&right))
}

/// An export with the Greek subtitles drawn into its picture.
pub(super) fn is_burned(stem: &str) -> bool {
    stem.to_lowercase().rsplit_once(".el.burned").is_some_and(|(_, tail)| {
        tail.is_empty()
            || tail.strip_prefix('.').is_some_and(|number| {
                !number.is_empty() && number.bytes().all(|c| c.is_ascii_digit())
            })
    })
}

fn generated_video(stem: &str) -> bool {
    let lower = stem.to_lowercase();
    is_burned(stem) || enhanced_source(&lower).is_some() || made_source(&lower).is_some()
}

/// The name of the episode `stem` was made from, by an enhancement or by a work
/// on its picture, or `stem` itself.
pub(super) fn source_stem(stem: &str) -> &str {
    let lower = stem.to_lowercase();
    let mut source = lower.as_str();
    while let Some(shorter) = enhanced_source(source).or_else(|| made_source(source)) {
        source = shorter;
    }
    // What MYLE adds is plain ASCII: as long in either case.
    stem.len().checked_sub(lower.len() - source.len()).and_then(|length| stem.get(..length)).unwrap_or(stem)
}

/// What a video was made from whose subtitles were read (`.read`), whose picture
/// was cleaned (`.clean`), or that was given a Greek track (`.greek`).
fn made_source(stem: &str) -> Option<&str> {
    let (rest, last) = stem.rsplit_once('.')?;
    let (source, kind) = if !last.is_empty() && last.bytes().all(|c| c.is_ascii_digit()) { rest.rsplit_once('.')? } else { (rest, last) };
    (matches!(kind, "read" | "clean" | "greek") && !source.is_empty()).then_some(source)
}

/// A series (however its words are separated), a season and a number.
pub(super) type Episode = (String, u32, u32);

/// The episode a file is about, going by its name without the extension.
pub(super) fn episode_of(stem: &str) -> Option<Episode> {
    let name = episode_name(Path::new(&format!("{}.mkv", stem.to_lowercase())))?;
    let series = name.series.replace('.', " ");
    let series = series.split_whitespace().collect::<Vec<_>>().join(" ");
    Some((series, name.season.unwrap_or(1), name.number))
}

/// The episode a finished enhancement was made from: `Show - 01` for
/// `show - 01.enhanced.1080p.2`. `stem` is already lowercase.
fn enhanced_source(stem: &str) -> Option<&str> {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|c| c.is_ascii_digit());
    let (source, tail) = stem.rsplit_once(".enhanced.")?;
    let mut fields = tail.split('.');
    let height = fields.next()?.strip_suffix('p')?;
    (digits(height) && fields.next().is_none_or(digits) && fields.next().is_none())
        .then_some(source)
}

/// The finished enhancements of one episode folder.
#[derive(Default)]
pub(super) struct Enhanced(HashMap<String, PathBuf>);

impl Enhanced {
    /// Reads them from the disk, so exports of an earlier session count too.
    /// Unfinished ones are in a hidden working folder until they are complete.
    pub(super) fn find(folder: &Path) -> Self {
        let mut newest: HashMap<String, (SystemTime, PathBuf)> = HashMap::new();
        let beside = (!media::is_output_folder(folder)).then(|| folder.to_owned());
        for directory in media::output_locations(folder).chain(beside) {
            let Ok(entries) = std::fs::read_dir(directory) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if !path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("mkv"))
                {
                    continue;
                }
                let Some(stem) = path.file_stem().map(|s| s.to_string_lossy().to_lowercase())
                else {
                    continue;
                };
                let Some(source) = enhanced_source(&stem) else {
                    continue;
                };
                let Ok(metadata) = entry.metadata() else {
                    continue;
                };
                if !metadata.is_file() || metadata.len() == 0 {
                    continue;
                }
                let made = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                if newest.get(source).is_none_or(|(at, _)| *at < made) {
                    newest.insert(source.to_owned(), (made, path));
                }
            }
        }
        Self(
            newest
                .into_iter()
                .map(|(source, (_, path))| (source, path))
                .collect(),
        )
    }

    /// The newest enhancement of `video`.
    pub(super) fn of(&self, video: &Path) -> Option<&PathBuf> {
        self.0
            .get(&video.file_stem()?.to_string_lossy().to_lowercase())
    }
}

pub(super) fn scan(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let include_exports = media::is_output_folder(folder);
    for entry in std::fs::read_dir(folder).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_file())
            && super::known_kind(&path)
            && (include_exports
                || !path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .is_some_and(generated_video))
        {
            let order =
                episode_name(&path).map(|name| (name.season.unwrap_or_default(), name.number));
            files.push((order, path));
        }
    }
    files.sort_by(|(left, a), (right, b)| {
        match (left, right) {
            (Some(left), Some(right)) => left.cmp(right),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        }
        .then_with(|| natural(&a.to_string_lossy(), &b.to_string_lossy()))
        .then_with(|| a.cmp(b))
    });
    Ok(files.into_iter().map(|(_, path)| path).collect())
}

pub(super) fn rename_episode(from: &Path, to: &Path) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let folder = from.parent().ok_or("The episode has no folder.")?;
    if to.parent() != Some(folder) {
        return Err("The new name must stay in the episode folder.".into());
    }
    let old = from
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or("Invalid episode name.")?;
    let new = to
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or("Invalid short episode name.")?;
    let mut moves = Vec::new();
    let exports = media::output_locations(folder)
        .flat_map(|output| [output.join("Subtitles"), output.join("Previews"), output])
        .filter(|output| output != folder);
    for directory in std::iter::once(folder.to_path_buf()).chain(exports) {
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if directory != folder && error.kind() == std::io::ErrorKind::NotFound => {
                continue;
            }
            Err(error) => return Err(error.to_string()),
        };
        for entry in entries {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let Some(tail) = name.strip_prefix(old).filter(|tail| tail.starts_with('.')) else {
                continue;
            };
            let ext = path
                .extension()
                .and_then(|ext| ext.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let is_sidecar = if directory == folder {
                matches!(ext.as_str(), "srt" | "ass" | "ssa" | "vtt" | "idx" | "sub")
            } else {
                (tail.starts_with(".el.") && matches!(ext.as_str(), "srt" | "ass")) || tail == ".heard.srt"
            };
            let is_export = ext == "mkv"
                && path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .is_some_and(generated_video);
            if (is_sidecar || is_export) && entry.file_type().is_ok_and(|kind| kind.is_file()) {
                moves.push((path.clone(), directory.join(format!("{new}{tail}"))));
            }
        }
    }
    // Move the video last. On failure roll back any sidecars already moved.
    moves.push((from.to_path_buf(), to.to_path_buf()));
    for (_, destination) in &moves {
        match destination.try_exists() {
            Ok(true) => {
                return Err(format!(
                    "The new name already exists: {}",
                    destination
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                ));
            }
            Ok(false) => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    for (index, (from, to)) in moves.iter().enumerate() {
        if let Err(error) = media::move_new(from, to) {
            let mut rollback_failures = Vec::new();
            for (original, renamed) in moves[..index].iter().rev() {
                if media::move_new(renamed, original).is_err() {
                    rollback_failures.push(renamed.display().to_string());
                }
            }
            return if rollback_failures.is_empty() {
                Err(format!("Could not rename this episode. {error}"))
            } else {
                Err(format!(
                    "Could not rename this episode. Could not restore: {}",
                    rollback_failures.join(", ")
                ))
            };
        }
    }
    Ok(moves)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_mixed_episode_names_numerically_and_excludes_burned_exports() {
        let root = crate::test_dirs::temp_dir("subtitle-episode-order");
        for name in [
            "Wangan Midnight - 10 - Dogfight [DarkDream].mkv",
            "Wangan_Midnight_[07_of_2x]_[ru_jp].mkv",
            "Wangan Midnight - 02 - Blackbird.mkv",
            "Wangan Midnight - 02.el.burned.2.mkv",
        ] {
            std::fs::write(root.join(name), []).unwrap();
        }
        let paths = scan(&root).unwrap();
        let names = paths
            .iter()
            .map(|path| {
                short_path(path)
                    .unwrap()
                    .file_name()
                    .unwrap()
                    .to_os_string()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            [
                "Wangan Midnight - 02.mkv",
                "Wangan Midnight - 07.mkv",
                "Wangan Midnight - 10.mkv"
            ]
        );
    }

    #[test]
    fn an_episode_is_known_by_the_same_key_wherever_and_whatever_it_is_called() {
        let key = |path: &str| watch_key(Path::new(path));
        let episode = key(r"C:\Anime\Wangan Midnight - 07.mkv");
        for same in [
            r"D:\Other\Wangan_Midnight_[07_of_2x]_[ru_jp].mkv",
            r"C:\Anime\[Group] wangan midnight - 07 - Title [x].mkv",
            r"C:\Anime\MYLE Output\Wangan Midnight - 07.enhanced.1080p.2.mkv",
            r"C:\Anime\Wangan Midnight - 07.el.burned.mkv",
        ] {
            assert_eq!(key(same), episode, "{same}");
        }
        assert_ne!(key(r"C:\Anime\Wangan Midnight - 08.mkv"), episode);
        assert_ne!(key(r"C:\A\Show S01E02.mkv"), key(r"C:\A\Show S02E02.mkv"));
        // A name that says nothing about the series needs its folder.
        assert_ne!(key(r"C:\One\Episode - 01.mkv"), key(r"C:\Two\Episode - 01.mkv"));
        assert_ne!(key(r"C:\One\01.mkv"), key(r"C:\Two\01.mkv"));
        assert_eq!(key(r"C:\One\Film.mkv"), key(r"D:\One\MYLE Output\Film.enhanced.1080p.mkv"));
    }

    #[test]
    fn the_newest_finished_enhancement_of_each_episode_is_found_on_disk() {
        let root = crate::test_dirs::temp_dir("subtitle-enhanced-exports");
        let output = media::output_folder(&root);
        std::fs::create_dir_all(output.join(".myle-video-working")).unwrap();
        let save = |path: PathBuf, seconds: u64| {
            std::fs::write(&path, b"video").unwrap();
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(seconds))
                .unwrap();
            path
        };
        save(output.join("Σειρά - 01.enhanced.1440p.mkv"), 100);
        let newest = save(output.join("Σειρά - 01.enhanced.1080p.2.mkv"), 200);
        // An older export beside the episode, and things that are not finished exports.
        let beside = save(root.join("Σειρά - 02.enhanced.1080p.mkv"), 100);
        save(output.join(".myle-video-working/finished.mkv"), 300);
        save(output.join("Σειρά - 03.el.burned.mkv"), 300);
        std::fs::write(output.join("Σειρά - 04.enhanced.1080p.mkv"), []).unwrap();

        let found = Enhanced::find(&root);
        assert_eq!(found.of(&root.join("ΣΕΙΡΆ - 01.mkv")), Some(&newest));
        assert_eq!(found.of(&root.join("Σειρά - 02.mkv")), Some(&beside));
        assert_eq!(found.of(&root.join("Σειρά - 03.mkv")), None);
        assert_eq!(found.of(&root.join("Σειρά - 04.mkv")), None);
        // A missing folder has none.
        assert_eq!(Enhanced::find(&root.join("missing")).of(&newest), None);
        // They are exports, so importing the folder does not list them as episodes.
        assert!(scan(&root).unwrap().is_empty());
    }

    #[test]
    fn renames_exact_sidecars_and_refuses_to_replace_a_collision() {
        let root = crate::test_dirs::temp_dir("subtitle-rename-episode");
        let original = root.join("Wangan Midnight - 02 - Blackbird.mkv");
        let sidecar = original.with_extension("el.srt");
        let to = short_path(&original).unwrap();
        std::fs::write(&original, b"video").unwrap();
        std::fs::write(&sidecar, b"Greek subtitles").unwrap();
        std::fs::write(to.with_extension("el.srt"), b"existing").unwrap();
        assert!(rename_episode(&original, &to).is_err());
        assert!(original.is_file() && sidecar.is_file());
        assert_eq!(
            std::fs::read(to.with_extension("el.srt")).unwrap(),
            b"existing"
        );
        std::fs::remove_file(to.with_extension("el.srt")).unwrap();
        let nested = media::save_subtitles(
            &original,
            crate::subtitle_translator::document::Format::Ass,
            true,
            "Reviewed",
        )
        .unwrap();
        let export = media::output_folder(&root)
            .join(original.file_name().unwrap())
            .with_extension("el.burned.mkv");
        std::fs::write(&export, b"burned").unwrap();
        let nested_target =
            nested.with_file_name(to.with_extension("el.reviewed.ass").file_name().unwrap());
        std::fs::write(&nested_target, b"existing nested").unwrap();
        assert!(rename_episode(&original, &to).is_err());
        assert!(original.is_file() && sidecar.is_file() && nested.is_file() && export.is_file());
        std::fs::remove_file(&nested_target).unwrap();
        rename_episode(&original, &to).unwrap();
        assert_eq!(std::fs::read(nested_target).unwrap(), b"Reviewed");
        assert_eq!(
            std::fs::read(
                export.with_file_name(to.with_extension("el.burned.mkv").file_name().unwrap())
            )
            .unwrap(),
            b"burned"
        );
        assert_eq!(std::fs::read(&to).unwrap(), b"video");
        assert_eq!(
            std::fs::read(to.with_extension("el.srt")).unwrap(),
            b"Greek subtitles"
        );
    }
}
