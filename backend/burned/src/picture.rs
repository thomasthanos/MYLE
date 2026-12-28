//! Cuts what a painting network needs out of a frame, and puts what it painted
//! back. Only covered pixels change.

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

    fn colour(size: Size) -> Size {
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

    fn rgb(self, y: u8, u: u8, v: u8) -> [f32; 3] {
        let light = (f32::from(y) - self.range.0) / self.range.1;
        let red = light + 2.0 * (1.0 - self.red) * (f32::from(v) - 128.0) / self.range.2;
        let blue = light + 2.0 * (1.0 - self.blue) * (f32::from(u) - 128.0) / self.range.2;
        let green = (light - self.red * red - self.blue * blue) / (1.0 - self.red - self.blue);
        [red.clamp(0.0, 1.0), green.clamp(0.0, 1.0), blue.clamp(0.0, 1.0)]
    }

    fn light(self, [red, green, blue]: [f32; 3]) -> f32 {
        self.red * red + (1.0 - self.red - self.blue) * green + self.blue * blue
    }

    fn yuv(self, rgb: [f32; 3]) -> [f32; 3] {
        let light = self.light(rgb);
        [
            self.range.0 + light * self.range.1,
            128.0 + (rgb[2] - light) / (2.0 * (1.0 - self.blue)) * self.range.2,
            128.0 + (rgb[0] - light) / (2.0 * (1.0 - self.red)) * self.range.2,
        ]
    }
}

/// Takes covered parts out of frames, one after the other.
pub struct Cleaner {
    colours: Colours,
    /// The part of the picture that was looked at when the covers were made.
    looked: Size,
    last: Option<Painted>,
}

/// What was painted last, for the frames that show the same drawing.
struct Painted {
    window: Area,
    /// Which covers the hole is of, by where they are.
    covers: Vec<*const Cover>,
    hole: Vec<f32>,
    light: Vec<u8>,
    picture: Vec<f32>,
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

impl Cleaner {
    pub fn new(colours: Colours, video: Size) -> Self {
        Self { colours, looked: crate::looked(video), last: None }
    }

