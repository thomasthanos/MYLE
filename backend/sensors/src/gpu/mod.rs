//! Graphics cards: NVIDIA's through the library of their driver, which knows
//! the most, and every other one through Windows.
pub(crate) mod kernel;
pub(crate) mod nvml;

use std::sync::atomic::AtomicBool;

/// NVIDIA's own library reads NVIDIA's cards now, so Windows' way leaves them out.
static NVIDIA_READS: AtomicBool = AtomicBool::new(false);
const NVIDIA: u32 = 0x10DE;

/// Where the card sits in the PC. Both ways know that, and it stays the same.
fn id(bus: u32, device: u32) -> String {
    format!("gpu:{bus}.{device}")
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;
    use std::time::Duration;
    use super::*;
    use crate::board::Report;
    use crate::model::{Metric, What};

    /// Windows' way is all there is for a card of another maker, so it is held against NVIDIA's own on a card that has both.
    #[test]
    #[ignore = "needs an NVIDIA card"]
    fn both_ways_say_the_same_of_one_card() {
        let mut sources = [nvml::Nvidia::open().unwrap(), kernel::Adapters::open().unwrap()];
        NVIDIA_READS.store(false, Ordering::SeqCst);
        let mut sums = [[0.0; 5]; 2];
        let what: [Metric; 5] = [What::Load.into(), What::Temperature.into(), What::Fan.into(), What::Used.into(), What::Total.into()];
        const ROUNDS: usize = 8;
        for round in 0..=ROUNDS {
            let mut id = String::new();
            for (source, sums) in sources.iter_mut().zip(&mut sums) {
                let mut report = Report::default();
                source.look(&mut report).unwrap();
                // The first one is NVIDIA's; Windows calls it the same.
                let (device, readings) = report.devices.into_iter().find(|(device, _)| id.is_empty() || device.id == id).expect("the same card");
                id = device.id;
                // The first look has nothing to measure from.
                for (sum, metric) in sums.iter_mut().zip(what).filter(|_| round > 0) {
                    *sum += readings.iter().find(|(known, _)| *known == metric).and_then(|(_, given)| given.ok()).unwrap_or_else(|| panic!("{metric}")).mean / ROUNDS as f64;
                }
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        println!("load, temperature, fan, used, total:\n{:?}\n{:?}", sums[0], sums[1]);
        for (at, (most, name)) in [(8.0, "load"), (2.0, "temperature"), (60.0, "fan"), (0.3e9, "used"), (0.5e9, "total")].into_iter().enumerate() {
            assert!((sums[0][at] - sums[1][at]).abs() <= most, "{name}: {} and {}", sums[0][at], sums[1][at]);
        }
    }
}
