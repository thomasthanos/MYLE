//! How the Greek subtitles look. The plain file keeps what the translation is;
//! from it comes an ASS file with a look, for the player, for the video with a
//! Greek track and for the one that always shows them. The fonts are inside the
//! file, so it looks the same in each. Signs, songs and whatever a fansub put in
//! a place of its own stay as they are.

use serde::{Deserialize, Serialize};

use super::document::{Document, Format};
use super::media::ImageSize;

/// A letter's height at 100 %, of a picture 1080 high.
const LETTER: f64 = 58.0;
/// Greek letters somebody reads in a second.
const READ_PER_SECOND: f64 = 15.0;
const SHORTEST: f64 = 0.8;
const LONGEST: f64 = 7.0;
/// Between two subtitles, so that they do not run into each other.
const GAP: f64 = 0.08;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Kind {
    /// Round letters with two outlines, a dark and a coloured one.
    Anime,
    /// On a dark box with round corners.
    Box,
    /// Heavy black letters on white.
    Manga,
    /// White with a thin black outline.
    Clean,
}

struct Font {
    family: &'static str,
    file: &'static str,
    data: &'static [u8],
    /// The size ASS counts in for a letter one high: its line, from top to bottom.
    line: f64,
}

impl Kind {
    fn font(self) -> Font {
        match self {
            Self::Anime => Font { family: "MYLE Anime", file: "myleanime_0.ttf", data: include_bytes!("fonts/anime.ttf"), line: 1.395 },
            Self::Box => Font { family: "MYLE Soft Box", file: "mylesoftbox_0.ttf", data: include_bytes!("fonts/box.ttf"), line: 1.448 },
            Self::Manga => Font { family: "MYLE Manga", file: "mylemanga_0.ttf", data: include_bytes!("fonts/manga.ttf"), line: 1.448 },
            Self::Clean => Font { family: "MYLE Clean", file: "myleclean_0.ttf", data: include_bytes!("fonts/clean.ttf"), line: 1.505 },
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Look {
    kind: Kind,
    /// `#rrggbb`, for the outline or the box's edge.
    colour: String,
    /// In percent of the usual size.
    size: u32,
    /// How far above the bottom, in percent of the picture.
    height: u32,
    /// Fansubs with a look of their own keep it.
    keep_own: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self { kind: Kind::Anime, colour: "#D4537E".into(), size: 100, height: 5, keep_own: true }
    }
}

/// A line of the maker's own, at the top of the picture.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Card {
    text: String,
    /// When, and for how long, in seconds.
    at: f64,
    seconds: f64,
}

impl Look {
    fn letter(&self) -> f64 {
        LETTER * f64::from(self.size.clamp(50, 200)) / 100.0
    }

    /// ASS has blue first.
    fn colour(&self) -> String {
        let digits = self.colour.strip_prefix('#').filter(|digits| digits.len() == 6 && digits.bytes().all(|c| c.is_ascii_hexdigit())).unwrap_or("D4537E");
        format!("&H00{}{}{}", &digits[4..6], &digits[2..4], &digits[..2]).to_uppercase()
    }

