//! MYLE Sensors, the program. All of it is in the library (`service`).
#![windows_subsystem = "windows"]

fn main() {
    std::process::exit(myle_sensors::service::main());
}
