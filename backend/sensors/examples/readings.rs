//! Prints what this PC gives, a line of JSON every second: to be held against
//! known tools by `scripts/compare-readings.ps1`, or looked at.
//!
//!     cargo run -p myle-sensors --example readings -- 10 [--table] [--approved]
//!
//! `--approved`: MYLE Sensors is asked as well, where it is approved. It speaks
//! to one at a time, so the dashboard has to be closed.
use std::time::{Duration, Instant, SystemTime};
use myle_sensors::{Kind, Sensors, State};

fn main() {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let seconds = arguments.iter().find_map(|argument| argument.parse::<u64>().ok()).unwrap_or(5);
    let table = arguments.iter().any(|argument| argument == "--table");
    myle_sensors::use_service(arguments.iter().any(|argument| argument == "--approved"));
    let began = Instant::now();
    let sensors = Sensors::default();
    sensors.want(&Kind::ALL);
    std::thread::sleep(Duration::from_millis(300));
    let end = began + Duration::from_secs(seconds);
    loop {
        let at = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis();
        let now = sensors.now();
        if table {
            println!("\nafter {:.2} s, {} bytes", began.elapsed().as_secs_f32(), serde_json::to_string(&now).unwrap().len());
            for one in &now {
                println!("{:<8} {}{} {} {}", format!("{:?}", one.device.kind), if one.main { "*" } else { " " }, one.device.name, one.device.detail, one.device.limit.map(|limit| format!("(limit {limit}°)")).unwrap_or_default());
                let cores = one.readings.keys().filter(|metric| metric.to_string().starts_with("load.")).count();
                for (metric, reading) in one.readings.iter().filter(|(metric, _)| cores < 5 || !metric.to_string().starts_with("load.")) {
                    let state = if reading.state == State::Fresh { String::new() } else { format!("{:?}", reading.state) };
                    println!("           {metric:<14} {} {} {state}", reading.value.map_or("–".into(), |value| format!("{value:.1}")), reading.peak.map(|peak| format!("(peak {peak:.1})")).unwrap_or_default());
                }
            }
        } else {
            println!("{}", serde_json::json!({ "at": at as u64, "devices": now }));
        }
        if Instant::now() >= end {
            break;
        }
        std::thread::sleep(sensors.until_next());
    }
    for (source, mut took) in sensors.costs() {
        // Opening it takes longer, and happens once.
        let first = f64::from(took.remove(0)) / 1000.0;
        took.sort_unstable();
        let within = |percent: usize| took.get((took.len() * percent).div_ceil(100).saturating_sub(1)).map_or(0.0, |&took| f64::from(took) / 1000.0);
        eprintln!("{source:<9} the first look {first:>6.1} ms, then {:>4}: half within {:>5.2} ms, 95 of 100 within {:>5.2} ms, the longest {:>5.2} ms", took.len(), within(50), within(95), within(100));
    }
}
