//! Takes letters out of a run of frames. What stood behind them is often in
//! another frame: before they came, after they went, or beside them once the
//! picture has moved. What no frame shows is painted by a network, which does it
//! a little differently in every frame, and that would flicker: so each frame
//! goes on from what stood there in the one before it, moved as the picture did.
//! Where it cannot be told how it moved, a frame stands for itself.
//!
//! It is done in two steps that can go on at the same time: the `Gatherer` looks
//! at the frames from the last one back, the `Cleaner` fills them from the first
//! one on, and is the one that waits for the network.

use std::collections::VecDeque;
use std::sync::Arc;

use crate::find::Size;
use crate::lines::{Area, Cover};
use crate::motion::{self, Moves, STEP, Sight};
use crate::picture::{Colours, Frame, Request, blend, enlarged, hole, place, request, shared};

/// How many frames wait at most for what later ones show, and how much memory they may take.
const WAITING: usize = 60;
const WAITING_BYTES: usize = 200 << 20;
/// Frames without letters are passed on so many at a time.
const CLEAN: usize = 12;
/// Fewer pixels than this are evened out from those around them.
const FEW: usize = 64;
/// How far around it is looked for how much lighter a picture became, in steps.
const WIDE: usize = 8;
/// How much of what stood there in the last frame stays, against what is new.
const STAYS: f32 = 0.88;
/// While the last frame tells it all, only every so many frames are painted.
const PAINTED_EVERY: i32 = 3;
/// What is known this surely need not be painted.
const SURE: f32 = 0.97;

/// The lower part of a picture, where letters are, with what is known behind them.
struct Layer {
    /// Brightness for each pixel, and the two colours for every four.
    light: Vec<u8>,
    colour: [Vec<u8>; 2],
    /// How surely each pixel is the picture's own: 255 where no letter was, 0 where it was painted.
    sure: Vec<u8>,
    /// Pixels, and fours of them, that nothing is known of.
    missing: [Vec<bool>; 2],
}

/// What covers a part of the picture, and how much of each pixel it takes.
struct Hole {
    /// Which ones they are, by where they lie.
    covers: Vec<usize>,
    much: Vec<f32>,
    /// The pixels that are covered at all.
    at: Vec<u32>,
    area: Area,
}

struct Waiting {
    frame: Frame,
    hole: Option<Arc<Hole>>,
    sight: Option<Arc<Sight>>,
    /// It shows the same as the last one that has a sight, and has the same letters.
    same: bool,
}

/// What stands in the covered pixels, in the order of `Hole::at`.
#[derive(Clone, Default)]
struct Fill {
    values: Vec<[f32; 3]>,
    /// As a layer has it.
    sure: Vec<f32>,
    /// How well it could be told where each pixel was before.
    told: Vec<f32>,
}

/// A frame as it was left, to go on from.
struct Done {
    layer: Layer,
    /// What could be seen of the frame itself. A clean one is only looked at when it is needed.
    sight: Option<Arc<Sight>>,
    /// How the picture moved on the way to it.
    moves: Option<Moves>,
    fill: Fill,
}

/// The part of a video's frames that is worked on.
#[derive(Clone, Copy)]
struct Shape {
    frame: Size,
    looked: Size,
    /// From this line down.
    top: usize,
    band: Size,
}

/// Frames that go together, with what later ones show of what they hide.
pub struct Batch(Vec<(Waiting, Fill)>);

/// The first step: collects frames, and looks at them from the last one back.
pub struct Gatherer {
    shape: Shape,
    most: usize,
    waiting: VecDeque<Waiting>,
    holes: Vec<Arc<Hole>>,
    /// The last frame that was not the same as one before it. Not simply the one before:
    /// a slow move is less than noise from one frame to the next.
    fresh: Option<(Vec<u8>, Arc<Hole>)>,
}

/// The second step: fills the holes, from the first frame on.
pub struct Cleaner {
    shape: Shape,
    colours: Colours,
    /// The last frame without letters, as long as nothing else came.
    before: Option<Vec<u8>>,
    last: Option<Done>,
    /// How many frames went on from the last painted one.
    since: i32,
}

impl Gatherer {
    pub fn new(frame: Size) -> Self {
        Self {
            shape: Shape::of(frame),
            most: (WAITING_BYTES / Frame::bytes(frame).max(1)).clamp(8, WAITING),
            waiting: VecDeque::new(),
            holes: Vec::new(),
            fresh: None,
        }
    }

