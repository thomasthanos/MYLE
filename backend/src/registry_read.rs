//! Safe Registry enumeration, shared by every scanner (System Cleaner, Debloat,
//! Game Saves, Spotify Hub, Steam Automation, cloud detection, Install Apps).
//! It was Uninstall Apps' own (`uninstall::leftovers`); it lives here so the
//! other tools keep it while Uninstall Apps is shelved (`shelved/`).

/// The longest value name the scanners read (winreg, which other code
/// passes these names to, writes past a 2048-character buffer for longer ones).
const LONGEST_VALUE_NAME: u32 = 2047;
/// Room for any value name Windows allows (16,383 characters) and its NUL.
const NAME_BUFFER: usize = 16_384;
/// The data buffer a value is first read into; it grows to what Windows asks.
const FIRST_DATA_BYTES: usize = 4096;
/// The most data one value may hold to be read.
const MAX_VALUE_BYTES: usize = 64 << 20;

/// A key's values, read safely with `RegEnumValueW` itself (winreg's
/// `enum_values` overruns a fixed buffer for long names). A key whose longest
/// value name is over `LONGEST_VALUE_NAME` is refused; a value that is (one
/// added since), or whose data is over `MAX_VALUE_BYTES`, is an error item.
/// Every enumeration of values in Uninstall Apps goes through this (AB3, AC2).
pub(crate) fn safe_values(
    key: &winreg::RegKey,
) -> Result<impl Iterator<Item = std::io::Result<(String, winreg::RegValue<'static>)>> + '_, String> {
    let info = key.query_info().map_err(|e| format!("Could not read the Registry key: {e}"))?;
    if info.max_value_name_len > LONGEST_VALUE_NAME {
        return Err("The Registry key holds a value name too long to read safely.".into());
    }
    Ok(SafeValues::new(key))
}

/// `safe_values`' enumeration, one value at a time, into buffers it keeps.
struct SafeValues<'a> {
    key: &'a winreg::RegKey,
    index: u32,
    done: bool,
    /// Room for any value name Windows allows.
    name: Vec<u16>,
    /// Grows to the largest value read so far.
    data: Vec<u8>,
}

/// What reading one index of a key's values found.
enum Read {
    Value((String, winreg::RegValue<'static>)),
    /// Something wrong with this one value (its name, type or size): the next
    /// one may still be read.
    Problem(std::io::Error),
    /// Windows' own error for the key (deleted under the handle, access
    /// denied, an invalid handle): every later index would answer the same.
    Broken(std::io::Error),
    End,
}

impl<'a> SafeValues<'a> {
    fn new(key: &'a winreg::RegKey) -> Self {
        Self { key, index: 0, done: false, name: vec![0u16; NAME_BUFFER], data: vec![0u8; FIRST_DATA_BYTES] }
    }

    /// The value at `index`.
    fn read(&mut self, index: u32) -> Read {
        use std::io::{Error, ErrorKind};
        use std::os::windows::ffi::OsStringExt;
        use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS};
        use windows_sys::Win32::System::Registry::RegEnumValueW;
        let problem = |text: &str| Read::Problem(Error::new(ErrorKind::InvalidData, text.to_string()));
        // A value that keeps growing while it is read is given up on.
        for _ in 0..8 {
            let mut name_len = self.name.len() as u32;
            let mut data_len = self.data.len() as u32;
            let mut kind = 0u32;
            // SAFETY: each length passed is the length of its buffer; the key handle is open.
            let status = unsafe {
                RegEnumValueW(
                    self.key.raw_handle() as _,
                    index,
                    self.name.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null(),
                    &mut kind,
                    self.data.as_mut_ptr(),
                    &mut data_len,
                )
            };
            match status {
                0 => {
                    if name_len > LONGEST_VALUE_NAME {
                        return problem("A value name is too long to read safely.");
                    }
                    let Ok(text) = std::ffi::OsString::from_wide(&self.name[..name_len as usize]).into_string() else {
                        return problem("A value name is not valid text.");
                    };
                    let Some(vtype) = reg_type(kind) else {
                        return problem("A value has a type Windows does not define.");
                    };
                    let bytes = self.data[..data_len as usize].to_vec();
                    return Read::Value((text, winreg::RegValue { bytes: bytes.into(), vtype }));
                }
                ERROR_NO_MORE_ITEMS => return Read::End,
                ERROR_MORE_DATA if data_len as usize > self.data.len() && data_len as usize <= MAX_VALUE_BYTES => {
                    self.data.resize(data_len as usize, 0);
                }
                ERROR_MORE_DATA => return problem("A value is too large to read."),
                error => return Read::Broken(Error::from_raw_os_error(error as i32)),
            }
        }
        problem("A value kept changing while it was read.")
    }
}

impl Iterator for SafeValues<'_> {
    type Item = std::io::Result<(String, winreg::RegValue<'static>)>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        match self.read(self.index) {
            Read::Value(value) => {
                self.index += 1;
                Some(Ok(value))
            }
            Read::Problem(e) => {
                self.index += 1;
                Some(Err(e))
            }
            Read::Broken(e) => {
                self.done = true;
                Some(Err(e))
            }
            Read::End => {
                self.done = true;
                None
            }
        }
    }
}

/// winreg's name for a value type Windows defines.
fn reg_type(kind: u32) -> Option<winreg::enums::RegType> {
    use winreg::enums::RegType::*;
    Some(match kind {
        0 => REG_NONE,
        1 => REG_SZ,
        2 => REG_EXPAND_SZ,
        3 => REG_BINARY,
        4 => REG_DWORD,
        5 => REG_DWORD_BIG_ENDIAN,
        6 => REG_LINK,
        7 => REG_MULTI_SZ,
        8 => REG_RESOURCE_LIST,
        9 => REG_FULL_RESOURCE_DESCRIPTOR,
        10 => REG_RESOURCE_REQUIREMENTS_LIST,
        11 => REG_QWORD,
        _ => return None,
    })
}

/// The names of a key's subkeys, for the scanners. winreg answers Windows' own
/// error for every index there could be when the key is deleted while it is
/// read, as an uninstaller still at work does: four billion of them, so a scan
/// that skipped errors never ended. Here the first of those ends it; only a
/// name that is not valid text is skipped.
pub(crate) fn readable_keys(key: &winreg::RegKey) -> impl Iterator<Item = String> + '_ {
    key.enum_keys().map_while(|name| match name {
        Ok(name) => Some(Some(name)),
        Err(error) if not_text(&error) => Some(None),
        Err(_) => None,
    })
    .flatten()
}

/// winreg's answer for one subkey whose name is not valid text.
pub(crate) fn not_text(error: &std::io::Error) -> bool {
    use windows_sys::Win32::Foundation::{ERROR_INVALID_DATA, ERROR_MORE_DATA};
    error.raw_os_error().is_some_and(|code| [ERROR_INVALID_DATA, ERROR_MORE_DATA].contains(&(code as u32)))
}

/// `safe_values` for the scanners (here, in the Cleaner's health scans and in
/// Debloat): nothing from a refused key, and the values that can be read from
/// any other.
pub(crate) fn readable_values(key: &winreg::RegKey) -> impl Iterator<Item = (String, winreg::RegValue<'static>)> + '_ {
    safe_values(key).into_iter().flatten().flatten()
}
