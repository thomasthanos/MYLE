//! From lines that were read to subtitles: which of them are English, what
//! belongs together, and the file they are written to.

use crate::find::Size;
use crate::lines::{Area, Cover};

/// Below this, what was read is a guess.
const SURE: f32 = 0.8;

/// What a network read in one line.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub area: Area,
    pub text: String,
    /// How sure the network is of the letters, from 0 to 1.
    pub sure: f32,
}

/// What was read in the strokes that came and went together.
#[derive(Clone, Debug)]
pub struct Read {
    /// Its first and last frame.
    pub first: u32,
    pub last: u32,
    pub lines: Vec<Line>,
    pub cover: Option<Cover>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Subtitle {
    pub first: u32,
    pub last: u32,
    pub lines: Vec<String>,
    /// It stood after a note: somebody sings.
    pub sung: bool,
    pub area: Area,
    pub sure: f32,
}

/// The same subtitle again within so many frames is one that something interrupted.
const INTERRUPTED: u32 = 14;

/// Whether these are English words: letters that can be said together.
fn is_english(text: &str) -> bool {
    let (mut good, mut bad) = (0, 0);
    for word in text.split(|c: char| c.is_whitespace() || matches!(c, '.' | '…' | '—')).filter(|word| word.chars().any(char::is_alphanumeric)) {
        let size = word.chars().count();
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        let plain = word.chars().all(|c| c.is_ascii_alphabetic() || matches!(c, '\'' | '’' | '-'));
        let number = word.len() <= 5 && word.chars().all(|c| c.is_ascii_digit() || matches!(c, ',' | ':'));
        if plain || number { good += size } else { bad += size }
    }
    good >= 2 && good > 2 * bad
}

/// A line without the note before it, and with its dots as they were.
fn tidy(text: &str) -> (String, bool) {
    let text = text.trim();
    let notes = ['♪', '♫', '♬', '♩'];
    let mut sung = text.contains(notes);
    let mut rest = text.trim_matches(|c: char| notes.contains(&c) || c.is_whitespace());
    // The network has no notes: it takes one for a letter by itself.
    let note = |word: &str| {
        let letter = word.chars().count() == 1 && word.chars().all(|c| c.is_alphabetic() && !matches!(c, 'I' | 'A' | 'a' | 'O'));
        letter || word.chars().count() <= 2 && word.chars().any(|c| !c.is_alphanumeric() && !matches!(c, '.' | '…' | '!' | '?' | '-' | '\'' | '"' | '“' | '’' | ','))
    };
    if let Some((first, after)) = rest.split_once(' ')
        && (note(first) || first == "5" && after.starts_with(char::is_uppercase))
    {
        rest = after.trim_start();
        sung = true;
    }
    let mut out = String::new();
    let mut dots = 0;
    for c in rest.chars() {
        if c == '.' {
            dots += 1;
            continue;
        }
        out.push_str(ellipsis(dots));
        dots = 0;
        out.push(c);
    }
    out.push_str(ellipsis(dots));
    // A capital I by itself or before an apostrophe looks like a small L.
    let words = out.split_whitespace().map(|word| {
        let bare = word.trim_start_matches(|c: char| !c.is_alphanumeric());
        let alone = bare.trim_end_matches(|c: char| !c.is_alphanumeric()) == "l";
        if alone || bare.starts_with("l'") || bare.starts_with("l’") { word.replacen('l', "I", 1) } else { word.to_string() }
    });
    (words.collect::<Vec<_>>().join(" "), sung)
}

/// Two of three dots are often all that is read.
fn ellipsis(dots: usize) -> &'static str {
    match dots {
        0 => "",
        1 => ".",
        _ => "...",
    }
}

