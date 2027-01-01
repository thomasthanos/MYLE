//! The memory in use, as Task Manager counts it: without the pages that only
//! wait to be written to the disk.
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use crate::board::Report;
use crate::counters::{Counter, Query};
use crate::model::{Device, Kind, Reason, What};
use crate::threads::Source;

pub(crate) fn device() -> Device {
    Device { id: "memory".into(), kind: Kind::Memory, name: "Memory".into(), detail: String::new(), limit: None, rank: 0 }
}
pub(crate) struct Memory {
    query: Option<(Query, Counter)>,
}
impl Memory {
    pub(crate) fn open() -> Result<Box<dyn Source>, Reason> {
        let query = Query::open().and_then(|query| query.add(r"\Memory\Modified Page List Bytes").map(|waiting| (query, waiting)));
        Ok(Box::new(Self { query }))
    }
}
impl Source for Memory {
    fn look(&mut self, report: &mut Report) -> Result<(), Reason> {
        let mut status = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        // SAFETY: a local struct that says its own size.
        if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 || status.ullTotalPhys == 0 {
            return Err(Reason::Failed);
        }
        let waiting = self.query.as_ref().filter(|(query, _)| query.collect()).and_then(|(query, waiting)| query.values(*waiting).first().map(|(_, bytes)| *bytes));
        let used = (status.ullTotalPhys.saturating_sub(status.ullAvailPhys)) as f64 - waiting.unwrap_or_default();
        report.device(device()).value(What::Used, Some(used.max(0.0))).value(What::Total, Some(status.ullTotalPhys as f64));
        Ok(())
    }
}
