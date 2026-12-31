use std::time::Instant;

/// How fast a counter grows.
#[derive(Clone, Copy, Default)]
pub(crate) struct Rate(Option<(Instant, u64)>);
impl Rate {
    /// Per second, since the last time. `None` for the first time, and where
    /// the counter began anew: a drive or an adapter that was away. One that
    /// comes to the end of its numbers just goes on.
    pub(crate) fn per_second(&mut self, now: Instant, count: u64) -> Option<f64> {
        let (then, before) = self.0.replace((now, count))?;
        let seconds = now.saturating_duration_since(then).as_secs_f64();
        let grown = count.wrapping_sub(before);
        (seconds > 0.0 && grown < 1 << 63).then(|| grown as f64 / seconds)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;
    use super::*;

    #[test]
    fn a_rate_needs_two_points_in_time() {
        let mut rate = Rate::default();
        let start = Instant::now();
        assert_eq!(rate.per_second(start, 1000), None);
        assert_eq!(rate.per_second(start + Duration::from_secs(2), 5000), Some(2000.0));
        assert_eq!(rate.per_second(start + Duration::from_secs(2), 6000), None, "no time went by");
        assert_eq!(rate.per_second(start + Duration::from_secs(3), 10), None, "it began anew");
        assert_eq!(rate.per_second(start + Duration::from_secs(4), 110), Some(100.0));
        // Windows counts the time of a graphics card from below 0.
        rate.per_second(start + Duration::from_secs(5), -60_i64 as u64);
        assert_eq!(rate.per_second(start + Duration::from_secs(6), 40), Some(100.0));
    }
}
