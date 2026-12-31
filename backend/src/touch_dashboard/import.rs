//! The Touch app that came before this one. Its connection to Discord can be
//! taken over, and its start with Windows turned off: two dashboards at once
//! would quarrel over the touch screen and over Discord. Its own files are
//! only ever read.
use std::path::PathBuf;
use windows::Win32::Foundation::VARIANT_BOOL;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::System::TaskScheduler::{IExecAction, IRegisteredTask, ITaskService, TaskScheduler};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{BSTR, Interface};
use super::discord::Session;
use crate::account::vault;
use crate::one_copy::trial;

const CONNECTION: &str = r"Dashboard.data\discord-private.dpapi";
/// What its file begins with, before what Windows sealed.
const MARK: &[u8] = b"TOUCH-DISCORD\x01";
const LARGEST: u64 = 64 * 1024;

pub(super) struct Old {
    /// Where its program is, and beside it its data.
    folder: PathBuf,
    /// It starts with Windows.
    pub(super) starts: bool,
}
/// By the task that starts it, which is the only sign of it outside its own folder: it can be anywhere.
pub(super) fn find() -> Option<Old> {
    // A trial leaves the user's own alone. `MYLE_OLD_TOUCH`: the folder of one that is made up.
    if trial().is_some() {
        return std::env::var_os("MYLE_OLD_TOUCH").map(|folder| Old { folder: folder.into(), starts: true });
    }
    with_task(|task| {
        // SAFETY: COM calls on an object of this thread, all of which may fail.
        unsafe {
            let action: IExecAction = task.Definition()?.Actions()?.get_Item(1)?.cast()?;
            let mut program = BSTR::new();
            action.Path(&mut program)?;
            let folder = PathBuf::from(program.to_string().trim_matches('"')).parent().map(PathBuf::from).unwrap_or_default();
            Ok(Old { folder, starts: task.Enabled()?.as_bool() })
        }
    })
    .filter(|old| old.folder.is_absolute())
}
/// From the next sign-in on it stays away. Its own switch turns it on again.
pub(super) fn turn_off() -> Result<(), String> {
    if trial().is_some() {
        return Err("A trial copy changes nothing of Windows.".into());
    }
    // SAFETY: as above.
    with_task(|task| unsafe { task.SetEnabled(VARIANT_BOOL::from(false)) }).ok_or_else(|| "Windows did not let the old Touch's start be turned off.".into())
}
impl Old {
    /// One is running now.
    pub(super) fn runs(&self) -> bool {
        let folder = self.folder.to_string_lossy().to_lowercase();
        crate::processes::all().unwrap_or_default().into_iter().filter(|process| process.name.to_lowercase().ends_with(".exe")).any(|process| {
            crate::processes::program_of(process.id).is_some_and(|program| program.to_string_lossy().to_lowercase().starts_with(&format!(r"{folder}\")))
        })
    }
    pub(super) fn has_connection(&self) -> bool {
        self.folder.join(CONNECTION).metadata().is_ok_and(|file| file.is_file() && file.len() <= LARGEST)
    }
    /// Windows opens it only for the user who sealed it.
    pub(super) fn connection(&self) -> Option<Session> {
        self.has_connection().then(|| std::fs::read(self.folder.join(CONNECTION)).ok()).flatten().and_then(|file| open(&file))
    }
}
fn open(file: &[u8]) -> Option<Session> {
    Session::read(&vault::unprotect(file.strip_prefix(MARK)?)?)
}

/// The task has the user's own number in its name.
fn with_task<T>(work: impl FnOnce(&IRegisteredTask) -> windows::core::Result<T>) -> Option<T> {
    struct Com;
    impl Drop for Com {
        fn drop(&mut self) {
            // SAFETY: begun below, on this thread.
            unsafe { CoUninitialize() };
        }
    }
    let name = format!("TouchPortableDashboard-{}", crate::elevated_pipe::process_account(std::process::id())?);
    // SAFETY: COM is begun first and ended last, after every object below is gone. A thread that has it in another way keeps that.
    unsafe {
        let _com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok().then_some(Com);
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER).ok()?;
        let none = VARIANT::default();
        service.Connect(&none, &none, &none, &none).ok()?;
        let task = service.GetFolder(&BSTR::from("\\")).ok()?.GetTask(&BSTR::from(name)).ok()?;
        work(&task).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_connection_is_read_and_left_as_it_was() {
        let folder = crate::test_dirs::temp_dir("touch-old");
        let old = Old { folder: folder.clone(), starts: true };
        assert!(!old.has_connection() && old.connection().is_none());
        let plain = br#"{"client_id":"123456789012345678","client_secret":"a-secret-of-an-application","access_token":"a","refresh_token":"r","expires_at":5,"user_id":"1"}"#;
        let sealed = folder.join("sealed");
        vault::save(&sealed, plain).unwrap();
        let mut file = MARK.to_vec();
        file.extend(std::fs::read(&sealed).unwrap());
        let path = folder.join(CONNECTION);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &file).unwrap();
        assert!(old.has_connection());
        assert_eq!(old.connection(), Session::read(plain));
        assert_eq!(std::fs::read(&path).unwrap(), file);
        for damaged in [&file[MARK.len()..], &file[..file.len() - 1], b"TOUCH-DISCORD\x01", b""] {
            assert!(open(damaged).is_none());
        }
        assert!(!old.runs());
    }
}
