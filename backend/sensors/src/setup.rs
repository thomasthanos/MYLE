//! Puts MYLE Sensors in its place, and takes it away again. Both take an
//! administrator, once. It stands where only administrators can change it,
//! because Windows runs it with more rights than the user has.
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_SERVICE_DOES_NOT_EXIST, GetLastError, LocalFree};
use windows_sys::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows_sys::Win32::Security::{
    CreateWellKnownSid, DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, SetFileSecurityW, SetTokenInformation, TOKEN_ADJUST_DEFAULT, TOKEN_OWNER, TokenOwner,
    WinBuiltinAdministratorsSid,
};
use windows_sys::Win32::Storage::FileSystem::{CreateDirectoryW, WRITE_DAC};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Services::{
    ChangeServiceConfig2W, ChangeServiceConfigW, ControlService, CreateServiceW, DeleteService, SC_HANDLE, SC_MANAGER_CONNECT, SC_MANAGER_CREATE_SERVICE, SERVICE_CHANGE_CONFIG, SERVICE_CONFIG_DESCRIPTION,
    SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO, SERVICE_CONTROL_STOP, SERVICE_DEMAND_START, SERVICE_DESCRIPTIONW, SERVICE_ERROR_NORMAL, SERVICE_QUERY_STATUS, SERVICE_REQUIRED_PRIVILEGES_INFOW, SERVICE_STATUS, SERVICE_STOP,
    SERVICE_STOPPED, SERVICE_WIN32_OWN_PROCESS, SetServiceObjectSecurity,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath};
use crate::approved::Entry;
use crate::device::Open;
use crate::protected::line::{is_account, wide};
use crate::service::NAME;

pub const PROGRAM: &str = "myle-sensors.exe";
/// In Program Files itself: whoever could change a folder in between could put another in the place of this one.
const FOLDER: &str = "MYLE Sensors";
const DESCRIPTION: &str = "Reads temperatures and the speeds of fans for MYLE's Touch Dashboard. Runs only while the dashboard shows them, and changes nothing.";
/// `DELETE`, of an entry in the list of services.
const DELETE: u32 = 0x0001_0000;
const STOPS_WITHIN: Duration = Duration::from_secs(12);
/// It belongs to the administrators. They and Windows change it, everybody may run it, and nothing is taken over from the folder above.
const FOLDER_RULE: &str = "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)";

/// What went wrong. It goes from the administrator's half to the other one as a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// It was not said for whom.
    Account = 21,
    /// The program that came with MYLE is not there, or is not what it was. For whoever hands it over.
    Program = 22,
    Folder = 23,
    Files = 24,
    Entry = 25,
    Rights = 26,
    /// It runs on, although it was told to stop.
    Runs = 27,
}
impl Failure {
    const ALL: [Self; 7] = [Self::Account, Self::Program, Self::Folder, Self::Files, Self::Entry, Self::Rights, Self::Runs];
    pub fn code(self) -> i32 {
        self as i32
    }
    pub fn from_code(code: i32) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.code() == code)
    }
    pub fn text(self) -> &'static str {
        match self {
            Self::Account => "Your Windows account could not be read.",
            Self::Program => "Its program, which comes with MYLE, is missing or was changed, so it was not installed. Install MYLE again.",
            Self::Folder => "Its folder in Program Files could not be made.",
            Self::Files => "Its files in Program Files could not be written or taken away. Something else may be using them: try again in a moment.",
            Self::Entry => "Windows did not take it into its list of services. If it was just removed, restart the PC and try again.",
            Self::Rights => "Windows did not take over who may start it, so it was not installed.",
            Self::Runs => "It did not stop. Try again in a moment.",
        }
    }
}

/// `program`: all of it. Whoever hands it over has made sure that it is MYLE Sensors, and that MYLE has signed it.
/// `account`: who may start it and listen to it.
pub fn install(program: &[u8], account: &str) -> Result<(), Failure> {
    if !is_account(account) {
        return Err(Failure::Account);
    }
    let folder = folder().ok_or(Failure::Folder)?;
    own_as_administrators().ok_or(Failure::Folder)?;
    stop()?;
    make(&folder, FOLDER_RULE).ok_or(Failure::Folder)?;
    put(&folder, program).ok_or(Failure::Files)?;
    let entered = enter(&folder.join(PROGRAM), account);
    if entered.is_err() {
        // Half of it is worse than none.
        let _ = remove();
    }
    entered
}
/// All of it: the entry, the program, and the folder.
pub fn remove() -> Result<(), Failure> {
    stop()?;
    match Entry::open(NAME, DELETE) {
        // SAFETY: the entry is open.
        Ok(entry) if unsafe { DeleteService(entry.0) } != 0 => {}
        Err(ERROR_SERVICE_DOES_NOT_EXIST) => {}
        _ => return Err(Failure::Entry),
    }
    take_away(&folder().ok_or(Failure::Folder)?).ok_or(Failure::Files)
}