/// The English subtitles among everything that was read, in order.
pub fn subtitles(all: &[Read]) -> Vec<Subtitle> {
    let good = |line: &Line| line.sure >= SURE && is_english(&line.text);
    let clear = |line: &&Line| good(line) && line.text.chars().count() >= 12;
    // English and another language often stand below each other, and signs and
    // names stand elsewhere: the lines that were read best say what is usual.
    let mut heights: Vec<usize> = all.iter().flat_map(|read| &read.lines).filter(clear).map(|line| line.area.height()).collect();
    heights.sort_unstable();
    let usual = heights.get(heights.len() / 2).copied().unwrap_or(0);
    let places: Vec<Area> = all.iter().flat_map(|read| &read.lines).filter(clear).map(|line| line.area).collect();
    let known = |area: &Area| places.iter().filter(|place| beside(place, area)).count() * 20 >= places.len().min(100);
    let mut sorted: Vec<&Read> = all.iter().collect();
    sorted.sort_by_key(|read| (read.first, read.last));
    let mut out: Vec<Subtitle> = Vec::new();
    for read in sorted {
        let lines: Vec<&Line> = read
            .lines
            .iter()
            .filter(|line| good(line) && line.area.height() * 100 >= usual * 68 && (line.text.chars().count() >= 12 || known(&line.area)))
            .collect();
        let Some(area) = lines.iter().map(|line| line.area).reduce(Area::with) else { continue };
        let tidied: Vec<_> = lines.iter().map(|line| tidy(&line.text)).filter(|(text, _)| text.chars().any(char::is_alphanumeric)).collect();
        if tidied.is_empty() {
            continue;
        }
        let next = Subtitle {
            first: read.first,
            last: read.last,
            sung: tidied.iter().any(|(_, sung)| *sung),
            lines: tidied.into_iter().map(|(text, _)| text).collect(),
            area,
            sure: lines.iter().map(|line| line.sure).sum::<f32>() / lines.len() as f32,
        };
        // Two cannot stand in one place at one time: the other is a piece of it that came or went by itself.
        if let Some(before) = out.iter_mut().rev().take(6).find(|before| before.hides(&next)) {
            if next.letters().chars().count() > before.letters().chars().count() {
                *before = next;
            }
            continue;
        }
        let same = out.iter_mut().rev().take(4).find(|before| next.first <= before.last + INTERRUPTED && alike(&before.letters(), &next.letters()));
        match same {
            Some(before) => {
                let (first, last) = (before.first, before.last.max(next.last));
                if next.sure > before.sure {
                    *before = next;
                }
                (before.first, before.last) = (first, last);
            }
            None => out.push(next),
        }
    }
    out
}

fn beside(a: &Area, b: &Area) -> bool {
    (a.top + a.bottom).abs_diff(b.top + b.bottom) <= 14 && (a.left + a.right).abs_diff(b.left + b.right) <= 60
}

/// Of the lines that came and went together, those that are a subtitle: the ones
/// that were read, and what stands right above or below them, as another
/// language does. Something bright that only came with the same cut is not.
pub fn together(lines: &[Line], size: Size) -> Vec<Area> {
    let middle = |area: &Area| (area.left + area.right).abs_diff(size.width);
    let mut taken: Vec<Area> = lines.iter().filter(|line| line.sure >= SURE && is_english(&line.text)).map(|line| line.area).collect();
    if taken.is_empty() {
        // Nothing to go by but where subtitles are: in the middle.
        return lines.iter().map(|line| line.area).filter(|area| middle(area) * 12 <= size.width).collect();
    }
    let mut rest: Vec<Area> = lines.iter().map(|line| line.area).filter(|area| !taken.contains(area)).collect();
    loop {
        let next = rest.iter().position(|area| taken.iter().any(|line| next_to(line, area)));
        let Some(at) = next else { return taken };
        taken.push(rest.remove(at));
    }
}

/// Whether two lines follow each other, or one is a piece of the other's row.
fn next_to(line: &Area, other: &Area) -> bool {
    let apart = other.top.saturating_sub(line.bottom).max(line.top.saturating_sub(other.bottom));
    let over = line.right.min(other.right) > line.left.max(other.left);
    apart <= 18 && over && other.height() * 10 <= line.height() * 16
}

