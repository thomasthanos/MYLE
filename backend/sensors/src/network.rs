//! The network cards that are connected. Windows lists dozens more: filters
//! and tunnels, through which the same bytes go once again.
use std::time::{Duration, Instant};
use windows_sys::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetBestInterface, GetIfEntry2, GetIfTable2, MIB_IF_ROW2, MIB_IF_TABLE2};
use windows_sys::Win32::NetworkManagement::Ndis::{IfOperStatusUp, NET_LUID_LH};
use crate::board::Report;
use crate::model::{Device, Kind, Reason, What, mark, tidy};
use crate::rate::Rate;
use crate::threads::Source;

const LIST_AGAIN: Duration = Duration::from_secs(10);
/// `MIB_IF_ROW2::InterfaceAndOperStatusFlags`: a card, not a filter on one, with a plug or an antenna.
const CARD: u8 = 1;
const FILTER: u8 = 1 << 1;
const PLUG: u8 = 1 << 2;
/// Any address outside: which card would it go through? Nothing is sent.
const OUTSIDE: u32 = u32::from_ne_bytes([1, 1, 1, 1]);

struct Card {
    luid: NET_LUID_LH,
    device: Device,
    down: Rate,
    up: Rate,
}
#[derive(Default)]
pub(crate) struct Network {
    cards: Vec<Card>,
    listed: Option<Instant>,
}
impl Network {
    pub(crate) fn open() -> Result<Box<dyn Source>, Reason> {
        Ok(Box::<Self>::default())
    }
}
fn text(letters: &[u16]) -> String {
    String::from_utf16_lossy(letters.split(|&letter| letter == 0).next().unwrap_or_default())
}
fn is_card(flags: u8) -> bool {
    flags & (CARD | FILTER | PLUG) == CARD | PLUG
}
/// The cards that are connected, the one the internet is behind first.
fn list() -> Option<Vec<(NET_LUID_LH, Device)>> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    let mut outside = 0;
    // SAFETY: Windows makes the table, whose rows are as many as it says; what is kept of it is copied before it is freed.
    unsafe {
        if GetIfTable2(&mut table) != 0 || table.is_null() {
            return None;
        }
        GetBestInterface(OUTSIDE, &mut outside);
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        let cards = rows.iter().filter(|row| row.OperStatus == IfOperStatusUp && is_card(row.InterfaceAndOperStatusFlags._bitfield)).map(|row| {
            let guid = &row.InterfaceGuid;
            let id = mark(&format!("{:08x}{:04x}{:04x}{:02x?}", guid.data1, guid.data2, guid.data3, guid.data4));
            let device = Device { id: format!("net:{id}"), kind: Kind::Network, name: text(&row.Alias), detail: tidy(&text(&row.Description)), limit: None, rank: (row.InterfaceIndex == outside).into() };
            (row.InterfaceLuid, device)
        });
        let cards = cards.collect();
        FreeMibTable(table.cast());
        Some(cards)
    }
}
impl Source for Network {
    fn look(&mut self, report: &mut Report) -> Result<(), Reason> {
        if self.listed.is_none_or(|at| at.elapsed() > LIST_AGAIN) {
            self.listed = Some(Instant::now());
            let mut before = std::mem::take(&mut self.cards);
            for (luid, device) in list().ok_or(Reason::Failed)? {
                // One that is known keeps its counters.
                let rates = before.iter().position(|card| card.device.id == device.id).map(|at| before.swap_remove(at)).map(|card| (card.down, card.up)).unwrap_or_default();
                self.cards.push(Card { luid, device, down: rates.0, up: rates.1 });
            }
        }
        let mut lost = false;
        for card in &mut self.cards {
            let mut row = MIB_IF_ROW2 { InterfaceLuid: card.luid, ..Default::default() };
            // SAFETY: the row says which card it is about, and Windows fills in the rest.
            if unsafe { GetIfEntry2(&mut row) } != 0 || row.OperStatus != IfOperStatusUp {
                lost = true;
                continue;
            }
            let now = Instant::now();
            let (down, up) = (card.down.per_second(now, row.InOctets), card.up.per_second(now, row.OutOctets));
            report.device(card.device.clone()).value(What::Down, down).value(What::Up, up);
        }
        if lost {
            self.listed = None;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filter_on_a_card_is_not_a_card() {
        assert!(is_card(CARD | PLUG));
        assert!(!is_card(CARD | PLUG | FILTER), "the same bytes once more");
        assert!(!is_card(PLUG) && !is_card(CARD), "a tunnel, and the PC talking to itself");
    }
}
