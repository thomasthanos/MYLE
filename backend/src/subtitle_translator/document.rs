use serde::Serialize;

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Format {
    Ass,
    Srt,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Ass => "ass",
            Self::Srt => "srt",
        }
    }
}

pub(super) struct Document {
    pub format: Format,
    source: String,
    pub cues: Vec<Cue>,
}

pub(super) struct Cue {
    start: usize,
    end: usize,
    pub time: String,
    /// When it comes, and for how long.
    pub begin: f64,
    pub seconds: f64,
    pub masked: String,
    marks: Vec<String>,
}

fn timestamp(value: &str) -> Option<f64> {
    let mut fields = value.trim().rsplit(':');
    let seconds: f64 = fields.next()?.replace(',', ".").parse().ok()?;
    let minutes: u32 = fields.next()?.parse().ok()?;
    let hours: u32 = fields.next()?.parse().ok()?;
    (fields.next().is_none()
        && seconds.is_finite()
        && (0.0..60.0).contains(&seconds)
        && minutes < 60)
        .then_some(f64::from(hours) * 3600.0 + f64::from(minutes) * 60.0 + seconds)
}

impl Document {
    pub fn parse(format: Format, source: String) -> Result<Self, String> {
        let mut document = Self {
            format,
            source,
            cues: Vec::new(),
        };
        match format {
            Format::Ass => document.parse_ass()?,
            Format::Srt => document.parse_srt()?,
        }
        if document.cues.is_empty() {
            return Err("This track contains no translatable text.".into());
        }
        Ok(document)
    }

    fn parse_ass(&mut self) -> Result<(), String> {
        let mut events = false;
        let mut fields = Vec::new();
        let mut offset = 0;
        for line in self.source.split_inclusive('\n') {
            let content = line.trim_end_matches(['\r', '\n']);
            if content.starts_with('[') {
                events = content.trim().eq_ignore_ascii_case("[Events]");
            }
            if events {
                if let Some(format) = content.strip_prefix("Format:") {
                    fields = format.split(',').map(str::trim).collect();
                }
                if let Some(body) = content.strip_prefix("Dialogue:") {
                    if fields.last() != Some(&"Text") {
                        return Err("The ASS event format is missing its Text field.".into());
                    }
                    let values: Vec<_> = body.splitn(fields.len(), ',').collect();
                    let position = |name| fields.iter().position(|field| *field == name);
                    let times = position("Start")
                        .zip(position("End"))
                        .and_then(|(start, end)| Some((*values.get(start)?, *values.get(end)?)));
                    let Some(((start, end), text)) = times.zip(values.last()) else {
                        return Err("An ASS dialogue is missing its timing.".into());
                    };
                    if values.len() != fields.len() {
                        return Err("An ASS dialogue is missing fields.".into());
                    }
                    let end_offset = offset + content.len();
                    if let Some(cue) =
                        Cue::new(self.format, text, end_offset - text.len(), start, end)?
                    {
                        self.cues.push(cue);
                    }
                }
            }
            offset += line.len();
        }
        Ok(())
    }

    fn parse_srt(&mut self) -> Result<(), String> {
        // FFmpeg exports SubRip in sequence, with a blank line between cues.
        let lines: Vec<_> = self
            .source
            .split_inclusive('\n')
            .scan(0, |offset, line| {
                let start = *offset;
                *offset += line.len();
                Some((start, line.trim_end_matches(['\r', '\n'])))
            })
            .collect();
        for block in lines
            .split(|(_, line)| line.trim().is_empty())
            .filter(|block| !block.is_empty())
        {
            let Some((timing_line, (start, end))) = block
                .iter()
                .enumerate()
                .find_map(|(i, (_, line))| line.split_once("-->").map(|times| (i, times)))
            else {
                return Err("A SubRip cue is missing its timing.".into());
            };
            let Some((text_start, _)) = block.get(timing_line + 1) else {
                continue;
            };
            let (last_start, last_line) = block[block.len() - 1];
            let text = &self.source[*text_start..last_start + last_line.len()];
            let end = end.split_whitespace().next().unwrap_or_default();
            if let Some(cue) = Cue::new(self.format, text, *text_start, start, end)? {
                self.cues.push(cue);
            }
        }
        Ok(())
    }

    pub fn render(&self, translations: &[String]) -> Result<String, String> {
        if translations.len() != self.cues.len() {
            return Err("The translation is missing subtitle cues.".into());
        }
        let mut output = String::new();
        let mut offset = 0;
        for (cue, text) in self.cues.iter().zip(translations) {
            output.push_str(&self.source[offset..cue.start]);
            output.push_str(&cue.restore(self.format, text)?);
            offset = cue.end;
        }
        output.push_str(&self.source[offset..]);
        Ok(output)
    }

    /// A cue's text with everything its format has in it.
    pub fn raw(&self, cue: &Cue) -> &str {
        &self.source[cue.start..cue.end]
    }