/// What to take out of the picture, and in which frames: all lines that stand
/// with a subtitle, also those in another language.
pub fn covers<'a>(all: &'a [Read], subtitles: &[Subtitle]) -> Vec<(u32, u32, &'a Cover)> {
    let known = |read: &Read| {
        subtitles.iter().any(|subtitle| read.first <= subtitle.last && subtitle.first <= read.last && read.lines.iter().any(|line| next_to(&subtitle.area, &line.area))) || read.lines.iter().any(|line| subtitles.iter().filter(|subtitle| beside(&subtitle.area, &line.area)).take(3).count() == 3)
    };
    all.iter().filter(|read| known(read)).filter_map(|read| Some((read.first, read.last, read.cover.as_ref()?))).collect()
}

impl Subtitle {
    /// Whether both stand in the same place for most of the time of the shorter one, with other words.
    fn hides(&self, other: &Self) -> bool {
        let together = self.last.min(other.last).saturating_sub(self.first.max(other.first));
        let shorter = (self.last - self.first).min(other.last - other.first);
        let rows = self.area.bottom.min(other.area.bottom).saturating_sub(self.area.top.max(other.area.top));
        let columns = self.area.right.min(other.area.right).saturating_sub(self.area.left.max(other.area.left));
        together * 2 > shorter && rows * 2 > self.area.height().min(other.area.height()) && columns > 0 && !alike(&self.letters(), &other.letters())
    }

    fn letters(&self) -> String {
        self.lines.iter().flat_map(|line| line.chars()).filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
    }
}

/// Whether two readings are of the same words: at most a fifth differs.
fn alike(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut corner = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.iter().enumerate() {
            let next = (corner + usize::from(x != y)).min(row[j] + 1).min(row[j + 1] + 1);
            corner = std::mem::replace(&mut row[j + 1], next);
        }
    }
    row[b.len()] * 5 <= a.len().max(b.len())
}

/// Hours, minutes, seconds and hundredths, as ASS has them.
fn clock(milliseconds: i64) -> String {
    let hundredths = (milliseconds.max(0) + 5) / 10;
    format!("{}:{:02}:{:02}.{:02}", hundredths / 360_000, hundredths / 6000 % 60, hundredths / 100 % 60, hundredths % 100)
}