/// In the Program Files that Windows names, and not in what the environment says: that is the user's.
fn folder() -> Option<PathBuf> {
    let mut path = null_mut();
    // SAFETY: Windows allocates the path, which ends with a zero, and it is freed whatever came of it.
    unsafe {
        let found = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, 0, null_mut(), &mut path);
        let folder = (found == 0 && !path.is_null()).then(|| {
            let length = (0..).take_while(|&at| *path.add(at) != 0).count();
            PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(path, length)))
        });
        CoTaskMemFree(path.cast());
        folder.filter(|folder| folder.is_absolute()).map(|folder| folder.join(FOLDER))
    }
}
/// What this makes from now on belongs to the administrators, and not to whoever said yes: an owner can always change who may
/// write to it. Only an administrator can do that, so nobody else gets any further than here.
fn own_as_administrators() -> Option<()> {
    let (mut administrators, mut token) = ([0_u64; 9], null_mut());
    let mut length = size_of_val(&administrators) as u32;
    // SAFETY: the room is as large as the longest account there is and outlives the calls, and the token is closed by `Open`.
    unsafe {
        let named = CreateWellKnownSid(WinBuiltinAdministratorsSid, null_mut(), administrators.as_mut_ptr().cast(), &mut length) != 0;
        if !named || OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_DEFAULT, &mut token) == 0 {
            return None;
        }
        let token = Open(token);
        let owner = TOKEN_OWNER { Owner: administrators.as_mut_ptr().cast() };
        (SetTokenInformation(token.0, TokenOwner, (&raw const owner).cast(), size_of::<TOKEN_OWNER>() as u32) != 0).then_some(())
    }
}
/// A rule in Windows' own form.
struct Rule(PSECURITY_DESCRIPTOR);
impl Drop for Rule {
    fn drop(&mut self) {
        // SAFETY: made by `Rule::new`, and freed once.
        unsafe { LocalFree(self.0) };
    }
}
impl Rule {
    fn new(text: &str) -> Option<Self> {
        let mut rule = null_mut();
        // SAFETY: the text ends with a zero, and the answer is a local.
        let made = unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(wide(text).as_ptr(), SDDL_REVISION_1, &mut rule, null_mut()) };
        (made != 0).then_some(Self(rule))
    }
}
fn path_of(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}
/// It has this rule from its first moment, or from now on.
fn make(folder: &Path, rule: &str) -> Option<()> {
    let what = DACL_SECURITY_INFORMATION | if rule.starts_with("O:") { OWNER_SECURITY_INFORMATION } else { 0 };
    let (path, rule) = (path_of(folder), Rule::new(rule)?);
    let attributes = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: rule.0, bInheritHandle: 0 };
    // SAFETY: the path ends with a zero, and the rule outlives both calls.
    unsafe {
        let there = CreateDirectoryW(path.as_ptr(), &attributes) != 0 || GetLastError() == ERROR_ALREADY_EXISTS;
        (there && SetFileSecurityW(path.as_ptr(), what, rule.0) != 0).then_some(())
    }
}
/// Whole, or as it was before.
fn put(folder: &Path, program: &[u8]) -> Option<()> {
    let new = folder.join("myle-sensors.new");
    std::fs::write(&new, program).ok()?;
    let done = patiently(|| std::fs::rename(&new, folder.join(PROGRAM)));
    if done.is_none() {
        let _ = std::fs::remove_file(&new);
    }
    done
}
fn take_away(folder: &Path) -> Option<()> {
    if !folder.exists() {
        return Some(());
    }
    patiently(|| std::fs::remove_dir_all(folder))
}
/// A program that has just ended is held for another moment: by Windows, or by whatever looks for viruses.
fn patiently(work: impl Fn() -> std::io::Result<()>) -> Option<()> {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        match work() {
            Ok(()) => return Some(()),
            Err(_) if Instant::now() < until => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => return None,
        }
    }
}

