//! Which strokes stand in lines of text, and which pixels a line covers.

use crate::find::{Found, Size, grow, standing_out, whiteness};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
}

impl Area {
    pub fn width(&self) -> usize {
        self.right - self.left
    }

    pub fn height(&self) -> usize {
        self.bottom - self.top
    }

    pub fn with(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    /// Larger by so much on each side, within the picture.
    pub fn grown(self, across: usize, down: usize, size: Size) -> Self {
        Self {
            left: self.left.saturating_sub(across),
            top: self.top.saturating_sub(down),
            right: (self.right + across).min(size.width),
            bottom: (self.bottom + down).min(size.height),
        }
    }

    /// How many rows both cover.
    fn shared_rows(&self, other: &Self) -> usize {
        self.bottom.min(other.bottom).saturating_sub(self.top.max(other.top))
    }
}

/// The separate marks, with how many pixels each has. Strokes that are almost
/// touching belong together.
fn marks(strokes: &[u8], Size { width, height }: Size) -> Vec<(Area, usize)> {
    let mut left = strokes.to_vec();
    let mut found = Vec::new();
    let mut open = Vec::new();
    for start in 0..left.len() {
        if std::mem::take(&mut left[start]) == 0 {
            continue;
        }
        open.push(start);
        let mut area = Area { left: width, top: height, right: 0, bottom: 0 };
        let mut pixels = 0;
        while let Some(at) = open.pop() {
            let (x, y) = (at % width, at / width);
            pixels += 1;
            area = area.with(Area { left: x, top: y, right: x + 1, bottom: y + 1 });
            for y in y.saturating_sub(1)..(y + 2).min(height) {
                for x in x.saturating_sub(2)..(x + 3).min(width) {
                    if std::mem::take(&mut left[y * width + x]) != 0 {
                        open.push(y * width + x);
                    }
                }
            }
        }
        found.push((area, pixels));
    }
    found
}

/// Without the letters that something bright behind them has become a part of. One that
/// reaches far out of its line would make two lines one, or too high to be one.
fn without_joined(letters: Vec<Area>) -> Vec<Area> {
    let joined = |letter: &Area| {
        let mut beside: Vec<usize> = letters
            .iter()
            // Drops and sparks are smaller than any letter.
            .filter(|other| *other != letter && other.height() >= 12 && other.left <= letter.right + 200 && letter.left <= other.right + 200 && letter.shared_rows(other) * 2 >= other.height())
            .map(Area::height)
            .collect();
        beside.sort_unstable();
        beside.len() >= 4 && letter.height() >= 2 * beside[beside.len() / 2] + 4
    };
    letters.iter().filter(|letter| !joined(letter)).copied().collect()
}

/// The lines of text among the strokes, from top to bottom.
pub fn lines(strokes: &[u8], size: Size) -> Vec<Area> {
    let marks = marks(strokes, size);
    let mut letters: Vec<Area> = marks
        .iter()
        .filter(|(area, pixels)| (8..=56).contains(&area.height()) && area.width() <= 90 && *pixels >= 10)
        .map(|(area, _)| *area)
        .collect();
    letters.sort_by_key(|area| area.left);
    let letters = without_joined(letters);
    let mut parts: Vec<(Area, usize)> = Vec::new();
    for letter in letters {
        let fits = |line: &Area| {
            line.shared_rows(&letter) * 2 >= line.height().min(letter.height())
                && letter.left <= line.right + line.height().max(20)
                && letter.height() <= line.height() * 2
                && line.height() <= letter.height() * 3
        };
        match parts.iter_mut().filter(|(line, _)| fits(line)).max_by_key(|(line, _)| line.right) {
            Some((line, count)) => {
                *line = line.with(letter);
                *count += 1;
            }
            None => parts.push((letter, 1)),
        }
    }
    // An ellipsis or a wide space splits a line: what stands in the same rows belongs together.
    let mut whole: Vec<(Area, usize)> = Vec::new();
    for (part, count) in parts {
        let same = whole.iter_mut().find(|(line, _)| {
            line.shared_rows(&part) * 5 >= line.height().min(part.height()) * 3 && part.left <= line.right + 3 * line.height().max(part.height())
        });
        match same {
            Some((line, all)) => {
                *line = line.with(part);
                *all += count;
            }
            None => whole.push((part, count)),
        }
    }
    let mut lines: Vec<Area> = whole
        .into_iter()
        .filter(|(line, count)| *count >= 3 && line.width() >= 2 * line.height() && line.height() <= 64)
        .map(|(line, _)| line)
        .collect();
    // The dots and commas at its ends.
    for (small, _) in marks.iter().filter(|(area, _)| area.height() < 8 && area.width() <= 40) {
        for line in &mut lines {
            if line.shared_rows(small) == small.height() && small.left <= line.right + 24 && small.right + 24 >= line.left {
                *line = line.with(*small);
            }
        }
    }
    lines.sort_by_key(|line| line.top);
    lines
}

/// The pixels a subtitle covers, as a cut-out of the picture that was looked at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cover {
    pub area: Area,
    /// 1 for each covered pixel of `area`.
    pub pixels: Vec<u8>,
}

