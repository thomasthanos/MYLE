//! How a picture moved, seen through the holes that letters leave in it. Where
//! it shows nothing to go by, it moves as what is around it.

use crate::find::Size;
use crate::lines::Area;

/// The motion is worked out for places this far apart, in pixels of the frame.
pub(crate) const STEP: usize = 16;
/// How far around a place is looked, in pixels of each smaller picture.
const REACH: i32 = 6;
/// Halves of halves: the smallest one tells large moves, the largest one exact ones.
const LEVELS: usize = 4;

struct Level {
    size: Size,
    light: Vec<f32>,
    known: Vec<f32>,
}

/// What of a picture can be compared with another one.
pub(crate) struct Sight(Vec<Level>);

impl Sight {
    /// `known` says of each pixel whether it is the picture's own.
    pub fn of(light: &[u8], size: Size, known: impl Fn(usize) -> bool) -> Self {
        let mut levels: Vec<Level> = Vec::with_capacity(LEVELS);
        let (mut values, mut weights) = (Vec::new(), Vec::new());
        let mut from = size;
        for level in 0..LEVELS {
            let to = Size { width: from.width / 2, height: from.height / 2 };
            if to.width < 8 || to.height < 8 {
                break;
            }
            let (mut smaller, mut share) = (vec![0.0f32; to.pixels()], vec![0.0f32; to.pixels()]);
            for y in 0..to.height {
                for x in 0..to.width {
                    let (mut sum, mut count) = (0.0, 0.0);
                    for at in [2 * y * from.width + 2 * x, 2 * y * from.width + 2 * x + 1, (2 * y + 1) * from.width + 2 * x, (2 * y + 1) * from.width + 2 * x + 1] {
                        let (value, weight) = if level == 0 { (f32::from(light[at]), f32::from(u8::from(known(at)))) } else { (values[at], weights[at]) };
                        sum += value * weight;
                        count += weight;
                    }
                    // One that is known in part would be of a place a little beside.
                    if count >= if level == 0 { 4.0 } else { 3.0 } {
                        smaller[y * to.width + x] = sum / count;
                        share[y * to.width + x] = count / 4.0;
                    }
                }
            }
            levels.push(Level { size: to, light: smaller.clone(), known: share.clone() });
            (values, weights, from) = (smaller, share, to);
        }
        Self(levels)
    }
}

/// Where each part of a picture was in another one.
#[derive(Clone)]
pub(crate) struct Moves {
    /// Which places it has, counted in steps from the picture's corner.
    pub places: Area,
    pub by: Vec<[f32; 2]>,
}

impl Moves {
    pub fn none(places: Area) -> Self {
        Self { places, by: vec![[0.0; 2]; places.width() * places.height()] }
    }

    /// The places around `area`, with enough of them to go by.
    pub fn places(area: Area, size: Size) -> Area {
        let around = 4;
        Area {
            left: (area.left / STEP).saturating_sub(around),
            top: (area.top / STEP).saturating_sub(around),
            right: (area.right / STEP + around + 1).min(size.width.div_ceil(STEP)),
            bottom: (area.bottom / STEP + around + 1).min(size.height.div_ceil(STEP)),
        }
    }

    pub fn at(&self, x: f32, y: f32) -> [f32; 2] {
        let (columns, rows) = (self.places.width(), self.places.height());
        let along = |at: f32, first: usize, count: usize| {
            let at = ((at + 0.5) / STEP as f32 - 0.5 - first as f32).clamp(0.0, (count - 1) as f32);
            let low = (at as usize).min(count.saturating_sub(2));
            (low, (low + 1).min(count - 1), at - low as f32)
        };
        let ((x0, x1, fx), (y0, y1, fy)) = (along(x, self.places.left, columns), along(y, self.places.top, rows));
        let of = |x: usize, y: usize| self.by[y * columns + x];
        let ([ax, ay], [bx, by], [cx, cy], [dx, dy]) = (of(x0, y0), of(x1, y0), of(x0, y1), of(x1, y1));
        let mix = |a: f32, b: f32, c: f32, d: f32| (a * (1.0 - fx) + b * fx) * (1.0 - fy) + (c * (1.0 - fx) + d * fx) * fy;
        [mix(ax, bx, cx, dx), mix(ay, by, cy, dy)]
    }
}

