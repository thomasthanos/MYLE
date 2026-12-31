//! Every graphics card, through Windows' graphics kernel, as Task Manager
//! reads them. The built-in one of a processor has no more than this.
use std::time::{Duration, Instant};
use std::sync::atomic::Ordering;
use windows_sys::Wdk::Graphics::Direct3D::{
    D3DKMT_ADAPTER_PERFDATA, D3DKMT_ADAPTERADDRESS, D3DKMT_ADAPTERINFO, D3DKMT_ADAPTERREGISTRYINFO, D3DKMT_CLOSEADAPTER, D3DKMT_ENUMADAPTERS2,
    D3DKMT_QUERYADAPTERINFO, D3DKMT_QUERYSTATISTICS, D3DKMT_QUERYSTATISTICS_ADAPTER, D3DKMT_QUERYSTATISTICS_NODE, D3DKMT_QUERYSTATISTICS_SEGMENT, D3DKMT_SEGMENTSIZEINFO,
    D3DKMTCloseAdapter, D3DKMTEnumAdapters2, D3DKMTQueryAdapterInfo, D3DKMTQueryStatistics, KMTQAITYPE_ADAPTERADDRESS, KMTQAITYPE_ADAPTERPERFDATA,
    KMTQAITYPE_ADAPTERREGISTRYINFO, KMTQAITYPE_ADAPTERTYPE, KMTQAITYPE_GETSEGMENTSIZE, KMTQAITYPE_PHYSICALADAPTERDEVICEIDS, KMTQUERYADAPTERINFOTYPE,
};
use windows_sys::Win32::Foundation::LUID;
use super::{NVIDIA, NVIDIA_READS, id};
use crate::board::{Report, Value};
use crate::model::{Device, Kind, Reason, What, tidy};
use crate::rate::Rate;
use crate::threads::Source;

/// Cards seldom come and go.
const LIST_AGAIN: Duration = Duration::from_secs(30);
/// A built-in card keeps some of the PC's memory for itself; it works with what it is lent. A card has more than this.
const OWN_MEMORY: u64 = 512 << 20;
/// `D3DKMT_ADAPTERTYPE`: it draws, and it is neither software nor a screen that is not there.
const RENDERS: u32 = 1;
const NO_CARD: u32 = 1 << 2 | 1 << 6 | 1 << 7;

/// An open adapter. Its number is let go of with it.
struct Adapter {
    handle: u32,
    luid: LUID,
}
impl Drop for Adapter {
    fn drop(&mut self) {
        // SAFETY: opened by `adapters`, and closed once.
        unsafe { D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: self.handle }) };
    }
}
fn adapters() -> Vec<Adapter> {
    let mut list = [D3DKMT_ADAPTERINFO::default(); 32];
    let mut all = D3DKMT_ENUMADAPTERS2 { NumAdapters: list.len() as u32, pAdapters: list.as_mut_ptr() };
    // SAFETY: the list has the length it is said to have.
    if unsafe { D3DKMTEnumAdapters2(&mut all) } != 0 {
        return Vec::new();
    }
    list[..all.NumAdapters as usize].iter().map(|found| Adapter { handle: found.hAdapter, luid: found.AdapterLuid }).collect()
}
impl Adapter {
    fn ask<T: Default>(&self, what: KMTQUERYADAPTERINFOTYPE) -> Option<T> {
        let mut answer = T::default();
        let mut query = D3DKMT_QUERYADAPTERINFO { hAdapter: self.handle, Type: what, pPrivateDriverData: (&raw mut answer).cast(), PrivateDriverDataSize: size_of::<T>() as u32 };
        // SAFETY: the callers ask for the struct that belongs to `what`, and it says its own size.
        (unsafe { D3DKMTQueryAdapterInfo(&mut query) } == 0).then_some(answer)
    }
    fn count(&self, change: impl FnOnce(&mut D3DKMT_QUERYSTATISTICS)) -> Option<D3DKMT_QUERYSTATISTICS> {
        let mut query = D3DKMT_QUERYSTATISTICS { AdapterLuid: self.luid, ..Default::default() };
        change(&mut query);
        // SAFETY: Windows writes the answer into the struct, which is its own, although the binding says it only reads it.
        (unsafe { D3DKMTQueryStatistics(&raw mut query) } == 0).then_some(query)
    }
}
/// 16 bit letters up to the first zero.
fn text(letters: &[u16]) -> String {
    String::from_utf16_lossy(letters.split(|&letter| letter == 0).next().unwrap_or_default())
}
/// `D3DKMT_QUERY_DEVICE_IDS`: which of the physical adapters is asked about, and then its maker, and more.
#[repr(C)]
#[derive(Default)]
struct DeviceIds {
    physical: u32,
    vendor: u32,
    rest: [u32; 5],
}

