//! Read-only inventory of local Windows services and kernel drivers.
use std::collections::HashSet;
use std::io;
use std::mem::{size_of, size_of_val};
use std::ptr::null;
use windows_sys::Win32::Foundation::ERROR_MORE_DATA;
use windows_sys::Win32::System::Services::{
    CloseServiceHandle, ENUM_SERVICE_STATUS_PROCESSW, ENUM_SERVICE_TYPE, EnumServicesStatusExW,
    OpenSCManagerW, OpenServiceW, QUERY_SERVICE_CONFIGW, QueryServiceConfigW, SC_ENUM_PROCESS_INFO,
    SC_HANDLE, SC_MANAGER_CONNECT, SC_MANAGER_ENUMERATE_SERVICE, SERVICE_AUTO_START,
    SERVICE_BOOT_START, SERVICE_CONTINUE_PENDING, SERVICE_DEMAND_START, SERVICE_DISABLED,
    SERVICE_DRIVER, SERVICE_FILE_SYSTEM_DRIVER, SERVICE_KERNEL_DRIVER, SERVICE_PAUSE_PENDING,
    SERVICE_PAUSED, SERVICE_QUERY_CONFIG, SERVICE_RUNNING, SERVICE_START_PENDING,
    SERVICE_STATE_ALL, SERVICE_STOP_PENDING, SERVICE_STOPPED, SERVICE_SYSTEM_START, SERVICE_WIN32,
};

const PAGE_BYTES: usize = 256 * 1024;
const CONFIG_BYTES: usize = 8 * 1024;

struct Handle(SC_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: this wrapper owns a non-null SCM handle.
        unsafe { CloseServiceHandle(self.0) };
    }
}

pub(super) struct Registration {
    pub name: String,
    pub image: String,
    pub state: u32,
    service_type: ENUM_SERVICE_TYPE,
    start_type: u32,
}

impl Registration {
    pub fn is_driver(&self) -> bool {
        self.service_type & SERVICE_DRIVER != 0
    }

    pub fn driver_kind(&self) -> &'static str {
        if self.service_type & SERVICE_FILE_SYSTEM_DRIVER != 0 {
            "File system driver"
        } else if self.service_type & SERVICE_KERNEL_DRIVER != 0 {
            "Kernel driver"
        } else {
            "Driver"
        }
    }

    pub fn startup(&self) -> Option<&'static str> {
        Some(match self.start_type {
            SERVICE_BOOT_START => "Boot",
            SERVICE_SYSTEM_START => "System startup",
            SERVICE_AUTO_START => "Automatic",
            SERVICE_DEMAND_START => "On demand",
            SERVICE_DISABLED => "Disabled",
            _ => return None,
        })
    }
}

pub(super) fn state_name(state: u32) -> Option<&'static str> {
    Some(match state {
        SERVICE_RUNNING => "Running",
        SERVICE_STOPPED => "Stopped",
        SERVICE_START_PENDING => "Starting",
        SERVICE_STOP_PENDING => "Stopping",
        SERVICE_CONTINUE_PENDING => "Resuming",
        SERVICE_PAUSE_PENDING => "Pausing",
        SERVICE_PAUSED => "Paused",
        _ => return None,
    })
}

/// SCM returns pointers into its output buffer. Read only terminated UTF-16
/// strings that lie completely inside that buffer.
fn buffer_text(buffer: &[usize], text: *const u16) -> Option<String> {
    let bytes = size_of_val(buffer);
    let offset = (text as usize).checked_sub(buffer.as_ptr() as usize)?;
    if offset >= bytes || offset % size_of::<u16>() != 0 {
        return None;
    }
    // SAFETY: the initialized word buffer is at least u16-aligned, and this
    // view spans exactly the same bytes. Every u16 representation is valid.
    let words = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u16>(), bytes / 2) };
    let tail = &words[offset / 2..];
    let end = tail.iter().position(|&word| word == 0)?;
    if end == 0 {
        return None;
    }
    String::from_utf16(&tail[..end]).ok()
}

