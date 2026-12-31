//! Windows' performance counters, by their English names, whatever language Windows is in.
use std::ptr::{null, null_mut};
use windows_sys::Win32::System::Performance::{
    PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};

/// Not in the bindings (`pdh.h`): the value as it is, also above 100.
const PDH_FMT_NOCAP100: u32 = 0x8000;

/// Some counters that are read together.
pub(crate) struct Query(PDH_HQUERY);
#[derive(Clone, Copy)]
pub(crate) struct Counter(PDH_HCOUNTER);

impl Query {
    pub(crate) fn open() -> Option<Self> {
        let mut query = null_mut();
        // SAFETY: a query of this process's own, closed on drop.
        (unsafe { PdhOpenQueryW(null(), 0, &mut query) } == 0).then_some(Self(query))
    }
    /// `None`: this Windows, or this PC, does not have it.
    pub(crate) fn add(&self, path: &str) -> Option<Counter> {
        let path: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
        let mut counter = null_mut();
        // SAFETY: the query is open, and the path ends with a zero and outlives the call.
        (unsafe { PdhAddEnglishCounterW(self.0, path.as_ptr(), 0, &mut counter) } == 0).then_some(Counter(counter))
    }
    pub(crate) fn collect(&self) -> bool {
        // SAFETY: the query is open.
        unsafe { PdhCollectQueryData(self.0) == 0 }
    }
    /// The value of every instance that has one, by its name. Empty for a rate that was collected only once.
    pub(crate) fn values(&self, counter: Counter) -> Vec<(String, f64)> {
        let (mut bytes, mut count) = (0, 0);
        let format = PDH_FMT_DOUBLE | PDH_FMT_NOCAP100;
        // SAFETY: without room, Windows only says how much it needs.
        if unsafe { PdhGetFormattedCounterArrayW(counter.0, format, &mut bytes, &mut count, null_mut()) } != PDH_MORE_DATA {
            return Vec::new();
        }
        // The names come after the items, in the same room.
        let mut room = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); (bytes as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>())];
        // SAFETY: the room is as large as was asked for; the names point into it.
        unsafe {
            if PdhGetFormattedCounterArrayW(counter.0, format, &mut bytes, &mut count, room.as_mut_ptr()) != 0 {
                return Vec::new();
            }
            room[..count as usize]
                .iter()
                .filter(|item| matches!(item.FmtValue.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA))
                .map(|item| (text(item.szName), item.FmtValue.Anonymous.doubleValue))
                .filter(|(_, value)| value.is_finite())
                .collect()
        }
    }
}
impl Drop for Query {
    fn drop(&mut self) {
        // SAFETY: opened by this value, which nobody uses any more; its counters go with it.
        unsafe { PdhCloseQuery(self.0) };
    }
}
/// # Safety
/// `text` is null, or ends with a zero.
unsafe fn text(text: *const u16) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: the caller's promise.
    unsafe {
        let length = (0..).take_while(|&at| *text.add(at) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(text, length))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_counter_gives_what_windows_has() {
        let query = Query::open().unwrap();
        let memory = query.add(r"\Memory\Available Bytes").unwrap();
        assert!(query.add(r"\Memory\No such counter").is_none());
        assert!(query.collect());
        let values = query.values(memory);
        assert!(matches!(&values[..], [(_, bytes)] if *bytes > 1e6), "{values:?}");
    }
}
