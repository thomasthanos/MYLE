//! The environment of every program an administrator helper starts (G4), and
//! the admin-only folder its temporary files go to. Used by the Debloat helper
//! (Windows Optimization). It was Uninstall Apps' own (`uninstall::elevated`);
//! it lives here, copied as it was, so Debloat keeps it while Uninstall Apps is
//! shelved (`shelved/`).

use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf, Prefix};

// --------------------------------------------------------------------------- Paths

/// `path` when it is an absolute path on a local drive (`C:\…`), with no
/// stream or NUL in any part.
fn local_path(path: &Path) -> Option<PathBuf> {
    let mut parts = path.components();
    if !matches!(parts.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        || !matches!(parts.next(), Some(Component::RootDir))
        || !parts.all(|p| matches!(p, Component::Normal(part) if !part.to_string_lossy().contains([':', '\0'])))
        || path.parent().is_none()
    {
        return None;
    }
    Some(path.to_path_buf())
}

/// Whether `path` is `root` or below it (names compared without regard to case).
fn within(path: &Path, root: &Path) -> bool {
    fn drive(component: Component<'_>) -> Option<u8> {
        let Component::Prefix(prefix) = component else { return None };
        match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => Some(letter.to_ascii_uppercase()),
            _ => None,
        }
    }
    let mut child = path.components();
    root.components().all(|r| {
        child.next().is_some_and(|c| match (drive(c), drive(r)) {
            (Some(left), Some(right)) => left == right,
            _ => c.as_os_str().to_string_lossy().eq_ignore_ascii_case(&r.as_os_str().to_string_lossy()),
        })
    })
}

/// A folder held against rename, deletion and replacement by a link
/// (`apps::custom::lock_directory`). `None` when it is not a plain folder or
/// cannot be opened so.
fn hold_folder(folder: &Path) -> Option<std::fs::File> {
    crate::apps::custom::lock_directory(folder).ok()
}

// --------------------------------------------------------------------------- The helper's folder (E2)

/// `%ProgramData%`, as Windows' Known Folders name it (never the environment,
/// which the user's programs could set), on a local drive.
fn program_data() -> Result<PathBuf, String> {
    use windows_sys::Win32::UI::Shell::FOLDERID_ProgramData;
    crate::storage::known_folder(&FOLDERID_ProgramData)
        .and_then(|path| local_path(&path))
        .ok_or_else(|| "Windows could not locate ProgramData, so nothing was changed.".to_string())
}

/// The helper's own folder, `%ProgramData%\MYLE`: made by it and changeable by
/// administrators only.
fn admin_folder() -> Result<PathBuf, String> {
    Ok(program_data()?.join("MYLE"))
}

/// The Windows folder as Windows names it (`GetWindowsDirectoryW`), never from
/// the environment.
fn windows_directory() -> Result<PathBuf, String> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::SystemInformation::GetWindowsDirectoryW;
    let mut buffer = [0u16; 260];
    // SAFETY: the buffer and its length match.
    let length = unsafe { GetWindowsDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err("Windows could not name its own folder.".into());
    }
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&buffer[..length])))
}

/// The helper's own temporary folder, `%ProgramData%\MYLE\uninstall-backups\temp`
/// (administrators only): what its children get as `TEMP` and `TMP`. The name
/// is kept so the folder the helpers already made is the one used.
fn helper_temp() -> Result<PathBuf, String> {
    Ok(admin_folder()?.join("uninstall-backups").join("temp"))
}

const NOT_PROTECTED: &str =
    "MYLE's administrator backups folder is not protected (or a folder on the way is a link), so nothing was changed.";