    /// Takes the next frame, and gives a batch when there is one.
    pub fn push(&mut self, frame: Frame, covers: &[&Cover]) -> Option<Batch> {
        let hidden = self.waiting.back().is_some_and(|last| last.hole.is_some());
        let Some(hole) = self.hole(covers) else {
            self.fresh = None;
            self.waiting.push_back(Waiting { frame, hole: None, sight: None, same: false });
            // It shows what those before it hide.
            return (hidden || self.waiting.len() >= CLEAN).then(|| self.batch(self.waiting.len()));
        };
        let shape = self.shape;
        let same = self.fresh.as_ref().is_some_and(|(before, other)| Arc::ptr_eq(other, &hole) && shape.unchanged(before, shape.light(&frame), &hole));
        if !same {
            self.fresh = Some((shape.light(&frame).to_vec(), hole.clone()));
        }
        let sight = (!same).then(|| shape.sight(&frame, &hole));
        self.waiting.push_back(Waiting { frame, hole: Some(hole), sight, same });
        // Some stay back: they may show what the next ones hide.
        (self.waiting.len() >= self.most).then(|| self.batch(self.most * 2 / 3))
    }

    /// Gives the frames that still wait, after the last one came.
    pub fn finish(&mut self) -> Option<Batch> {
        (!self.waiting.is_empty()).then(|| self.batch(self.waiting.len()))
    }

    fn batch(&mut self, count: usize) -> Batch {
        let later = self.shown_later();
        Batch(self.waiting.drain(..count).zip(later).collect())
    }

    fn hole(&mut self, covers: &[&Cover]) -> Option<Arc<Hole>> {
        let shape = self.shape;
        let whole = covers.iter().map(|cover| place(cover.area, shape.looked, shape.frame)).reduce(Area::with)?;
        let covers_at: Vec<usize> = covers.iter().map(|&cover| std::ptr::from_ref(cover).addr()).collect();
        if let Some(known) = self.holes.iter().find(|hole| hole.covers == covers_at) {
            return Some(known.clone());
        }
        let band = Area { left: 0, right: shape.band.width, top: shape.top, bottom: shape.frame.height };
        let much = hole(covers, band, shape.looked, shape.frame);
        let at = much.iter().enumerate().filter(|(_, much)| **much > 0.0).map(|(at, _)| at as u32).collect();
        let area = Area { left: whole.left, right: whole.right, top: whole.top.saturating_sub(shape.top), bottom: whole.bottom - shape.top };
        let hole = Arc::new(Hole { covers: covers_at, much, at, area });
        // Addresses are only told apart while what they point to lives, which is longer than a run.
        if self.holes.len() == 4 {
            self.holes.remove(0);
        }
        self.holes.push(hole.clone());
        Some(hole)
    }

    /// What the waiting frames show of what is hidden in those before them.
    fn shown_later(&self) -> Vec<Fill> {
        let shape = self.shape;
        let mut fills: Vec<Fill> = Vec::with_capacity(self.waiting.len());
        let mut clean: Option<&Frame> = None;
        let mut next: Option<Done> = None;
        // One that is the same as the one before it has no sight of its own: they are looked at as one.
        let mut same = 0;
        for waiting in self.waiting.iter().rev() {
            let Some(hole) = &waiting.hole else {
                (clean, next) = (Some(&waiting.frame), None);
                fills.push(Fill::default());
                continue;
            };
            let Some(sight) = &waiting.sight else {
                same += 1;
                continue;
            };
            if let Some(clean) = clean.take() {
                next = Some(Done::clean(Layer::of(&shape.part(clean), shape.band)));
            }
            let (fill, moves) = match &mut next {
                Some(next) => next.next(&waiting.frame, shape, hole, sight),
                None => (Fill::lost(hole.at.len()), None),
            };
            let mut layer = Layer::of(&shape.part(&waiting.frame), shape.band);
            layer.fill_known(hole, &fill, shape.band);
            for _ in 0..same {
                fills.push(fill.clone());
            }
            same = 0;
            fills.push(fill);
            next = Some(Done { layer, sight: Some(sight.clone()), moves, fill: Fill::default() });
        }
        // The first ones go on from a frame that is gone already.
        for _ in 0..same {
            fills.push(Fill::default());
        }
        fills.reverse();
        fills
    }
}

impl Shape {
    fn of(frame: Size) -> Self {
        let looked = crate::looked(frame);
        // Enough above the letters for a network to go by.
        let top = ((crate::LOOKED_HIGH - looked.height) * frame.height / crate::LOOKED_HIGH).saturating_sub(frame.height / 12) / 2 * 2;
        Self { frame, looked, top, band: Size { width: frame.width, height: frame.height - top } }
    }

    fn sight(&self, frame: &Frame, hole: &Hole) -> Arc<Sight> {
        Arc::new(Sight::of(self.light(frame), self.band, |at| hole.much[at] == 0.0))
    }

