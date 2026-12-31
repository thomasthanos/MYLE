//! The setup of a newer version on this PC: downloaded into a folder of its
//! own, checked, and kept until it is installed. It is checked once more right
//! before it runs, however long it has waited.
use std::fs::File;
use std::io::{Read, Seek};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use semver::Version;
use serde::{Deserialize, Serialize};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
};
use super::feed::Found;
use super::{ASSET_NAME, USER_AGENT};
use crate::download::{self, err};

/// SHA-1 thumbprints of the certificates MYLE releases are signed with
/// (scripts/sign.ps1, from the WIN_CSC_LINK secret). The SHA-256 an update is
/// checked against comes from the same place as the file, so it only proves
/// the download arrived whole; the signature proves who made it. A new
/// certificate must be added here, in a release signed with the old one,
/// before any release is signed with the new one.
const RELEASE_SIGNERS: &[&str] = &[
    "C997612EEBB8AA08ADAD30BF64F208344B264D50",
    // ThomasT (backend/installer/ThomasT.cer), from 12.0.1 on.
    "858E7A6EEA4472A1FBA22A6709A5997687BBCA0C",
];
/// Next to the setups' folders: the one that waits to be installed.
const RECORD: &str = "waiting.json";

/// A setup that is here and was found in order.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Waiting {
    pub version: String,
    pub size: u64,
    sha256: String,
    /// The folder it is in: 32 hexadecimal digits, never a path.
    folder: String,
    /// Windows' approval was declined: it is not asked for again at a start,
    /// only when the user says "Restart now".
    #[serde(default)]
    pub declined: bool,
}
impl Waiting {
    pub fn version(&self) -> Option<Version> {
        Version::parse(&self.version).ok()
    }
    fn path(&self, root: &Path) -> Result<PathBuf, String> {
        if self.folder.len() != 32 || !self.folder.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("The note about the waiting update cannot be read.".into());
        }
        Ok(root.join(&self.folder).join(ASSET_NAME))
    }
}
/// What `fetch` is doing.
pub(super) enum Part {
    Bytes(u64, Option<u64>),
    Checking,
}
/// A folder that goes again unless its setup turns out in order.
struct Unfinished(Option<PathBuf>);
impl Drop for Unfinished {
    fn drop(&mut self) {
        if let Some(folder) = &self.0 {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

fn root() -> Result<PathBuf, String> {
    Ok(crate::storage::local_dir()?.join("internal").join("update"))
}
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(err)?
}

/// Downloads the setup of `found` and keeps it, in the place of any other.
pub(super) async fn fetch(
    found: &Found,
    on: impl Fn(Part),
    cancelled: impl Fn() -> bool,
) -> Result<Waiting, String> {
    #[cfg(debug_assertions)]
    if super::demo::mode().is_some() {
        super::demo::fetch(found, on, cancelled).await?;
        return Ok(Waiting { version: found.version.to_string(), size: found.size, sha256: found.sha256.clone(), folder: String::new(), declined: false });
    }
    fetch_into(root()?, found, on, cancelled).await
}
async fn fetch_into(
    root: PathBuf,
    found: &Found,
    on: impl Fn(Part),
    cancelled: impl Fn() -> bool,
) -> Result<Waiting, String> {
    let waiting = Waiting {
        version: found.version.to_string(),
        size: found.size,
        sha256: found.sha256.clone(),
        folder: uuid::Uuid::new_v4().simple().to_string(),
        declined: false,
    };
    let path = waiting.path(&root)?;
    let mut unfinished = Unfinished(path.parent().map(Path::to_path_buf));
    let (made, place) = (root.clone(), path.clone());
    // Held until the bytes are in: the downloader opens its own writers on this very file.
    let slot = blocking(move || {
        clear(&made);
        std::fs::create_dir_all(place.parent().unwrap_or(&made)).map_err(err)?;
        File::options().write(true).create_new(true).open(&place).map_err(err)
    })
    .await?;
    let client = download::http_client(USER_AGENT)?;
    let progress = |downloaded, total| on(Part::Bytes(downloaded, total));
    download::download_reserved(&client, &found.url, &path, Some(found.size), progress, cancelled)
        .await
        .map_err(plain)?;
    drop(slot);
    on(Part::Checking);
    let checked = waiting.clone();
    blocking(move || {
        check(&path, &checked)?;
        write_record(&root, &checked)
    })
    .await?;
    unfinished.0 = None;
    Ok(waiting)
}
/// A download's error, for a person.
fn plain(error: String) -> String {
    const NETWORK: [&str; 5] = ["error sending request", "error decoding response body", "body error", "timed out", "The download stopped early"];
    if error != download::CANCELLED && NETWORK.iter().any(|part| error.contains(part)) {
        return "The download stopped before it was complete. Check your internet connection.".into();
    }
    error
}
fn write_record(root: &Path, waiting: &Waiting) -> Result<(), String> {
    let part = root.join(format!("{RECORD}.part"));
    std::fs::write(&part, serde_json::to_vec_pretty(waiting).map_err(err)?).map_err(err)?;
    std::fs::rename(&part, root.join(RECORD)).map_err(err)
}
/// The setup that waits since an earlier run, if it is newer than `current`.
/// Anything else left there goes.
pub(super) fn waiting(current: &Version) -> Option<Waiting> {
    let root = root().ok()?;
    waiting_in(&root, current)
}
fn waiting_in(root: &Path, current: &Version) -> Option<Waiting> {
    let kept = std::fs::read(root.join(RECORD))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Waiting>(&bytes).ok())
        .filter(|waiting| waiting.version().is_some_and(|version| version > *current))
        .filter(|waiting| waiting.path(root).is_ok_and(|path| path.is_file()));
    if kept.is_none() {
        clear(root);
    }
    kept
}
/// Removes the setups that were downloaded, here and where versions up to
/// 13.2 kept them. One that is still running stays until the next time.
pub(super) fn discard() {
    if let Ok(root) = root() {
        clear(&root);
    }
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join("MakeYourLifeEasier").join("update"));
}
fn clear(root: &Path) {
    let _ = std::fs::remove_file(root.join(RECORD));
    let _ = std::fs::remove_dir_all(root);
}
/// Remembers that Windows' approval for it was declined.
pub(super) fn set_declined(waiting: &mut Waiting) {
    waiting.declined = true;
    if let Ok(root) = root()
        && root.join(RECORD).is_file()
    {
        let _ = write_record(&root, waiting);
    }
}

