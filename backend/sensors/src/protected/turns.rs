//! Programs that read the same chips take turns. MSI Center, HWiNFO and the
//! others have agreed on a name for each bus, and whoever holds it is alone.
use std::marker::PhantomData;
use std::ptr::null_mut;
use std::time::Duration;
use windows_sys::Win32::Foundation::{LocalFree, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows_sys::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::Threading::{CreateMutexExW, ReleaseMutex, WaitForSingleObject};
use super::line::wide;
use crate::device::Open;

/// The chip on the board, and what else is on its bus.
pub(super) const BOARD: &str = r"Global\Access_ISABUS.HTP.Method";
pub(super) const MEMORY: &str = r"Global\Access_SMBUS.HTP.Method";
/// Everybody may take a turn: that is the agreement.
const EVERYBODY: &str = "D:(A;;0x1F0001;;;WD)";
/// `SYNCHRONIZE` and `MUTEX_MODIFY_STATE`: to wait for it, and to give it back.
const RIGHTS: u32 = 0x0010_0001;

pub(super) struct Turns(Open);
impl Turns {
    /// `None`: whoever made it lets nobody else in. Then what it is about is left alone.
    pub(super) fn of(name: &str) -> Option<Self> {
        let (name, rule) = (wide(name), wide(EVERYBODY));
        let mut descriptor = null_mut();
        // SAFETY: both texts end with a zero, and the descriptor lives until it is freed below.
        unsafe {
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(rule.as_ptr(), SDDL_REVISION_1, &mut descriptor, null_mut()) == 0 {
                return None;
            }
            let attributes = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: descriptor, bInheritHandle: 0 };
            let mutex = CreateMutexExW(&attributes, name.as_ptr(), 0, RIGHTS);
            LocalFree(descriptor);
            (!mutex.is_null()).then(|| Self(Open(mutex)))
        }
    }
    /// `None`: somebody else has it for longer than that.
    pub(super) fn take(&self, patience: Duration) -> Option<Turn<'_>> {
        // SAFETY: the mutex is open as long as this is.
        let got = unsafe { WaitForSingleObject(self.0.0, patience.as_millis() as u32) };
        // Abandoned: its holder ended without giving it back, and it is ours all the same.
        matches!(got, WAIT_OBJECT_0 | WAIT_ABANDONED).then_some(Turn(self, PhantomData))
    }
}
/// It is given back by the thread that took it, so it stays there.
pub(super) struct Turn<'a>(&'a Turns, PhantomData<*const ()>);
impl Drop for Turn<'_> {
    fn drop(&mut self) {
        // SAFETY: taken by this thread, and given back once.
        unsafe { ReleaseMutex(self.0.0.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_at_a_time_and_nobody_waits_for_ever() {
        let name = format!(r"Local\myle-sensors-test-{}", std::process::id());
        let (mine, theirs) = (Turns::of(&name).unwrap(), Turns::of(&name).unwrap());
        let soon = Duration::from_millis(20);
        let turn = mine.take(soon).unwrap();
        let theirs = std::thread::spawn(move || {
            assert!(theirs.take(soon).is_none(), "somebody has it");
            theirs
        });
        let theirs = theirs.join().unwrap();
        drop(turn);
        // This one ends without giving it back.
        std::thread::spawn(move || std::mem::forget(theirs.take(soon).unwrap())).join().unwrap();
        assert!(mine.take(soon).is_some(), "and nobody is locked out by it");
    }
}