    /// Takes what the `covers` cover out of a frame. `paint` answers a request
    /// with a picture of the same size.
    pub fn clean<E>(&mut self, frame: &mut Frame, covers: &[&Cover], paint: impl FnOnce(Request) -> Result<Vec<f32>, E>) -> Result<(), E> {
        let Some(area) = covers.iter().map(|cover| place(cover.area, self.looked, frame.size)).reduce(Area::with) else { return Ok(()) };
        let (window, painted) = window(area, frame.size);
        let of: Vec<*const Cover> = covers.iter().map(|&cover| std::ptr::from_ref(cover)).collect();
        let light = cut(&frame.data, frame.size.width, window);
        let last = self.last.take().filter(|last| last.window == window && last.covers == of);
        let now = match last {
            Some(last) if unchanged(&last.light, &light, &last.hole) => last,
            last => {
                let hole = last.map_or_else(|| hole(covers, window, self.looked, frame.size), |last| last.hole);
                let request = request(frame, window, &hole, self.colours, painted);
                let picture = paint(request)?;
                let whole = Size { width: window.width(), height: window.height() };
                let picture = picture.chunks_exact(painted.pixels()).flat_map(|plane| resized(plane, painted, whole)).collect();
                Painted { window, covers: of, hole, light, picture }
            }
        };
        blend(frame, &now, self.colours);
        self.last = Some(now);
        Ok(())
    }
}

fn request(frame: &Frame, window: Area, hole: &[f32], colours: Colours, painted: Size) -> Request {
    let size = Size { width: window.width(), height: window.height() };
    let colour = Frame::colour(frame.size);
    let (us, vs) = frame.data[frame.size.pixels()..].split_at(colour.pixels());
    let mut planes = [(); 3].map(|()| vec![0.0; size.pixels()]);
    let known: Vec<f32> = hole.iter().map(|&hole| if hole >= 1.0 { 0.0 } else { 1.0 }).collect();
    for y in 0..size.height {
        for x in 0..size.width {
            let at = y * size.width + x;
            if known[at] == 0.0 {
                continue;
            }
            let (fx, fy) = (window.left + x, window.top + y);
            let near = fy / 2 * colour.width + fx / 2;
            let rgb = colours.rgb(frame.data[fy * frame.size.width + fx], us[near], vs[near]);
            for (plane, value) in planes.iter_mut().zip(rgb) {
                plane[at] = value;
            }
        }
    }
    // Made smaller, a pixel is the average of what is known of it: letters do not bleed into what is around them.
    let share = resized(&known, size, painted);
    let mask: Vec<f32> = share.iter().map(|&share| if share < 0.5 { 1.0 } else { 0.0 }).collect();
    let mut values = Vec::with_capacity(3 * painted.pixels());
    for plane in &planes {
        values.extend(resized(plane, size, painted).iter().zip(&share).map(|(&value, &share)| if share < 0.5 { 0.0 } else { value / share }));
    }
    Request { width: painted.width, height: painted.height, values, mask }
}

/// Where an area of the looked-at part is in the whole picture.
fn place(area: Area, looked: Size, frame: Size) -> Area {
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
fn window(area: Area, frame: Size) -> (Area, Size) {
    let scale = (frame.height as f64 / PAINTED_HIGH as f64).max(1.0);
    let around = (frame.height / 32).max(16);
    let fit = |from: usize, to: usize, step: usize, least: usize, whole: usize| {
        let most = (whole as f64 / scale) as usize / 8 * 8;
        let painted = (((to - from + 2 * around) as f64 / scale) as usize).max(least).next_multiple_of(step).min(most);
        let length = ((painted as f64 * scale) as usize).min(whole);
        let start = ((from + to) / 2).saturating_sub(length / 2).min(whole - length) & !1;
        (start, start + length, painted)
    };
    let (left, right, width) = fit(area.left, area.right, STEP.width, STEP.width, frame.width);
    let (top, bottom, height) = fit(area.top, area.bottom, STEP.height, LEAST_HIGH, frame.height);
    (Area { left, top, right, bottom }, Size { width, height })
}

/// How much of each pixel in the window is painted: all of a covered one, and less and less of those around.
fn hole(covers: &[&Cover], window: Area, looked: Size, frame: Size) -> Vec<f32> {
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

fn cut(plane: &[u8], width: usize, window: Area) -> Vec<u8> {
    (window.top..window.bottom).flat_map(|y| plane[y * width + window.left..y * width + window.right].iter().copied()).collect()
}

/// Whether both show the same drawing, apart from compression noise.
fn unchanged(before: &[u8], now: &[u8], hole: &[f32]) -> bool {
    let (mut all, mut sum, mut far) = (0usize, 0usize, 0usize);
    for ((&before, &now), &hole) in before.iter().zip(now).zip(hole).step_by(3) {
        if hole == 0.0 {
            let apart = usize::from(before.abs_diff(now));
            all += 1;
            sum += apart;
            far += usize::from(apart > 10);
        }
    }
    all > 0 && sum * 10 <= all * 9 && far * 400 <= all
}

fn blend(frame: &mut Frame, painted: &Painted, colours: Colours) {
    let Painted { window, hole, picture, .. } = painted;
    let (width, height) = (window.width(), window.height());
    let colour = Frame::colour(frame.size);
    let (ys, rest) = frame.data.split_at_mut(frame.size.pixels());
    let (us, vs) = rest.split_at_mut(colour.pixels());
    let mix = |old: &mut u8, new: f32, much: f32| *old = (f32::from(*old) * (1.0 - much) + new * much).round().clamp(0.0, 255.0) as u8;
    // The window begins at an even place, so every four pixels here share one colour.
    for y in (0..height).step_by(2) {
        for x in (0..width).step_by(2) {
            let (mut u, mut v, mut much, mut count) = (0.0, 0.0, 0.0f32, 0.0);
            for (x, y) in [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)] {
                let at = y * width + x;
                if x >= width || y >= height || hole[at] == 0.0 {
                    continue;
                }
                let rgb = [0, 1, 2].map(|plane| picture[plane * width * height + at].clamp(0.0, 1.0));
                let [light, blue, red] = colours.yuv(rgb);
                mix(&mut ys[(window.top + y) * frame.size.width + window.left + x], light, hole[at]);
                u += blue;
                v += red;
                much = much.max(hole[at]);
                count += 1.0;
            }
            if count > 0.0 {
                let at = (window.top + y) / 2 * colour.width + (window.left + x) / 2;
                mix(&mut us[at], u / count, much);
                mix(&mut vs[at], v / count, much);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_come_back_as_they_were() {
        for (matrix, full) in [("bt709", false), ("smpte170m", false), ("bt709", true)] {
            let colours = Colours::new(matrix, full);
            for (y, u, v) in [(16, 128, 128), (180, 120, 140), (90, 150, 110), (235, 128, 128)] {
                let [ny, nu, nv] = colours.yuv(colours.rgb(y, u, v));
                assert!((ny - f32::from(y)).abs() < 1.0 && (nu - f32::from(u)).abs() < 1.0 && (nv - f32::from(v)).abs() < 1.0, "{matrix} {y} {u} {v}: {ny} {nu} {nv}");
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
                let (window, painted) = window(area, frame);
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
        let (window, _) = window(place, frame);
        let hole = hole(&[&cover], window, looked, frame);
        let at = |x: usize, y: usize| hole[(y - window.top) * window.width() + x - window.left];
        assert_eq!((at(320, 330), at(299, 330), at(298, 330), at(296, 330)), (1.0, 0.75, 0.5, 0.0));
        let mut picture = Frame::new(frame);
        picture.data.fill(100);
        let painted = Painted { window, covers: Vec::new(), light: Vec::new(), picture: vec![1.0; 3 * hole.len()], hole };
        blend(&mut picture, &painted, Colours::new("bt709", false));
        assert_eq!((picture.data[330 * 640 + 320], picture.data[330 * 640 + 290], picture.data[300 * 640 + 320]), (235, 100, 100));
    }

    #[test]
    fn a_drawing_that_stays_is_painted_once() {
        let size = Size { width: 640, height: 360 };
        let area = Area { left: 600, right: 680, top: 220, bottom: 260 };
        let cover = Cover { area, pixels: vec![1; area.width() * area.height()] };
        let mut cleaner = Cleaner::new(Colours::new("bt709", false), size);
        let mut asked = 0;
        for light in [100, 100, 100, 160] {
            let mut frame = Frame::new(size);
            frame.data.fill(light);
            cleaner
                .clean(&mut frame, &[&cover], |request| {
                    asked += 1;
                    assert_eq!((request.values.len(), request.mask.len()), (3 * request.width * request.height, request.width * request.height));
                    Ok::<_, ()>(vec![1.0; request.values.len()])
                })
                .unwrap();
            assert_eq!((frame.data[330 * 640 + 320], frame.data[0]), (235, light));
        }
        assert_eq!(asked, 2);
    }

    #[test]
    fn the_same_drawing_is_known_through_noise() {
        let before = vec![100; 30_000];
        let hole = vec![0.0; 30_000];
        let noisy: Vec<u8> = (0..30_000).map(|i| 100 + (i % 2) as u8).collect();
        assert!(unchanged(&before, &noisy, &hole));
        let mut moved = before.clone();
        moved[..600].fill(160);
        assert!(!unchanged(&before, &moved, &hole));
    }
}
