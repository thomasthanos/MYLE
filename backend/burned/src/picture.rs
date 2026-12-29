//! Cuts what a painting network needs out of a picture, and puts what stands
//! behind letters back into a frame. Only covered pixels change.

use crate::find::Size;
use crate::lines::{Area, Cover};
use crate::resize::resized;

/// One picture as video has it: brightness for each pixel, colour for every four.
#[derive(Clone)]
pub struct Frame {
    pub size: Size,
    pub data: Vec<u8>,
}

impl Frame {
    pub fn new(size: Size) -> Self {
        Self { size, data: vec![0; Self::bytes(size)] }
    }

    pub fn bytes(size: Size) -> usize {
        size.pixels() + 2 * Self::colour(size).pixels()
    }

    pub(crate) fn colour(size: Size) -> Size {
        Size { width: size.width.div_ceil(2), height: size.height.div_ceil(2) }
    }
}

/// How brightness and colour are told apart in a video.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colours {
    red: f32,
    blue: f32,
    /// The least and the full range of brightness, and the full range of colour.
    range: (f32, f32, f32),
}

impl Colours {
    pub fn new(matrix: &str, full: bool) -> Self {
        let (red, blue) = match matrix {
            "smpte170m" | "bt470bg" | "fcc" => (0.299, 0.114),
            "bt2020nc" => (0.2627, 0.0593),
            "smpte240m" => (0.212, 0.087),
            _ => (0.2126, 0.0722),
        };
        Self { red, blue, range: if full { (0.0, 255.0, 255.0) } else { (16.0, 219.0, 224.0) } }
    }

    pub(crate) fn rgb(self, [y, u, v]: [f32; 3]) -> [f32; 3] {
        let light = (y - self.range.0) / self.range.1;
        let red = light + 2.0 * (1.0 - self.red) * (v - 128.0) / self.range.2;
        let blue = light + 2.0 * (1.0 - self.blue) * (u - 128.0) / self.range.2;
        let green = (light - self.red * red - self.blue * blue) / (1.0 - self.red - self.blue);
        [red.clamp(0.0, 1.0), green.clamp(0.0, 1.0), blue.clamp(0.0, 1.0)]
    }

    fn light(self, [red, green, blue]: [f32; 3]) -> f32 {
        self.red * red + (1.0 - self.red - self.blue) * green + self.blue * blue
    }

    pub(crate) fn yuv(self, rgb: [f32; 3]) -> [f32; 3] {
        let light = self.light(rgb);
        [
            self.range.0 + light * self.range.1,
            128.0 + (rgb[2] - light) / (2.0 * (1.0 - self.blue)) * self.range.2,
            128.0 + (rgb[0] - light) / (2.0 * (1.0 - self.red)) * self.range.2,
        ]
    }
}

/// A part of a frame for the network: red, green and blue after each other from
/// 0 to 1, and 1 for each pixel it is to paint.
pub struct Request {
    pub width: usize,
    pub height: usize,
    pub values: Vec<f32>,
    pub mask: Vec<f32>,
}

/// Holes reach softly this far into what is around them.
const SOFT: usize = 3;
/// Pictures higher than this are painted as if they were no higher: what is put
/// back is as true to the original (measured on frames without subtitles), in
/// half the time.
const PAINTED_HIGH: usize = 810;
/// The network prepares itself for each new size, which takes seconds: so there are few.
const STEP: Size = Size { width: 384, height: 96 };
const LEAST_HIGH: usize = 192;

/// What the network needs to paint what is not known around `area`, and where
/// that is in the picture. `known` gives a pixel's colour, if it has one.
/// `whole` is the frame that the picture is the lower part of.
pub(crate) fn request(area: Area, picture: Size, whole: Size, known: impl Fn(usize) -> Option<[f32; 3]> + Sync) -> (Area, Request) {
    let (window, painted) = window(area, picture, whole);
    let size = Size { width: window.width(), height: window.height() };
    let found = shared(size.pixels(), |at| known((window.top + at / size.width) * picture.width + window.left + at % size.width));
    let found = &found;
    // Made smaller, a pixel is the average of what is known of it: letters do not bleed into what is around them.
    let smaller = move |of: &(dyn Fn([f32; 3]) -> f32 + Sync)| resized(&found.iter().map(|rgb| rgb.map_or(0.0, of)).collect::<Vec<f32>>(), size, painted);
    let [share, red, green, blue] = std::thread::scope(|scope| {
        let parts = [scope.spawn(move || smaller(&|_| 1.0)), scope.spawn(move || smaller(&|rgb| rgb[0])), scope.spawn(move || smaller(&|rgb| rgb[1])), scope.spawn(move || smaller(&|rgb| rgb[2]))];
        parts.map(|part| part.join().expect("a plane is made smaller"))
    });
    let mask: Vec<f32> = share.iter().map(|&share| if share < 0.5 { 1.0 } else { 0.0 }).collect();
    let mut values = Vec::with_capacity(3 * painted.pixels());
    for plane in [red, green, blue] {
        values.extend(plane.iter().zip(&share).map(|(&value, &share)| if share < 0.5 { 0.0 } else { value / share }));
    }
    (window, Request { width: painted.width, height: painted.height, values, mask })
}