/// Holds every folder from the drive's root down to `dir` (`hold_folder`:
/// listed, never shared for deletion, never a link), and checks each: Windows'
/// folders on the way only administrators may rename or empty, and the
/// helper's own (`ours` and below) only administrators may change at all and
/// own. A missing folder of the helper's own is made with that protection
/// first. A folder of the helper's own someone else made first (anyone may add
/// folders to ProgramData) is moved aside through its own handle, untouched,
/// and a new one made (G6).
fn hold_admin_folder(dir: &Path, ours: &Path) -> Result<Vec<std::fs::File>, String> {
    let chain: Vec<&Path> = dir.ancestors().filter(|p| p.has_root()).collect();
    let mut held = Vec::with_capacity(chain.len());
    for folder in chain.into_iter().rev() {
        let own = within(folder, ours);
        if own && std::fs::symlink_metadata(folder).is_err_and(|e| e.kind() == ErrorKind::NotFound) {
            protected::create_folder(folder)?;
        }
        let (mask, installer) = if own { (protected::CHANGES | protected::MOVES, false) } else { (protected::MOVES, true) };
        let checked = protected::folder_only_administrators(folder, mask, installer);
        if own && checked.is_err() && protected::rename_aside(folder).is_ok() {
            protected::create_folder(folder)?;
        }
        held.push(hold_folder(folder).ok_or(NOT_PROTECTED)?);
        protected::folder_only_administrators(folder, mask, installer).map_err(|_| NOT_PROTECTED.to_string())?;
    }
    Ok(held)
}

// --------------------------------------------------------------------------- The helper's environment (G4)

/// G4: the variables the helper gives every program it starts: none of them
/// from the user's environment (a user's `COR_PROFILER` or `PSModulePath` must
/// never reach an administrator's process). Windows' folders from Windows
/// itself, `PATH` System32's own folders, `PSModulePath` Windows PowerShell's
/// own modules.
pub(crate) fn system_variables() -> Result<Vec<(String, String)>, String> {
    use windows_sys::Win32::UI::Shell::{
        FOLDERID_ProgramFiles, FOLDERID_ProgramFilesCommon, FOLDERID_ProgramFilesCommonX64, FOLDERID_ProgramFilesCommonX86,
        FOLDERID_ProgramFilesX64, FOLDERID_ProgramFilesX86,
    };
    let known = |id, name: &str| {
        crate::storage::known_folder(id).ok_or_else(|| format!("Windows could not locate {name}, so nothing was changed."))
    };
    let windows = windows_directory()?;
    let system32 = crate::apps::process::system32("");
    let system32 = system32.to_string_lossy().trim_end_matches('\\').to_string();
    let text = |path: PathBuf| path.to_string_lossy().into_owned();
    let drive: String = text(windows.clone()).chars().take(2).collect();
    let data = text(program_data()?);
    let temp = text(helper_temp()?);
    Ok(vec![
        ("SystemRoot".into(), text(windows.clone())),
        ("windir".into(), text(windows)),
        ("SystemDrive".into(), drive),
        ("ProgramData".into(), data.clone()),
        ("ALLUSERSPROFILE".into(), data),
        ("ProgramFiles".into(), text(known(&FOLDERID_ProgramFiles, "Program Files")?)),
        ("ProgramW6432".into(), text(known(&FOLDERID_ProgramFilesX64, "Program Files")?)),
        ("ProgramFiles(x86)".into(), text(known(&FOLDERID_ProgramFilesX86, "Program Files (x86)")?)),
        ("CommonProgramFiles".into(), text(known(&FOLDERID_ProgramFilesCommon, "Common Files")?)),
        ("CommonProgramW6432".into(), text(known(&FOLDERID_ProgramFilesCommonX64, "Common Files")?)),
        ("CommonProgramFiles(x86)".into(), text(known(&FOLDERID_ProgramFilesCommonX86, "Common Files (x86)")?)),
        ("ComSpec".into(), format!(r"{system32}\cmd.exe")),
        ("PATH".into(), format!(r"{system32};{system32}\Wbem;{system32}\WindowsPowerShell\v1.0")),
        ("TEMP".into(), temp.clone()),
        ("TMP".into(), temp),
        ("PSModulePath".into(), text(crate::debloat::helper::ps_home().join("Modules"))),
    ])
}