    pub fn recover_translations(&self, existing: String) -> Option<Vec<String>> {
        let existing = Self::parse(self.format, existing).ok()?;
        let texts: Vec<_> = existing.cues.into_iter().map(|cue| cue.masked).collect();
        let has_greek = texts.iter().any(|text| {
            text.chars().any(|c| {
                matches!(c, '\u{0370}'..='\u{03ff}' | '\u{1f00}'..='\u{1fff}') && c.is_alphabetic()
            })
        });
        // A MYLE export must match every timestamp, style and formatting tag of the source.
        (has_greek && self.render(&texts).ok()? == existing.source).then_some(texts)
    }
}

impl Cue {
    fn new(
        format: Format,
        text: &str,
        position: usize,
        start: &str,
        end: &str,
    ) -> Result<Option<Self>, String> {
        let start = start.trim();
        let end = end.trim();
        let Some((begin, finish)) = timestamp(start).zip(timestamp(end)) else {
            return Err("A subtitle cue has an invalid timestamp.".into());
        };
        if finish < begin {
            return Err("A subtitle cue ends before it starts.".into());
        }
        let (masked, marks, visible) = mask(format, text);
        Ok(visible.then(|| Self {
            start: position,
            end: position + text.len(),
            time: format!("{start} → {end}"),
            begin,
            seconds: finish - begin,
            masked,
            marks,
        }))
    }

    pub fn original(&self, format: Format) -> String {
        self.plain(format, &self.masked)
    }

    pub fn plain(&self, format: Format, text: &str) -> String {
        self.replace_marks(format, text, false).unwrap_or_default()
    }

    pub fn restore(&self, format: Format, text: &str) -> Result<String, String> {
        self.replace_marks(format, text, true)
    }

    /// Its marks are only line breaks, or stand before or after all of the words: they
    /// find their places in a translation that came back without them.
    pub fn has_simple_marks(&self) -> bool {
        let mut rest = self.masked.as_str();
        let mut before = 0;
        self.marks.iter().enumerate().all(|(i, mark)| {
            let Some((words, after)) = rest.split_once(&format!("[[M{i}]]")) else { return false };
            before += words.trim().len();
            rest = after;
            is_spacing_mark(mark) || before == 0 || visible_length(self.marks.iter().enumerate().fold(after.to_owned(), |text, (at, _)| text.replace(&format!("[[M{at}]]"), "")).trim()) == 0
        })
    }

    pub fn format_plain(&self, format: Format, text: &str) -> Option<String> {
        if !valid_visible(format, text) {
            return None;
        }
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if self.marks.is_empty() {
            return Some(text);
        }

        // Use the source's relative text lengths to place its markers at Greek word boundaries.
        let mut source = self.masked.as_str();
        let mut source_chars = 0;
        let mut offsets = Vec::with_capacity(self.marks.len());
        for i in 0..self.marks.len() {
            let (before, after) = source.split_once(&format!("[[M{i}]]"))?;
            source_chars += visible_length(before);
            offsets.push(source_chars);
            source = after;
        }
        source_chars += visible_length(source);

        let target_chars = visible_length(&text);
        let boundaries: Vec<_> = text
            .split(' ')
            .scan((0, 0), |(bytes, chars), word| {
                *bytes += word.len();
                *chars += visible_length(word);
                let boundary = (*bytes, *chars);
                *bytes += 1;
                Some(boundary)
            })
            .take_while(|(byte, _)| *byte < text.len())
            .collect();
        let mut formatted = String::new();
        let mut start = 0;
        let mut after_spacing = false;
        for (i, offset) in offsets.into_iter().enumerate() {
            let end = if offset == 0 {
                0
            } else if offset == source_chars {
                text.len()
            } else {
                boundaries
                    .iter()
                    .min_by_key(|(_, chars)| (chars * source_chars).abs_diff(offset * target_chars))
                    .map_or_else(
                        || {
                            if offset <= source_chars / 2 {
                                0
                            } else {
                                text.len()
                            }
                        },
                        |&(byte, _)| byte,
                    )
            };
            if start != end {
                formatted.push_str(after_break(&text[start..end], after_spacing));
                after_spacing = false;
            }
            formatted.push_str(&format!("[[M{i}]]"));
            after_spacing |= is_spacing_mark(&self.marks[i]);
            start = end;
        }
        formatted.push_str(after_break(&text[start..], after_spacing));
        Some(formatted)
    }

    fn replace_marks(
        &self,
        format: Format,
        mut text: &str,
        formatted: bool,
    ) -> Result<String, String> {
        let mut result = String::new();
        let mut has_text = false;
        for i in 0..=self.marks.len() {
            let (visible, rest) = if i < self.marks.len() {
                let expected = format!("[[M{i}]]");
                text.split_once(&expected)
                    .ok_or("DeepSeek changed subtitle formatting.")?
            } else {
                (text, "")
            };
            if !valid_visible(format, visible) {
                return Err("DeepSeek returned unexpected subtitle formatting.".into());
            }
            result.push_str(visible);
            has_text |= !visible.trim().is_empty();
            if let Some(mark) = self.marks.get(i) {
                if formatted {
                    result.push_str(mark);
                } else if is_spacing_mark(mark) {
                    result.push(' ');
                }
            }
            text = rest;
        }
        if !has_text {
            return Err("DeepSeek returned an empty subtitle cue.".into());
        }
        Ok(result)
    }
}