/// Where each part of `now` was in `then`: `then` at a place and its move looks as `now` at the place.
/// `guess` is what it was a moment ago.
pub(crate) fn moves(now: &Sight, then: &Sight, places: Area, guess: Option<&Moves>) -> Moves {
    let mut moves = Moves::none(places);
    if let Some(guess) = guess {
        for (i, by) in moves.by.iter_mut().enumerate() {
            let (x, y) = (places.left + i % places.width(), places.top + i / places.width());
            *by = guess.at((x * STEP + STEP / 2) as f32, (y * STEP + STEP / 2) as f32);
        }
    }
    let mut sure = vec![0.0f32; moves.by.len()];
    // How much lighter each part has become: light and shadow are no motion.
    let mut lighter = vec![0.0f32; moves.by.len()];
    let threads = std::thread::available_parallelism().map_or(1, |cores| (cores.get() / 4).clamp(1, 4)).min(places.height());
    for level in (0..now.0.len().min(then.0.len())).rev() {
        let (now, then) = (&now.0[level], &then.0[level]);
        let scale = (2 << level) as f32;
        // The large ones only bring it near, and with a guess it is near already.
        for _ in 0..match level { 0 => 3, _ if guess.is_some() => 1, _ => 2 } {
            let rows = places.height().div_ceil(threads) * places.width();
            std::thread::scope(|scope| {
                for (part, ((by, sure), lighter)) in moves.by.chunks_mut(rows).zip(sure.chunks_mut(rows)).zip(lighter.chunks_mut(rows)).enumerate() {
                    let work = move || {
                        for (i, ((by, sure), lighter)) in by.iter_mut().zip(sure).zip(lighter).enumerate() {
                            let i = part * rows + i;
                            let (x, y) = (places.left + i % places.width(), places.top + i / places.width());
                            *sure = closer(now, then, scale, ((x * STEP + STEP / 2) as f32, (y * STEP + STEP / 2) as f32), by, lighter);
                        }
                    };
                    if threads == 1 { work() } else { drop(scope.spawn(work)) }
                }
            });
            even(&mut moves.by, &sure, places.width());
        }
    }
    for by in &mut moves.by {
        // A picture that stands still must not swim.
        if by.iter().all(|by| (by - by.round()).abs() < 0.07) {
            *by = by.map(f32::round);
        }
    }
    moves
}