/// `system_variables`, with the helper's temporary folder made (administrators
/// only): the environment of every program the helper starts.
pub(crate) fn child_environment() -> Result<Vec<(String, String)>, String> {
    let ours = admin_folder()?;
    let _held = hold_admin_folder(&helper_temp()?, &ours)?;
    system_variables()
}

/// A program the helper starts (G4): hidden, and with `environment` only,
/// nothing of the helper's own (`env_clear`).
pub(crate) fn system_command(program: impl AsRef<std::ffi::OsStr>, environment: &[(String, String)]) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut command = std::process::Command::new(program);
    command
        .env_clear()
        .envs(environment.iter().map(|(name, value)| (name, value)))
        .creation_flags(crate::apps::process::CREATE_NO_WINDOW);
    command
}

/// Folders only Administrators (and SYSTEM) can change.
mod protected {
    use std::fs::File;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
        SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::{
        ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_SIZE_INFORMATION, AclSizeInformation, DACL_SECURITY_INFORMATION, GetAce,
        GetAclInformation, GetSecurityDescriptorDacl, GetSecurityDescriptorOwner, IsWellKnownSid, OWNER_SECURITY_INFORMATION,
        PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, WinBuiltinAdministratorsSid, WinLocalSystemSid,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, CreateDirectoryW, DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, GetFileInformationByHandle, READ_CONTROL, SetFileInformationByHandle,
    };

    const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
    const ACCESS_DENIED_ACE_TYPE: u8 = 1;
    /// An entry only what the object holds inherits; it does not apply to the object.
    const INHERIT_ONLY_ACE: u8 = 0x08;
    /// `NT SERVICE\TrustedInstaller`, which owns Windows' own folders.
    const TRUSTED_INSTALLER: &str = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";
    /// Rights that change a file's contents or its security: write data,
    /// append, write extended attributes, WRITE_DAC, WRITE_OWNER, GENERIC_ALL,
    /// GENERIC_WRITE, MAXIMUM_ALLOWED.
    pub(super) const CHANGES: u32 = 0x2 | 0x4 | 0x10 | 0x4_0000 | 0x8_0000 | 0x1000_0000 | 0x4000_0000 | 0x0200_0000;
    /// Rights that let one rename or delete a folder or what it holds, or
    /// change who may: DELETE, FILE_DELETE_CHILD, WRITE_DAC, WRITE_OWNER,
    /// GENERIC_ALL, MAXIMUM_ALLOWED. (Adding files and folders is not one.)
    pub(super) const MOVES: u32 = 0x1_0000 | 0x40 | 0x4_0000 | 0x8_0000 | 0x1000_0000 | 0x0200_0000;

    /// A security descriptor, freed when dropped.
    struct Descriptor(PSECURITY_DESCRIPTOR);

