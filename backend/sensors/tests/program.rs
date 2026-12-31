//! The program itself, as it is built.
use std::process::Command;

const PROGRAM: &str = env!("CARGO_BIN_EXE_myle-sensors");

#[test]
fn started_by_hand_it_does_nothing() {
    // Only Windows' list of services can make it do anything, whatever it is told.
    for arguments in [&[][..], &["S-1-5-21-1-2-3-1001"], &["install"], &["--help"]] {
        let ran = Command::new(PROGRAM).args(arguments).output().unwrap();
        assert_eq!((ran.status.code(), ran.stdout.len(), ran.stderr.len()), (Some(1), 0, 0), "{arguments:?}");
    }
}
