//! The processor's load through Windows' performance counters. `% Processor
//! Utility` is the one Task Manager shows: it counts how fast the cores run
//! too, where the older `% Processor Time` only counts whether they are busy.
use std::ptr::{null, null_mut};
use windows_sys::Win32::System::Performance::{
    PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterValue, PdhOpenQueryW,
};

const PATH: *const u16 = windows_sys::w!(r"\Processor Information(_Total)\% Processor Utility");
/// Not in the bindings (`pdh.h`): the value as it is, also above 100.
const PDH_FMT_NOCAP100: u32 = 0x8000;

pub(crate) struct Counter {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    primed: bool,
}

impl Counter {
    pub(crate) fn open() -> Option<Self> {
        let mut query = null_mut();
        // SAFETY: a query of this process's own, closed on drop.
        if unsafe { PdhOpenQueryW(null(), 0, &mut query) } != 0 {
            return None;
        }
        let mut this = Self { query, counter: null_mut(), primed: false };
        // SAFETY: the query is open and the path ends with a zero.
        (unsafe { PdhAddEnglishCounterW(query, PATH, 0, &mut this.counter) } == 0).then_some(this)
    }

    /// `None`: the counter does not answer. `Some(None)`: the first reading,
    /// with nothing before it to measure from.
    pub(crate) fn read(&mut self) -> Option<Option<f32>> {
        // SAFETY: the query is open.
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return None;
        }
        if !std::mem::replace(&mut self.primed, true) {
            return Some(None);
        }
        let mut value = PDH_FMT_COUNTERVALUE::default();
        // SAFETY: the counter belongs to the open query, and `value` is a local.
        let status = unsafe {
            PdhGetFormattedCounterValue(self.counter, PDH_FMT_DOUBLE | PDH_FMT_NOCAP100, null_mut(), &mut value)
        };
        if status != 0 || !matches!(value.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA) {
            return None;
        }
        // SAFETY: a double was asked for.
        percent(unsafe { value.Anonymous.doubleValue }).map(Some)
    }
}

/// A boosted processor does more than its rated 100%: Task Manager stops there as well.
fn percent(value: f64) -> Option<f32> {
    (value.is_finite() && value >= 0.0).then(|| value.min(100.0) as f32)
}

impl Drop for Counter {
    fn drop(&mut self) {
        // SAFETY: opened by this value, which nobody uses any more.
        unsafe { PdhCloseQuery(self.query) };
    }
}

#[cfg(test)]
mod tests {
    use super::percent;

    #[test]
    fn a_load_stays_between_0_and_100() {
        assert_eq!(percent(11.25), Some(11.25));
        assert_eq!(percent(137.0), Some(100.0), "above its rated speed");
        assert_eq!(percent(-1.0), None);
        assert_eq!(percent(f64::NAN), None);
    }
}