/// One step closer to where the surroundings of a place were, and how much there was to go by.
fn closer(now: &Level, then: &Level, scale: f32, (x, y): (f32, f32), by: &mut [f32; 2], lighter: &mut f32) -> f32 {
    let (width, height) = (now.size.width as i32, now.size.height as i32);
    let (cx, cy) = (((x + 0.5) / scale) as i32, ((y + 0.5) / scale) as i32);
    let (dx, dy) = (by[0] / scale, by[1] / scale);
    let (fx, fy) = (dx.floor(), dy.floor());
    let (ox, oy) = (fx as i32, fy as i32);
    let (tx, ty) = (dx - fx, dy - fy);
    let shares = [(1.0 - tx) * (1.0 - ty), tx * (1.0 - ty), (1.0 - tx) * ty, tx * ty];
    let (mut xx, mut xy, mut yy, mut ex, mut ey, mut all) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let (mut sx, mut sy, mut se) = (0.0f32, 0.0f32, 0.0f32);
    for y in (cy - REACH).max(1).max(-oy)..=(cy + REACH).min(height - 2).min(height - 2 - oy) {
        for x in (cx - REACH).max(1).max(-ox)..=(cx + REACH).min(width - 2).min(width - 2 - ox) {
            let at = (y * width + x) as usize;
            let line = width as usize;
            let own = now.known[at].min(now.known[at - 1]).min(now.known[at + 1]).min(now.known[at - line]).min(now.known[at + line]);
            if own <= 0.0 {
                continue;
            }
            let old = ((y + oy) * width + x + ox) as usize;
            let corners = [old, old + 1, old + line, old + line + 1];
            let theirs = corners.iter().zip(&shares).fold(1.0f32, |least, (&at, &share)| if share > 0.0 { least.min(then.known[at]) } else { least });
            if theirs <= 0.0 {
                continue;
            }
            let before: f32 = corners.iter().zip(&shares).map(|(&at, share)| then.light[at] * share).sum();
            let off = before - now.light[at];
            let (gx, gy) = ((now.light[at + 1] - now.light[at - 1]) / 2.0, (now.light[at + line] - now.light[at - line]) / 2.0);
            // What moves differently here counts little.
            let weight = own * theirs / (1.0 + (off - *lighter).powi(2) / 200.0);
            xx += weight * gx * gx;
            xy += weight * gx * gy;
            yy += weight * gy * gy;
            ex += weight * gx * off;
            ey += weight * gy * off;
            sx += weight * gx;
            sy += weight * gy;
            se += weight * off;
            all += weight;
        }
    }
    if all < 6.0 {
        return 0.0;
    }
    *lighter = se / all;
    xx -= sx * sx / all;
    xy -= sx * sy / all;
    yy -= sy * sy / all;
    ex -= sx * se / all;
    ey -= sy * se / all;
    let calm = 0.4 * all;
    let (a, d) = (xx + calm, yy + calm);
    let whole = a * d - xy * xy;
    let step = [(d * ex - xy * ey) / whole, (a * ey - xy * ex) / whole];
    let most = REACH as f32 / 2.0;
    by[0] -= step[0].clamp(-most, most) * scale;
    by[1] -= step[1].clamp(-most, most) * scale;
    // The weaker of the two directions: a lone line tells only how it moved across itself.
    let (sum, apart) = ((xx + yy) / 2.0, (((xx - yy) / 2.0).powi(2) + xy * xy).sqrt());
    (sum - apart).max(0.0)
}

/// Lets places with little to go by follow those around them. What all of them
/// do together, such as a zoom, is left out of it: a mean would flatten it.
fn even(by: &mut [[f32; 2]], sure: &[f32], columns: usize) {
    let together = together(by, sure, columns);
    let whole = |at: usize, axis: usize| {
        let [plain, across, down] = together[axis];
        plain + across * (at % columns) as f32 + down * (at / columns) as f32
    };
    let mut old: Vec<[f32; 2]> = by.iter().enumerate().map(|(at, by)| [by[0] - whole(at, 0), by[1] - whole(at, 1)]).collect();
    let rows = old.len() / columns;
    for _ in 0..2 {
        let now = (0..old.len()).map(|at| {
            let (x, y) = (at % columns, at / columns);
            let (mut sums, mut all) = ([0.0f32; 2], 0.0f32);
            for ny in y.saturating_sub(1)..(y + 2).min(rows) {
                for nx in x.saturating_sub(1)..(x + 2).min(columns) {
                    let near = if (nx, ny) == (x, y) { 10.0 } else if nx == x || ny == y { 1.0 } else { 0.5 };
                    let weight = near * (sure[ny * columns + nx] + 0.05);
                    sums[0] += weight * old[ny * columns + nx][0];
                    sums[1] += weight * old[ny * columns + nx][1];
                    all += weight;
                }
            }
            sums.map(|sum| sum / all)
        });
        old = now.collect();
    }
    for (at, by) in by.iter_mut().enumerate() {
        *by = [old[at][0] + whole(at, 0), old[at][1] + whole(at, 1)];
    }
}

