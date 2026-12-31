//! Tells Windows what MYLE Sensors is: Task Manager and the file's properties
//! show it. Only the service has it, and no library or test.
fn main() {
    let package = "../../package.json";
    println!("cargo:rerun-if-changed={package}");
    println!("cargo:rerun-if-changed=build.rs");
    let text = std::fs::read_to_string(package).expect("package.json");
    let package: serde_json::Value = serde_json::from_str(&text).expect("package.json is JSON");
    let version = package["version"].as_str().expect("a version in package.json");
    let numbers = version.split(['.', '-']).take(3).filter_map(|part| part.parse::<u64>().ok()).fold(0, |all, part| all << 16 | part) << 16;
    let mut facts = tauri_winres::WindowsResource::new();
    facts.set("FileDescription", "MYLE Sensors").set("ProductName", "MYLE").set("CompanyName", "ThomasThanos").set("OriginalFilename", "myle-sensors.exe");
    facts.set("FileVersion", version).set("ProductVersion", version);
    facts.set_version_info(tauri_winres::VersionInfo::FILEVERSION, numbers).set_version_info(tauri_winres::VersionInfo::PRODUCTVERSION, numbers);
    facts.compile_for(&["myle-sensors"]).expect("the facts about the service");
}