fn is_spacing_mark(mark: &str) -> bool {
    mark.starts_with(['\r', '\n']) || matches!(mark, "\\N" | "\\n" | "\\h")
}

fn after_break(text: &str, has_spacing_mark: bool) -> &str {
    if has_spacing_mark {
        text.strip_prefix(' ').unwrap_or(text)
    } else {
        text
    }
}

fn visible_length(text: &str) -> usize {
    text.chars().filter(|c| !c.is_whitespace()).count()
}

fn valid_visible(format: Format, text: &str) -> bool {
    !text.contains("[[M")
        && !text.chars().any(|c| {
            c.is_control()
                || match format {
                    Format::Ass => matches!(c, '{' | '}' | '\\'),
                    Format::Srt => matches!(c, '<' | '>' | '{' | '}'),
                }
        })
}

fn mask(format: Format, mut text: &str) -> (String, Vec<String>, bool) {
    let mut masked = String::new();
    let mut marks = Vec::new();
    let mut drawing = false;
    let mut has_text = false;
    while let Some(c) = text.chars().next() {
        let length = if c == '{' || (format == Format::Srt && c == '<') {
            let close = if c == '{' { '}' } else { '>' };
            let length = text.find(close).map_or(1, |i| i + 1);
            if format == Format::Ass && c == '{' {
                for tag in text[..length].split('\\').skip(1) {
                    if let Some(level) =
                        tag.strip_prefix('p').and_then(|tag| tag.as_bytes().first())
                        && level.is_ascii_digit()
                    {
                        drawing = *level != b'0';
                    }
                }
            }
            length
        } else if drawing {
            text.find('{').unwrap_or(text.len())
        } else if text.starts_with("[[M") {
            3
        } else if matches!(c, '\\' | '\r') && (format == Format::Ass || c == '\r') {
            if text.starts_with("\r\n")
                || ["\\N", "\\n", "\\h"]
                    .iter()
                    .any(|mark| text.starts_with(mark))
            {
                2
            } else {
                1
            }
        } else if c.is_control() || c == '}' || (format == Format::Srt && c == '>') {
            c.len_utf8()
        } else {
            masked.push(c);
            has_text |= !c.is_whitespace();
            text = &text[c.len_utf8()..];
            continue;
        };
        masked.push_str(&format!("[[M{}]]", marks.len()));
        marks.push(text[..length].to_owned());
        text = &text[length..];
    }
    (masked, marks, has_text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_marks_whose_place_is_plain_are_put_back_without_asking() {
        let text = "1\n00:00:01,000 --> 00:00:02,000\n<i>One line\nand another</i>\n\n2\n00:00:03,000 --> 00:00:04,000\nI <i>really</i> mean it\n\n3\n00:00:05,000 --> 00:00:06,000\nPlain\n\n";
        let document = Document::parse(Format::Srt, text.into()).unwrap();
        assert_eq!(document.cues.iter().map(Cue::has_simple_marks).collect::<Vec<_>>(), [true, false, true]);
        assert_eq!(document.cues[0].format_plain(Format::Srt, "Μία γραμμή κι άλλη μία").unwrap(), "[[M0]]Μία γραμμή[[M1]]κι άλλη μία[[M2]]");
    }

    #[test]
    fn ass_replaces_only_text_and_preserves_overlapping_cues_and_tags() {
        let header = "[Events]\r\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\r\n";
        let first = "Dialogue: 0,0:00:02.30,0:00:04.25,Default,,0,0,0,,";
        let second = "Dialogue: 1,0:00:03.10,0:00:05.00,Sign,,0,0,0,,";
        let source = format!(
            "{header}{first}{{\\i1}}Look, now\\NPlease{{\\i0}}\r\n{second}{{\\p1}}m 0 0 l 1 1\r\n"
        );
        let document = Document::parse(Format::Ass, source.clone()).unwrap();
        assert_eq!(document.cues.len(), 1);
        assert_eq!(document.cues[0].masked, "[[M0]]Look, now[[M1]]Please[[M2]]");
        let output = document
            .render(&["[[M0]]Κοίτα, τώρα[[M1]]Παρακαλώ[[M2]]".into()])
            .unwrap();
        assert_eq!(
            output,
            source
                .replace("Look, now", "Κοίτα, τώρα")
                .replace("Please", "Παρακαλώ")
        );
        assert!(document.render(&["Κοίτα".into()]).is_err());
    }

    #[test]
    fn subrip_preserves_line_breaks_and_timestamps() {
        let source = "1\n00:00:01,040 --> 00:00:02,800\n<i>Hi</i>\nAgain\n\n";
        let document = Document::parse(Format::Srt, source.into()).unwrap();
        let output = document
            .render(&["[[M0]]Γεια[[M1]][[M2]]Πάλι".into()])
            .unwrap();
        assert_eq!(
            output,
            source.replace("Hi", "Γεια").replace("Again", "Πάλι")
        );
    }
}