/// The one plain, straight field that is closest to all of them: for each axis what
/// it is in the corner, and how it changes across and down.
fn together(by: &[[f32; 2]], sure: &[f32], columns: usize) -> [[f32; 3]; 2] {
    let mut sums = [[0.0f64; 3]; 3];
    let mut ends = [[0.0f64; 3]; 2];
    for (at, (by, sure)) in by.iter().zip(sure).enumerate() {
        let weight = f64::from(sure.min(400.0)) + 0.01;
        let place = [1.0, (at % columns) as f64, (at / columns) as f64];
        for i in 0..3 {
            for j in 0..3 {
                sums[i][j] += weight * place[i] * place[j];
            }
            ends[0][i] += weight * place[i] * f64::from(by[0]);
            ends[1][i] += weight * place[i] * f64::from(by[1]);
        }
    }
    let less = |of: &[[f64; 3]; 3], i: usize, j: usize| {
        let (a, b, c, d) = ((i + 1) % 3, (i + 2) % 3, (j + 1) % 3, (j + 2) % 3);
        of[a][c] * of[b][d] - of[a][d] * of[b][c]
    };
    let whole: f64 = (0..3).map(|j| sums[0][j] * less(&sums, 0, j)).sum();
    if whole.abs() < 1e-6 * sums[0][0].powi(3) {
        return [0, 1].map(|axis| [(ends[axis][0] / sums[0][0]) as f32, 0.0, 0.0]);
    }
    [0, 1].map(|axis| [0, 1, 2].map(|i| ((0..3).map(|j| less(&sums, i, j) * ends[axis][j]).sum::<f64>() / whole) as f32))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Size = Size { width: 640, height: 240 };

    /// A picture with something everywhere, as it looks at any place.
    fn drawn(x: f32, y: f32) -> f32 {
        120.0 + 40.0 * (x / 17.0).sin() * (y / 13.0).cos() + 25.0 * ((x + 2.0 * y) / 41.0).sin() + 12.0 * ((x / 19.0).sin() * 6.0).tanh() * ((y / 14.0).sin() * 6.0).tanh()
    }

    fn picture(from: impl Fn(f32, f32) -> (f32, f32)) -> Vec<u8> {
        (0..SIZE.pixels()).map(|at| { let (x, y) = from((at % 640) as f32, (at / 640) as f32); drawn(x, y).round() as u8 }).collect()
    }

    fn covered(at: usize) -> bool {
        let (x, y) = (at % 640, at / 640);
        (150..500).contains(&x) && (120..160).contains(&y) && x % 22 < 12
    }

    #[test]
    fn a_slow_move_and_a_zoom_are_seen_through_letters() {
        let places = Moves::places(Area { left: 150, right: 500, top: 120, bottom: 160 }, SIZE);
        let first = picture(|x, y| (x, y));
        let zoomed = |x: f32, y: f32| (320.0 + (x - 320.0) / 1.02 + 3.4, 120.0 + (y - 120.0) / 1.02 - 1.7);
        let second = picture(zoomed);
        let known = |at: usize| !covered(at);
        let (then, now) = (Sight::of(&first, SIZE, known), Sight::of(&second, SIZE, known));
        let moves = moves(&now, &then, places, None);
        let mut worst = 0.0f32;
        for y in (124..158).step_by(8) {
            for x in (160..500).step_by(20) {
                let (tx, ty) = zoomed(x as f32, y as f32);
                let [dx, dy] = moves.at(x as f32, y as f32);
                worst = worst.max((x as f32 + dx - tx).abs()).max((y as f32 + dy - ty).abs());
            }
        }
        assert!(worst < 0.25, "{worst}");
    }

    #[test]
    fn a_large_move_is_found_too_and_a_still_picture_stays_still() {
        let places = Moves::places(Area { left: 150, right: 500, top: 120, bottom: 160 }, SIZE);
        let first = picture(|x, y| (x, y));
        let known = |at: usize| !covered(at);
        let then = Sight::of(&first, SIZE, known);
        let far = moves(&Sight::of(&picture(|x, y| (x + 19.0, y)), SIZE, known), &then, places, None);
        let [dx, dy] = far.at(320.0, 140.0);
        assert!((dx - 19.0).abs() < 0.5 && dy.abs() < 0.5, "{dx} {dy}");
        let noisy: Vec<u8> = first.iter().enumerate().map(|(at, value)| value + ((at * 7919) % 3) as u8 - 1).collect();
        let still = moves(&Sight::of(&noisy, SIZE, known), &then, places, None);
        assert!(still.by.iter().all(|by| *by == [0.0; 2]), "{:?}", still.by.iter().find(|by| **by != [0.0; 2]));
    }
}
