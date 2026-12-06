use super::{cleanup, inventory};
use std::fs::{File, OpenOptions};
use std::os::windows::{
    ffi::OsStrExt,
    fs::OpenOptionsExt,
    io::{AsRawHandle, FromRawHandle, OwnedHandle},
};
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HANDLE, LocalFree};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

pub(super) fn pin_signed(path: &Path, publisher: &str) -> Result<(File, Vec<File>), String> {
    let pinned = cleanup::hold_uninstaller(path, &cleanup::file_identity(path)?)?;
    if trusted_signer_matches(path, &pinned.0, publisher) {
        Ok(pinned)
    } else {
        Err(format!(
            "Windows could not verify the {publisher} signature on this uninstaller."
        ))
    }
}

fn trusted_signer_matches(path: &Path, handle: &File, publisher: &str) -> bool {
    use windows_sys::Win32::Security::Cryptography::{
        CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW,
    };
    use windows_sys::Win32::Security::WinTrust::{
        WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
        WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_STATEACTION_CLOSE,
        WTD_STATEACTION_VERIFY, WTD_UI_NONE, WTHelperGetProvSignerFromChain,
        WTHelperProvDataFromStateData, WinVerifyTrust,
    };
    let path = wide(path);
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: path.as_ptr(),
        hFile: handle.as_raw_handle(),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // Both calls share the provider state. Read the verified certificate before closing it.
    unsafe {
        let status = WinVerifyTrust(null_mut(), &mut action, (&raw mut data).cast());
        let matches = status == 0
            && (|| {
                let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
                if provider.is_null() {
                    return false;
                }
                let signer = WTHelperGetProvSignerFromChain(provider, 0, 0, 0);
                if signer.is_null()
                    || (*signer).csCertChain == 0
                    || (*signer).pasCertChain.is_null()
                {
                    return false;
                }
                let certificate = (*(*signer).pasCertChain).pCert;
                if certificate.is_null() {
                    return false;
                }
                let mut name = [0u16; 512];
                let length = CertGetNameStringW(
                    certificate,
                    CERT_NAME_SIMPLE_DISPLAY_TYPE,
                    0,
                    null(),
                    name.as_mut_ptr(),
                    name.len() as u32,
                ) as usize;
                length > 1
                    && length < name.len()
                    && String::from_utf16_lossy(&name[..length - 1]).eq_ignore_ascii_case(publisher)
            })();
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(null_mut(), &mut action, (&raw mut data).cast());
        matches
    }
}

/// A signed binary can load adjacent code or configuration. Check that the
/// requesting (unelevated) account cannot change the directory or replace it.
pub(super) fn verify_protected_folder(path: &Path, caller: u32) -> Result<(), String> {
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_ADD_FILE, FILE_ADD_SUBDIRECTORY, FILE_DELETE_CHILD, FILE_WRITE_DATA,
        WRITE_DAC, WRITE_OWNER,
    };
    let token = caller_token(caller)?;
    let rename_rights = DELETE | WRITE_DAC | WRITE_OWNER;
    let folder = path
        .parent()
        .ok_or("The vendor folder could not be verified.")?;
    let can_change_target =
        access(path, token.as_raw_handle())? & (rename_rights | FILE_WRITE_DATA) != 0;
    let can_change_folder = access(folder, token.as_raw_handle())?
        & (rename_rights | FILE_ADD_FILE | FILE_ADD_SUBDIRECTORY | FILE_DELETE_CHILD)
        != 0;
    if can_change_target || can_change_folder {
        return Err("The vendor uninstaller is in a folder writable by the current user.".into());
    }
    for parent in folder.ancestors().skip(1) {
        if access(parent, token.as_raw_handle())? & (rename_rights | FILE_DELETE_CHILD) != 0 {
            return Err(
                "A parent of the vendor uninstaller can be replaced by the current user.".into(),
            );
        }
    }
    Ok(())
}

fn caller_token(caller: u32) -> Result<OwnedHandle, String> {
    use windows_sys::Win32::Security::{
        DuplicateToken, SecurityImpersonation, TOKEN_DUPLICATE, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    // The named pipe already verified this PID as the requesting MYLE process.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, caller);
        if process.is_null() {
            return Err("Could not check the requesting Windows account.".into());
        }
        let process = OwnedHandle::from_raw_handle(process);
        let mut token = null_mut();
        if OpenProcessToken(
            process.as_raw_handle(),
            TOKEN_QUERY | TOKEN_DUPLICATE,
            &mut token,
        ) == 0
        {
            return Err("Could not read the requesting account's access token.".into());
        }
        let token = OwnedHandle::from_raw_handle(token);
        let mut impersonation = null_mut();
        if DuplicateToken(
            token.as_raw_handle(),
            SecurityImpersonation,
            &mut impersonation,
        ) == 0
        {
            return Err("Could not check access for the requesting account.".into());
        }
        Ok(OwnedHandle::from_raw_handle(impersonation))
    }
}

