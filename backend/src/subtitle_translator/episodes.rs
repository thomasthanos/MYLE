use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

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

pub(super) fn short_path(path: &Path) -> Option<PathBuf> {
    let EpisodeName {
        series,
        season,
        number,
    } = episode_name(path)?;
    let name = match season {
        Some(season) => format!("{series} - S{season:02}E{number:02}.mkv"),
        None => format!("{series} - {number:02}.mkv"),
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

fn generated_video(stem: &str) -> bool {
    let stem = stem.to_ascii_lowercase();
    stem.rsplit_once(".el.burned").is_some_and(|(_, tail)| {
        tail.is_empty()
            || tail.strip_prefix('.').is_some_and(|number| {
                !number.is_empty() && number.bytes().all(|c| c.is_ascii_digit())
            })
    }) || stem.rsplit_once(".enhanced.").is_some_and(|(_, tail)| {
        let mut fields = tail.split('.');
        fields
            .next()
            .and_then(|height| height.strip_suffix('p'))
            .is_some_and(|height| !height.is_empty() && height.bytes().all(|c| c.is_ascii_digit()))
            && fields.next().is_none_or(|number| {
                !number.is_empty() && number.bytes().all(|c| c.is_ascii_digit())
            })
            && fields.next().is_none()
    })
}

pub(super) fn scan(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(folder).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_file())
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("mkv"))
            && !path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .is_some_and(generated_video)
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
    for directory in [
        folder.to_path_buf(),
        media::output_folder(folder),
        media::subtitles_folder(folder),
        media::output_folder(folder).join("Previews"),
    ] {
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
                tail.starts_with(".el.") && matches!(ext.as_str(), "srt" | "ass")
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
