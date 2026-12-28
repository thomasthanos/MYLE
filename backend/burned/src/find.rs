//! Finds subtitles that are drawn into the picture. Whatever is behind them
//! moves or changes; their strokes are thin, bright and dark around, and they
//! all come and go together. So each pixel notes since when it has been such a
//! stroke, and a subtitle is many pixels that began and ended at the same time.

use std::collections::{BTreeMap, VecDeque};

/// Strokes are thinner than this. Sizes are in pixels of a picture 720 high.
const WIDEST: usize = 15;
const BRIGHT: u8 = 118;
/// How much a stroke stands out from what is around it.
const ABOVE: u8 = 52;
/// How much darker than a stroke its outline is, a few pixels away.
const OUTLINE: u8 = 84;
/// Frames a pixel may drop out for (a flash, a compression hiccup).
const GAP: u32 = 2;
/// A subtitle stays for at least this many frames.
const SHORTEST: u32 = 8;
/// Pixels a subtitle has at the least: two or three letters.
const FEWEST: usize = 110;
/// How far apart the pixels of one subtitle begin or end, as it fades.
const TOGETHER: u32 = 4;
/// Every so many frames a picture is kept, to look at a subtitle once it has ended.
const KEEP_EVERY: u32 = 6;
const KEPT: usize = 50;
const BLOCK: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub width: usize,
    pub height: usize,
}

impl Size {
    pub fn pixels(self) -> usize {
        self.width * self.height
    }
}

/// Many strokes that came and went together.
pub struct Found {
    /// Its first and last frame, counted from 0.
    pub first: u32,
    pub last: u32,
    /// Its strokes: 1 for each pixel that is part of one.
    pub strokes: Vec<u8>,
    /// Pictures from its time, as they came in.
    pub pictures: Vec<Vec<u8>>,
}

pub struct Finder {
    size: Size,
    frame: u32,
    /// Since when each pixel has been part of a stroke.
    since: Vec<u32>,
    /// For how many more frames it may drop out.
    alive: Vec<u8>,
    strokes: Vec<u8>,
    ended: Vec<Run>,
    /// How many ended at each of the latest frames.
    counts: VecDeque<(u32, usize)>,
    kept: VecDeque<(u32, Vec<u8>)>,
    light: Vec<u8>,
    work: Work,
}

/// A pixel that was part of a stroke from one frame to another.
#[derive(Clone, Copy)]
struct Run {
    pixel: u32,
    from: u32,
    to: u32,
}

#[derive(Default)]
struct Work {
    a: Vec<u8>,
    b: Vec<u8>,
    /// The picture without its thin bright strokes.
    open: Vec<u8>,
    /// The darkest value near each pixel.
    low: Vec<u8>,
}

/// The least or greatest value within `reach` pixels to the right and down.
fn spread(from: &[u8], out: &mut Vec<u8>, copy: &mut Vec<u8>, Size { width, height }: Size, reach: usize, pick: impl Fn(u8, u8) -> u8 + Copy) {
    out.clear();
    out.extend_from_slice(from);
    let mut have = 1;
    while have < reach {
        // Each pass doubles what a pixel covers, across and then down.
        let step = have.min(reach - have);
        copy.clear();
        copy.extend_from_slice(out);
        for (to, line) in out.chunks_exact_mut(width).zip(copy.chunks_exact(width)) {
            for ((to, &near), &far) in to.iter_mut().zip(line).zip(&line[step..]) {
                *to = pick(near, far);
            }
        }
        for row in 0..height - step {
            let (upper, lower) = out.split_at_mut((row + step) * width);
            for (near, &far) in upper[row * width..(row + 1) * width].iter_mut().zip(&lower[..width]) {
                *near = pick(*near, far);
            }
        }
        have += step;
    }
}