fn access(path: &Path, caller: HANDLE) -> Result<u32, String> {
    use windows_sys::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
    use windows_sys::Win32::Security::{
        AccessCheck, DACL_SECURITY_INFORMATION, GENERIC_MAPPING, GROUP_SECURITY_INFORMATION,
        OWNER_SECURITY_INFORMATION,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ALL_ACCESS, FILE_GENERIC_EXECUTE, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
    };
    // MAXIMUM_ALLOWED asks for individual granted bits, rather than a single
    // all-or-nothing answer across several write permissions.
    const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
    let path = wide(path);
    let mut descriptor = null_mut();
    unsafe {
        let status = GetNamedSecurityInfoW(
            path.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor,
        );
        if status != 0 || descriptor.is_null() {
            return Err(format!(
                "Could not verify vendor file permissions (Windows error {status})."
            ));
        }
        let mapping = GENERIC_MAPPING {
            GenericRead: FILE_GENERIC_READ,
            GenericWrite: FILE_GENERIC_WRITE,
            GenericExecute: FILE_GENERIC_EXECUTE,
            GenericAll: FILE_ALL_ACCESS,
        };
        let mut privileges = [0u64; 32];
        let mut privilege_size = size_of_val(&privileges) as u32;
        let mut granted = 0;
        let mut allowed = 0;
        let ok = AccessCheck(
            descriptor,
            caller,
            MAXIMUM_ALLOWED,
            &mapping,
            privileges.as_mut_ptr().cast(),
            &mut privilege_size,
            &mut granted,
            &mut allowed,
        );
        let error = std::io::Error::last_os_error();
        LocalFree(descriptor);
        if ok == 0 {
            return Err(format!(
                "Could not validate vendor file permissions: {error}"
            ));
        }
        Ok(if allowed != 0 { granted } else { 0 })
    }
}

pub(super) fn pin_python_alias(path: &Path, family: &str) -> Result<(File, Vec<File>), String> {
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::UI::Shell::FOLDERID_ProgramFiles;
    const FSCTL_GET_REPARSE_POINT: u32 = 0x0009_00a8;
    let parents = cleanup::hold_parent_directories(path)?;
    inventory::plain_path(path.parent().ok_or("Invalid Python alias folder.")?)?;
    let handle = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|error| error.to_string())?;
    let mut data = [0u8; 16 * 1024];
    let mut size = 0;
    // The alias is pinned so Windows sees the same link when creating the process.
    let ok = unsafe {
        DeviceIoControl(
            handle.as_raw_handle(),
            FSCTL_GET_REPARSE_POINT,
            null(),
            0,
            data.as_mut_ptr().cast(),
            data.len() as u32,
            &mut size,
            null_mut(),
        )
    };
    if ok == 0 {
        return Err("Windows could not read the Python install manager alias.".into());
    }
    let fields = python_alias_fields(&data[..size as usize])
        .ok_or("The Python install manager alias changed.")?;
    let target = Path::new(&fields[2]);
    let (package_name, publisher) = family
        .split_once('_')
        .ok_or("Invalid Python package family.")?;
    let package_matches = target
        .parent()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            let name = name.to_ascii_lowercase();
            name.starts_with(&format!("{}_", package_name.to_ascii_lowercase()))
                && name.ends_with(&format!("_{publisher}"))
        });
    let root = crate::storage::known_folder(&FOLDERID_ProgramFiles)
        .ok_or("Windows could not find Program Files.")?
        .join("WindowsApps");
    if !package_matches
        || !fields[0].eq_ignore_ascii_case(family)
        || !fields[1].eq_ignore_ascii_case(&format!("{family}!PyManager.EXE"))
        || !target
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("pymanager.exe"))
        || !target
            .parent()
            .and_then(Path::parent)
            .is_some_and(|path| inventory::same_path(path, &root))
    {
        return Err("This alias does not belong to the registered Python install manager.".into());
    }
    Ok((handle, parents))
}

fn python_alias_fields(data: &[u8]) -> Option<Vec<String>> {
    let tag = u32::from_le_bytes(data.get(..4)?.try_into().ok()?);
    let length = u16::from_le_bytes(data.get(4..6)?.try_into().ok()?) as usize;
    // IO_REPARSE_TAG_APPEXECLINK and its version-3 payload.
    if tag != 0x8000_001b || data.get(8..12)? != [3, 0, 0, 0] || length < 4 || !length.is_multiple_of(2) {
        return None;
    }
    let wide: Vec<_> = data
        .get(12..8 + length)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|part| u16::from_le_bytes(*part))
        .collect();
    let fields = wide
        .split(|&unit| unit == 0)
        .take(3)
        .map(String::from_utf16)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    (fields.len() == 3 && fields.iter().all(|field| !field.is_empty())).then_some(fields)
}