/// The three planes that a network painted, as large as what they are for.
pub(crate) fn enlarged(planes: &[f32], from: Size, to: Size) -> Vec<Vec<f32>> {
    std::thread::scope(|scope| {
        let parts: Vec<_> = planes.chunks_exact(from.pixels()).map(|plane| scope.spawn(move || resized(plane, from, to))).collect();
        parts.into_iter().map(|part| part.join().expect("a plane is made larger")).collect()
    })
}

/// What `work` gives for each number up to `count`, worked out by a few threads.
pub(crate) fn shared<T: Send>(count: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(1, |cores| (cores.get() / 4).clamp(1, 4));
    let (each, work) = (count.div_ceil(threads).max(1), &work);
    std::thread::scope(|scope| {
        let parts: Vec<_> = (0..count).step_by(each).map(|from| scope.spawn(move || (from..(from + each).min(count)).map(work).collect::<Vec<T>>())).collect();
        let mut all = Vec::with_capacity(count);
        for part in parts {
            all.append(&mut part.join().expect("a part of the work ended early"));
        }
        all
    })
}

/// Where an area of the looked-at part is in the whole picture.
pub(crate) fn place(area: Area, looked: Size, frame: Size) -> Area {
    let scale = frame.height as f64 / crate::LOOKED_HIGH as f64;
    let above = crate::LOOKED_HIGH - looked.height;
    let across = frame.width as f64 / looked.width as f64;
    Area {
        left: ((area.left as f64 * across) as usize).min(frame.width - 1),
        top: (((area.top + above) as f64 * scale) as usize).min(frame.height - 1),
        right: ((area.right as f64 * across).ceil() as usize).min(frame.width),
        bottom: (((area.bottom + above) as f64 * scale).ceil() as usize).min(frame.height),
    }
}

/// What the network sees: the area with enough around it to go by. And how large it is painted.
fn window(area: Area, picture: Size, whole: Size) -> (Area, Size) {
    let scale = (whole.height as f64 / PAINTED_HIGH as f64).max(1.0);
    let around = (whole.height / 32).max(16);
    let fit = |from: usize, to: usize, step: usize, least: usize, whole: usize| {
        let most = (whole as f64 / scale) as usize / 8 * 8;
        let painted = (((to - from + 2 * around) as f64 / scale) as usize).max(least).next_multiple_of(step).min(most);
        let length = ((painted as f64 * scale) as usize).min(whole);
        let start = ((from + to) / 2).saturating_sub(length / 2).min(whole - length) & !1;
        (start, start + length, painted)
    };
    let (left, right, width) = fit(area.left, area.right, STEP.width, STEP.width, picture.width);
    let (top, bottom, height) = fit(area.top, area.bottom, STEP.height, LEAST_HIGH, picture.height);
    (Area { left, top, right, bottom }, Size { width, height })
}

/// How much of each pixel in the window is painted: all of a covered one, and less and less of those around.
pub(crate) fn hole(covers: &[&Cover], window: Area, looked: Size, frame: Size) -> Vec<f32> {
    let above = crate::LOOKED_HIGH - looked.height;
    let size = Size { width: window.width(), height: window.height() };
    let mut covered = vec![0u8; size.pixels()];
    for cover in covers {
        for y in 0..size.height {
            let Some(row) = ((window.top + y) * crate::LOOKED_HIGH / frame.height).checked_sub(above + cover.area.top).filter(|&row| row < cover.area.height()) else { continue };
            let line = &cover.pixels[row * cover.area.width()..(row + 1) * cover.area.width()];
            for x in 0..size.width {
                let column = ((window.left + x) * looked.width / frame.width).checked_sub(cover.area.left);
                if column.and_then(|column| line.get(column)) == Some(&1) {
                    covered[y * size.width + x] = 1;
                }
            }
        }
    }
    let mut hole: Vec<f32> = covered.iter().map(|&on| f32::from(on)).collect();
    let (mut wide, mut copy) = (Vec::new(), Vec::new());
    for step in 1..=SOFT {
        crate::find::grow(&covered, &mut wide, &mut copy, size, step);
        for (hole, &on) in hole.iter_mut().zip(&wide) {
            if on != 0 && *hole == 0.0 {
                *hole = 1.0 - step as f32 / (SOFT + 1) as f32;
            }
        }
    }
    hole
}