    fn light<'a>(&self, frame: &'a Frame) -> &'a [u8] {
        &frame.data[self.top * self.frame.width..self.frame.pixels()]
    }

    /// The bytes of the part that is worked on.
    fn part(&self, frame: &Frame) -> Vec<u8> {
        let colour = Frame::colour(self.frame);
        let (us, vs) = frame.data[self.frame.pixels()..].split_at(colour.pixels());
        let from = self.top / 2 * colour.width;
        [self.light(frame), &us[from..], &vs[from..]].concat()
    }

    /// Whether both frames show the same drawing around the letters, apart from compression noise.
    fn unchanged(&self, before: &[u8], now: &[u8], hole: &Hole) -> bool {
        let around = self.around(hole);
        let (mut all, mut sum, mut far) = (0usize, 0usize, 0usize);
        for y in around.top..around.bottom {
            for x in (around.left + y % 3..around.right).step_by(3) {
                let at = y * self.band.width + x;
                if hole.much[at] == 0.0 {
                    let apart = usize::from(before[at].abs_diff(now[at]));
                    all += 1;
                    sum += apart;
                    far += usize::from(apart > 10);
                }
            }
        }
        all > 0 && sum * 10 <= all * 9 && far * 400 <= all
    }

    /// The pixels that say how the picture behind the letters moves.
    fn around(&self, hole: &Hole) -> Area {
        let places = Moves::places(hole.area, self.band);
        Area { left: places.left * STEP, top: places.top * STEP, right: (places.right * STEP).min(self.band.width), bottom: (places.bottom * STEP).min(self.band.height) }
    }

}

impl Cleaner {
    pub fn new(colours: Colours, frame: Size) -> Self {
        Self { shape: Shape::of(frame), colours, before: None, last: None, since: 0 }
    }

    /// Fills the holes of the frames in a batch, and gives them back in their order.
    /// `paint` answers a request with a picture of the same size.
    pub fn clean<E>(&mut self, batch: Batch, paint: &mut impl FnMut(Request) -> Result<Vec<f32>, E>) -> Result<Vec<Frame>, E> {
        let shape = self.shape;
        let mut done = Vec::with_capacity(batch.0.len());
        let mut batch = batch.0.into_iter().peekable();
        while let Some((Waiting { mut frame, hole, sight, same }, later)) = batch.next() {
            let Some(hole) = hole else {
                // Letters may come next: this is what they will hide.
                if batch.peek().is_none_or(|(next, _)| next.hole.is_some()) {
                    self.before = Some(shape.part(&frame));
                }
                done.push(frame);
                continue;
            };
            let clean = self.before.take();
            if let Some(clean) = &clean {
                self.last = Some(Done::clean(Layer::of(clean, shape.band)));
            }
            if clean.is_some() || !same || self.last.is_none() {
                let sight = sight.unwrap_or_else(|| shape.sight(&frame, &hole));
                self.fill(&frame, &hole, sight, &later, paint)?;
            }
            if let Some(last) = &self.last {
                blend(&mut frame, shape.top, &hole.at, &hole.much, &last.fill.values);
            }
            done.push(frame);
        }
        Ok(done)
    }

    /// Works out what stands behind the letters of a frame, and leaves it in `last`.
    fn fill<E>(&mut self, frame: &Frame, hole: &Hole, sight: Arc<Sight>, later: &Fill, paint: &mut impl FnMut(Request) -> Result<Vec<f32>, E>) -> Result<(), E> {
        let count = hole.at.len();
        let (stood, moves) = match &mut self.last {
            Some(last) => last.next(frame, self.shape, hole, &sight),
            None => (Fill::lost(count), None),
        };
        // What it is by the frames before and after it.
        let mut fill = stood.clone();
        for i in 0..count {
            let theirs = later.sure.get(i).copied().unwrap_or(0.0);
            if theirs <= 0.0 {
                continue;
            }
            let own = fill.sure[i];
            if own <= 0.0 {
                (fill.values[i], fill.sure[i]) = (later.values[i], theirs);
            } else if (fill.values[i][0] - later.values[i][0]).abs() < 10.0 {
                let share = own * own / (own * own + theirs * theirs);
                fill.values[i] = [0, 1, 2].map(|at| fill.values[i][at] * share + later.values[i][at] * (1.0 - share));
                fill.sure[i] = own.max(theirs);
            } else {
                // They tell different things.
                if theirs > own {
                    fill.values[i] = later.values[i];
                }
                fill.sure[i] = own.max(theirs) * 0.6;
            }
        }
        let mut layer = Layer::of(&self.shape.part(frame), self.shape.band);
        layer.fill_known(hole, &fill, self.shape.band);
        let lost = fill.sure.iter().filter(|sure| **sure < SURE).count();
        let untold = fill.sure.iter().zip(&stood.told).filter(|(sure, told)| **sure < SURE && **told < 0.9).count();
        self.since += 1;
        if untold * 100 <= lost && self.since < PAINTED_EVERY {
            // The last frame has all of it.
            for i in 0..count {
                let sure = fill.sure[i];
                if sure < SURE {
                    fill.values[i] = [0, 1, 2].map(|at| fill.values[i][at] * sure + stood.values[i][at] * (1.0 - sure));
                }
            }
        } else if lost > 0 {
            self.paint_lost(&mut layer, hole, &mut fill, lost, paint)?;
        }
        let painted = self.since >= PAINTED_EVERY || untold * 100 > lost;
        let keeps = if painted { STAYS.powi(self.since) } else { STAYS };
        if painted {
            self.since = 0;
        }
        for i in 0..count {
            let stays = keeps * stood.told[i];
            fill.values[i] = [0, 1, 2].map(|at| stood.values[i][at] * stays + fill.values[i][at] * (1.0 - stays));
        }
        layer.fill(hole, &fill, self.shape.band);
        self.last = Some(Done { layer, sight: Some(sight), moves, fill });
        Ok(())
    }

