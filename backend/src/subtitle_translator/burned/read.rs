//! Reads the lines that were found, with a small network made for it
//! (PaddleOCR's English one). It looks at the picture as it is.

use std::path::Path;

use myle_burned::lines::{enlarged, lines, longer, mirrored};
use myle_burned::script::Line;
use myle_burned::{Area, Found, Size};

use super::net::Net;

/// What the network can answer, one to a line; 0 is "nothing here" and the last a space.
const LETTERS: &str = include_str!("letters.txt");
/// The height the network reads at.
const HEIGHT: usize = 48;
/// Below this in one picture, the others are not worth a look.
const HOPELESS: f32 = 0.5;
/// From here on the other pictures would say the same.
const CERTAIN: f32 = 0.965;
/// From here on it is text, and worth a look at what may be missing of it.
const SURE_ENOUGH: f32 = 0.75;

pub(super) struct Reader {
    net: Net,
    letters: Vec<char>,
}

impl Reader {
    pub fn load(model: &Path) -> Result<Self, String> {
        let letters = LETTERS.lines().filter_map(|line| line.chars().next()).chain([' ']).collect();
        Ok(Self { net: Net::load(model, false)?, letters })
    }

    /// The lines of text in what was found, from top to bottom.
    pub fn read(&mut self, found: &Found, size: Size) -> Result<Vec<Line>, String> {
        if found.pictures.is_empty() {
            return Ok(Vec::new());
        }
        lines(&found.strokes, size).into_iter().map(|area| self.line(found, area, size)).collect()
    }

    fn line(&mut self, found: &Found, area: Area, size: Size) -> Result<Line, String> {
        let mut best = Line { area, text: String::new(), sure: 0.0 };
        let count = found.pictures.len();
        for at in [count / 2, count / 4, count * 3 / 4] {
            let picture = &found.pictures[at];
            for looked in std::iter::once(area).chain(mirrored(area, size)) {
                let line = self.look(picture, looked, size)?;
                if weight(&line) > weight(&best) {
                    best = line;
                }
            }
            // Its ends may have been lost against what is behind them: further out, for as long as there are more letters.
            while best.sure >= SURE_ENOUGH
                && let Some(further) = longer(best.area, size)
            {
                let line = self.look(picture, further, size)?;
                if letters(&line) < letters(&best) + 2 || weight(&line) <= weight(&best) {
                    break;
                }
                best = line;
            }
            if best.sure < HOPELESS || best.sure >= CERTAIN || count < 3 {
                break;
            }
        }
        Ok(best)
    }

    fn look(&mut self, picture: &[u8], area: Area, size: Size) -> Result<Line, String> {
        let (values, width) = enlarged(picture, area.grown(14, 3, size), size, HEIGHT);
        let answer = self.net.run(Vec::new(), &[("x", &[1, 3, HEIGHT as i64, width as i64], &values)])?;
        let choices = answer.shape.last().copied().unwrap_or(0) as usize;
        if choices == 0 {
            return Err("The model gave no answer.".into());
        }
        let (mut text, mut sure, mut before) = (String::new(), Vec::new(), 0);
        for step in answer.values.chunks_exact(choices) {
            let (choice, &likely) = step.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap_or((0, &0.0));
            if choice != 0 && choice != before {
                text.extend(self.letters.get(choice - 1));
                sure.push(likely);
            }
            before = choice;
        }
        let sure = sure.iter().sum::<f32>() / sure.len().max(1) as f32;
        Ok(Line { area, text: text.trim().to_string(), sure })
    }
}

fn letters(line: &Line) -> usize {
    line.text.chars().filter(|c| !c.is_whitespace()).count()
}

/// More letters count for a reading as long as each one is likely.
fn weight(line: &Line) -> f32 {
    letters(line) as f32 * (line.sure - HOPELESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_network_and_the_list_of_letters_agree() {
        // 438 answers: nothing, 436 letters, a space.
        assert_eq!(LETTERS.lines().filter_map(|line| line.chars().next()).count(), 436);
    }
}