/// Puts `values` into a frame: brightness and the two colours for each pixel of
/// `at`, which counts from the line `top` on, as much as `much` says.
pub(crate) fn blend(frame: &mut Frame, top: usize, at: &[u32], much: &[f32], values: &[[f32; 3]]) {
    let width = frame.size.width;
    let colour = Frame::colour(frame.size);
    let (ys, rest) = frame.data.split_at_mut(frame.size.pixels());
    let (us, vs) = rest.split_at_mut(colour.pixels());
    let mix = |old: &mut u8, new: f32, much: f32| *old = (f32::from(*old) * (1.0 - much) + new * much).round().clamp(0.0, 255.0) as u8;
    // Every four pixels share one colour: the mean of what the covered ones have.
    let mut shared: Vec<[f32; 4]> = Vec::new();
    let line = |y: usize| (y / 2) * colour.width;
    let (first, last) = (at.first().map_or(0, |&at| at as usize / width), at.last().map_or(0, |&at| at as usize / width));
    shared.resize(line(last) + colour.width - line(first), [0.0; 4]);
    for (&at, &[light, blue, red]) in at.iter().zip(values) {
        let (x, y, much) = (at as usize % width, at as usize / width, much[at as usize]);
        mix(&mut ys[(top + y) * width + x], light, much);
        let shared = &mut shared[line(y) - line(first) + x / 2];
        *shared = [shared[0] + blue, shared[1] + red, shared[2].max(much), shared[3] + 1.0];
    }
    let from = line(top) + line(first);
    for (at, [blue, red, much, count]) in shared.into_iter().enumerate().filter(|(_, shared)| shared[3] > 0.0) {
        mix(&mut us[from + at], blue / count, much);
        mix(&mut vs[from + at], red / count, much);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_come_back_as_they_were() {
        for (matrix, full) in [("bt709", false), ("smpte170m", false), ("bt709", true)] {
            let colours = Colours::new(matrix, full);
            for (y, u, v) in [(16.0, 128.0, 128.0), (180.0, 120.0, 140.0), (90.0, 150.0, 110.0), (235.0, 128.0, 128.0)] {
                let [ny, nu, nv] = colours.yuv(colours.rgb([y, u, v]));
                assert!((ny - y).abs() < 1.0 && (nu - u).abs() < 1.0 && (nv - v).abs() < 1.0, "{matrix} {y} {u} {v}: {ny} {nu} {nv}");
            }
        }
    }

    #[test]
    fn a_window_holds_what_is_covered_in_one_of_a_few_sizes() {
        let mut sizes = std::collections::BTreeSet::new();
        for frame in [Size { width: 1908, height: 1080 }, Size { width: 1280, height: 720 }, Size { width: 3840, height: 2160 }, Size { width: 640, height: 360 }] {
            for (left, right, high) in [(0, 40, 60), (260, 740, 60), (300, 700, 150), (0, 1000, 60), (970, 1000, 60)] {
                let of = |part: usize| part * frame.width / 1000;
                let area = Area { left: of(left), right: of(right), top: frame.height - high * frame.height / 1080, bottom: frame.height };
                let (window, painted) = window(area, frame, frame);
                assert!(window.left <= area.left + 10 && window.right + 10 >= area.right && window.top <= area.top && window.bottom <= frame.height, "{window:?}");
                assert!(window.left % 2 == 0 && window.top % 2 == 0 && painted.width % 8 == 0 && painted.height % 8 == 0 && painted.width <= window.width(), "{painted:?}");
                sizes.insert((painted.width, painted.height));
            }
        }
        assert!(sizes.len() <= 10, "{sizes:?}");
    }

    #[test]
    fn only_what_is_covered_changes_and_softly_around_it() {
        let (frame, looked) = (Size { width: 640, height: 360 }, Size { width: 1280, height: 302 });
        let area = Area { left: 600, right: 680, top: 220, bottom: 260 };
        let cover = Cover { area, pixels: vec![1; area.width() * area.height()] };
        let place = place(area, looked, frame);
        assert_eq!((place.left, place.right, place.top, place.bottom), (300, 340, 319, 339));
        let band = Area { left: 0, right: 640, top: 200, bottom: 360 };
        let hole = hole(&[&cover], band, looked, frame);
        let of = |x: usize, y: usize| hole[(y - 200) * 640 + x];
        assert_eq!((of(320, 330), of(299, 330), of(298, 330), of(296, 330)), (1.0, 0.75, 0.5, 0.0));
        let mut picture = Frame::new(frame);
        picture.data.fill(100);
        let at: Vec<u32> = (0..hole.len() as u32).filter(|&at| hole[at as usize] > 0.0).collect();
        blend(&mut picture, 200, &at, &hole, &vec![[235.0, 90.0, 140.0]; at.len()]);
        assert_eq!((picture.data[330 * 640 + 320], picture.data[330 * 640 + 290], picture.data[300 * 640 + 320]), (235, 100, 100));
        let colour = |plane: usize, x: usize, y: usize| picture.data[640 * 360 + plane * 320 * 180 + y / 2 * 320 + x / 2];
        assert_eq!((colour(0, 320, 330), colour(1, 320, 330), colour(0, 280, 330)), (90, 140, 100));
    }
}