/// The subtitles as an ASS file for a picture of `video` pixels. `times` has
/// each frame's time in milliseconds. `above`: the old ones stay in the picture,
/// so these stand above the highest of them, on a dark box.
pub fn write(subtitles: &[Subtitle], times: &[i64], video: Size, above: bool) -> String {
    // The usual size and place of what was read, on the height the video has.
    let scale = video.height as f64 / crate::LOOKED_HIGH as f64;
    let bottom = if above {
        // Not the very highest: one odd one would lift all of them.
        let mut tops: Vec<usize> = subtitles.iter().map(|subtitle| subtitle.area.top).collect();
        tops.sort_unstable();
        let highest = tops.get(tops.len() / 25).copied().unwrap_or(crate::LOOKED_PART);
        ((crate::LOOKED_PART - highest) as f64 + 10.0) * scale
    } else {
        36.0 * scale
    };
    let (border, outline) = if above { (3, 6.0) } else { (1, 2.4) };
    let style = |name: &str, italic: i32| {
        format!(
            "Style: {name},Arial,{:.0},&H00FFFFFF,&H00FFFFFF,&H00101010,&H80000000,0,{italic},0,0,100,100,0,0,{border},{:.1},0,2,{side:.0},{side:.0},{bottom:.0},1\n",
            40.0 * scale,
            outline * scale,
            side = 60.0 * scale,
        )
    };
    let mut out = format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {}\nPlayResY: {}\nWrapStyle: 0\nScaledBorderAndShadow: yes\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n{}{}\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        video.width,
        video.height,
        style("Default", 0),
        style("Lyrics", -1),
    );
    let step = times.windows(2).map(|pair| pair[1] - pair[0]).min().unwrap_or(40).clamp(1, 100);
    for (i, subtitle) in subtitles.iter().enumerate() {
        let Some(&start) = times.get(subtitle.first as usize) else { continue };
        let mut end = times.get(subtitle.last as usize + 1).copied().unwrap_or_else(|| times.last().map_or(start, |last| last + step));
        // One that fades out while the next comes in would push it up for a moment.
        if let Some(next) = subtitles.get(i + 1).and_then(|next| times.get(next.first as usize))
            && *next > start
            && *next < end
            && end - next <= 400
        {
            end = *next;
        }
        let text = subtitle.lines.join("\\N").replace(['{', '}', '\n', '\r'], " ");
        let style = if subtitle.sung { "Lyrics" } else { "Default" };
        out.push_str(&format!("Dialogue: 0,{},{},{style},,0,0,0,,{}{text}\n", clock(start), clock(end), if subtitle.sung { "♪ " } else { "" }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(top: usize, height: usize, text: &str, sure: f32) -> Line {
        let half = text.chars().count() * 7;
        Line { area: Area { left: 640 - half, right: 640 + half, top, bottom: top + height }, text: text.into(), sure }
    }
    fn read(first: u32, last: u32, lines: Vec<Line>) -> Read {
        Read { first, last, lines, cover: None }
    }
    fn texts(subtitles: &[Subtitle]) -> Vec<String> {
        subtitles.iter().map(|subtitle| subtitle.lines.join(" / ")).collect()
    }

    #[test]
    fn only_the_english_lines_are_taken_with_their_times() {
        let all = [
            read(200, 260, vec![line(184, 29, "I can't tell which of us", 0.98), line(223, 29, "is the demon.", 0.99), line(256, 16, "tlt t3use", 0.86)]),
            read(10, 80, vec![line(223, 29, "Would you make me your bride?", 0.99), line(256, 16, "mn3...n3.&528!", 0.65)]),
            read(90, 130, vec![line(100, 40, "Ill", 0.9)]),
            read(300, 330, vec![line(223, 29, "Papa!", 0.88)]),
            read(340, 390, vec![line(223, 29, "Wha she sa", 0.7)]),
        ];
        let found = subtitles(&all);
        assert_eq!(texts(&found), ["Would you make me your bride?", "I can't tell which of us / is the demon.", "Papa!"]);
        assert_eq!((found[0].first, found[0].last), (10, 80));
    }

    #[test]
    fn only_what_stands_with_the_words_goes_with_them() {
        let size = Size { width: 1280, height: 302 };
        let words = [line(184, 29, "Zenitsu... Inosuke...", 0.98), line(223, 29, "I'm sorry... thank you!", 0.98)];
        let below = line(256, 16, "mn3 528", 0.6);
        let collar = Line { area: Area { left: 560, right: 700, top: 60, bottom: 110 }, text: "L I".into(), sure: 0.4 };
        let earring = Line { area: Area { left: 420, right: 480, top: 170, bottom: 230 }, text: "".into(), sure: 0.0 };
        let all = [collar.clone(), words[0].clone(), words[1].clone(), below.clone(), earring];
        assert_eq!(together(&all, size), [words[0].area, words[1].area, below.area]);
        // Nothing was read: what stands in the middle.
        let side = Line { area: Area { left: 100, right: 300, top: 223, bottom: 252 }, text: "".into(), sure: 0.0 };
        assert_eq!(together(&[below.clone(), side], size), [below.area]);
        let cover = || Some(Cover { area: collar.area, pixels: Vec::new() });
        let reads = [Read { cover: cover(), ..read(10, 80, words.to_vec()) }, Read { cover: cover(), ..read(10, 80, vec![collar.clone()]) }, Read { cover: cover(), ..read(12, 78, vec![below]) }];
        assert_eq!(covers(&reads, &subtitles(&reads)).iter().map(|(first, ..)| *first).collect::<Vec<_>>(), [10, 12], "not the collar");
    }

    #[test]
    fn one_that_something_interrupted_is_one_subtitle_in_its_best_reading() {
        let all = [read(10, 40, vec![line(223, 29, "lf only, one more tine", 0.85)]), read(46, 90, vec![line(223, 29, "If only, one more time", 0.97)]), read(200, 240, vec![line(223, 29, "If only, one more time", 0.97)])];
        let found = subtitles(&all);
        assert_eq!(texts(&found), ["If only, one more time", "If only, one more time"]);
        assert_eq!((found[0].first, found[0].last), (10, 90), "said again later, it is another one");
    }

    #[test]
    fn a_piece_of_a_subtitle_is_not_another_one() {
        let all = [
            read(100, 200, vec![line(184, 29, "The biwa woman is mine. You run", 0.99), line(223, 29, "around like a fool and be the bait.", 0.98)]),
            read(150, 198, vec![line(223, 29, "round like a fool and be the bai", 0.9)]),
            read(210, 215, vec![line(223, 29, "giving ground...! P", 0.9)]),
            read(212, 260, vec![line(223, 29, "He's giving ground...! Push!", 0.99)]),
            read(262, 300, vec![line(223, 29, "I thought I was dead for sure...!", 0.99)]),
        ];
        assert_eq!(texts(&subtitles(&all)), ["The biwa woman is mine. You run / around like a fool and be the bait.", "He's giving ground...! Push!", "I thought I was dead for sure...!"]);
    }

    #[test]
    fn notes_and_dots_are_put_right() {
        assert_eq!(tidy("5 The little light you gave to me"), ("The little light you gave to me".into(), true));
        assert_eq!(tidy("5 brains, seven hearts"), ("5 brains, seven hearts".into(), false));
        assert_eq!(tidy("l'll go. ...l can't, but l will."), ("I'll go. ...I can't, but I will.".into(), false));
        assert_eq!(tidy("∫ One! Two!"), ("One! Two!".into(), true));
        assert_eq!(tidy("/5 Two blades, one road"), ("Two blades, one road".into(), true));
        assert_eq!(tidy("\"I will.\" ...So he said."), ("\"I will.\" ...So he said.".into(), false));
        assert_eq!(tidy("S If only, one more time"), ("If only, one more time".into(), true));
        assert_eq!(tidy("♪ calling each one"), ("calling each one".into(), true));
        assert_eq!(tidy("I can still fight."), ("I can still fight.".into(), false));
        assert_eq!(tidy("..You did well.."), ("...You did well...".into(), false));
        assert_eq!(tidy("No one is coming."), ("No one is coming.".into(), false));
        assert_eq!(tidy("9 whips. Two arms."), ("9 whips. Two arms.".into(), false));
        assert!(is_english("Get up. Tanjiro! No underling") && is_english("Wait...what?") && !is_english("mn3...n3.&528!"));
    }

    #[test]
    fn the_file_has_times_from_the_frames_and_keeps_clear_of_old_subtitles() {
        let all = [read(24, 47, vec![line(223, 29, "Take {this} with you", 0.99)]), read(46, 95, vec![line(184, 29, "S It is all I have", 0.99), line(223, 29, "of my mother", 0.99)])];
        let times: Vec<i64> = (0..96).map(|frame| frame * 1000 / 24).collect();
        let video = Size { width: 1920, height: 1080 };
        let file = write(&subtitles(&all), &times, video, false);
        assert!(file.contains("Dialogue: 0,0:00:01.00,0:00:01.92,Default,,0,0,0,,Take  this  with you\n"), "{file}");
        assert!(file.contains("Dialogue: 0,0:00:01.92,0:00:04.00,Lyrics,,0,0,0,,♪ It is all I have\\Nof my mother\n"), "{file}");
        assert!(file.contains(",2,90,90,54,1\n"));
        // 302 - 184 rows, and a little more, one and a half times as large.
        assert!(write(&subtitles(&all), &times, video, true).contains(",2,90,90,192,1\n"));
    }
}