    /// The fonts a file with this look needs, for a container that carries them itself.
    pub(super) fn font(&self) -> (&'static str, &'static [u8]) {
        let font = self.kind.font();
        (font.file, font.data)
    }
}

struct Event {
    start: f64,
    end: f64,
    text: String,
}

/// The lines of a translated file with a look. `own`: the file is a fansub's, whose look can stay.
pub(super) fn styled(format: Format, text: &str, own: bool, look: &Look, video: Option<ImageSize>, card: Option<&Card>) -> Result<String, String> {
    let keep = format == Format::Ass && own && look.keep_own;
    let (mut file, mut events) = match format {
        Format::Ass => taken_apart(text, own),
        Format::Srt => (blank(video), spoken(text)?),
    };
    longer(&mut events);
    // English that stays in the picture must stay readable.
    let least = (file.free_from / file.high * 100.0).ceil() as u32;
    let look = &Look { height: look.height.max(least), ..look.clone() };
    if keep {
        // Only the time changes.
        for event in &events {
            file.events.push(format!("Dialogue: {},{},{},{}", event.layer(), clock(event.start), clock(event.end), event.rest()));
        }
    } else {
        file.styles.push_str(&styles(look, &file));
        file.events.extend(drawn(&events, look, &file));
        file.fonts.push(look.kind.font());
    }
    if let Some(card) = card.filter(|card| !card.text.trim().is_empty() && card.seconds > 0.0 && card.at >= 0.0) {
        let clean = Look { kind: Kind::Clean, ..look.clone() };
        if keep || look.kind != Kind::Clean {
            file.fonts.push(clean.kind.font());
        }
        let (scale, font) = (file.high / 1080.0, clean.kind.font());
        file.styles.push_str(&format!(
            "Style: MYLE card,{},{:.1},&H00FFFFFF,&H00FFFFFF,&H50000000,&H50000000,0,0,0,0,100,100,0,0,3,{:.1},0,8,40,40,{:.0},1\n",
            font.family, 40.0 * scale * font.line, 12.0 * scale, 60.0 * scale
        ));
        file.events.push(format!("Dialogue: 5,{},{},MYLE card,,0,0,0,,{{\\fad(300,300)}}{}", clock(card.at), clock(card.at + card.seconds), plain(&card.text)));
    }
    Ok(file.written())
}

/// One line with a look, to see it on a picture.
pub(super) fn sample(look: &Look, line: &str, video: ImageSize) -> String {
    let mut file = blank(Some(video));
    file.styles.push_str(&styles(look, &file));
    file.events.extend(drawn(&[Event { start: 0.0, end: 36_000.0, text: line.replace('\n', "\\N") }], look, &file).into_iter().map(|line| line.replace(FADE, "")));
    file.fonts.push(look.kind.font());
    file.written()
}

const FADE: &str = "\\fad(90,90)";
const STYLE_FIELDS: &str = "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n";
const EVENT_FIELDS: &str = "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n";

/// An ASS file in parts: what it says of itself, its styles, and what is not spoken.
struct File {
    info: String,
    styles: String,
    events: Vec<String>,
    fonts: Vec<Font>,
    wide: f64,
    high: f64,
    /// How far up from the bottom the picture has subtitles of its own.
    free_from: f64,
}

fn blank(video: Option<ImageSize>) -> File {
    let size = video.unwrap_or(ImageSize { width: 1920, height: 1080 });
    File {
        info: format!("[Script Info]\nScriptType: v4.00+\nPlayResX: {}\nPlayResY: {}\nWrapStyle: 0\nScaledBorderAndShadow: yes\n\n", size.width, size.height),
        styles: format!("[V4+ Styles]\n{STYLE_FIELDS}"),
        events: Vec::new(),
        fonts: Vec::new(),
        wide: f64::from(size.width),
        high: f64::from(size.height),
        free_from: 0.0,
    }
}

impl File {
    fn written(&self) -> String {
        let mut out = format!("{}{}\n", self.info, self.styles);
        if !self.fonts.is_empty() {
            out.push_str("[Fonts]\n");
            for font in &self.fonts {
                out.push_str(&format!("fontname: {}\n{}\n", font.file, encoded(font.data)));
            }
        }
        out.push_str(&format!("[Events]\n{EVENT_FIELDS}{}\n", self.events.join("\n")));
        out
    }
}

/// A file as text, the way ASS wants it: three bytes in four characters.
fn encoded(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len() * 4 / 3 + data.len() / 58);
    let mut along = 0;
    for part in data.chunks(3) {
        let all = part.iter().enumerate().fold(0u32, |all, (at, &byte)| all | u32::from(byte) << (16 - 8 * at));
        for at in 0..=part.len() {
            out.push(char::from((all >> (18 - 6 * at) & 63) as u8 + 33));
            along += 1;
            if along % 80 == 0 {
                out.push('\n');
            }
        }
    }
    out
}

/// The cues of a SubRip file, with ASS's marks for slanted text.
fn spoken(text: &str) -> Result<Vec<Event>, String> {
    let document = Document::parse(Format::Srt, text.into())?;
    Ok(document
        .cues
        .iter()
        .map(|cue| {
            let mut text = String::new();
            for (at, part) in document.raw(cue).replace("\r\n", "\n").split('<').enumerate() {
                let (tag, rest) = if at == 0 { ("", part) } else { part.split_once('>').unwrap_or(("", part)) };
                match tag.to_ascii_lowercase().as_str() {
                    "i" => text.push_str("{\\i1}"),
                    "/i" => text.push_str("{\\i0}"),
                    _ => {}
                }
                text.push_str(&rest.replace(['{', '}', '\\'], " ").trim_end_matches('\n').replace('\n', "\\N"));
            }
            Event { start: cue.begin, end: cue.begin + cue.seconds, text }
        })
        .collect())
}

