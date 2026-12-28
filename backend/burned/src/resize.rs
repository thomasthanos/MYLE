//! Makes planes of a picture smaller or larger.

use crate::find::Size;

/// For each value of the new length, where to begin in the old one and how much each value from there counts.
fn weights(from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
    let step = from as f64 / to as f64;
    (0..to)
        .map(|at| {
            if step >= 1.0 {
                // Smaller: the average of everything it stands for.
                let (start, end) = (at as f64 * step, ((at + 1) as f64 * step).min(from as f64));
                let first = start as usize;
                let shares = (first..(end.ceil() as usize).min(from)).map(|old| ((end.min((old + 1) as f64) - start.max(old as f64)) / (end - start)) as f32);
                (first, shares.collect())
            } else {
                // Larger: a smooth curve through the four around it (Catmull-Rom).
                let place = (at as f64 + 0.5) * step - 0.5;
                let (first, t) = (place.floor() as i64 - 1, (place - place.floor()) as f32);
                let curve = [((2.0 - t) * t - 1.0) * t / 2.0, ((3.0 * t - 5.0) * t * t + 2.0) / 2.0, ((4.0 - 3.0 * t) * t + 1.0) * t / 2.0, (t - 1.0) * t * t / 2.0];
                let start = first.clamp(0, from as i64 - 1) as usize;
                let last = (first + 3).clamp(0, from as i64 - 1) as usize;
                let mut shares = vec![0.0; last - start + 1];
                for (i, share) in curve.into_iter().enumerate() {
                    shares[(first + i as i64).clamp(start as i64, last as i64) as usize - start] += share;
                }
                (start, shares)
            }
        })
        .collect()
}

/// One plane in another size.
pub(crate) fn resized(plane: &[f32], from: Size, to: Size) -> Vec<f32> {
    if from == to {
        return plane.to_vec();
    }
    let (across, down) = (weights(from.width, to.width), weights(from.height, to.height));
    let mut half = vec![0.0; to.width * from.height];
    for (line, out) in plane.chunks_exact(from.width).zip(half.chunks_exact_mut(to.width)) {
        for (out, (start, shares)) in out.iter_mut().zip(&across) {
            *out = line[*start..].iter().zip(shares).map(|(value, share)| value * share).sum();
        }
    }
    let mut out = vec![0.0; to.pixels()];
    for (out, (start, shares)) in out.chunks_exact_mut(to.width).zip(&down) {
        for (line, share) in half[start * to.width..].chunks_exact(to.width).zip(shares) {
            for (out, value) in out.iter_mut().zip(line) {
                *out += value * share;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_or_even_picture_stays_so() {
        let (small, large) = (Size { width: 96, height: 48 }, Size { width: 128, height: 64 });
        assert!(resized(&vec![0.4; large.pixels()], large, small).iter().all(|value| (value - 0.4).abs() < 1e-5));
        let ramp: Vec<f32> = (0..small.pixels()).map(|at| (at % 96) as f32 / 96.0).collect();
        let wide = resized(&ramp, small, large);
        assert!((10..118).all(|x| (wide[20 * 128 + x] - ((x as f32 + 0.5) * 0.75 - 0.5) / 96.0).abs() < 1e-4));
        let back = resized(&wide, large, small);
        assert!((8..88).all(|x| (back[20 * 96 + x] - ramp[x]).abs() < 1e-3));
    }
}
