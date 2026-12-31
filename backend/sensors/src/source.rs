//! One place readings come from. It is opened when it is first needed; after
//! a failure it is closed and tried again later, each time a little later.
use std::time::{Duration, Instant};

const WAITS: [Duration; 4] = [Duration::from_secs(5), Duration::from_secs(10), Duration::from_secs(30), Duration::from_secs(60)];

pub(crate) struct Source<T> {
    open: Option<T>,
    failures: usize,
    not_before: Option<Instant>,
}

impl<T> Default for Source<T> {
    fn default() -> Self {
        Self { open: None, failures: 0, not_before: None }
    }
}

impl<T> Source<T> {
    pub(crate) fn read<R>(&mut self, open: impl FnOnce() -> Option<T>, read: impl FnOnce(&mut T) -> Option<R>) -> Option<R> {
        self.read_at(Instant::now(), open, read)
    }

    fn read_at<R>(&mut self, now: Instant, open: impl FnOnce() -> Option<T>, read: impl FnOnce(&mut T) -> Option<R>) -> Option<R> {
        if self.not_before.is_some_and(|at| now < at) {
            return None;
        }
        if self.open.is_none() {
            self.open = open();
        }
        let reading = self.open.as_mut().and_then(read);
        if reading.is_some() {
            self.failures = 0;
            self.not_before = None;
        } else {
            self.open = None;
            self.not_before = Some(now + WAITS[self.failures.min(WAITS.len() - 1)]);
            self.failures += 1;
        }
        reading
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_that_fails_is_left_alone_for_longer_each_time() {
        let mut source = Source::<()>::default();
        let mut now = Instant::now();
        for wait in [5, 10, 30, 60, 60] {
            assert_eq!(source.read_at(now, || Some(()), |()| None::<u8>), None);
            let early = now + Duration::from_secs(wait - 1);
            assert_eq!(source.read_at(early, || panic!("opened too early"), |()| Some(1)), None);
            now += Duration::from_secs(wait);
        }
        assert_eq!(source.read_at(now, || Some(()), |()| Some(1)), Some(1), "it is back");
        assert_eq!(source.read_at(now, || panic!("it is still open"), |()| Some(2)), Some(2));
        // The next failure starts from the shortest wait again.
        assert_eq!(source.read_at(now, || None, |()| None::<u8>), None);
        assert_eq!(source.read_at(now + Duration::from_secs(5), || Some(()), |()| Some(3)), Some(3));
    }
}