/// A setup that was in order a moment ago and is held open since: until this
/// goes, nothing can change it, take its name or move a folder it is in.
pub(super) struct Checked {
    path: PathBuf,
    _file: File,
}
impl Checked {
    pub fn path(&self) -> &Path {
        &self.path
    }
}
/// `waiting`'s setup, checked for this very moment.
pub(super) async fn open(waiting: &Waiting) -> Result<Checked, String> {
    let (root, waiting) = (root()?, waiting.clone());
    blocking(move || check(&waiting.path(&root)?, &waiting)).await
}
/// A program that came with this MYLE, all of it: signed by MYLE, the one that it is called, and of the same version. It is
/// held meanwhile, so what was checked is what is read.
pub(crate) fn read_own(path: &Path) -> Result<Vec<u8>, String> {
    let (mut file, path) = hold(path)?;
    // Nothing is signed where it is built, and no debug build is given to anybody.
    if !cfg!(debug_assertions) {
        signed_by_myle(authenticode_signer(&path, &file))?;
    }
    if crate::elevated_pipe::exe_version(&path) != crate::elevated_pipe::running_version() {
        return Err("is of another version".into());
    }
    let mut program = Vec::new();
    file.rewind().map_err(err)?;
    file.read_to_end(&mut program).map_err(err)?;
    // MYLE's other programs are signed by MYLE as well.
    if !path.file_name().and_then(|name| name.to_str()).is_some_and(|name| is_called(&program, name)) {
        return Err("is another program".into());
    }
    Ok(program)
}
/// Whether this is what the program was called when it was built, by its own version resource. That is looked for in what the
/// signature covers, and not asked of Windows, which would take it from a file beside the program as well.
fn is_called(program: &[u8], name: &str) -> bool {
    let words: Vec<u8> = format!("OriginalFilename\0{name}\0").encode_utf16().flat_map(u16::to_le_bytes).collect();
    covered(program).is_some_and(|covered| covered.windows(words.len()).any(|bytes| bytes == words))
}
/// All of a 64-bit program but the signature itself, at its end: that can hold anything, and is still a good one.
fn covered(program: &[u8]) -> Option<&[u8]> {
    let number = |at: usize| Some(u32::from_le_bytes(program.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize);
    let header = number(0x3C)?.checked_add(24)?;
    if program.get(header..header + 2)? != [0x0B, 0x02] {
        return None;
    }
    // The fifth of its directories says where the signature is, and how long.
    let signature = number(header + 112 + 4 * 8 + 4)?;
    program.get(..program.len().checked_sub(signature)?)
}
/// Opened so that nobody can change it or put another in its place, and where it really is: a link among the folders of `path`
/// could be turned elsewhere after a check, and the file at its real place cannot. `Err`: what is wrong with it.
fn hold(path: &Path) -> Result<(File, PathBuf), String> {
    let file = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|error| format!("could not be opened: {error}"))?;
    let attributes = file.metadata().map_err(err)?.file_attributes();
    if attributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
        return Err("is not a regular file.".into());
    }
    let path = real_path(&file)?;
    Ok((file, path))
}
fn check(path: &Path, expected: &Waiting) -> Result<Checked, String> {
    let (mut file, path) = hold(path).map_err(|wrong| format!("The downloaded update {wrong}"))?;
    if download::hash_open_file(&mut file)? != expected.sha256 {
        return Err("The downloaded update is damaged. Try again.".into());
    }
    file.rewind().map_err(err)?;
    signed_by_myle(authenticode_signer(&path, &file)).map_err(|wrong| format!("The downloaded update {wrong}, so it was not installed."))?;
    // An older setup is signed by MYLE as well.
    let version = expected.version().ok_or("The note about the waiting update cannot be read.")?;
    if crate::elevated_pipe::exe_version(&path).is_none_or(|(major, minor, patch)| {
        (u64::from(major), u64::from(minor), u64::from(patch)) != (version.major, version.minor, version.patch)
    }) {
        return Err(format!("The downloaded update is not version {version}, so it was not installed."));
    }
    Ok(Checked { path, _file: file })
}
fn real_path(file: &File) -> Result<PathBuf, String> {
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{FILE_NAME_NORMALIZED, GetFinalPathNameByHandleW, VOLUME_NAME_DOS};
    let mut buffer = vec![0u16; 1024];
    loop {
        // SAFETY: the open file and the buffer outlive the call, which is told the buffer's length.
        let length = unsafe {
            GetFinalPathNameByHandleW(file.as_raw_handle(), buffer.as_mut_ptr(), buffer.len() as u32, FILE_NAME_NORMALIZED | VOLUME_NAME_DOS)
        } as usize;
        if length == 0 {
            return Err(err(std::io::Error::last_os_error()));
        }
        if length < buffer.len() {
            let path = std::ffi::OsString::from_wide(&buffer[..length]);
            // Programs read their own path: the plain spelling, where there is one.
            let plain = path.to_str().and_then(|text| {
                text.strip_prefix(r"\\?\").filter(|rest| rest.as_bytes().get(1) == Some(&b':') && rest.len() < 250).map(PathBuf::from)
            });
            return Ok(plain.unwrap_or_else(|| PathBuf::from(path)));
        }
        buffer.resize(length + 1, 0);
    }
}
/// The SHA-1 thumbprint (upper-case hex) of the certificate whose embedded
/// Authenticode signature covers `path` unaltered; `Err` with Windows' code
/// otherwise. Windows checks the signature and the file's hash first: an
/// altered file is `TRUST_E_BAD_DIGEST`, an unsigned one `TRUST_E_NOSIGNATURE`.
/// MYLE's certificate is its own (no public authority issued it), so a chain
/// that ends at a root Windows does not trust is accepted here, and the
/// signer is pinned instead (`RELEASE_SIGNERS`).
fn authenticode_signer(path: &Path, installer: &File) -> Result<String, String> {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Security::Cryptography::{CERT_SHA1_HASH_PROP_ID, CertGetCertificateContextProperty};
    use windows_sys::Win32::Security::WinTrust::{
        WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL,
        WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
        WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust,
    };
    const CERT_E_UNTRUSTEDROOT: i32 = 0x800B_0109_u32 as i32;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: wide.as_ptr(),
        hFile: installer.as_raw_handle(),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: the buffers and open installer outlive both calls. The first
    // call opens provider state, and the second closes it after reading.
    let status = unsafe { WinVerifyTrust(std::ptr::null_mut(), &mut action, (&raw mut data).cast()) };
    let signer = if status != 0 && status != CERT_E_UNTRUSTEDROOT {
        Err(format!("0x{:08X}", status as u32))
    } else {
        // SAFETY: provider data of the verification just made, still open.
        unsafe {
            let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
            let signer = if provider.is_null() { std::ptr::null_mut() } else { WTHelperGetProvSignerFromChain(provider, 0, 0, 0) };
            if signer.is_null() || (*signer).csCertChain == 0 || (*signer).pasCertChain.is_null() || (*(*signer).pasCertChain).pCert.is_null() {
                Err("no signer certificate".to_string())
            } else {
                let mut hash = [0u8; 20];
                let mut length = hash.len() as u32;
                let ok = CertGetCertificateContextProperty(
                    (*(*signer).pasCertChain).pCert,
                    CERT_SHA1_HASH_PROP_ID,
                    hash.as_mut_ptr().cast(),
                    &mut length,
                );
                if ok == 0 || length != 20 {
                    Err("no certificate thumbprint".to_string())
                } else {
                    Ok(hash.iter().map(|b| format!("{b:02X}")).collect())
                }
            }
        }
    };
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    // SAFETY: closes the state the first call opened.
    unsafe { WinVerifyTrust(std::ptr::null_mut(), &mut action, (&raw mut data).cast()) };
    signer
}
/// Whether the signer `authenticode_signer` found is one of MYLE's release certificates.
fn signed_by_myle(signer: Result<String, String>) -> Result<(), String> {
    let thumbprint = signer.map_err(|code| format!("is not properly signed ({code})"))?;
    if !RELEASE_SIGNERS.iter().any(|known| known.eq_ignore_ascii_case(&thumbprint)) {
        return Err("is not signed by MYLE".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn kept(root: &Path, version: &str, contents: &[u8]) -> Waiting {
        let waiting = Waiting {
            version: version.into(),
            size: contents.len() as u64,
            sha256: ABC.into(),
            folder: uuid::Uuid::new_v4().simple().to_string(),
            declined: false,
        };
        let path = waiting.path(root).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
        write_record(root, &waiting).unwrap();
        waiting
    }
    #[test]
    fn a_setup_waits_for_the_next_start_unless_it_is_not_newer_any_more() {
        let root = crate::test_dirs::temp_dir("update-waiting").join("update");
        assert_eq!(waiting_in(&root, &Version::new(1, 0, 0)), None);
        let waiting = kept(&root, "1.1.0", b"abc");
        assert_eq!(waiting_in(&root, &Version::new(1, 0, 0)), Some(waiting));
        assert_eq!(waiting_in(&root, &Version::new(1, 1, 0)), None, "installed meanwhile");
        assert!(!root.exists(), "and gone from the disk");
        kept(&root, "1.2.0", b"abc");
        std::fs::write(root.join(RECORD), b"{ half a note").unwrap();
        assert_eq!(waiting_in(&root, &Version::new(1, 0, 0)), None);
        assert!(!root.exists());
    }
    #[test]
    fn the_note_cannot_name_a_file_outside_its_folder() {
        let root = crate::test_dirs::temp_dir("update-note").join("update");
        let mut waiting = kept(&root, "1.1.0", b"abc");
        for folder in ["..", r"..\..\elsewhere", "C:", ""] {
            waiting.folder = folder.into();
            assert!(waiting.path(&root).is_err(), "{folder}");
        }
    }
    #[test]
    fn a_damaged_or_foreign_setup_is_refused() {
        let root = crate::test_dirs::temp_dir("update-check").join("update");
        for (contents, reason) in [(b"bad", "damaged"), (b"abc", "not properly signed")] {
            let waiting = kept(&root, "1.1.0", contents);
            let error = check(&waiting.path(&root).unwrap(), &waiting).err().unwrap();
            assert!(error.contains(reason), "{error}");
        }
    }
    /// An installed MYLE (on a developer's PC; not present on CI runners) is
    /// signed with a release certificate: taken as the version it is, and
    /// refused as any other or once altered.
    #[test]
    fn a_signed_setup_is_taken_only_as_the_version_it_is() {
        let Some(installed) = std::env::var_os("LOCALAPPDATA")
            .map(|local| PathBuf::from(local).join(r"ThomasThanos\MakeYourLifeEasier\uninstall.exe"))
            .filter(|path| path.is_file())
        else {
            return;
        };
        let (major, minor, patch) = crate::elevated_pipe::exe_version(&installed).unwrap();
        let root = crate::test_dirs::temp_dir("update-version").join("update");
        let mut waiting = kept(&root, &format!("{major}.{minor}.{patch}"), &std::fs::read(&installed).unwrap());
        let path = waiting.path(&root).unwrap();
        waiting.sha256 = download::hash_open_file(&mut File::open(&path).unwrap()).unwrap();
        let checked = check(&path, &waiting).unwrap();
        assert!(checked.path().is_file() && !checked.path().to_string_lossy().starts_with(r"\\?\"));
        drop(checked);
        waiting.version = format!("{major}.{minor}.{}", patch + 1);
        assert!(check(&path, &waiting).err().unwrap().contains("not version"));
    }
    #[test]
    fn a_program_that_came_with_another_version_is_not_taken() {
        let folder = crate::test_dirs::temp_dir("update-own");
        std::fs::copy(crate::apps::process::system32("whoami.exe"), folder.join("whoami.exe")).unwrap();
        assert!(read_own(&folder.join("whoami.exe")).unwrap_err().contains("another version"));
        assert!(read_own(&folder.join("none.exe")).unwrap_err().contains("could not be opened"));
        assert!(read_own(&folder).is_err(), "a folder is no program");
    }
    #[test]
    fn a_program_is_what_its_signature_covers_and_not_what_was_added_to_it() {
        let whoami = std::fs::read(crate::apps::process::system32("whoami.exe")).unwrap();
        assert!(is_called(&whoami, "whoami.exe") && !is_called(&whoami, "myle-sensors.exe"));
        assert!(!is_called(b"no program", "whoami.exe") && !is_called(&[], "") && covered(&[0xFF; 100]).is_none());
        // Another name behind it: that is the program itself as long as it is not called a signature. Then its signature is no good any more.
        let mut changed = whoami.clone();
        let length = |program: &[u8]| {
            let at = u32::from_le_bytes(program[0x3C..0x40].try_into().unwrap()) as usize + 24 + 112 + 36;
            (at, u32::from_le_bytes(program[at..at + 4].try_into().unwrap()))
        };
        let more: Vec<u8> = "OriginalFilename\0myle-sensors.exe\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
        changed.extend(&more);
        let (at, before) = length(&changed);
        assert_eq!(is_called(&changed, "myle-sensors.exe"), before < more.len() as u32);
        // As a part of the signature it changes nothing about who signed it, and so it does not count.
        changed[at..at + 4].copy_from_slice(&(before + more.len() as u32).to_le_bytes());
        assert!(!is_called(&changed, "myle-sensors.exe") && is_called(&changed, "whoami.exe"));
    }
    #[test]
    fn a_held_setup_cannot_be_changed_replaced_or_moved() {
        let root = crate::test_dirs::temp_dir("update-held").join("update");
        let waiting = kept(&root, "1.1.0", b"abc");
        let path = waiting.path(&root).unwrap();
        let mut file = File::options().read(true).share_mode(FILE_SHARE_READ).open(&path).unwrap();
        let mut contents = String::new();
        file.read_to_string(&mut contents).unwrap();
        assert_eq!(contents, "abc");
        assert_eq!(real_path(&file).unwrap().file_name(), path.file_name());
        assert!(File::open(&path).is_ok(), "it can be read, and run");
        assert!(File::options().write(true).open(&path).is_err());
        assert!(std::fs::rename(&path, path.with_extension("old")).is_err());
        assert!(std::fs::rename(path.parent().unwrap(), root.join("elsewhere")).is_err());
        assert!(std::fs::rename(&root, root.with_file_name("moved")).is_err(), "nor any folder above it");
        // What others do beside it goes on as always.
        std::fs::write(root.join("a.txt"), b"a").unwrap();
        std::fs::rename(root.join("a.txt"), root.join("b.txt")).unwrap();
    }
    #[tokio::test]
    async fn a_setup_that_is_not_in_order_leaves_nothing_behind() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = server.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut line, _)) = server.accept().await {
                let _ = line.read(&mut [0; 2048]).await;
                let _ = line.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 3\r\ncontent-type: application/octet-stream\r\nconnection: close\r\n\r\nabc").await;
            }
        });
        let root = crate::test_dirs::temp_dir("update-fetch").join("update");
        let found = Found { version: Version::new(9, 9, 9), url: format!("http://{address}/MYLE.exe"), size: 3, sha256: ABC.into() };
        let checking = std::cell::Cell::new(false);
        let on = |part| if matches!(part, Part::Checking) { checking.set(true) };
        let error = fetch_into(root.clone(), &found, on, || false).await.unwrap_err();
        assert!(checking.get() && error.contains("not properly signed"), "whole, and signed by nobody: {error}");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
        assert_eq!(fetch_into(root.clone(), &found, |_| {}, || true).await.unwrap_err(), download::CANCELLED);
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
        let nowhere = Found { url: "http://127.0.0.1:9/MYLE.exe".into(), ..found };
        assert!(fetch_into(root, &nowhere, |_| {}, || false).await.unwrap_err().contains("internet connection"));
    }
    /// Releases signed with ThomasT, the certificate the setup offers to trust
    /// (`installer/ThomasT.cer`, scripts/new-release-certificate.ps1), are
    /// taken as updates.
    #[test]
    fn the_certificate_the_setup_offers_signs_accepted_updates() {
        use windows_sys::Win32::Security::Cryptography::{
            CERT_SHA1_HASH_PROP_ID, CertCreateCertificateContext, CertFreeCertificateContext,
            CertGetCertificateContextProperty, X509_ASN_ENCODING,
        };
        let der = include_bytes!("../../installer/ThomasT.cer");
        let mut hash = [0u8; 20];
        let mut length = hash.len() as u32;
        // SAFETY: the context made from `der` is freed after the one read.
        let read = unsafe {
            let context = CertCreateCertificateContext(X509_ASN_ENCODING, der.as_ptr(), der.len() as u32);
            assert!(!context.is_null(), "ThomasT.cer is a certificate");
            let read = CertGetCertificateContextProperty(context, CERT_SHA1_HASH_PROP_ID, hash.as_mut_ptr().cast(), &mut length);
            CertFreeCertificateContext(context);
            read
        };
        assert!(read != 0 && length == 20);
        let thumbprint: String = hash.iter().map(|b| format!("{b:02X}")).collect();
        assert!(
            RELEASE_SIGNERS.contains(&thumbprint.as_str()),
            "add {thumbprint} to RELEASE_SIGNERS, in a release signed with the old certificate"
        );
        assert!(signed_by_myle(Ok(thumbprint)).is_ok());
    }
    #[test]
    fn an_update_must_be_signed_by_a_release_certificate() {
        let mine = RELEASE_SIGNERS[0];
        assert!(signed_by_myle(Ok(mine.to_string())).is_ok());
        assert!(signed_by_myle(Ok(mine.to_lowercase())).is_ok());
        assert!(signed_by_myle(Ok("0123456789ABCDEF0123456789ABCDEF01234567".into())).is_err());
        assert!(signed_by_myle(Err("0x80096010".into())).is_err());
    }
    #[test]
    fn an_unsigned_or_altered_file_has_no_signer() {
        let signer_for = |path: &Path| authenticode_signer(path, &File::open(path).unwrap());
        let scratch = std::env::temp_dir().join(format!("myle-authenticode-{}", std::process::id()));
        std::fs::create_dir_all(&scratch).unwrap();
        // This test program itself: unsigned.
        let unsigned = scratch.join("unsigned.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &unsigned).unwrap();
        assert!(signer_for(&unsigned).is_err());
        // An installed MYLE (on a developer's PC): signed with one of the
        // release certificates (whichever its version was), and an altered
        // copy of it refused. Not present on CI runners.
        let installed = std::env::var_os("LOCALAPPDATA")
            .map(|local| std::path::PathBuf::from(local).join(r"ThomasThanos\MakeYourLifeEasier\uninstall.exe"))
            .filter(|path| path.is_file());
        if let Some(installed) = installed {
            let signer = signer_for(&installed).expect("an installed MYLE is signed");
            assert!(RELEASE_SIGNERS.contains(&signer.as_str()), "{signer} is not a release certificate");
            let mut bytes = std::fs::read(&installed).unwrap();
            bytes[600] ^= 0xFF;
            let altered = scratch.join("altered.exe");
            std::fs::write(&altered, bytes).unwrap();
            assert!(signer_for(&altered).is_err());
        }
        let _ = std::fs::remove_dir_all(scratch);
    }
}