/// Moves a result of `spread` by `by` pixels right and down.
fn shifted(from: &[u8], out: &mut Vec<u8>, size: Size, by: usize) {
    out.clear();
    out.resize(size.pixels(), 0);
    for row in by..size.height {
        out[row * size.width + by..(row + 1) * size.width].copy_from_slice(&from[(row - by) * size.width..(row - by + 1) * size.width - by]);
    }
}

/// Everything within `by` pixels of what is set, in each direction.
pub fn grow(from: &[u8], out: &mut Vec<u8>, copy: &mut Vec<u8>, size: Size, by: usize) {
    spread(from, out, copy, size, 2 * by + 1, u8::max);
    shifted(out, copy, size, by);
    std::mem::swap(out, copy);
}

impl Work {
    fn run(&mut self, light: &[u8], size: Size) {
        let Self { a, b, open, low } = self;
        spread(light, a, b, size, WIDEST, u8::min);
        shifted(a, b, size, WIDEST - 1);
        spread(b, open, a, size, WIDEST, u8::max);
        spread(light, a, b, size, 9, u8::min);
        shifted(a, low, size, 4);
    }
}

/// How far each pixel stands out from its surroundings as part of a thin bright stroke.
pub fn standing_out(light: &[u8], size: Size) -> Vec<u8> {
    let mut work = Work::default();
    work.run(light, size);
    light.iter().zip(&work.open).map(|(&light, &open)| light.saturating_sub(open)).collect()
}

/// The weakest of the three colours of each pixel: letters are white, and a
/// bright colour behind them is not. `picture` has one colour after the other.
pub fn whiteness(picture: &[u8], out: &mut Vec<u8>) {
    let pixels = picture.len() / 3;
    let (one, rest) = picture.split_at(pixels);
    let (two, three) = rest.split_at(pixels);
    out.clear();
    out.extend(one.iter().zip(two).zip(three).map(|((&one, &two), &three)| one.min(two).min(three)));
}

impl Finder {
    pub fn new(size: Size) -> Self {
        Self {
            size,
            frame: 0,
            since: vec![0; size.pixels()],
            alive: vec![0; size.pixels()],
            strokes: vec![0; size.pixels()],
            ended: Vec::new(),
            counts: VecDeque::new(),
            kept: VecDeque::new(),
            light: Vec::new(),
            work: Work::default(),
        }
    }

    /// Takes the next picture. What it finds ended a few frames before.
    pub fn next(&mut self, picture: &[u8]) -> Vec<Found> {
        // Counted from 1 in here: 0 is "never".
        self.frame += 1;
        let now = self.frame;
        whiteness(picture, &mut self.light);
        self.work.run(&self.light, self.size);
        for (((stroke, &light), &open), &low) in self.strokes.iter_mut().zip(&self.light).zip(&self.work.open).zip(&self.work.low) {
            *stroke = u8::from(light >= BRIGHT) & u8::from(light.saturating_sub(open) >= ABOVE) & u8::from(light.saturating_sub(low) >= OUTLINE);
        }
        let gone = now.saturating_sub(GAP + 1);
        let before = self.ended.len();
        // Most of the picture has no strokes: whole stretches are passed over at once.
        let blocks = self.strokes.chunks(BLOCK).zip(self.alive.chunks_mut(BLOCK)).zip(self.since.chunks_mut(BLOCK));
        for (block, ((strokes, alive), since)) in blocks.enumerate() {
            if strokes.iter().fold(0, |any, &stroke| any | stroke) | alive.iter().fold(0, |any, &alive| any | alive) == 0 {
                continue;
            }
            for (i, ((&stroke, alive), since)) in strokes.iter().zip(alive).zip(since).enumerate() {
                if stroke != 0 {
                    if *alive == 0 {
                        *since = now;
                    }
                    *alive = GAP as u8 + 1;
                } else if *alive > 0 {
                    *alive -= 1;
                    if *alive == 0 && gone + 1 - *since >= SHORTEST {
                        self.ended.push(Run { pixel: (block * BLOCK + i) as u32, from: *since, to: gone });
                    }
                }
            }
        }
        self.counts.push_back((gone, self.ended.len() - before));
        if now % KEEP_EVERY == 1 {
            let mut copy = if self.kept.len() >= KEPT { self.kept.pop_front().unwrap_or_default().1 } else { Vec::new() };
            copy.clear();
            copy.extend_from_slice(picture);
            self.kept.push_back((now, copy));
        }
        if self.counts.len() <= 2 * TOGETHER as usize + 1 {
            return Vec::new();
        }
        self.counts.pop_front();
        self.look()
    }