struct Card {
    adapter: Adapter,
    device: Device,
    nvidia: bool,
    engines: Vec<Rate>,
    /// Parts of its memory, and whether each is the PC's own memory, lent to it.
    segments: Vec<bool>,
    /// How much it has of its own, and how much the PC can lend it.
    sizes: D3DKMT_SEGMENTSIZEINFO,
}
impl Card {
    fn new(adapter: Adapter) -> Option<Self> {
        let kind: u32 = adapter.ask(KMTQAITYPE_ADAPTERTYPE)?;
        if kind & RENDERS == 0 || kind & NO_CARD != 0 {
            return None;
        }
        let place: D3DKMT_ADAPTERADDRESS = adapter.ask(KMTQAITYPE_ADAPTERADDRESS)?;
        let names: D3DKMT_ADAPTERREGISTRYINFO = adapter.ask(KMTQAITYPE_ADAPTERREGISTRYINFO)?;
        let maker: DeviceIds = adapter.ask(KMTQAITYPE_PHYSICALADAPTERDEVICEIDS).unwrap_or_default();
        // SAFETY: the answer to this question is this part of the union, here and below.
        let parts = unsafe { adapter.count(|query| query.Type = D3DKMT_QUERYSTATISTICS_ADAPTER)?.QueryResult.AdapterInformation };
        let mut card = Self {
            device: Device { id: id(place.BusNumber, place.DeviceNumber), kind: Kind::Gpu, name: tidy(&text(&names.AdapterString)), detail: String::new(), limit: None, rank: 0 },
            nvidia: maker.vendor == NVIDIA,
            engines: vec![Rate::default(); parts.NodeCount as usize],
            segments: Vec::new(),
            sizes: adapter.ask(KMTQAITYPE_GETSEGMENTSIZE).unwrap_or_default(),
            adapter,
        };
        card.segments = (0..parts.NbSegments).map_while(|segment| card.segment(segment)).map(|(lent, _)| lent).collect();
        card.device.rank = card.sizes.DedicatedVideoMemorySize.saturating_sub(OWN_MEMORY);
        Some(card)
    }
    /// Whether it is lent, and what is used of it. How large one is says little: some have no end.
    fn segment(&self, segment: u32) -> Option<(bool, u64)> {
        let answer = self.adapter.count(|query| {
            query.Type = D3DKMT_QUERYSTATISTICS_SEGMENT;
            query.Anonymous.QuerySegment.SegmentId = segment;
        })?;
        // SAFETY: as in `new`.
        let segment = unsafe { answer.QueryResult.SegmentInformation };
        Some((segment.Aperture != 0, segment.BytesResident))
    }
    /// Used and in all: its own memory, or, without any worth the name, what the PC lends it.
    fn memory(&self) -> Option<(u64, u64)> {
        let lent = self.device.rank == 0;
        let total = if lent { self.sizes.SharedSystemMemorySize } else { self.sizes.DedicatedVideoMemorySize };
        let parts = self.segments.iter().enumerate().filter(|&(_, &is_lent)| is_lent == lent);
        let used = parts.filter_map(|(at, _)| self.segment(at as u32)).fold(0, |sum: u64, (_, used)| sum.saturating_add(used));
        // More than there is: a number of the driver's that means something else.
        (used <= total && total > 0).then_some((used, total))
    }
    /// The busiest of its engines, as Task Manager has it: drawing, copying and video work side by side.
    fn load(&mut self) -> Option<f64> {
        let now = Instant::now();
        let adapter = &self.adapter;
        let busy = self.engines.iter_mut().enumerate().filter_map(|(engine, rate)| {
            let answer = adapter.count(|query| {
                query.Type = D3DKMT_QUERYSTATISTICS_NODE;
                query.Anonymous.QueryNode.NodeId = engine as u32;
            })?;
            // SAFETY: as in `new`. The time it ran, in steps of 100 ns, from any beginning: it can be below 0, and only the difference counts.
            let ran = unsafe { answer.QueryResult.NodeInformation.GlobalInformation.RunningTime };
            Some(rate.per_second(now, ran as u64)? / 1e5)
        });
        busy.max_by(f64::total_cmp).map(|percent| percent.min(100.0))
    }
}

pub(crate) struct Adapters {
    cards: Vec<Card>,
    listed: Instant,
}
impl Adapters {
    pub(crate) fn open() -> Result<Box<dyn Source>, Reason> {
        Ok(Box::new(Self { cards: adapters().into_iter().filter_map(Card::new).collect(), listed: Instant::now() }))
    }
}
impl Source for Adapters {
    fn look(&mut self, report: &mut Report) -> Result<(), Reason> {
        if self.listed.elapsed() > LIST_AGAIN {
            self.listed = Instant::now();
            // The same ones keep their counters. One whose driver was changed is another one to Windows, and the old is of no use.
            let now: Vec<_> = adapters().into_iter().filter_map(Card::new).collect();
            let ids = |cards: &[Card]| cards.iter().map(|card| (card.adapter.luid.HighPart, card.adapter.luid.LowPart)).collect::<Vec<_>>();
            if ids(&now) != ids(&self.cards) {
                self.cards = now;
            }
        }
        let theirs = NVIDIA_READS.load(Ordering::SeqCst);
        for card in self.cards.iter_mut().filter(|card| !(card.nvidia && theirs)) {
            let load = card.load();
            let memory = card.memory();
            let more: Option<D3DKMT_ADAPTER_PERFDATA> = card.adapter.ask(KMTQAITYPE_ADAPTERPERFDATA);
            // 0 is a card that does not measure it.
            let known = |value: Option<u32>| value.filter(|&value| value > 0).map(f64::from);
            let mut readings = report.device(card.device.clone());
            readings.value(What::Load, load);
            for (what, bytes) in [(What::Used, memory.map(|memory| memory.0)), (What::Total, memory.map(|memory| memory.1))] {
                readings.given(what, bytes.map(|bytes| Value::from(bytes as f64)).ok_or(Reason::NotSupported));
            }
            if let Some(tenths) = known(more.map(|more| more.Temperature)) {
                readings.value(What::Temperature, Some(tenths / 10.0));
            } else {
                readings.given(What::Temperature, Err(Reason::NotSupported));
            }
            if let Some(rpm) = known(more.map(|more| more.FanRPM)) {
                readings.value(What::Fan, Some(rpm));
            }
        }
        Ok(())
    }
}