/// What a fansub shows in a place or a way of its own is no dialogue.
fn placed(text: &str) -> bool {
    let mut rest = text;
    while let Some((_, after)) = rest.split_once('{') {
        let (tags, after) = after.split_once('}').unwrap_or((after, ""));
        for tag in tags.split('\\').skip(1).map(str::trim) {
            let number = |name: &str| tag.strip_prefix(name).and_then(|rest| rest.trim().parse::<u32>().ok());
            if ["pos", "move", "org", "clip", "iclip", "k", "K", "fr", "fa", "t("].iter().any(|name| tag.starts_with(name)) || number("p").is_some_and(|p| p > 0) || number("an").is_some_and(|an| an > 3) || number("a").is_some_and(|a| a > 3) {
                return true;
            }
        }
        rest = after;
    }
    false
}

/// Whether a style's name says that it is not for what is spoken.
fn for_signs(name: &str) -> bool {
    let name = name.to_lowercase();
    ["sign", "title", "song", "kara", "lyric", "credit", "note", "typeset", "logo"].iter().any(|word| name.contains(word)) || name.split(|c: char| !c.is_alphabetic()).any(|word| matches!(word, "op" | "ed" | "ts" | "opening" | "ending"))
}

/// Takes an ASS file apart. Events that are spoken come second; the others stay in the file.
/// One that is nobody's `own` was read from a picture: all of it is spoken, or sung.
fn taken_apart(text: &str, own: bool) -> (File, Vec<Event>) {
    let mut file = File { info: String::new(), styles: String::new(), events: Vec::new(), fonts: Vec::new(), wide: 0.0, high: 0.0, free_from: 0.0 };
    let (mut section, mut fields, mut style_fields) = (String::new(), Vec::new(), Vec::new());
    let mut below = std::collections::HashMap::new();
    let mut events = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        if line.starts_with('[') {
            section = line.trim().to_lowercase();
            match section.as_str() {
                "[script info]" => file.info.push_str("[Script Info]\n"),
                "[v4+ styles]" | "[v4 styles]" => file.styles.push_str(&format!("{}\n", line.trim())),
                _ => {}
            }
            continue;
        }
        match section.as_str() {
            "[script info]" => {
                let value = |name: &str| line.strip_prefix(name).and_then(|rest| rest.trim().parse::<f64>().ok()).filter(|value| *value > 0.0);
                file.wide = value("PlayResX:").unwrap_or(file.wide);
                file.high = value("PlayResY:").unwrap_or(file.high);
                file.info.push_str(&format!("{line}\n"));
            }
            "[v4+ styles]" | "[v4 styles]" => {
                if let Some(format) = line.strip_prefix("Format:") {
                    style_fields = format.split(',').map(|field| field.trim().to_owned()).collect();
                } else if let Some(style) = line.strip_prefix("Style:") {
                    let values: Vec<&str> = style.split(',').map(str::trim).collect();
                    let value = |name: &str| style_fields.iter().position(|field| field == name).and_then(|at| values.get(at).copied());
                    if let Some(name) = value("Name") {
                        below.insert(name.to_owned(), !own || value("Alignment").and_then(|value| value.parse::<u32>().ok()).is_none_or(|value| value <= 3) && !for_signs(name));
                    }
                    // What was read and still stands in the picture is written on a box above it.
                    if !own && value("BorderStyle") == Some("3") {
                        file.free_from = value("MarginV").and_then(|value| value.parse().ok()).unwrap_or(0.0);
                    }
                }
                if !line.trim().is_empty() {
                    file.styles.push_str(&format!("{line}\n"));
                }
            }
            "[events]" => {
                if let Some(format) = line.strip_prefix("Format:") {
                    fields = format.split(',').map(|field| field.trim().to_owned()).collect();
                } else if let Some(body) = line.strip_prefix("Dialogue:") {
                    let values: Vec<&str> = body.splitn(fields.len().max(1), ',').collect();
                    let value = |name: &str| fields.iter().position(|field| field == name).and_then(|at| values.get(at).copied()).unwrap_or_default();
                    let times = seconds(value("Start")).zip(seconds(value("End")));
                    let words = value("Text");
                    let normal = format!("{},{},{},{},{},{},{},{}", value("Style").trim(), value("Name"), number(value("MarginL")), number(value("MarginR")), number(value("MarginV")), value("Effect"), words, "");
                    let normal = normal.strip_suffix(',').unwrap_or(&normal).to_owned();
                    let layer = number(value("Layer"));
                    match times {
                        Some((start, end)) if below.get(value("Style").trim().trim_start_matches('*')).copied().unwrap_or(true) && !placed(words) && value("Effect").trim().is_empty() => {
                            let sung = if !own && value("Style").trim() == "Lyrics" { "{\\i1}" } else { "" };
                            events.push(Event { start, end, text: format!("{layer}\u{1}{normal}\u{1}{sung}{words}") });
                        }
                        _ => file.events.push(format!("Dialogue: {layer},{},{},{normal}", value("Start").trim(), value("End").trim())),
                    }
                }
            }
            _ => {}
        }
    }
    // What a player takes when the file does not say.
    if file.high == 0.0 {
        (file.wide, file.high) = if file.wide == 0.0 { (384.0, 288.0) } else { (file.wide, file.wide * 0.75) };
    }
    if file.wide == 0.0 {
        file.wide = file.high * 4.0 / 3.0;
    }
    file.info.push('\n');
    (file, events)
}