    /// Whatever was still there when the video ended.
    pub fn finish(mut self) -> Vec<Found> {
        let last = self.frame;
        for (pixel, (&from, &alive)) in self.since.iter().zip(&self.alive).enumerate() {
            if alive > 0 && last + 1 - from >= SHORTEST {
                self.ended.push(Run { pixel: pixel as u32, from, to: last });
            }
        }
        for run in &mut self.ended {
            if run.to + GAP + TOGETHER >= last {
                run.to = last;
            }
        }
        self.group(last)
    }

    /// Groups what ended around the frame in the middle of `counts`, if more
    /// ended there than just before and after.
    fn look(&mut self) -> Vec<Found> {
        let middle = TOGETHER as usize;
        let at = self.counts[middle].0;
        let around = |i: usize| self.counts.iter().skip(i.saturating_sub(1)).take(3).map(|(_, count)| count).sum::<usize>();
        let here = around(middle);
        let peak = (0..self.counts.len()).all(|i| if i < middle { around(i) < here } else { around(i) <= here });
        if peak && here >= FEWEST / 2 {
            return self.group(at);
        }
        if at.is_multiple_of(64) {
            self.ended.retain(|run| run.to + 4 * TOGETHER >= at);
        }
        Vec::new()
    }

    fn group(&mut self, at: u32) -> Vec<Found> {
        let mut found = Vec::new();
        loop {
            let near = |run: &Run| run.to.abs_diff(at) <= TOGETHER;
            let mut begun = BTreeMap::<u32, usize>::new();
            for run in self.ended.iter().filter(|run| near(run)) {
                *begun.entry(run.from).or_default() += 1;
            }
            let count = |from: u32| begun.range(from.saturating_sub(TOGETHER)..=from + TOGETHER).map(|(_, count)| count).sum::<usize>();
            let Some((from, pixels)) = begun.keys().map(|&from| (from, count(from))).max_by_key(|&(from, count)| (count, begun[&from])) else { break };
            if pixels < FEWEST {
                break;
            }
            let own = |run: &Run| near(run) && run.from.abs_diff(from) <= TOGETHER;
            let mut strokes = vec![0; self.size.pixels()];
            let (mut first, mut last) = (u32::MAX, 0);
            for run in self.ended.iter().filter(|run| own(run)) {
                strokes[run.pixel as usize] = 1;
                first = first.min(run.from);
                last = last.max(run.to);
            }
            self.ended.retain(|run| !own(run));
            found.push(Found { first: first - 1, last: last - 1, strokes, pictures: self.pictures(from, at) });
        }
        self.ended.retain(|run| run.to + TOGETHER > at);
        found
    }

    /// Some of the pictures between two frames, without the ends, where it may be fading.
    fn pictures(&self, first: u32, last: u32) -> Vec<Vec<u8>> {
        let within = |margin: u32| self.kept.iter().filter(move |(at, _)| (first + margin..=last.saturating_sub(margin)).contains(at)).collect::<Vec<_>>();
        let pictures = Some(within(3)).filter(|inner| !inner.is_empty()).unwrap_or_else(|| within(0));
        let every = pictures.len().div_ceil(12).max(1);
        pictures.into_iter().step_by(every).map(|(_, picture)| picture.clone()).collect()
    }
}
