//! MYLE Sensors in its place, from the approval to the removal, as Windows has
//! it. It changes the PC it runs on and needs an administrator, so it is for a
//! machine that is thrown away afterwards (.github/workflows/ci.yml).
//!
//!     cargo test -p myle-sensors --test service -- --ignored --nocapture
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use myle_sensors::setup;
use myle_sensors::{Kind, Reason, Sensors, Standing, State, look_again, standing, use_service};

const NAME: &str = "MyleSensors";
const FOLDER: &str = r"C:\Program Files\MYLE Sensors";
/// Somebody without any rights who takes the name of its line, says so, and tells whoever comes that it is 99°.
const IMPOSTOR: &str = "$line = [IO.Pipes.NamedPipeServerStream]::new('MYLE Sensors', [IO.Pipes.PipeDirection]::Out); 'here'; $line.WaitForConnection();
    $words = [Text.Encoding]::ASCII.GetBytes(\"MYLE Sensors 2`ncpu 100 99 99`n`ncpu 100 99 99`n`n\"); $line.Write($words, 0, $words.Length); Start-Sleep 60";

fn windows(program: &str, arguments: &[&str]) -> String {
    let said = Command::new(Path::new(r"C:\Windows\System32").join(program)).args(arguments).output().unwrap();
    String::from_utf8_lossy(&said.stdout).into_owned()
}
/// Windows' own PowerShell. Under the newer one, as on a runner, it would look for its modules among those of that one,
/// and could not load them.
fn powershell(command: &str) -> Command {
    let mut powershell = Command::new("powershell.exe");
    powershell.args(["-NoProfile", "-Command", command]).env_remove("PSModulePath");
    powershell
}
fn runs() -> bool {
    windows("sc.exe", &["query", NAME]).contains("RUNNING")
}
fn within(what: &str, time: Duration, done: impl Fn() -> bool) {
    let began = Instant::now();
    while !done() {
        assert!(began.elapsed() < time, "{what}: not within {time:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("{what}: {:?}", began.elapsed());
}
/// Whether it is the service that speaks: with the driver, or, on a runner, without it.
fn speaks(sensors: &Sensors) -> bool {
    matches!(temperature(sensors), Some(Ok(5.0..=98.0) | Err(Reason::DriverMissing | Reason::NotSupported)))
}
/// While it does not run, anybody could take its name.
fn nobody_else_is_believed(sensors: &Sensors) {
    let mut impostor = powershell(IMPOSTOR).stdout(Stdio::piped()).spawn().unwrap();
    BufReader::new(impostor.stdout.take().unwrap()).read_line(&mut String::new()).unwrap();
    sensors.want(&[Kind::Cpu]);
    within("nobody else is believed", Duration::from_secs(10), || {
        assert!(!matches!(temperature(sensors), Some(Ok(_))), "{:?}", temperature(sensors));
        temperature(sensors) == Some(Err(Reason::Failed))
    });
    impostor.kill().unwrap();
    impostor.wait().unwrap();
    within("without them it is back", Duration::from_secs(20), || speaks(sensors));
}
fn temperature(sensors: &Sensors) -> Option<Result<f64, Reason>> {
    word(sensors, Kind::Cpu, "temperature")
}
/// What is said about that. `None`: nothing yet.
fn word(sensors: &Sensors, kind: Kind, what: &str) -> Option<Result<f64, Reason>> {
    let now = sensors.now();
    let device = now.iter().find(|one| one.device.kind == kind)?;
    let reading = device.readings.iter().find(|(metric, _)| metric.to_string() == what)?.1;
    match (reading.state, reading.value) {
        (State::Missing(Reason::Waiting), _) => None,
        (State::Missing(reason), _) => Some(Err(reason)),
        (_, value) => value.map(Ok),
    }
}

#[test]
#[ignore = "installs a service, as an administrator"]
fn approved_once_it_runs_while_somebody_looks_and_leaves_nothing_behind() {
    assert_eq!(standing(), Standing::Missing, "it is on this PC already: this test would remove it");
    let program = std::fs::read(env!("CARGO_BIN_EXE_myle-sensors")).unwrap();
    let account = windows("whoami.exe", &["/user", "/fo", "csv", "/nh"]).trim().rsplit(',').next().unwrap().trim_matches('"').to_owned();
    println!("for {account}");

    // Twice: the second time over the first, as after a change of it.
    for _ in 0..2 {
        setup::install(&program, &account).unwrap();
        look_again();
    }
    assert_eq!(standing(), Standing::Off, "approved, and nobody has turned it on");
    assert!(!runs(), "it does not begin by itself");
    let entry = windows("sc.exe", &["qc", NAME]);
    let command = format!("\"{FOLDER}\\myle-sensors.exe\" {account}");
    assert!(entry.contains("DEMAND_START") && entry.contains("LocalSystem") && entry.contains(&command), "{entry}");
    let privileges = windows("sc.exe", &["qprivs", NAME]);
    let kept: Vec<_> = privileges.split_whitespace().filter(|word| word.ends_with("Privilege")).collect();
    assert_eq!(kept, ["SeChangeNotifyPrivilege"], "{privileges}");
    let rule = windows("sc.exe", &["sdshow", NAME]);
    // Windows has two letters for the administrator that a PC begins with, which a runner may be.
    let own = if account.ends_with("-500") { "LA" } else { &account };
    assert!(rule.contains(&format!("(A;;LCRPWPRC;;;{own})")), "{rule}");
    // An administrator is also told of whom Windows writes down what they tried in vain: of everybody. That lets nobody in.
    let lets_in = rule.split("S:").next().unwrap();
    for everybody in [";;;IU)", ";;;AU)", ";;;BU)", ";;;WD)", ";;;SU)"] {
        assert!(!lets_in.contains(everybody), "nobody else may even ask for it: {rule}");
    }

    // Neither the folder nor the program belongs to whoever approved it, who could otherwise change them later.
    for path in [FOLDER, &format!("{FOLDER}\\myle-sensors.exe")] {
        let owner = powershell(&format!("(Get-Acl -LiteralPath '{path}').GetOwner([Security.Principal.SecurityIdentifier]).Value")).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&owner.stdout).trim(), "S-1-5-32-544", "{path}: {}", String::from_utf8_lossy(&owner.stderr));
    }

    // Somebody looks.
    use_service(true);
    let sensors = Sensors::default();
    sensors.want(&[Kind::Cpu, Kind::Board, Kind::Memory]);
    // A program that Windows has never seen is looked at for viruses first, and then a second try may have to do it.
    within("its first word", Duration::from_secs(30), || temperature(&sensors).is_some_and(|word| word != Err(Reason::Failed)));
    assert!(speaks(&sensors), "{:?}", temperature(&sensors));
    assert!(runs() && standing() == Standing::On);
    if temperature(&sensors) == Some(Err(Reason::DriverMissing)) {
        // Board and memory have threads of their own in there, and the same to say.
        for (kind, what) in [(Kind::Board, "fan.1"), (Kind::Memory, "temperature")] {
            within(&format!("a word about {kind:?}"), Duration::from_secs(15), || word(&sensors, kind, what) == Some(Err(Reason::DriverMissing)));
        }
    }
    sensors.want(&[Kind::Cpu]);

    // The switch.
    use_service(false);
    within("it stops at once", Duration::from_secs(5), || !runs());
    within("and the page says so", Duration::from_secs(5), || temperature(&sensors) == Some(Err(Reason::TurnedOff)));
    use_service(true);
    within("it is back", Duration::from_secs(15), || speaks(&sensors));

    // Nobody looks any more.
    sensors.want(&[]);
    within("it goes by itself", Duration::from_secs(80), || !runs());

    nobody_else_is_believed(&sensors);

    // It is taken away while it runs.
    assert!(runs());
    setup::remove().unwrap();
    look_again();
    within("Windows does not know it any more", Duration::from_secs(5), || windows("sc.exe", &["query", NAME]).contains("1060"));
    assert_eq!(standing(), Standing::Missing);
    assert!(!Path::new(FOLDER).exists());
    assert_eq!(setup::remove(), Ok(()), "and there is nothing to remove twice");
}
