//! The space on every drive that has a letter.
use std::ptr::null_mut;
use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetVolumeInformationW};
use windows_sys::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode};
use windows_sys::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};
use crate::board::Report;
use crate::disk::{system_letter, used_letters};
use crate::model::{Device, Kind, Reason, What};
use crate::threads::Source;

pub(crate) struct Volumes;
impl Volumes {
    pub(crate) fn open() -> Result<Box<dyn Source>, Reason> {
        // SAFETY: only for this thread. A card reader without a card is a drive that does not answer, and not a question to the user.
        unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, null_mut()) };
        Ok(Box::new(Self))
    }
}
impl Source for Volumes {
    fn look(&mut self, report: &mut Report) -> Result<(), Reason> {
        let system = system_letter();
        for letter in used_letters() {
            let root: Vec<u16> = format!("{letter}:\\").encode_utf16().chain(Some(0)).collect();
            let (mut free, mut total) = (0, 0);
            let mut label = [0_u16; 261];
            // SAFETY: the root ends with a zero, the label has the room it is said to have, and the numbers are locals.
            let known = unsafe {
                // Not another PC's, and not a disc: asking those can take long, or start a motor.
                matches!(GetDriveTypeW(root.as_ptr()), DRIVE_FIXED | DRIVE_REMOVABLE)
                    && GetDiskFreeSpaceExW(root.as_ptr(), null_mut(), &mut total, &mut free) != 0
                    && GetVolumeInformationW(root.as_ptr(), label.as_mut_ptr(), label.len() as u32, null_mut(), null_mut(), null_mut(), null_mut(), 0) != 0
            };
            if !known || total == 0 {
                continue;
            }
            let label = String::from_utf16_lossy(label.split(|&unit| unit == 0).next().unwrap_or_default());
            let device = Device { id: format!("volume:{letter}"), kind: Kind::Volume, name: format!("{letter}:"), detail: label, limit: None, rank: (letter == system).into() };
            report.device(device).value(What::Used, Some(total.saturating_sub(free) as f64)).value(What::Total, Some(total as f64));
        }
        Ok(())
    }
}
