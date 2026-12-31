//! The programs that run on this PC now, and the file each one is.
use std::path::PathBuf;

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW,
    WaitForSingleObject,
};

pub struct Process {
    pub id: u32,
    /// The one that started it. It may be gone, and its number given to another.
    pub parent: u32,
    /// Its program's file name, such as `Spotify.exe`.
    pub name: String,
}
/// Everything that runs, everyone's; `None` when Windows does not say.
pub fn all() -> Option<Vec<Process>> {
    let mut found = Vec::new();
    // SAFETY: plain calls; `entry` says its own size, and the list is closed below.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list.is_null() || list == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(list, &mut entry) != 0;
        while more {
            let end = entry.szExeFile.iter().position(|&unit| unit == 0).unwrap_or(entry.szExeFile.len());
            found.push(Process {
                id: entry.th32ProcessID,
                parent: entry.th32ParentProcessID,
                name: String::from_utf16_lossy(&entry.szExeFile[..end]),
            });
            more = Process32NextW(list, &mut entry) != 0;
        }
        CloseHandle(list);
    }
    Some(found)
}
fn named(name: &str) -> impl Iterator<Item = Process> {
    all().unwrap_or_default().into_iter().filter(move |process| process.name.eq_ignore_ascii_case(name))
}
/// Whether a program with this file name runs, whoever started it.
pub fn runs(name: &str) -> bool {
    named(name).next().is_some()
}
/// The copies of it in this user's session: someone else signed in to this PC may have it open too.
pub fn here(name: &str) -> Vec<Process> {
    let session = |process: u32| {
        let mut session = 0u32;
        // SAFETY: a plain query that fills a local.
        (unsafe { ProcessIdToSessionId(process, &mut session) } != 0).then_some(session)
    };
    let Some(mine) = session(std::process::id()) else { return Vec::new() };
    named(name).filter(|process| session(process.id) == Some(mine)).collect()
}
/// Whether this user has it open.
pub fn runs_here(name: &str) -> bool {
    !here(name).is_empty()
}
/// The program file `pid` runs, if it can be asked (it can for elevated
/// processes too: only limited information is needed).
pub fn program_of(pid: u32) -> Option<PathBuf> {
    // SAFETY: the handle is closed below; the buffer outlives the call.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut buffer = [0u16; 1024];
        let mut length = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, buffer.as_mut_ptr(), &mut length);
        CloseHandle(process);
        (ok != 0).then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..length as usize])))
    }
}
/// Waits until `pid` has ended, not longer than `patience`. One that is gone already is not waited for.
pub fn wait_for_end(pid: u32, patience: std::time::Duration) {
    // SAFETY: the handle is closed below.
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !process.is_null() {
            WaitForSingleObject(process, patience.as_millis() as u32);
            CloseHandle(process);
        }
    }
}
/// Whether `pid` runs this very program.
pub fn is_this_program(pid: u32) -> bool {
    program_of(pid).zip(std::env::current_exe().ok()).is_some_and(|(other, mine)| crate::paths::same_file(&other, &mine))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn this_program_is_among_what_runs() {
        let me = std::env::current_exe().unwrap();
        let name = me.file_name().unwrap().to_string_lossy().to_uppercase();
        assert!(runs(&name) && runs_here(&name), "{name}");
        assert!(!runs("myle-no-such-helper.exe") && !runs_here("myle-no-such-helper.exe"));
        let own = all().unwrap().into_iter().find(|process| process.id == std::process::id()).unwrap();
        assert!(own.name.eq_ignore_ascii_case(&name));
        assert_ne!(own.parent, 0);
    }
    #[test]
    fn a_process_and_its_program_belong_together() {
        assert!(is_this_program(std::process::id()));
        assert!(!is_this_program(4), "the System process is not this program");
        assert_eq!(program_of(std::process::id()).unwrap().file_name(), std::env::current_exe().unwrap().file_name());
    }
}