    /// Has the network paint what the other frames do not show for sure.
    fn paint_lost<E>(&self, layer: &mut Layer, hole: &Hole, fill: &mut Fill, lost: usize, paint: &mut impl FnMut(Request) -> Result<Vec<f32>, E>) -> Result<(), E> {
        let width = self.shape.band.width;
        let painted: Vec<[f32; 3]> = if lost < FEW {
            layer.even(hole, self.shape.band);
            hole.at.iter().map(|&at| layer.get(at as usize, self.shape.band)).collect()
        } else {
            let mut area: Option<Area> = None;
            for (&at, _) in hole.at.iter().zip(&fill.sure).filter(|(_, sure)| **sure < SURE) {
                let (x, y) = (at as usize % width, at as usize / width);
                let one = Area { left: x, right: x + 1, top: y, bottom: y + 1 };
                area = Some(area.map_or(one, |area| area.with(one)));
            }
            let Some(area) = area else { return Ok(()) };
            let (window, request) = request(area, self.shape.band, self.shape.frame, |at| (layer.sure(at) >= SURE).then(|| self.colours.rgb(layer.get(at, self.shape.band))));
            let (size, small) = (Size { width: window.width(), height: window.height() }, Size { width: request.width, height: request.height });
            let picture = enlarged(&paint(request)?, small, size);
            hole.at
                .iter()
                .zip(&fill.sure)
                .map(|(&at, &sure)| {
                    if sure >= SURE {
                        return [0.0; 3];
                    }
                    let (x, y) = (at as usize % width - window.left, at as usize / width - window.top);
                    self.colours.yuv([0, 1, 2].map(|plane| picture[plane][y * size.width + x].clamp(0.0, 1.0)))
                })
                .collect()
        };
        for ((value, sure), painted) in fill.values.iter_mut().zip(&fill.sure).zip(painted) {
            if *sure < SURE {
                *value = [0, 1, 2].map(|at| value[at] * sure + painted[at] * (1.0 - sure));
            }
        }
        Ok(())
    }
}

impl Fill {
    fn lost(count: usize) -> Self {
        Self { values: vec![[0.0; 3]; count], sure: vec![0.0; count], told: vec![0.0; count] }
    }
}

impl Layer {
    fn of(part: &[u8], band: Size) -> Self {
        let (light, colour) = part.split_at(band.pixels());
        let (us, vs) = colour.split_at(colour.len() / 2);
        Self { light: light.to_vec(), colour: [us.to_vec(), vs.to_vec()], sure: vec![u8::MAX; band.pixels()], missing: [vec![false; band.pixels()], vec![false; band.width.div_ceil(2) * band.height.div_ceil(2)]] }
    }

    fn colour_at(at: usize, band: Size) -> usize {
        at / band.width / 2 * band.width.div_ceil(2) + at % band.width / 2
    }

    fn sure(&self, at: usize) -> f32 {
        f32::from(self.sure[at]) / 255.0
    }

    fn get(&self, at: usize, band: Size) -> [f32; 3] {
        let near = Self::colour_at(at, band);
        [self.light[at], self.colour[0][near], self.colour[1][near]].map(f32::from)
    }

    fn put(&mut self, at: usize, band: Size, [light, blue, red]: [f32; 3], sure: f32) {
        let near = Self::colour_at(at, band);
        let byte = |value: f32| value.round().clamp(0.0, 255.0) as u8;
        (self.light[at], self.colour[0][near], self.colour[1][near], self.sure[at]) = (byte(light), byte(blue), byte(red), byte(sure * 255.0));
        (self.missing[0][at], self.missing[1][near]) = (false, false);
    }

    fn fill(&mut self, hole: &Hole, fill: &Fill, band: Size) {
        for ((&at, &values), &sure) in hole.at.iter().zip(&fill.values).zip(&fill.sure) {
            self.put(at as usize, band, values, sure);
        }
    }

    /// Fills only what is known, and remembers what is not.
    fn fill_known(&mut self, hole: &Hole, fill: &Fill, band: Size) {
        for ((&at, &values), &sure) in hole.at.iter().zip(&fill.values).zip(&fill.sure) {
            let at = at as usize;
            if sure > 0.0 {
                self.put(at, band, values, sure);
            } else {
                self.sure[at] = 0;
                self.missing[0][at] = true;
                self.missing[1][Self::colour_at(at, band)] = true;
            }
        }
    }

