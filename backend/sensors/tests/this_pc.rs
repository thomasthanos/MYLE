//! The real sources on a real PC. Not part of the usual tests: a machine that
//! only builds has no graphics card, and Windows keeps its drives to itself.
//!
//!     cargo test -p myle-sensors --test this_pc -- --ignored --nocapture
use std::time::{Duration, Instant};
use myle_sensors::{Kind, Reason, Sensors, Shown, State};

fn value(one: &Shown, metric: &str) -> Option<f64> {
    one.readings.iter().find(|(known, _)| known.to_string() == metric)?.1.value
}
fn within(one: &Shown, metric: &str, least: f64, most: f64) {
    if let Some(value) = value(one, metric) {
        assert!((least..=most).contains(&value), "{} says {metric} is {value}", one.device.name);
    }
}

#[test]
#[ignore = "needs a real PC"]
fn everything_is_read_and_nothing_is_impossible() {
    let sensors = Sensors::default();
    sensors.want(&Kind::ALL);
    let began = Instant::now();
    std::thread::sleep(Duration::from_millis(300));
    let first = sensors.now();
    for kind in [Kind::Cpu, Kind::Memory] {
        let one = first.iter().find(|one| one.device.kind == kind).unwrap_or_else(|| panic!("no {kind:?} after 300 ms"));
        assert!(one.readings.values().any(|reading| reading.value.is_some()), "{one:?}");
    }
    std::thread::sleep(Duration::from_millis(3300));
    let now = sensors.now();
    for one in &now {
        println!("{:?} {} {}: {:?}", one.device.kind, one.device.name, one.device.detail, one.readings.iter().map(|(metric, reading)| (metric.to_string(), reading.value, reading.state)).collect::<Vec<_>>());
        for (metric, reading) in &one.readings {
            let known = matches!(reading.state, State::Fresh | State::Missing(Reason::NotSupported | Reason::NeedsApproval | Reason::TurnedOff | Reason::Asleep));
            assert!(known, "{} {metric} is {:?} after {:?}", one.device.name, reading.state, began.elapsed());
        }
        within(one, "load", 0.0, 100.0);
        within(one, "temperature", 5.0, 125.0);
        within(one, "power", 0.0, 1000.0);
        within(one, "clock", 0.0, 8000.0);
        within(one, "fan", 0.0, 6000.0);
        within(one, "wear", 0.0, 255.0);
        if let (Some(used), Some(total)) = (value(one, "used"), value(one, "total")) {
            assert!(used <= total && total > 0.0, "{} uses {used} of {total}", one.device.name);
        }
        assert!(!one.device.id.contains(['\\', '#']), "an id is not to say which drive it is");
    }
    for kind in [Kind::Cpu, Kind::Memory, Kind::Volume] {
        assert_eq!(now.iter().filter(|one| one.device.kind == kind && one.main).count(), 1, "the one that counts: {kind:?}");
    }
    let looks = sensors.costs();
    sensors.want(&[]);
    std::thread::sleep(Duration::from_millis(1200));
    let resting = sensors.costs();
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(resting, sensors.costs(), "nobody looks, and still it reads");
    println!("{:?}", looks.iter().map(|(source, took)| (source, took.len())).collect::<Vec<_>>());
}

/// How hot the processor is, or why not. `None`: nothing yet.
fn heat(sensors: &Sensors) -> Option<Result<f64, Reason>> {
    let now = sensors.now();
    let (_, reading) = now.iter().find(|one| one.device.kind == Kind::Cpu)?.readings.iter().find(|(metric, _)| metric.to_string() == "temperature")?;
    match reading.state {
        State::Missing(Reason::Waiting) => None,
        State::Missing(reason) => Some(Err(reason)),
        _ => reading.value.map(Ok),
    }
}
/// Until there is a number, and how long that took.
fn first(sensors: &Sensors) -> Duration {
    let began = Instant::now();
    sensors.want(&[Kind::Cpu]);
    loop {
        match heat(sensors) {
            Some(Ok(degrees)) => {
                assert!((5.0..=125.0).contains(&degrees));
                return began.elapsed();
            }
            other => assert!(began.elapsed() < Duration::from_secs(12), "still {other:?}"),
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
#[test]
#[ignore = "needs a real PC on which MYLE Sensors is approved, and no dashboard that is open"]
fn the_processors_temperature_is_there_each_time_somebody_looks() {
    assert_ne!(myle_sensors::standing(), myle_sensors::Standing::Missing, "it is not approved for this account");
    myle_sensors::use_service(true);
    // Opened and closed, at once and after a while, as a dashboard is.
    for pause in [0, 200, 1200, 2500, 0] {
        let sensors = Sensors::default();
        println!("the first number after {:?}", first(&sensors));
        std::thread::sleep(Duration::from_millis(1500));
        assert!(matches!(heat(&sensors), Some(Ok(_))));
        drop(sensors);
        std::thread::sleep(Duration::from_millis(pause));
    }
    // And while the service is just going, as it does a minute after nobody looks any more.
    for wait in 0..12 {
        std::thread::sleep(Duration::from_millis(1500));
        let mut stop = std::process::Command::new(r"C:\Windows\System32\sc.exe").args(["stop", "MyleSensors"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(wait * 3));
        println!("{} ms after it was told to stop: {:?}", wait * 3, first(&Sensors::default()));
        stop.wait().unwrap();
    }
}