/// How far a letter's outline and shadow reach.
const SHADOW: usize = 4;

/// What the lines of a subtitle cover, with outlines and shadows. Where the
/// letters are hard to tell from what is behind them, the whole line.
pub fn cover(found: &Found, lines: &[Area], size: Size) -> Option<Cover> {
    // Letters stay bright and their outlines dark in every picture; what moves behind them does neither.
    let mut darkest = vec![255; size.pixels()];
    let mut brightest = vec![0; size.pixels()];
    let mut light = Vec::new();
    for picture in &found.pictures {
        whiteness(picture, &mut light);
        for ((dark, bright), &light) in darkest.iter_mut().zip(&mut brightest).zip(&light) {
            *dark = light.min(*dark);
            *bright = light.max(*bright);
        }
    }
    let letters = standing_out(&darkest, size);
    let inverted: Vec<u8> = brightest.iter().map(|value| 255 - value).collect();
    let outlines = standing_out(&inverted, size);
    let (mut wide, mut copy) = (Vec::new(), Vec::new());
    let mut covered = vec![0u8; size.pixels()];
    // A line that was not found at all, above or below these: letters with an outline right beside them.
    let marked: Vec<u8> = outlines.iter().map(|&outline| u8::from(outline >= 40)).collect();
    grow(&marked, &mut wide, &mut copy, size, 2);
    let whole = lines.iter().map(|line| mirrored(*line, size).unwrap_or(*line)).reduce(Area::with)?;
    let high = lines.iter().map(Area::height).max()?;
    let around = whole.grown(0, high, size);
    for at in (around.top..around.bottom).flat_map(|y| y * size.width + around.left..y * size.width + around.right) {
        covered[at] = u8::from(letters[at] >= 40 && wide[at] != 0);
    }
    for line in lines {
        let near = mirrored(*line, size).unwrap_or(*line).grown(24, 5, size);
        let mut count = 0;
        for at in (near.top..near.bottom).flat_map(|y| y * size.width + near.left..y * size.width + near.right) {
            let on = found.strokes[at] != 0 || letters[at] >= 24 || outlines[at] >= 34;
            covered[at] |= u8::from(on);
            count += usize::from(on);
        }
        if count * 100 < line.width() * line.height() * 22 {
            for y in line.top..line.bottom {
                covered[y * size.width + line.left..y * size.width + line.right].fill(1);
            }
        }
    }
    grow(&covered, &mut wide, &mut copy, size, SHADOW);
    let rows = |y: &usize| wide[y * size.width..(y + 1) * size.width].contains(&1);
    let columns = |x: &usize| (0..size.height).any(|y| wide[y * size.width + x] != 0);
    let area = Area {
        left: (0..size.width).find(columns)?,
        top: (0..size.height).find(rows)?,
        right: (0..size.width).rev().find(columns)? + 1,
        bottom: (0..size.height).rev().find(rows)? + 1,
    };
    let pixels = (area.top..area.bottom).flat_map(|y| wide[y * size.width + area.left..y * size.width + area.right].iter().copied()).collect();
    Some(Cover { area, pixels })
}

/// Subtitles stand in the middle: where one end of a line was lost against the
/// background, the other says how far it goes.
pub fn mirrored(area: Area, size: Size) -> Option<Area> {
    let middle = size.width / 2;
    let reach = middle.checked_sub(area.left)?.max(area.right.checked_sub(middle)?);
    let whole = Area { left: middle.saturating_sub(reach), right: (middle + reach).min(size.width), ..area };
    (whole.width() > area.width() + 12 && whole.width() <= area.width() * 2).then_some(whole)
}

/// The same line with a little more at both ends, unless it fills the picture.
pub fn longer(area: Area, size: Size) -> Option<Area> {
    let more = area.grown(area.height() * 2, 0, size);
    (more != area).then_some(more)
}

/// The value at a place of the enlarged `area`, between the four pixels around it.
fn between(plane: &[u8], area: Area, size: Size, (x, across): (usize, usize), (y, down): (usize, usize)) -> f32 {
    let place = |at: usize, of: usize, length: usize| {
        let place = ((at as f32 + 0.5) * length as f32 / of as f32 - 0.5).clamp(0.0, (length - 1) as f32);
        (place as usize, (place as usize + 1).min(length - 1), place.fract())
    };
    let (x0, x1, right) = place(x, across, area.width());
    let (y0, y1, low) = place(y, down, area.height());
    let at = |x: usize, y: usize| f32::from(plane[(area.top + y) * size.width + area.left + x]);
    (at(x0, y0) * (1.0 - right) + at(x1, y0) * right) * (1.0 - low) + (at(x0, y1) * (1.0 - right) + at(x1, y1) * right) * low
}