fn configuration(
    manager: &Handle,
    name: &str,
    buffer: &mut [usize],
) -> Option<(String, ENUM_SERVICE_TYPE, u32)> {
    let name: Vec<_> = name.encode_utf16().chain(Some(0)).collect();
    // SAFETY: the manager is open and the service name is NUL-terminated.
    let handle = unsafe { OpenServiceW(manager.0, name.as_ptr(), SERVICE_QUERY_CONFIG) };
    if handle.is_null() {
        return None;
    }
    let service = Handle(handle);
    buffer.fill(0);
    let config = buffer.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
    let mut needed = 0;
    // SAFETY: config is aligned and holds the documented maximum buffer size.
    if unsafe { QueryServiceConfigW(service.0, config, CONFIG_BYTES as u32, &mut needed) } == 0 {
        return None;
    }
    // SAFETY: a successful query populated this structure and its strings.
    let config = unsafe { &*config };
    // Some built-in drivers have no registered path. Leave those out of
    // app ownership checks instead of guessing a path from the service name.
    let image = buffer_text(buffer, config.lpBinaryPathName)?;
    Some((image, config.dwServiceType, config.dwStartType))
}

pub(super) fn read() -> io::Result<Vec<Registration>> {
    read_types(SERVICE_WIN32 | SERVICE_DRIVER)
}

pub(super) fn read_drivers() -> io::Result<Vec<Registration>> {
    read_types(SERVICE_DRIVER)
}

fn read_types(service_types: ENUM_SERVICE_TYPE) -> io::Result<Vec<Registration>> {
    // SAFETY: null selects the local machine and its active database.
    let manager = unsafe {
        OpenSCManagerW(
            null(),
            null(),
            SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE,
        )
    };
    if manager.is_null() {
        return Err(io::Error::last_os_error());
    }
    let manager = Handle(manager);
    let mut page = vec![0usize; PAGE_BYTES / size_of::<usize>()];
    let mut config = vec![0usize; CONFIG_BYTES / size_of::<usize>()];
    let mut resume = 0;
    let mut seen = HashSet::new();
    let mut registrations = Vec::new();
    loop {
        let previous = resume;
        let (mut needed, mut returned) = (0, 0);
        page.fill(0);
        // SAFETY: all output pointers are writable and the page is aligned for
        // ENUM_SERVICE_STATUS_PROCESSW. A null group includes all groups.
        let done = unsafe {
            EnumServicesStatusExW(
                manager.0,
                SC_ENUM_PROCESS_INFO,
                service_types,
                SERVICE_STATE_ALL,
                page.as_mut_ptr().cast(),
                PAGE_BYTES as u32,
                &mut needed,
                &mut returned,
                &mut resume,
                null(),
            )
        } != 0;
        if !done {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_MORE_DATA as i32) {
                return Err(error);
            }
            if returned == 0 || resume == 0 || resume == previous {
                return Err(io::Error::other(
                    "Windows did not advance the service inventory.",
                ));
            }
        }
        let count = returned as usize;
        if count > PAGE_BYTES / size_of::<ENUM_SERVICE_STATUS_PROCESSW>() {
            return Err(io::Error::other(
                "Windows returned an invalid service inventory.",
            ));
        }
        // SAFETY: the completed page contains `returned` records, bounded above.
        let service_rows = unsafe {
            std::slice::from_raw_parts(page.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(), count)
        };
        for row in service_rows {
            let Some(name) = buffer_text(&page, row.lpServiceName) else {
                continue;
            };
            if !seen.insert(name.to_ascii_lowercase()) {
                continue;
            }
            if let Some((image, service_type, start_type)) =
                configuration(&manager, &name, &mut config)
            {
                registrations.push(Registration {
                    name,
                    image,
                    state: row.ServiceStatusProcess.dwCurrentState,
                    service_type,
                    start_type,
                });
            }
        }
        if done {
            return Ok(registrations);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scm_read_finds_builtin_drivers_and_a_service_on_this_pc() {
        let rows = read().expect("read-only SCM access");
        for (name, image) in [("Disk", "disk.sys"), ("FltMgr", "fltmgr.sys")] {
            let driver = rows
                .iter()
                .find(|row| row.name.eq_ignore_ascii_case(name))
                .unwrap_or_else(|| panic!("missing registered driver {name}"));
            assert!(driver.is_driver());
            assert!(driver.image.to_ascii_lowercase().ends_with(image));
            assert!(state_name(driver.state).is_some());
            assert!(driver.startup().is_some());
        }
        assert!(
            rows.iter()
                .any(|row| row.name.eq_ignore_ascii_case("EventLog") && !row.is_driver())
        );
    }

    #[test]
    fn scm_does_not_read_strings_beyond_the_output_page() {
        let page = [usize::MAX; 2];
        let text = page.as_ptr().cast::<u16>();
        assert_eq!(buffer_text(&page, text), None);
        assert_eq!(
            buffer_text(&page, text.wrapping_add(size_of_val(&page) / 2)),
            None
        );
    }
}
