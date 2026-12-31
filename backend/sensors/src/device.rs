//! Asking a device of the PC something, by the way its driver offers.
use std::ptr::{null, null_mut};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW, CM_Get_Device_Interface_ListW};
use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::core::GUID;

/// Every device of a kind that is there.
pub(crate) fn paths(kind: &GUID) -> Vec<String> {
    let mut length = 0;
    // SAFETY: the first call says how much room the second one needs, and both know the length.
    let list = unsafe {
        if CM_Get_Device_Interface_List_SizeW(&mut length, kind, null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != 0 {
            return Vec::new();
        }
        let mut list = vec![0_u16; length as usize];
        if CM_Get_Device_Interface_ListW(kind, null(), list.as_mut_ptr(), length, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != 0 {
            return Vec::new();
        }
        list
    };
    list.split(|&unit| unit == 0).filter(|path| !path.is_empty()).map(String::from_utf16_lossy).collect()
}

/// An open device.
pub(crate) struct Open(pub(crate) HANDLE);
// SAFETY: a handle belongs to the process, not to the thread that opened it.
unsafe impl Send for Open {}
impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: opened by `Open::with`, and closed once.
        unsafe { CloseHandle(self.0) };
    }
}
impl Open {
    /// Without any right to what is on it.
    pub(crate) fn ask_only(path: &str) -> Option<Self> {
        Self::with(path, 0)
    }
    pub(crate) fn to_read(path: &str) -> Option<Self> {
        Self::with(path, GENERIC_READ)
    }
    /// Some drivers answer only whoever could also write, whatever is asked. Windows gives that to administrators.
    pub(crate) fn as_administrator(path: &str) -> Option<Self> {
        Self::with(path, GENERIC_READ | GENERIC_WRITE)
    }
    fn with(path: &str, access: u32) -> Option<Self> {
        let path: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
        // SAFETY: the path ends with a zero and outlives the call.
        let handle = unsafe { CreateFileW(path.as_ptr(), access, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut()) };
        (handle != INVALID_HANDLE_VALUE).then_some(Self(handle))
    }
    /// `what` is one of the driver's numbers for its questions. The answer is as long as it is, up to `room`.
    pub(crate) fn ask(&self, what: u32, question: &[u8], room: usize) -> Option<Vec<u8>> {
        let mut answer = vec![0_u8; room];
        let mut length = 0;
        // SAFETY: both buffers have the length they are said to have.
        let answered = unsafe {
            DeviceIoControl(self.0, what, question.as_ptr().cast(), question.len() as u32, answer.as_mut_ptr().cast(), room as u32, &mut length, null_mut())
        };
        answer.truncate(length as usize);
        (answered != 0).then_some(answer)
    }
}

/// Numbers in an answer. `None`: it is not that long.
pub(crate) fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}
pub(crate) fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}
pub(crate) fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}