/// A line of a picture as a reading network takes it: `high` pixels high, blue,
/// green and red after each other, from -1 to 1. With how wide it is.
pub fn enlarged(picture: &[u8], area: Area, size: Size, high: usize) -> (Vec<f32>, usize) {
    let width = (area.width() * high / area.height()).max(high);
    let mut values = Vec::with_capacity(3 * width * high);
    // The pictures have green, blue and red.
    for colour in [1, 0, 2] {
        let plane = &picture[colour * size.pixels()..(colour + 1) * size.pixels()];
        for y in 0..high {
            for x in 0..width {
                values.push(between(plane, area, size, (x, width), (y, high)) / 127.5 - 1.0);
            }
        }
    }
    (values, width)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_lost_one_end_reaches_as_far_on_the_other_side() {
        let size = Size { width: 1280, height: 300 };
        let area = |left, right| Area { left, right, top: 200, bottom: 230 };
        assert_eq!(mirrored(area(500, 700), size), Some(area(500, 780)));
        assert_eq!(mirrored(area(500, 779), size), None, "in the middle already");
        assert_eq!(mirrored(area(100, 200), size), None, "a line at one side is not half of one");
        assert_eq!(mirrored(area(620, 660), size), None);
    }

    /// A picture with bright letters that have a dark outline: bars, 3 wide and 20 high.
    fn picture(size: Size, behind: u8, letters: &[(usize, usize)]) -> Vec<u8> {
        let mut plane = vec![behind; size.pixels()];
        for &(left, top) in letters {
            for y in top - 2..top + 22 {
                plane[y * size.width + left - 2..y * size.width + left + 5].fill(10);
            }
            for y in top..top + 20 {
                plane[y * size.width + left..y * size.width + left + 3].fill(250);
            }
        }
        [&plane[..]; 3].concat()
    }

    #[test]
    fn a_letter_that_grew_together_with_the_picture_does_not_lose_the_line() {
        let size = Size { width: 640, height: 200 };
        let mut strokes = vec![0; size.pixels()];
        let mut bar = |left: usize, top: usize, bottom: usize| (top..bottom).for_each(|y| strokes[y * size.width + left..y * size.width + left + 3].fill(1));
        // One line, a smaller one below it, and a letter of the first that a collar behind it reaches down from.
        (0..20).for_each(|i| bar(220 + 10 * i, 120, if i == 8 { 174 } else { 140 }));
        (0..14).for_each(|i| bar(250 + 10 * i, 150, 164));
        let both = [Area { left: 220, top: 120, right: 413, bottom: 140 }, Area { left: 250, top: 150, right: 383, bottom: 164 }];
        assert_eq!(lines(&strokes, size), both);
        // Small things around it make no letter too high.
        let mut bar = |left: usize, top: usize, bottom: usize| (top..bottom).for_each(|y| strokes[y * size.width + left..y * size.width + left + 3].fill(1));
        (0..30).for_each(|i| bar(20 + 6 * i, 126, 134));
        assert_eq!(lines(&strokes, size)[0].right, 413);
    }

    #[test]
    fn a_line_is_covered_with_its_outline_and_also_the_end_that_was_not_found() {
        let size = Size { width: 640, height: 200 };
        // Letters from 220 to 420, and another line below; only the right half of the first was found.
        let line: Vec<_> = (0..20).map(|i| (220 + 10 * i, 120)).collect();
        let below: Vec<_> = (0..10).map(|i| (270 + 10 * i, 148)).collect();
        let shown = picture(size, 90, &[line.clone(), below].concat());
        let mut strokes = vec![0; size.pixels()];
        for &(left, top) in &line[10..] {
            for y in top..top + 20 {
                strokes[y * size.width + left..y * size.width + left + 3].fill(1);
            }
        }
        let found = Found { first: 0, last: 30, strokes, pictures: vec![shown; 3] };
        let lines = lines(&found.strokes, size);
        assert_eq!(lines, [Area { left: 320, top: 120, right: 413, bottom: 140 }]);
        let cover = cover(&found, &lines, size).unwrap();
        let on = |x: usize, y: usize| {
            let area = cover.area;
            (area.left..area.right).contains(&x) && (area.top..area.bottom).contains(&y) && cover.pixels[(y - area.top) * area.width() + x - area.left] == 1
        };
        assert!(on(411, 130) && on(230, 130) && on(231, 119), "both ends, with their outline");
        assert!(on(301, 158), "the line below");
        assert!(!on(100, 130) && !on(500, 130) && !on(320, 60) && !on(320, 185), "{:?}", cover.area);
    }
}