    impl Descriptor {
        fn from_sddl(sddl: &str) -> Result<Self, String> {
            let wide: Vec<u16> = sddl.encode_utf16().chain([0]).collect();
            let mut descriptor = std::ptr::null_mut();
            // SAFETY: `wide` is NUL-terminated; the descriptor is freed on drop.
            let made = unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(wide.as_ptr(), SDDL_REVISION_1, &mut descriptor, std::ptr::null_mut())
            };
            if made == 0 || descriptor.is_null() {
                return Err(std::io::Error::last_os_error().to_string());
            }
            Ok(Self(descriptor))
        }
    }

    impl Drop for Descriptor {
        fn drop(&mut self) {
            // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW or GetSecurityInfo.
            unsafe { LocalFree(self.0) };
        }
    }

    /// The file's attributes and its number of names, from its handle.
    fn file_info(file: &File) -> std::io::Result<BY_HANDLE_FILE_INFORMATION> {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the handle is open; `info` receives the answer.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(info)
    }

    /// G6: moves a folder someone other than an administrator made where the
    /// helper's own must be (`<name>.squatted-<uuid>` beside it), through its
    /// own handle: opened as itself (never a link), its owner checked, and
    /// renamed. Its owner, permissions and contents are never touched; one an
    /// administrator owns is never moved.
    pub(super) fn rename_aside(folder: &Path) -> Result<std::path::PathBuf, String> {
        use windows_sys::Win32::Storage::FileSystem::{FILE_RENAME_INFO, FileRenameInfo};
        let opened = std::fs::OpenOptions::new()
            .access_mode(DELETE | READ_CONTROL | FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(folder)
            .map_err(|e| e.to_string())?;
        let info = file_info(&opened).map_err(|e| e.to_string())?;
        if info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != FILE_ATTRIBUTE_DIRECTORY {
            return Err(super::NOT_PROTECTED.into());
        }
        let descriptor = security_of(&opened)?;
        let mut owner: PSID = std::ptr::null_mut();
        let mut defaulted = 0;
        // SAFETY: a descriptor GetSecurityInfo returned.
        let read = unsafe { GetSecurityDescriptorOwner(descriptor.0, &mut owner, &mut defaulted) } != 0;
        if !read || owner.is_null() || administrator(owner, true) {
            return Err(super::NOT_PROTECTED.into());
        }
        let name = folder.file_name().ok_or(super::NOT_PROTECTED)?.to_string_lossy().into_owned();
        let aside = folder.with_file_name(format!("{name}.squatted-{}", uuid::Uuid::new_v4().simple()));
        let wide: Vec<u16> = aside.as_os_str().encode_wide().collect();
        // FILE_RENAME_INFO with the new name in place of its one-character array.
        let header = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
        let size = header + (wide.len() + 1) * 2;
        let mut buffer = vec![0u64; size.div_ceil(8)];
        // SAFETY: the buffer holds the header and the name, u64-aligned; the
        // fields are written in place before the call.
        let renamed = unsafe {
            let rename = buffer.as_mut_ptr().cast::<FILE_RENAME_INFO>();
            (*rename).Anonymous.ReplaceIfExists = false;
            (*rename).RootDirectory = std::ptr::null_mut();
            (*rename).FileNameLength = (wide.len() * 2) as u32;
            std::ptr::copy_nonoverlapping(wide.as_ptr(), (&raw mut (*rename).FileName).cast::<u16>(), wide.len());
            SetFileInformationByHandle(opened.as_raw_handle(), FileRenameInfo, buffer.as_ptr().cast(), size as u32)
        };
        if renamed == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(aside)
    }

    /// E2: makes one of the helper's own folders: owned by Administrators,
    /// full control for SYSTEM and Administrators only; nothing inherited. A
    /// folder that is there already is left as it is
    /// (`folder_only_administrators` judges it).
    pub(super) fn create_folder(folder: &Path) -> Result<(), String> {
        let descriptor = Descriptor::from_sddl("O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)")?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: 0,
        };
        let wide: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: `wide` is NUL-terminated; `attributes` and its descriptor live across the call.
        if unsafe { CreateDirectoryW(wide.as_ptr(), &attributes) } == 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(format!("The backups folder could not be made, so nothing was changed: {error}"));
            }
        }
        Ok(())
    }

    /// A folder (opened as itself) whose owner and permissions let only
    /// administrators do what `mask` names (`only_administrators`).
    pub(super) fn folder_only_administrators(folder: &Path, mask: u32, installer: bool) -> Result<(), String> {
        let opened = std::fs::OpenOptions::new()
            .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(folder)
            .map_err(|e| e.to_string())?;
        let info = file_info(&opened).map_err(|e| e.to_string())?;
        if info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != FILE_ATTRIBUTE_DIRECTORY {
            return Err(super::NOT_PROTECTED.into());
        }
        let descriptor = security_of(&opened)?;
        // SAFETY: a descriptor GetSecurityInfo returned.
        unsafe { only_administrators(descriptor.0, mask, installer) }.map_err(str::to_string)
    }

    /// The owner and permissions of an open file or folder.
    fn security_of(file: &File) -> Result<Descriptor, String> {
        let mut descriptor = std::ptr::null_mut();
        // SAFETY: the handle is open with READ_CONTROL; the descriptor is freed on drop.
        let status = unsafe {
            GetSecurityInfo(
                file.as_raw_handle(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut descriptor,
            )
        };
        if status != 0 || descriptor.is_null() {
            return Err(format!("Could not read the permissions: {}", std::io::Error::from_raw_os_error(status as i32)));
        }
        Ok(Descriptor(descriptor))
    }

    /// Administrators or SYSTEM; with `installer`, TrustedInstaller too.
    fn administrator(sid: PSID, installer: bool) -> bool {
        // SAFETY: `sid` points into a live security descriptor.
        let known = unsafe { IsWellKnownSid(sid, WinBuiltinAdministratorsSid) != 0 || IsWellKnownSid(sid, WinLocalSystemSid) != 0 };
        known || (installer && sid_text(sid).as_deref() == Some(TRUSTED_INSTALLER))
    }

    /// "S-1-5-…".
    fn sid_text(sid: PSID) -> Option<String> {
        let mut text = std::ptr::null_mut();
        // SAFETY: `sid` is valid; the text Windows allocates is freed below.
        unsafe {
            if ConvertSidToStringSidW(sid, &mut text) == 0 || text.is_null() {
                return None;
            }
            let length = (0..).take_while(|&at| *text.add(at) != 0).count();
            let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
            LocalFree(text.cast());
            Some(sid)
        }
    }

    /// Whether, by `descriptor`, only administrators (with `installer`,
    /// TrustedInstaller too) own its object and may do to it what `mask`
    /// names; `Err` says which of the two fails. Entries that only what the
    /// object holds inherits do not count; anything but plain allow and deny
    /// entries does, as a refusal.
    ///
    /// # Safety
    /// `descriptor` is a valid security descriptor.
    unsafe fn only_administrators(descriptor: PSECURITY_DESCRIPTOR, mask: u32, installer: bool) -> Result<(), &'static str> {
        let mut owner: PSID = std::ptr::null_mut();
        let mut defaulted = 0;
        // SAFETY (whole block): the caller's descriptor; every ACE pointer GetAce returns points into its DACL.
        unsafe {
            if GetSecurityDescriptorOwner(descriptor, &mut owner, &mut defaulted) == 0 || owner.is_null() || !administrator(owner, installer) {
                return Err("its owner");
            }
            let (mut present, mut dacl): (_, *mut ACL) = (0, std::ptr::null_mut());
            if GetSecurityDescriptorDacl(descriptor, &mut present, &mut dacl, &mut defaulted) == 0 || present == 0 || dacl.is_null() {
                return Err("its permissions");
            }
            let mut size = ACL_SIZE_INFORMATION::default();
            if GetAclInformation(dacl, (&raw mut size).cast(), size_of::<ACL_SIZE_INFORMATION>() as u32, AclSizeInformation) == 0 {
                return Err("its permissions");
            }
            for index in 0..size.AceCount {
                let mut ace = std::ptr::null_mut();
                if GetAce(dacl, index, &mut ace) == 0 || ace.is_null() {
                    return Err("its permissions");
                }
                let header = std::ptr::read_unaligned(ace.cast::<ACE_HEADER>());
                if header.AceFlags & INHERIT_ONLY_ACE != 0 {
                    continue;
                }
                match header.AceType {
                    ACCESS_DENIED_ACE_TYPE => {}
                    ACCESS_ALLOWED_ACE_TYPE => {
                        let allowed = ace.cast::<ACCESS_ALLOWED_ACE>();
                        let rights = std::ptr::read_unaligned(&raw const (*allowed).Mask);
                        let sid: PSID = (&raw mut (*allowed).SidStart).cast();
                        if rights & mask != 0 && !administrator(sid, installer) {
                            return Err("its permissions");
                        }
                    }
                    // Conditional, object and callback entries: never MYLE's.
                    _ => return Err("its permissions"),
                }
            }
        }
        Ok(())
    }
}