    /// Fills a few lost pixels with the mean of those around them.
    fn even(&mut self, hole: &Hole, band: Size) {
        let mut lost: Vec<usize> = hole.at.iter().map(|&at| at as usize).filter(|&at| self.sure(at) < SURE).collect();
        while !lost.is_empty() {
            let mut found = Vec::new();
            lost.retain(|&at| {
                let (x, y) = (at % band.width, at / band.width);
                let near = [(x > 0).then(|| at - 1), (x + 1 < band.width).then(|| at + 1), (y > 0).then(|| at - band.width), (y + 1 < band.height).then(|| at + band.width)];
                let known: Vec<[f32; 3]> = near.into_iter().flatten().filter(|&at| self.sure(at) >= SURE).map(|at| self.get(at, band)).collect();
                if known.is_empty() {
                    return true;
                }
                found.push((at, [0, 1, 2].map(|i| known.iter().map(|value| value[i]).sum::<f32>() / known.len() as f32)));
                false
            });
            if found.is_empty() {
                return;
            }
            for (at, values) in found {
                self.put(at, band, values, 1.0);
            }
        }
    }

    /// What is at a place between pixels, and how surely. Nothing outside the picture.
    fn sample(&self, x: f32, y: f32, band: Size) -> Option<([f32; 3], f32)> {
        let (width, height) = (band.width as i32, band.height as i32);
        let (fx, fy) = (x.floor(), y.floor());
        let (tx, ty) = (x - fx, y - fy);
        let (x0, y0) = (fx as i32, fy as i32);
        let (x1, y1) = (x0 + i32::from(tx > 0.0), y0 + i32::from(ty > 0.0));
        if x0 < 0 || y0 < 0 || x1 >= width || y1 >= height {
            return None;
        }
        let at = |x: i32, y: i32| (y * width + x) as usize;
        let [missing, colour_missing] = &self.missing;
        if missing[at(x0, y0)] || missing[at(x1, y0)] || missing[at(x0, y1)] || missing[at(x1, y1)] {
            return None;
        }
        let sure = self.sure[at(x0, y0)].min(self.sure[at(x1, y0)]).min(self.sure[at(x0, y1)]).min(self.sure[at(x1, y1)]);
        let own = |x: i32, y: i32| f32::from(self.light[at(x, y)]);
        let light = if tx == 0.0 && ty == 0.0 {
            own(x0, y0)
        } else if x0 > 0 && y0 > 0 && x0 + 2 < width && y0 + 2 < height && (-1..3).all(|dy| (-1..3).all(|dx| !missing[at(x0 + dx, y0 + dy)])) {
            // A smooth curve through the sixteen around it stays sharp.
            let curve = |t: f32| [((2.0 - t) * t - 1.0) * t / 2.0, ((3.0 * t - 5.0) * t * t + 2.0) / 2.0, ((4.0 - 3.0 * t) * t + 1.0) * t / 2.0, (t - 1.0) * t * t / 2.0];
            let (across, down) = (curve(tx), curve(ty));
            (0..4).map(|dy| down[dy as usize] * (0..4).map(|dx| across[dx as usize] * own(x0 + dx - 1, y0 + dy - 1)).sum::<f32>()).sum::<f32>().clamp(0.0, 255.0)
        } else {
            (own(x0, y0) * (1.0 - tx) + own(x1, y0) * tx) * (1.0 - ty) + (own(x0, y1) * (1.0 - tx) + own(x1, y1) * tx) * ty
        };
        let (columns, rows) = (band.width.div_ceil(2), band.height.div_ceil(2));
        let (cx, cy) = (((x - 0.5) / 2.0).clamp(0.0, (columns - 1) as f32), ((y - 0.5) / 2.0).clamp(0.0, (rows - 1) as f32));
        let (left, up) = (cx as usize, cy as usize);
        let (right, down, sx, sy) = ((left + 1).min(columns - 1), (up + 1).min(rows - 1), cx - left as f32, cy - up as f32);
        if [(left, up), (right, up), (left, down), (right, down)].into_iter().any(|(x, y)| colour_missing[y * columns + x]) {
            return None;
        }
        let colour = [0, 1].map(|plane| {
            let of = |x: usize, y: usize| f32::from(self.colour[plane][y * columns + x]);
            (of(left, up) * (1.0 - sx) + of(right, up) * sx) * (1.0 - sy) + (of(left, down) * (1.0 - sx) + of(right, down) * sx) * sy
        });
        Some(([light, colour[0], colour[1]], f32::from(sure) / 255.0))
    }
}

/// How well a part of the picture fits what it is filled from.
#[derive(Clone, Copy, Default)]
struct Fit {
    /// What it is lighter and more coloured by.
    off: [f32; 3],
    /// What is left of the difference, and how much there is to see, both squared.
    apart: f32,
    detail: f32,
}

