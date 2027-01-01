//! What the PC is doing right now, read without administrator rights. Only the
//! processor, the board with its fans and the memory tell how warm they are to
//! nobody else: that comes from MYLE Sensors, a small service that the user
//! approves once (`service`, `setup`).
//!
//! Nothing is read until somebody looks (`Sensors::want`), and a number that
//! Windows or a driver does not give is never a 0 or a guess: the page gets a
//! word for why it is missing. How each one compares to a known tool is what
//! `scripts/compare-readings.ps1` measures.
mod approved;
mod board;
mod counters;
mod cpu;
mod device;
mod disk;
mod gpu;
mod memory;
mod model;
mod network;
mod protected;
mod rate;
pub mod service;
pub mod setup;
mod threads;
mod volume;
mod wire;

pub use approved::{Standing, fans_are_there, has_driver, look_again, standing, use_service};
pub use board::{Moment, Shown};
pub use model::{Device, Kind, Metric, Reading, Reason, State, What};
pub use threads::Sensors;

use std::time::Duration;
use threads::Spec;

fn sources() -> Vec<Spec> {
    let same = |pace: Duration| pace;
    let slow = |pace: Duration| pace.max(Duration::from_secs(5));
    let seldom = |_: Duration| Duration::from_secs(30);
    vec![
        Spec { name: "load", kind: Kind::Cpu, every: same, looks: cpu::LOOKS, open: Box::new(cpu::Load::open) },
        Spec { name: "speed", kind: Kind::Cpu, every: same, looks: 1, open: Box::new(cpu::Speed::open) },
        Spec { name: "heat", kind: Kind::Cpu, every: same, looks: 1, open: Box::new(approved::Heat::open) },
        Spec { name: "board", kind: Kind::Board, every: same, looks: 1, open: Box::new(approved::Board::open) },
        Spec { name: "modules", kind: Kind::Memory, every: same, looks: 1, open: Box::new(approved::Modules::open) },
        Spec { name: "memory", kind: Kind::Memory, every: same, looks: 1, open: Box::new(memory::Memory::open) },
        Spec { name: "nvidia", kind: Kind::Gpu, every: same, looks: 1, open: Box::new(gpu::nvml::Nvidia::open) },
        Spec { name: "adapters", kind: Kind::Gpu, every: same, looks: 1, open: Box::new(gpu::kernel::Adapters::open) },
        Spec { name: "activity", kind: Kind::Disk, every: same, looks: 1, open: Box::new(disk::Activity::open) },
        Spec { name: "health", kind: Kind::Disk, every: slow, looks: 1, open: Box::new(disk::Health::open) },
        Spec { name: "space", kind: Kind::Volume, every: seldom, looks: 1, open: Box::new(volume::Volumes::open) },
        Spec { name: "network", kind: Kind::Network, every: same, looks: 1, open: Box::new(network::Network::open) },
    ]
}
