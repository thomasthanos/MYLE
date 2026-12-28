//! How FFmpeg, FFprobe and Video2X are started. They share one Job Object, so
//! - they end with MYLE however it ends, also when it crashes or is killed in
//!   Task Manager: an export nobody sees any more must not keep working;
//! - together they can only take a part of the PC's memory. One that runs away
//!   fails by itself instead of freezing Windows.

use std::io;
use std::os::windows::io::AsRawHandle;
use std::sync::OnceLock;

use tokio::process::{Child, Command};
use windows_sys::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW};

use crate::apps::process::JobObject;

const GIB: u64 = 1024 * 1024 * 1024;
/// Enough for a 4K export, also on a PC with little memory.
const LEAST_MEMORY: u64 = 6 * GIB;

/// Starts an export: it uses what everything else leaves free, so a video that
/// plays meanwhile and the rest of the PC stay smooth.
pub(super) fn spawn_export(command: &mut Command) -> io::Result<Child> {
    command.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    let child = spawn(command)?;
    if let Some(process) = child.raw_handle() {
        yield_gpu(process);
    }
    Ok(child)
}

/// An export whose frames MYLE itself reads or writes, on a thread of its own.
pub(super) fn spawn_frames(mut command: Command) -> io::Result<std::process::Child> {
    command.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    let child = command.as_std_mut().spawn()?;
    if let Some(job) = job() {
        job.assign(child.as_raw_handle());
    }
    Ok(child)
}

/// Starts a short job that someone is waiting for.
pub(super) fn spawn(command: &mut Command) -> io::Result<Child> {
    let child = command.kill_on_drop(true).spawn()?;
    if let (Some(job), Some(process)) = (job(), child.raw_handle()) {
        // Without the job it still ends when its task does, as it always did.
        job.assign(process);
    }
    Ok(child)
}

/// Never closed here: Windows closes it as MYLE's process goes away.
fn job() -> Option<&'static JobObject> {
    static JOB: OnceLock<Option<JobObject>> = OnceLock::new();
    JOB.get_or_init(|| JobObject::within(memory_share(installed_memory())))
        .as_ref()
}

/// Half of the PC's memory.
fn memory_share(installed: u64) -> u64 {
    (installed / 2).max(LEAST_MEMORY)
}

fn installed_memory() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `status` has its size set and outlives the call.
    match unsafe { GlobalMemoryStatusEx(&mut status) } {
        0 => 0,
        _ => status.ullTotalPhys,
    }
}

/// Video playback and the desktop go before this process on the graphics card.
/// The CPU's priority classes do not reach that far.
fn yield_gpu(process: std::os::windows::io::RawHandle) {
    const BELOW_NORMAL: i32 = 1; // D3DKMT_SCHEDULINGPRIORITYCLASS_BELOW_NORMAL
    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn D3DKMTSetProcessSchedulingPriorityClass(
            process: windows_sys::Win32::Foundation::HANDLE,
            class: i32,
        ) -> i32;
    }
    // SAFETY: the child's own handle, open for the call. A driver that does not
    // support it answers with an error, and nothing changes.
    unsafe { D3DKMTSetProcessSchedulingPriorityClass(process, BELOW_NORMAL) };
}

/// The most memory the exports of this process have taken at one time.
#[cfg(test)]
pub(super) fn peak_memory() -> u64 {
    use windows_sys::Win32::System::JobObjects::{
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        QueryInformationJobObject,
    };
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    // SAFETY: the job is open for the whole run and `info` has the size given.
    let read = unsafe {
        QueryInformationJobObject(
            job().expect("the shared job").handle(),
            JobObjectExtendedLimitInformation,
            (&raw mut info).cast(),
            size_of_val(&info) as u32,
            std::ptr::null_mut(),
        )
    };
    assert_ne!(read, 0);
    info.PeakJobMemoryUsed as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::process::system32;
    use std::process::Stdio;
    use std::time::Duration;

    fn ping(seconds: u32) -> Command {
        let mut command = Command::new(system32("ping.exe"));
        command
            .args(["-n", &(seconds + 1).to_string(), "127.0.0.1"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    #[test]
    fn exports_get_half_of_the_memory_and_never_too_little() {
        assert_eq!(memory_share(32 * GIB), 16 * GIB);
        assert_eq!(memory_share(8 * GIB), LEAST_MEMORY);
        assert_eq!(memory_share(0), LEAST_MEMORY);
        assert!(installed_memory() > GIB);
    }

    #[tokio::test]
    async fn an_export_runs_below_the_rest_in_the_shared_job() {
        use windows_sys::Win32::System::JobObjects::IsProcessInJob;
        use windows_sys::Win32::System::Threading::GetPriorityClass;
        let mut child = spawn_export(&mut ping(20)).unwrap();
        let process = child.raw_handle().unwrap();
        let mut inside = 0;
        // SAFETY: the child's handle is open, and `inside` outlives the call.
        let priority = unsafe {
            IsProcessInJob(process, job().unwrap().handle(), &mut inside);
            GetPriorityClass(process)
        };
        assert_eq!((inside, priority), (1, BELOW_NORMAL_PRIORITY_CLASS));
        child.kill().await.unwrap();
    }

    #[tokio::test]
    async fn programs_end_when_the_job_closes() {
        let job = JobObject::within(LEAST_MEMORY).unwrap();
        // Not ended by its own handle going away, as when MYLE is killed.
        let mut child = ping(20).spawn().unwrap();
        assert!(job.assign(child.raw_handle().unwrap()));
        assert!(child.try_wait().unwrap().is_none());
        drop(job);
        tokio::time::timeout(Duration::from_secs(5), child.wait())
            .await
            .expect("the program ended with the job")
            .unwrap();
    }

    #[tokio::test]
    async fn a_program_that_takes_too_much_memory_fails_instead_of_the_pc() {
        let job = JobObject::within(400 * 1024 * 1024).unwrap();
        let mut command = Command::new(system32(r"WindowsPowerShell\v1.0\powershell.exe"));
        command
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "$null = [Console]::In.ReadLine(); try { $all = @(); \
                 foreach ($i in 1..16) { $all += ,(New-Object byte[] 100MB) }; exit 0 } catch { exit 7 }",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let mut child = command.spawn().unwrap();
        assert!(job.assign(child.raw_handle().unwrap()));
        // It starts taking memory only once it is in the job.
        drop(child.stdin.take());
        let status = tokio::time::timeout(Duration::from_secs(30), child.wait())
            .await
            .unwrap()
            .unwrap();
        assert!(!status.success(), "1.6 GB did not fit in 400 MB");
    }
}