impl Fit {
    /// From 1 where what there is to see is where it should be, to 0 where a good part of it is not.
    fn told(&self) -> f32 {
        let (fine, bad) = (5.0 + 0.03 * self.detail, 16.0 + 0.12 * self.detail);
        let much = ((bad - self.apart) / (bad - fine)).clamp(0.0, 1.0);
        much * much * (3.0 - 2.0 * much)
    }
}

impl Done {
    fn clean(layer: Layer) -> Self {
        Self { layer, sight: None, moves: None, fill: Fill::default() }
    }

    /// What of this frame stands in the holes of the next one, and how the picture moved.
    fn next(&mut self, frame: &Frame, Shape { top, band, .. }: Shape, hole: &Hole, sight: &Sight) -> (Fill, Option<Moves>) {
        let count = hole.at.len();
        let own = self.sight.get_or_insert_with(|| Arc::new(Sight::of(&self.layer.light, band, |_| true)));
        let places = Moves::places(hole.area, band);
        let moves = motion::moves(sight, own, places, self.moves.as_ref());
        let fits = self.fits(frame, top, band, hole, &moves);
        if fits.iter().filter(|fit| fit.told() > 0.0).count() * 4 < fits.len() {
            // Another scene.
            return (Fill::lost(count), None);
        }
        // How well it is told changes softly from place to place, or its edges would show.
        let told = Moves { places, by: fits.iter().map(|fit| [fit.told(), fit.off[0]]).collect() };
        let off = Moves { places, by: fits.iter().map(|fit| [fit.off[1], fit.off[2]]).collect() };
        let layer = &self.layer;
        let found = shared(count, |i| {
            let at = hole.at[i] as usize;
            let (x, y) = ((at % band.width) as f32, (at / band.width) as f32);
            let ([dx, dy], [told, light], [blue, red]) = (moves.at(x, y), told.at(x, y), off.at(x, y));
            if told <= 0.0 {
                return ([0.0; 3], 0.0, 0.0);
            }
            match layer.sample(x + dx, y + dy, band) {
                Some((values, sure)) => ([values[0] - light, values[1] - blue, values[2] - red], if sure * told > 0.02 { sure * told } else { 0.0 }, told),
                None => ([0.0; 3], 0.0, 0.0),
            }
        });
        let mut fill = Fill { values: Vec::with_capacity(count), sure: Vec::with_capacity(count), told: Vec::with_capacity(count) };
        for (values, sure, told) in found {
            fill.values.push(values);
            fill.sure.push(sure);
            fill.told.push(told);
        }
        (fill, Some(moves))
    }