fn stop() -> Result<(), Failure> {
    let Some(entry) = Entry::ours(SERVICE_STOP | SERVICE_QUERY_STATUS) else { return Ok(()) };
    let mut status = SERVICE_STATUS::default();
    // SAFETY: the entry is open, and the answer is a local. One that does not run says no, and that is just as well.
    unsafe { ControlService(entry.0, SERVICE_CONTROL_STOP, &mut status) };
    let until = Instant::now() + STOPS_WITHIN;
    while entry.status().is_some_and(|status| status.dwCurrentState != SERVICE_STOPPED) {
        if Instant::now() > until {
            return Err(Failure::Runs);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}
/// Who may do what with the entry: Windows and administrators as with every service, and the account may start it, stop it and ask how it is.
fn entry_rule(account: &str) -> String {
    format!("D:(A;;CCLCSWRPWPDTLOCRRC;;;SY)(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)(A;;LCRPWPRC;;;{account})")
}
/// What it is started with. The quotes are part of it: there are spaces in the path.
fn command(program: &Path, account: &str) -> String {
    format!("\"{}\" {account}", program.display())
}
/// Into Windows' list of services: started only when asked, and with no more rights than it takes.
fn enter(program: &Path, account: &str) -> Result<(), Failure> {
    let rights = SERVICE_CHANGE_CONFIG | SERVICE_QUERY_STATUS | WRITE_DAC;
    let (name, shown, command) = (wide(NAME), wide(FOLDER), wide(&command(program, account)));
    // Windows' own account, which has no password.
    let (system, none) = (wide("LocalSystem"), wide(""));
    let entry = match Entry::open(NAME, rights) {
        // It was approved before: for another account, or another version of it.
        Ok(entry) => {
            // SAFETY: the entry is open, and every text ends with a zero and outlives the call.
            let changed = unsafe {
                ChangeServiceConfigW(entry.0, SERVICE_WIN32_OWN_PROCESS, SERVICE_DEMAND_START, SERVICE_ERROR_NORMAL, command.as_ptr(), null(), null_mut(), null(), system.as_ptr(), none.as_ptr(), shown.as_ptr())
            };
            if changed == 0 {
                return Err(Failure::Entry);
            }
            entry
        }
        Err(ERROR_SERVICE_DOES_NOT_EXIST) => {
            let list = Entry::list(SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE).map_err(|_| Failure::Entry)?;
            // SAFETY: the list is open, and every text ends with a zero and outlives the call.
            let new = unsafe {
                CreateServiceW(list.0, name.as_ptr(), shown.as_ptr(), rights, SERVICE_WIN32_OWN_PROCESS, SERVICE_DEMAND_START, SERVICE_ERROR_NORMAL, command.as_ptr(), null(), null_mut(), null(), system.as_ptr(), none.as_ptr())
            };
            if new.is_null() {
                return Err(Failure::Entry);
            }
            Entry(new)
        }
        Err(_) => return Err(Failure::Entry),
    };
    restrain(entry.0, account).ok_or(Failure::Rights)
}
fn restrain(entry: SC_HANDLE, account: &str) -> Option<()> {
    let rule = Rule::new(&entry_rule(account))?;
    let mut description = wide(DESCRIPTION);
    // Of all the privileges Windows' own account has it keeps the one that every program has. The list ends with one more zero.
    let mut privileges = wide("SeChangeNotifyPrivilege");
    privileges.push(0);
    let said = SERVICE_DESCRIPTIONW { lpDescription: description.as_mut_ptr() };
    let kept = SERVICE_REQUIRED_PRIVILEGES_INFOW { pmszRequiredPrivileges: privileges.as_mut_ptr() };
    // SAFETY: the entry is open, and what is handed over outlives the calls.
    unsafe {
        ChangeServiceConfig2W(entry, SERVICE_CONFIG_DESCRIPTION, (&raw const said).cast());
        let restrained = ChangeServiceConfig2W(entry, SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO, (&raw const kept).cast()) != 0;
        (restrained && SetServiceObjectSecurity(entry, DACL_SECURITY_INFORMATION, rule.0) != 0).then_some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOMEBODY: &str = "S-1-5-21-1-2-3-1001";

    fn temporary(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("myle-sensors-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn the_program_is_put_there_whole_and_leaves_nothing_behind() {
        let folder = temporary("setup");
        put(&folder, b"one").unwrap();
        put(&folder, b"another").unwrap();
        let names: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|file| file.unwrap().file_name()).collect();
        assert_eq!((names, std::fs::read(folder.join(PROGRAM)).unwrap()), (vec![PROGRAM.into()], b"another".to_vec()));
        take_away(&folder).unwrap();
        assert!(!folder.exists() && take_away(&folder).is_some(), "and there is nothing to take away twice");
    }
    /// The rule of a folder, as Windows has it now.
    fn rule_of(folder: &Path) -> String {
        use windows_sys::Win32::Security::Authorization::ConvertSecurityDescriptorToStringSecurityDescriptorW;
        use windows_sys::Win32::Security::GetFileSecurityW;
        let (path, mut room, mut length, mut text) = (path_of(folder), vec![0_u64; 512], 0, null_mut());
        // SAFETY: the room is as large as it is said to be, and Windows' text ends with a zero and is freed once it was read.
        unsafe {
            assert_ne!(GetFileSecurityW(path.as_ptr(), DACL_SECURITY_INFORMATION, room.as_mut_ptr().cast(), (room.len() * 8) as u32, &mut length), 0);
            assert_ne!(ConvertSecurityDescriptorToStringSecurityDescriptorW(room.as_mut_ptr().cast(), SDDL_REVISION_1, DACL_SECURITY_INFORMATION, &mut text, null_mut()), 0);
            let length = (0..).take_while(|&at| *text.add(at) != 0).count();
            let rule = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
            LocalFree(text.cast());
            rule
        }
    }
    #[test]
    fn only_administrators_can_change_the_folder() {
        let above = temporary("rule");
        let folder = above.join("ours");
        let mine = FOLDER_RULE.strip_prefix("O:BA").unwrap();
        for _ in ["new", "there already"] {
            make(&folder, mine).unwrap();
            assert!(rule_of(&folder).starts_with("D:P"), "nothing is taken over from the folder above: {}", rule_of(&folder));
            assert_eq!(rule_of(&folder).split_once('(').unwrap().1, mine.split_once('(').unwrap().1);
        }
        // An ordinary user cannot make anything the administrators' own, so this is where they stop.
        assert_eq!(own_as_administrators().is_some(), make(&folder, FOLDER_RULE).is_some());
        // Whoever owns it can set it right again; an ordinary user can do nothing else with it.
        if std::fs::write(folder.join("mine"), "mine").is_err() {
            assert!(std::fs::read_dir(&folder).is_ok(), "it can still be read");
        }
        make(&folder, "D:(A;OICI;FA;;;WD)").unwrap();
        std::fs::remove_dir_all(&above).unwrap();
    }
    #[test]
    fn windows_understands_every_rule() {
        for rule in [FOLDER_RULE, &entry_rule(SOMEBODY)] {
            assert!(Rule::new(rule).is_some(), "{rule}");
        }
        assert!(Rule::new("D:(A;;NONSENSE;;;BA)").is_none());
        // Nobody but administrators and Windows can change the program, or whom it speaks to.
        assert!(!FOLDER_RULE.contains("BU)(") && FOLDER_RULE.ends_with("(A;OICI;0x1200a9;;;BU)"));
        let own = entry_rule(SOMEBODY).rsplit_once("(A;;").unwrap().1.to_owned();
        assert_eq!(own, format!("LCRPWPRC;;;{SOMEBODY})"), "to start it, to stop it and to ask, and neither DC, WD, WO nor SD");
    }
    #[test]
    fn a_space_in_the_path_starts_no_other_program() {
        let program = folder().unwrap().join(PROGRAM);
        assert!(program.is_absolute() && program.to_string_lossy().contains(' '));
        let command = command(&program, SOMEBODY);
        assert!(command.starts_with('"') && command.ends_with(&format!("{PROGRAM}\" {SOMEBODY}")), "{command}");
    }
    #[test]
    fn it_is_for_a_person_and_nobody_else() {
        for wrong in ["", "S-1-1-0", "S-1-5-32-544", "S-1-5-21-1-2-3-1001 extra", "S-1-5-21-1-2-3-1001)(A;;GA;;;WD"] {
            assert_eq!(install(b"", wrong), Err(Failure::Account), "{wrong}");
        }
    }
    #[test]
    fn a_failure_is_the_same_on_both_sides() {
        for one in Failure::ALL {
            assert_eq!(Failure::from_code(one.code()), Some(one));
            assert!(one.text().ends_with('.'));
        }
        assert!([0, 1, 2, 1223].into_iter().all(|code| Failure::from_code(code).is_none()), "none of them is one of Windows' own");
    }
}