fn number(value: &str) -> u32 {
    value.trim().parse().unwrap_or(0)
}

impl Event {
    /// The words alone, whatever the file it is from has beside them.
    fn words(&self) -> &str {
        self.text.rsplit('\u{1}').next().unwrap_or_default()
    }

    fn layer(&self) -> &str {
        self.text.split('\u{1}').next().filter(|_| self.text.contains('\u{1}')).unwrap_or("0")
    }

    /// Style, margins and words, as an ASS file had them.
    fn rest(&self) -> &str {
        self.text.split('\u{1}').nth(1).unwrap_or_default()
    }

    /// The words with only their line breaks and what is slanted.
    fn simple(&self) -> String {
        let mut out = String::new();
        let mut rest = self.words();
        while let Some((before, after)) = rest.split_once('{') {
            out.push_str(before);
            let (tags, after) = after.split_once('}').unwrap_or((after, ""));
            for tag in tags.split('\\').skip(1).map(str::trim) {
                if matches!(tag, "i1" | "i0") {
                    out.push_str(&format!("{{\\{tag}}}"));
                }
            }
            rest = after;
        }
        out.push_str(rest);
        out.replace("\\n", " ").replace("\\h", " ")
    }

    fn letters(&self) -> usize {
        without_marks(&self.simple()).chars().filter(|c| !c.is_whitespace()).count()
    }
}

fn without_marks(text: &str) -> String {
    text.replace("{\\i1}", "").replace("{\\i0}", "").replace("\\N", " ")
}