    /// For each place, how far the pixels around it are from what this frame has for them.
    fn fits(&self, frame: &Frame, band_top: usize, band: Size, hole: &Hole, moves: &Moves) -> Vec<Fit> {
        let places = moves.places;
        let (columns, rows) = (places.width(), places.height());
        let own = &frame.data[band_top * band.width..];
        let near = |at: usize| frame.size.pixels() + (band_top / 2) * band.width.div_ceil(2) + Layer::colour_at(at, band);
        let colours = Frame::colour(frame.size).pixels();
        let layer = &self.layer;
        let sums = shared(columns * rows, |place| {
            let mut sum = [0.0f32; 7];
            let (left, top) = ((places.left + place % columns) * STEP, (places.top + place / columns) * STEP);
            for y in (top..(top + STEP).min(band.height)).step_by(2) {
                for x in (left + y / 2 % 2..(left + STEP).min(band.width)).step_by(2) {
                    let at = y * band.width + x;
                    if hole.much[at] > 0.0 {
                        continue;
                    }
                    let [dx, dy] = moves.at(x as f32, y as f32);
                    let Some((values, sure)) = layer.sample(x as f32 + dx, y as f32 + dy, band) else { continue };
                    if sure < 0.5 {
                        continue;
                    }
                    let light = f32::from(own[at]);
                    let off = values[0] - light;
                    let more = [1.0, off, off * off, light, light * light, values[1] - f32::from(frame.data[near(at)]), values[2] - f32::from(frame.data[near(at) + colours])];
                    sum.iter_mut().zip(more).for_each(|(sum, more)| *sum += more);
                }
            }
            sum
        });
        let around = |x: usize, y: usize, reach: usize| {
            let mut all = [0.0f32; 7];
            for ny in y.saturating_sub(reach)..(y + reach + 1).min(rows) {
                for nx in x.saturating_sub(reach)..(x + reach + 1).min(columns) {
                    all.iter_mut().zip(&sums[ny * columns + nx]).for_each(|(all, sum)| *all += sum);
                }
            }
            all
        };
        (0..columns * rows)
            .map(|at| {
                let (x, y) = (at % columns, at / columns);
                let sum = (1..5).map(|reach| around(x, y, reach)).find(|sum| sum[0] >= 60.0).unwrap_or_else(|| around(x, y, 5));
                // Light changes for a whole part of a picture. A difference close by is something else.
                let wide = around(x, y, WIDE);
                if sum[0] < 1.0 {
                    return Fit { apart: f32::MAX, ..Fit::default() };
                }
                let mean = |sum: &[f32; 7], i: usize| sum[i] / sum[0];
                let off = mean(&wide, 1);
                Fit { off: [off, mean(&wide, 5), mean(&wide, 6)], apart: mean(&sum, 2) - 2.0 * off * mean(&sum, 1) + off * off, detail: mean(&sum, 4) - mean(&sum, 3).powi(2) }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Size = Size { width: 640, height: 360 };

    /// A picture with something everywhere, moved by so much.
    fn drawn(x: f32, y: f32) -> u8 {
        (120.0 + 35.0 * (x / 17.0).sin() * (y / 13.0).cos() + 25.0 * ((x + 2.0 * y) / 41.0).sin() + 12.0 * ((x / 19.0).sin() * 6.0).tanh()) as u8
    }

    fn frame(moved: f32, letters: bool) -> Frame {
        let mut frame = Frame::new(SIZE);
        frame.data[SIZE.pixels()..].fill(128);
        for (at, light) in frame.data[..SIZE.pixels()].iter_mut().enumerate() {
            let (x, y) = (at % 640, at / 640);
            *light = if letters && (322..336).contains(&y) && (300..340).contains(&x) { 255 } else { drawn(x as f32 + moved, y as f32) };
        }
        frame
    }

    fn cover() -> Cover {
        let area = Area { left: 596, right: 684, top: 222, bottom: 258 };
        Cover { area, pixels: vec![1; area.width() * area.height()] }
    }

    /// Cleans frames with letters or without, and gives them back with how often the network was asked.
    fn cleaned(frames: Vec<(Frame, bool)>) -> (Vec<Frame>, usize) {
        let (cover, mut asked, mut done) = (cover(), 0, Vec::new());
        let (mut gatherer, mut cleaner) = (Gatherer::new(SIZE), Cleaner::new(Colours::new("bt709", false), SIZE));
        let mut paint = |request: Request| {
            asked += 1;
            assert_eq!((request.values.len(), request.mask.len()), (3 * request.width * request.height, request.width * request.height));
            assert!(request.mask.contains(&1.0) && request.mask.contains(&0.0));
            Ok::<_, ()>(vec![0.5; request.values.len()])
        };
        for (frame, letters) in frames {
            let covers: &[&Cover] = if letters { &[&cover] } else { &[] };
            done.extend(gatherer.push(frame, covers).into_iter().flat_map(|batch| cleaner.clean(batch, &mut paint).unwrap()));
        }
        done.extend(gatherer.finish().into_iter().flat_map(|batch| cleaner.clean(batch, &mut paint).unwrap()));
        (done, asked)
    }

    fn furthest(frame: &Frame, truth: &Frame) -> u8 {
        frame.data.iter().zip(&truth.data).map(|(a, b)| a.abs_diff(*b)).max().unwrap()
    }

    #[test]
    fn what_was_there_before_or_after_the_letters_is_put_back_and_nothing_painted() {
        for (before, after) in [(true, false), (false, true)] {
            let mut frames = Vec::new();
            frames.extend(before.then(|| (frame(0.0, false), false)));
            frames.extend((0..30).map(|_| (frame(0.0, true), true)));
            frames.extend(after.then(|| (frame(0.0, false), false)));
            let count = frames.len();
            let (done, asked) = cleaned(frames);
            assert_eq!((done.len(), asked), (count, 0), "{before} {after}");
            assert!(done.iter().all(|done| furthest(done, &frame(0.0, false)) <= 1));
        }
    }

    #[test]
    fn it_follows_a_picture_that_moves() {
        let mut frames = vec![(frame(0.0, false), false)];
        frames.extend((1..100).map(|at| (frame(at as f32 * 0.7, true), true)));
        let (done, asked) = cleaned(frames);
        assert_eq!((done.len(), asked), (100, 0));
        for (at, done) in done.iter().enumerate() {
            let truth = frame(at as f32 * 0.7, false);
            let away: u32 = done.data.iter().zip(&truth.data).map(|(a, b)| u32::from(a.abs_diff(*b))).sum();
            // 14 lines of 40 pixels stood behind the letters, and their edges are softer.
            println!("frame {at} is {away} away, {} at most", furthest(done, &truth));
            assert!(away < 9 * 22 * 48, "frame {at} is {away} away");
        }
    }

    #[test]
    fn what_no_frame_shows_is_painted_once_and_stays() {
        let (done, asked) = cleaned((0..60).map(|_| (frame(0.0, true), true)).collect());
        assert_eq!((done.len(), asked), (60, 1));
        let middle = 329 * 640 + 320;
        assert!(done.iter().all(|frame| frame.data[middle] == done[0].data[middle]));
    }

    #[test]
    fn another_scene_behind_the_same_letters_is_not_filled_from_the_one_before() {
        let other = |letters: bool| {
            let mut other = frame(0.0, letters);
            for (at, light) in other.data[..SIZE.pixels()].iter_mut().enumerate() {
                let (x, y) = ((at % 640) as f32, (at / 640) as f32);
                if *light != 255 { *light = (90.0 + 50.0 * (y / 9.0).sin() * (x / 31.0).sin()) as u8 }
            }
            other
        };
        let mut frames = vec![(frame(0.0, false), false)];
        frames.extend((0..10).map(|_| (frame(0.0, true), true)));
        frames.extend((0..10).map(|_| (other(true), true)));
        frames.push((other(false), false));
        let (done, asked) = cleaned(frames);
        assert_eq!((done.len(), asked), (22, 0));
        assert!(done[1..11].iter().all(|done| furthest(done, &frame(0.0, false)) <= 1));
        assert!(done[11..21].iter().all(|done| furthest(done, &other(false)) <= 1));
    }
}

#[cfg(test)]
mod speed {
    use super::*;

    /// `cargo test --release -p myle-burned how_long -- --ignored --nocapture`
    #[test]
    #[ignore = "measures"]
    fn how_long_a_frame_takes_without_the_network() {
        let size = Size { width: 1920, height: 1080 };
        let area = Area { left: 380, right: 900, top: 225, bottom: 285 };
        let cover = Cover { area, pixels: (0..area.width() * area.height()).map(|at| u8::from(at % 9 < 6)).collect() };
        let frames: Vec<Frame> = (0..72)
            .map(|at| {
                let mut frame = Frame::new(size);
                frame.data[size.pixels()..].fill(128);
                for (i, light) in frame.data[..size.pixels()].iter_mut().enumerate() {
                    let (x, y) = ((i % 1920) as f32 + at as f32 * 1.3, (i / 1920) as f32);
                    *light = (120.0 + 35.0 * (x / 17.0).sin() * (y / 13.0).cos() + 25.0 * ((x + 2.0 * y) / 41.0).sin()) as u8;
                }
                frame
            })
            .collect();
        let (mut gatherer, mut cleaner) = (Gatherer::new(size), Cleaner::new(Colours::new("bt709", false), size));
        let (mut asked, mut batches) = (0, Vec::new());
        let begun = std::time::Instant::now();
        for frame in frames {
            batches.extend(gatherer.push(frame, &[&cover]));
        }
        batches.extend(gatherer.finish());
        println!("the first step takes {:.1} ms a frame", begun.elapsed().as_secs_f64() * 1000.0 / 72.0);
        let begun = std::time::Instant::now();
        let mut paint = |request: Request| { asked += 1; Ok::<_, ()>(vec![0.5; request.values.len()]) };
        let done: usize = batches.into_iter().map(|batch| cleaner.clean(batch, &mut paint).unwrap().len()).sum();
        println!("the second step takes {:.1} ms a frame, {asked} painted of {done}", begun.elapsed().as_secs_f64() * 1000.0 / 72.0);
        let frame = Frame::new(size);
        let (hole, shape) = (gatherer.hole(&[&cover]).unwrap(), cleaner.shape);
        let time = |what: &str, work: &mut dyn FnMut()| { let begun = std::time::Instant::now(); for _ in 0..10 { work() } println!("{what} {:.2} ms", begun.elapsed().as_secs_f64() * 100.0); };
        let part = shape.part(&frame);
        time("part", &mut || { std::hint::black_box(shape.part(&frame)); });
        time("layer", &mut || { std::hint::black_box(Layer::of(&part, shape.band)); });
        time("sight", &mut || { std::hint::black_box(shape.sight(&frame, &hole)); });
        let layer = Layer::of(&part, shape.band);
        time("request", &mut || { std::hint::black_box(request(hole.area, shape.band, shape.frame, |at| (hole.much[at] == 0.0).then(|| cleaner.colours.rgb(layer.get(at, shape.band))))); });
        let (window, asked) = request(hole.area, shape.band, shape.frame, |_| None);
        let (small, large) = (Size { width: asked.width, height: asked.height }, Size { width: window.width(), height: window.height() });
        time("resizing the answer", &mut || { std::hint::black_box(enlarged(&asked.values, small, large)); });
        let sight = shape.sight(&frame, &hole);
        let places = Moves::places(hole.area, shape.band);
        println!("{} places, {} pixels covered", places.width() * places.height(), hole.at.len());
        time("moves", &mut || { std::hint::black_box(motion::moves(&sight, &sight, places, None)); });
        let mut clean = Done::clean(Layer::of(&part, shape.band));
        time("next", &mut || { std::hint::black_box(clean.next(&frame, shape, &hole, &sight)); });
    }
}
