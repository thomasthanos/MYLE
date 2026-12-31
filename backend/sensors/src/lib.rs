//! What the PC is doing right now, read without administrator rights. A
//! reading that Windows or a driver does not give is `None`: never 0, never
//! a guess.
mod cpu;
mod gpu;
mod memory;
mod source;

use serde::Serialize;
use source::Source;

pub use gpu::Gpu;
pub use memory::Memory;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// Percent of the whole processor, as Task Manager counts it.
    pub cpu: Option<f32>,
    pub memory: Option<Memory>,
    /// The graphics card with the most memory of its own.
    pub gpu: Option<Gpu>,
}

/// Keeps the counters open between readings. Each source fails and recovers
/// by itself, so one that is gone leaves the others alone.
#[derive(Default)]
pub struct Sampler {
    cpu: Source<cpu::Counter>,
    gpu: Source<gpu::Card>,
}

impl Sampler {
    /// The processor's load is measured since the last call, so the first
    /// one has none.
    pub fn sample(&mut self) -> Snapshot {
        Snapshot {
            cpu: self.cpu.read(cpu::Counter::open, cpu::Counter::read).flatten(),
            memory: memory::read(),
            gpu: self.gpu.read(gpu::Card::open, gpu::Card::read),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_gives_the_processor_and_the_memory() {
        let mut sampler = Sampler::default();
        assert_eq!(sampler.sample().cpu, None, "a load needs two points in time");
        std::thread::sleep(std::time::Duration::from_millis(300));
        let snapshot = sampler.sample();
        assert!(snapshot.cpu.is_some_and(|cpu| (0.0..=100.0).contains(&cpu)), "{snapshot:?}");
        assert!(snapshot.memory.is_some_and(|memory| memory.used > 0 && memory.used < memory.total), "{snapshot:?}");
    }

    /// Prints what this PC gives, to be held against Task Manager and `nvidia-smi`.
    #[test]
    #[ignore = "for looking at the readings of a real PC"]
    fn what_this_pc_gives() {
        let mut sampler = Sampler::default();
        for _ in 0..5 {
            let started = std::time::Instant::now();
            let snapshot = sampler.sample();
            println!("{:?} in {:?}", snapshot, started.elapsed());
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }
}