/// A line of somebody's own, without anything that ASS would take for a mark.
fn plain(text: &str) -> String {
    text.replace(['{', '}', '\\'], " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Lets lines that go too soon stay a little, if nothing else is said meanwhile.
fn longer(events: &mut [Event]) {
    let mut starts: Vec<f64> = events.iter().map(|event| event.start).collect();
    starts.sort_unstable_by(f64::total_cmp);
    for event in events {
        let wanted = (event.letters() as f64 / READ_PER_SECOND).clamp(SHORTEST, LONGEST);
        // The one after it, also if it begins before this one ends.
        let next = starts.get(starts.partition_point(|start| *start <= event.start + 0.001)).copied().unwrap_or(f64::MAX);
        event.end = event.end.max((event.start + wanted).min(next - GAP));
    }
}

fn styles(look: &Look, file: &File) -> String {
    let (scale, font) = (file.high / 1080.0, look.kind.font());
    let letter = look.letter() * scale;
    let (side, below) = (file.wide * 0.06, file.high * f64::from(look.height.min(80)) / 100.0);
    let style = |name: &str, fill: &str, edge: &str, outline: f64, shadow: f64| {
        format!(
            "Style: {name},{},{:.1},{fill},{fill},{edge},&H90000000,0,0,0,0,100,100,0,0,1,{:.2},{:.2},2,{side:.0},{side:.0},{below:.0},1\n",
            font.family,
            letter * font.line,
            letter * outline,
            letter * shadow
        )
    };
    let colour = look.colour();
    match look.kind {
        Kind::Anime => style("MYLE rim", &colour, &colour, 0.17, 0.0) + &style("MYLE", "&H00FFFFFF", "&H00331216", 0.095, 0.0),
        Kind::Manga => style("MYLE rim", &colour, &colour, 0.21, 0.0) + &style("MYLE", "&H00141414", "&H00FFFFFF", 0.14, 0.0),
        Kind::Clean => style("MYLE", "&H00FFFFFF", "&H00101010", 0.065, 0.03),
        Kind::Box => style("MYLE rim", "&H381C0C0D", &colour, 0.03, 0.0) + &style("MYLE", "&H00FFFFFF", "&H00FFFFFF", 0.0, 0.0),
    }
}

fn drawn(events: &[Event], look: &Look, file: &File) -> Vec<String> {
    if look.kind == Kind::Box {
        return boxes(events, look, file);
    }
    let mut lines = Vec::new();
    for (layer, style) in [(0, "MYLE rim"), (1, "MYLE")] {
        if layer == 0 && look.kind == Kind::Clean {
            continue;
        }
        for event in events {
            lines.push(format!("Dialogue: {layer},{},{},{style},,0,0,0,,{{\\q0{FADE}}}{}", clock(event.start), clock(event.end), event.simple()));
        }
    }
    lines
}

/// Lines on a box of their own size. Who speaks at the same time stands above.
fn boxes(events: &[Event], look: &Look, file: &File) -> Vec<String> {
    let scale = file.high / 1080.0;
    let (letter, line) = (look.letter() * scale, look.kind.font().line);
    let (pad, round) = (letter * 0.55, letter * 0.42);
    let mut order: Vec<&Event> = events.iter().collect();
    order.sort_by(|a, b| a.start.total_cmp(&b.start));
    // Until when each box stands, and how high it reaches.
    let mut standing: Vec<(f64, f64)> = Vec::new();
    let mut lines = Vec::new();
    for event in order {
        standing.retain(|(end, _)| *end > event.start + 0.02);
        let rows = wrapped(&event.simple(), file.wide * 0.8 / letter);
        let wide = rows.iter().map(|row| width(row)).fold(0.0, f64::max) * letter + 2.0 * pad;
        let high = rows.len() as f64 * letter * line * 0.84 + pad * 0.9;
        let below = standing.iter().map(|(_, top)| *top).fold(file.high * f64::from(look.height.min(80)) / 100.0, f64::max);
        standing.push((event.end, below + high + letter * 0.2));
        let (left, top) = ((file.wide - wide) / 2.0, file.high - below - high);
        let (r, w, h) = (round.min(high / 2.0), wide, high);
        // Four sides, and curves that are as good as quarters of a circle.
        let k = r * 0.4477;
        let shape = format!(
            "m {r:.1} 0 l {:.1} 0 b {:.1} 0 {w:.1} {k:.1} {w:.1} {r:.1} l {w:.1} {:.1} b {w:.1} {:.1} {:.1} {h:.1} {:.1} {h:.1} l {r:.1} {h:.1} b {k:.1} {h:.1} 0 {:.1} 0 {:.1} l 0 {r:.1} b 0 {k:.1} {k:.1} 0 {r:.1} 0",
            w - r, w - k, h - r, h - k, w - k, w - r, h - k, h - r
        );
        let (start, end) = (clock(event.start), clock(event.end));
        lines.push(format!("Dialogue: 0,{start},{end},MYLE rim,,0,0,0,,{{\\an7\\pos({left:.1},{top:.1}){FADE}\\p1}}{shape}"));
        lines.push(format!("Dialogue: 1,{start},{end},MYLE,,0,0,0,,{{\\an5\\pos({:.1},{:.1})\\q2{FADE}}}{}", file.wide / 2.0, top + high / 2.0, rows.join("\\N")));
    }
    lines
}

/// How wide a line is on the box, in letters' heights.
fn width(text: &str) -> f64 {
    static WIDTHS: std::sync::LazyLock<std::collections::HashMap<char, f64>> = std::sync::LazyLock::new(|| {
        include_str!("fonts/box-widths.txt")
            .lines()
            .filter_map(|line| line.split_once(' '))
            .filter_map(|(letter, width)| Some((char::from_u32(u32::from_str_radix(letter, 16).ok()?)?, width.trim().parse::<f64>().ok()? / 1000.0)))
            .collect()
    });
    without_marks(text).chars().map(|c| WIDTHS.get(&c).copied().unwrap_or(1.0)).sum()
}

/// Breaks a line that is too wide in two or more that are about as long as each other.
fn wrapped(text: &str, most: f64) -> Vec<String> {
    let mut rows = Vec::new();
    for line in text.split("\\N").map(str::trim).filter(|line| !line.is_empty()) {
        let parts = (width(line) / most).ceil().max(1.0);
        let goal = width(line) / parts;
        let mut row = String::new();
        for word in line.split_whitespace() {
            let longer = if row.is_empty() { word.to_owned() } else { format!("{row} {word}") };
            if !row.is_empty() && (width(&longer) > most || (width(&longer) - goal > goal - width(&row) && (rows.len() as f64) < parts - 1.0)) {
                rows.push(std::mem::replace(&mut row, word.to_owned()));
            } else {
                row = longer;
            }
        }
        rows.push(row);
    }
    rows
}

fn seconds(time: &str) -> Option<f64> {
    let mut parts = time.trim().rsplit(':');
    let seconds: f64 = parts.next()?.parse().ok()?;
    let minutes: f64 = parts.next()?.parse().ok()?;
    let hours: f64 = parts.next()?.parse().ok()?;
    Some(hours * 3600.0 + minutes * 60.0 + seconds)
}

fn clock(seconds: f64) -> String {
    let hundredths = (seconds.max(0.0) * 100.0).round() as u64;
    format!("{}:{:02}:{:02}.{:02}", hundredths / 360_000, hundredths / 6000 % 60, hundredths / 100 % 60, hundredths % 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRT: &str = "1\n00:00:01,000 --> 00:00:01,400\nΠρόσεχε, έρχεται από πίσω σου!\n\n2\n00:00:03,000 --> 00:00:04,000\n<i>Τι;</i>\n\n3\n00:00:04,100 --> 00:00:09,000\nΔύο\nγραμμές\n";
    const ASS: &str = "[Script Info]\nScriptType: v4.00+\nPlayResX: 640\nPlayResY: 360\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,Trebuchet MS,24,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,2,1,2,10,10,10,1\nStyle: Signs,Arial,20,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,2,1,2,10,10,10,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:01.30,Default,Ana,0,0,0,,{\\i1\\b1}Σκέφτομαι, άρα υπάρχω.\nDialogue: 0,0:00:05.00,0:00:06.00,Default,,0,0,0,,{\\pos(100,50)}Πινακίδα, με κόμμα\nDialogue: 2,0:00:05.00,0:00:06.00,Signs,,0,0,0,,Σταθμός\n";

    fn look(kind: Kind) -> Look {
        Look { kind, ..Look::default() }
    }

    fn events(file: &str) -> Vec<&str> {
        file.lines().filter(|line| line.starts_with("Dialogue:")).collect()
    }

    #[test]
    fn plain_subtitles_get_two_outlines_and_time_to_be_read() {
        let file = styled(Format::Srt, SRT, false, &look(Kind::Anime), None, None).unwrap();
        let events = events(&file);
        assert_eq!(events.len(), 6, "each line has a rim behind it");
        // 25 letters want 1.7 seconds, and the next line is far away.
        assert!(events[0].starts_with("Dialogue: 0,0:00:01.00,0:00:02.73,MYLE rim,") && events[3].starts_with("Dialogue: 1,0:00:01.00,0:00:02.73,MYLE,"), "{}", events[0]);
        assert!(events[1].contains("0:00:03.00,0:00:04.00") && events[1].ends_with("{\\i1}Τι;{\\i0}"), "{}", events[1]);
        assert!(events[2].contains("0:00:04.10,0:00:09.00") && events[2].ends_with("Δύο\\Nγραμμές"));
        assert!(file.contains("PlayResY: 1080") && file.contains("fontname: myleanime_0.ttf") && file.contains("&H007E53D4"));
        assert!(Document::parse(Format::Ass, file).is_ok());
    }

    #[test]
    fn a_fansub_keeps_its_look_unless_asked_and_its_signs_always() {
        let kept = styled(Format::Ass, ASS, true, &look(Kind::Anime), None, None).unwrap();
        assert!(!kept.contains("MYLE") && !kept.contains("[Fonts]"));
        assert!(kept.contains("Dialogue: 0,0:00:01.00,0:00:02.") && kept.contains("Default,Ana,0,0,0,,{\\i1\\b1}Σκέφτομαι, άρα υπάρχω."), "{kept}");
        let changed = styled(Format::Ass, ASS, true, &Look { keep_own: false, ..look(Kind::Anime) }, None, None).unwrap();
        for file in [&kept, &changed] {
            assert!(file.contains("Dialogue: 0,0:00:05.00,0:00:06.00,Default,,0,0,0,,{\\pos(100,50)}Πινακίδα, με κόμμα"));
            assert!(file.contains("Dialogue: 2,0:00:05.00,0:00:06.00,Signs,,0,0,0,,Σταθμός"));
        }
        assert!(changed.contains(",MYLE,,0,0,0,,{\\q0\\fad(90,90)}{\\i1}Σκέφτομαι, άρα υπάρχω."), "{changed}");
        assert_eq!(events(&changed).len(), 4);
    }

    #[test]
    fn what_was_read_from_a_picture_is_all_drawn_anew_and_stands_above_what_stays() {
        use myle_burned::{Area, Size, script::Subtitle};
        let subtitle = |first, text: &str, sung| Subtitle { first, last: first + 20, lines: vec![text.into()], sung, sure: 1.0, area: Area { left: 300, right: 900, top: 200, bottom: 230 } };
        let times: Vec<i64> = (0..100).map(|at| at * 40).collect();
        for (above, height) in [(false, 54), (true, 0)] {
            let read = myle_burned::script::write(&[subtitle(5, "Hello", false), subtitle(50, "La la", true)], &times, Size { width: 1920, height: 1080 }, above);
            let file = styled(Format::Ass, &read, false, &look(Kind::Clean), None, None).unwrap();
            let events = events(&file);
            assert!(events.len() == 2 && events.iter().all(|line| line.contains(",MYLE,")), "{events:?}");
            assert!(events[1].ends_with("{\\i1}♪ La la"), "{}", events[1]);
            let bottom: u32 = file.lines().find(|line| line.starts_with("Style: MYLE,")).unwrap().split(',').nth(21).unwrap().parse().unwrap();
            assert!(if above { bottom > 90 } else { bottom == height }, "{bottom}");
        }
    }

    #[test]
    fn boxes_fit_their_lines_and_do_not_cover_each_other() {
        let two = "1\n00:00:01,000 --> 00:00:05,000\nΜια πολύ μεγάλη γραμμή που δεν χωράει ποτέ σε μία σειρά της οθόνης όσο κι αν προσπαθήσεις να τη χωρέσεις\n\n2\n00:00:02,000 --> 00:00:04,000\nΝαι.\n";
        let file = styled(Format::Srt, two, false, &look(Kind::Box), None, None).unwrap();
        let events = events(&file);
        assert_eq!(events.len(), 4);
        assert_eq!(events[1].matches("\\N").count(), 1, "{}", events[1]);
        let top = |line: &str| line.split("\\pos(").nth(1).unwrap().split(')').next().unwrap().split(',').nth(1).unwrap().parse::<f64>().unwrap();
        assert!(top(events[2]) < top(events[0]), "the second stands above the first");
        assert!((width("Ναι.") - 2.0).abs() < 0.6, "{}", width("Ναι."));
    }

    #[test]
    fn a_card_shows_what_it_says_and_no_marks() {
        let card = Card { text: "Μετάφραση {\\b1}Ομάδα".into(), at: 600.0, seconds: 5.0 };
        let file = styled(Format::Srt, SRT, false, &look(Kind::Clean), None, Some(&card)).unwrap();
        assert!(file.contains("Dialogue: 5,0:10:00.00,0:10:05.00,MYLE card,,0,0,0,,{\\fad(300,300)}Μετάφραση b1 Ομάδα"));
        assert_eq!(file.matches("fontname:").count(), 1, "the font is there once");
        let none = Card { text: " ".into(), ..card };
        assert!(!styled(Format::Srt, SRT, false, &look(Kind::Clean), None, Some(&none)).unwrap().contains("card"));
    }

    #[test]
    fn files_are_written_as_ass_wants_them() {
        assert_eq!(encoded(b"abc"), "97*D");
        assert_eq!(encoded(b"a"), "91");
        assert!(encoded(&[7; 600]).lines().all(|line| line.len() <= 80));
        assert_eq!(Look { colour: "red; drop".into(), ..Look::default() }.colour(), "&H007E53D4");
    }
}
