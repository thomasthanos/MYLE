//! The SSH agent: `ssh`, `git` and the like ask it for the vault's keys, and
//! it signs for them without giving a key away. Off until the user turns it on.
//!
//! It speaks OpenSSH's agent protocol (draft-ietf-sshm-ssh-agent) on the pipe
//! Windows' own OpenSSH looks at, open to this user only. It lists the public
//! halves while the vault is open, and answers nothing else but signing:
//! each signature is asked of the user, with the program that wants it and
//! what for, and confirmed with Windows Hello (or the master password).
//!
//! Two things of Windows' own can be in the way, and the page says so: its
//! `ssh-agent` service holds the same pipe, and Git brings an `ssh` of its own
//! that does not look there, until Git is told to use Windows'.
use std::sync::Mutex;
use std::time::{Duration, Instant};
use myle_vault::activity::What;
use myle_vault::ssh::{self, Offered, Rsa, Signature};
use serde::Serialize;
use sha2::Digest;
use tauri::{AppHandle, State};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use super::hello::Consent;
use super::vault::{Prefs, Status};
use super::{PasswordsState, ask_master, browser, hello};
/// Where OpenSSH for Windows looks.
const PIPE: &str = r"\\.\pipe\openssh-ssh-agent";
/// The protocol's messages: what is asked, and what is answered.
const REQUEST_IDENTITIES: u8 = 11;
const IDENTITIES_ANSWER: u8 = 12;
const SIGN_REQUEST: u8 = 13;
const SIGN_RESPONSE: u8 = 14;
const FAILURE: u8 = 5;
/// The longest message OpenSSH's own agent takes.
const LONGEST: usize = 256 * 1024;
/// How long a program waits for the vault to be unlocked, and how long MYLE
/// then does not ask by itself again: an editor that looks for changes every
/// few minutes must not keep raising it.
const UNLOCK_WAIT: Duration = Duration::from_secs(60);
const ASK_AGAIN: Duration = Duration::from_secs(10 * 60);
/// A service that runs (`SERVICE_RUNNING`).
const RUNS: u32 = 4;
/// While another program holds the pipe.
const RETRY: Duration = Duration::from_secs(5);
#[derive(Default)]
struct Running {
    task: Option<tauri::async_runtime::JoinHandle<()>>,
    listening: bool,
    taken: bool,
}
static RUNNING: Mutex<Running> = Mutex::new(Running { task: None, listening: false, taken: false });
static UNANSWERED: Mutex<Option<Instant>> = Mutex::new(None);
fn running() -> std::sync::MutexGuard<'static, Running> {
    RUNNING.lock().unwrap_or_else(|p| p.into_inner())
}
fn pipe() -> String {
    // A debug copy never takes the place of the user's own agent.
    crate::one_copy::trial().map_or(PIPE.into(), |name| format!("{PIPE}-{name}"))
}
/// Starts it when the user has it on.
pub(super) fn start_if_on(app: &AppHandle, state: &PasswordsState) {
    if state.with_quiet(|vault| Ok(vault.prefs().ssh_agent)).unwrap_or(false) {
        start(app, state);
    }
}
fn start(app: &AppHandle, state: &PasswordsState) {
    let mut running = running();
    if running.task.is_none() {
        running.task = Some(tauri::async_runtime::spawn(serve(app.clone(), state.clone())));
    }
}
fn stop() {
    let mut running = running();
    if let Some(task) = running.task.take() {
        task.abort();
    }
    (running.listening, running.taken) = (false, false);
}
async fn serve(app: AppHandle, state: PasswordsState) {
    let name = pipe();
    let mut first = true;
    loop {
        let mut options = ServerOptions::new();
        options.first_pipe_instance(first).reject_remote_clients(true);
        let server = match crate::elevated_pipe::create_private(&options, &name) {
            Ok(server) => server,
            Err(error) => {
                {
                    let mut running = running();
                    running.listening = false;
                    running.taken = error.kind() == std::io::ErrorKind::PermissionDenied;
                }
                tokio::time::sleep(RETRY).await;
                continue;
            }
        };
        first = false;
        (running().listening, running().taken) = (true, false);
        if server.connect().await.is_ok() {
            tauri::async_runtime::spawn(talk(app.clone(), state.clone(), server));
        }
    }
}
/// One program's questions, until it hangs up.
async fn talk(app: AppHandle, state: PasswordsState, mut client: NamedPipeServer) {
    let who = asker(&client);
    while let Some(message) = read_message(&mut client).await {
        let answer = {
            let work = answer(&app, &state, &who, &message);
            tokio::pin!(work);
            // Whoever asked may be gone before the user has answered: the question goes with them.
            let mut more = [0u8; 1];
            tokio::select! {
                answer = &mut work => answer,
                _ = client.read(&mut more) => return,
            }
        };
        let mut framed = (answer.len() as u32).to_be_bytes().to_vec();
        framed.extend_from_slice(&answer);
        if client.write_all(&framed).await.is_err() || client.flush().await.is_err() {
            return;
        }
    }
}
async fn read_message(client: &mut (impl tokio::io::AsyncRead + Unpin)) -> Option<Vec<u8>> {
    let mut length = [0u8; 4];
    client.read_exact(&mut length).await.ok()?;
    let length = u32::from_be_bytes(length) as usize;
    if length == 0 || length > LONGEST {
        return None;
    }
    let mut message = vec![0u8; length];
    client.read_exact(&mut message).await.ok()?;
    Some(message)
}
async fn answer(app: &AppHandle, state: &PasswordsState, who: &str, message: &[u8]) -> Vec<u8> {
    match (message[0], &message[1..]) {
        (REQUEST_IDENTITIES, _) if open(app, state).await => match state.with_quiet(|vault| vault.ssh_keys()) {
            Ok(keys) => identities(&keys),
            Err(_) => vec![FAILURE],
        },
        // No keys, rather than an error: the program goes on to its other ways in.
        (REQUEST_IDENTITIES, _) => identities(&[]),
        (SIGN_REQUEST, rest) => match read_sign_request(rest) {
            Some((blob, data, flags)) if open(app, state).await => sign(app, state, who, blob, data, flags).await.unwrap_or_else(|| vec![FAILURE]),
            _ => vec![FAILURE],
        },
        // Adding, removing or locking keys, and the extensions: not from here.
        _ => vec![FAILURE],
    }
}
/// Whether the vault is open, after asking for it when it is not.
async fn open(app: &AppHandle, state: &PasswordsState) -> bool {
    let status = || state.with_quiet(|vault| Ok(vault.status())).unwrap_or(Status::New);
    match status() {
        Status::Unlocked => return true,
        Status::New => return false,
        Status::Locked => {}
    }
    let unanswered = || UNANSWERED.lock().unwrap_or_else(|p| p.into_inner());
    if unanswered().is_some_and(|at| at.elapsed() < ASK_AGAIN) {
        return false;
    }
    *unanswered() = Some(Instant::now());
    browser::ask_to_unlock(app);
    let until = Instant::now() + UNLOCK_WAIT;
    while Instant::now() < until {
        tokio::time::sleep(Duration::from_millis(400)).await;
        if status() == Status::Unlocked {
            *unanswered() = None;
            return true;
        }
    }
    false
}
async fn sign(app: &AppHandle, state: &PasswordsState, who: &str, blob: &[u8], data: &[u8], flags: u32) -> Option<Vec<u8>> {
    let key = state.with_quiet(|vault| vault.ssh_keys()).ok()?.into_iter().find(|key| key.blob == blob)?;
    let question = format!("{who} wants to {} with your SSH key “{}”", purpose(data), key.title);
    let agreed = match hello::verify(question.clone()).await {
        Consent::Verified => true,
        Consent::Refused => false,
        // No Windows Hello on this PC: the master password.
        Consent::Unavailable => ask_master(app, &question, super::Confirming::Signature).await,
    };
    if !agreed {
        return None;
    }
    let private = state.with(|vault| vault.ssh_private(&key.id)).ok()?;
    let signature = match ssh::sign(&private, data, flags).ok()? {
        Signature::Done(signature) => signature,
        Signature::Rsa(rsa) => rsa_signature(&rsa, data).ok()?,
    };
    let _ = state.with_quiet(|vault| {
        vault.note(What::SignedIn, &key.id, "sshKey.private", who);
        Ok(())
    });
    let mut answer = vec![SIGN_RESPONSE];
    put(&mut answer, &signature);
    Some(answer)
}
// --------------------------------------------------------------------------- What goes over the pipe
fn put(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    out.extend_from_slice(bytes);
}
/// The next string of a message, and what comes after it.
fn take(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let (length, rest) = bytes.split_at_checked(4)?;
    rest.split_at_checked(u32::from_be_bytes(length.try_into().ok()?) as usize)
}
fn identities(keys: &[Offered]) -> Vec<u8> {
    let mut answer = vec![IDENTITIES_ANSWER];
    answer.extend_from_slice(&(keys.len() as u32).to_be_bytes());
    for key in keys {
        put(&mut answer, &key.blob);
        put(&mut answer, key.comment.as_bytes());
    }
    answer
}
fn read_sign_request(rest: &[u8]) -> Option<(&[u8], &[u8], u32)> {
    let (blob, rest) = take(rest)?;
    let (data, rest) = take(rest)?;
    Some((blob, data, u32::from_be_bytes(rest.get(..4)?.try_into().ok()?)))
}
/// What a signature is for, as its data says: signing in somewhere, or a
/// commit or a file (`ssh-keygen -Y sign`, which Git uses).
fn purpose(data: &[u8]) -> String {
    // Whoever asks chose these words: nothing in them may turn the question around or end it early.
    let said = |bytes: &[u8]| String::from_utf8_lossy(bytes).chars().filter(|c| c.is_alphanumeric() || (c.is_ascii() && !c.is_control() && *c != '"')).take(60).collect::<String>();
    if let Some(rest) = data.strip_prefix(b"SSHSIG") {
        return match take(rest) {
            Some((b"git", _)) => "sign a Git commit".into(),
            Some((namespace, _)) if !namespace.is_empty() => format!("sign a file (“{}”)", said(namespace)),
            _ => "sign a file".into(),
        };
    }
    // RFC 4252: the session's id, then a user authentication request.
    let user = take(data).and_then(|(_, rest)| rest.strip_prefix(&[50])).and_then(take);
    match user {
        Some((user, _)) if !user.is_empty() => format!("sign in as “{}”", said(user)),
        _ => "sign something".into(),
    }
}
/// `algorithm | signature`, made by Windows from an RSA key's numbers: its
/// own code takes the same time whatever the key, which other libraries for
/// RSA do not promise yet.
fn rsa_signature(rsa: &Rsa, data: &[u8]) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Security::Cryptography::{
        BCRYPT_KEY_HANDLE, BCRYPT_PAD_PKCS1, BCRYPT_PKCS1_PADDING_INFO, BCRYPT_RSA_ALG_HANDLE, BCRYPT_RSAKEY_BLOB, BCRYPT_RSAPRIVATE_BLOB, BCRYPT_RSAPRIVATE_MAGIC, BCRYPT_SHA256_ALGORITHM,
        BCRYPT_SHA512_ALGORITHM, BCryptDestroyKey, BCryptImportKeyPair, BCryptSignHash,
    };
    let (hash, name) = match rsa.algorithm {
        "rsa-sha2-512" => (sha2::Sha512::digest(data).to_vec(), BCRYPT_SHA512_ALGORITHM),
        _ => (sha2::Sha256::digest(data).to_vec(), BCRYPT_SHA256_ALGORITHM),
    };
    let [p, q] = &rsa.primes;
    let header = [BCRYPT_RSAPRIVATE_MAGIC, rsa.modulus.len() as u32 * 8, rsa.exponent.len() as u32, rsa.modulus.len() as u32, p.len() as u32, q.len() as u32];
    let mut blob = zeroize::Zeroizing::new(Vec::with_capacity(size_of::<BCRYPT_RSAKEY_BLOB>() + rsa.modulus.len() * 3));
    header.iter().for_each(|part| blob.extend_from_slice(&part.to_le_bytes()));
    [&rsa.exponent, &rsa.modulus, &**p, &**q].iter().for_each(|part| blob.extend_from_slice(part));
    let mut signature = vec![0u8; rsa.modulus.len()];
    let mut key: BCRYPT_KEY_HANDLE = std::ptr::null_mut();
    let mut written = 0u32;
    let padding = BCRYPT_PKCS1_PADDING_INFO { pszAlgId: name };
    // SAFETY: every buffer outlives its call and is given with its own length; the key is destroyed below.
    let status = unsafe {
        let mut status = BCryptImportKeyPair(BCRYPT_RSA_ALG_HANDLE, std::ptr::null_mut(), BCRYPT_RSAPRIVATE_BLOB, &mut key, blob.as_ptr(), blob.len() as u32, 0);
        if status == 0 {
            status = BCryptSignHash(key, (&raw const padding).cast(), hash.as_ptr(), hash.len() as u32, signature.as_mut_ptr(), signature.len() as u32, &mut written, BCRYPT_PAD_PKCS1);
            BCryptDestroyKey(key);
        }
        status
    };
    if status != 0 || written as usize != signature.len() {
        return Err(format!("Windows could not sign with this key ({status:#x})."));
    }
    let mut out = Vec::new();
    put(&mut out, rsa.algorithm.as_bytes());
    put(&mut out, &signature);
    Ok(out)
}
// --------------------------------------------------------------------------- Who asks
/// Programs that only carry a question on for the one that started them.
const CARRIERS: [&str; 9] = ["ssh", "ssh-add", "ssh-keygen", "scp", "sftp", "git", "sh", "bash", "cmd"];
fn asker(client: &NamedPipeServer) -> String {
    use std::os::windows::io::AsRawHandle;
    let mut pid = 0u32;
    // SAFETY: a plain query that fills a local.
    unsafe { windows_sys::Win32::System::Pipes::GetNamedPipeClientProcessId(client.as_raw_handle().cast(), &mut pid) };
    let all: std::collections::HashMap<u32, (u32, String)> = crate::processes::all().unwrap_or_default().into_iter().map(|p| (p.id, (p.parent, p.name))).collect();
    let mut chain = Vec::new();
    while let Some((parent, name)) = all.get(&pid).filter(|_| chain.len() < 8) {
        chain.push(name.clone());
        pid = *parent;
    }
    name_of(&chain)
}
/// "Code", "git (from Code)": the program itself, and who is behind it.
fn name_of(chain: &[String]) -> String {
    let short = |name: &String| name.strip_suffix(".exe").or(name.strip_suffix(".EXE")).unwrap_or(name).to_string();
    let carries = |name: &String| CARRIERS.contains(&short(name).to_lowercase().as_str());
    let Some(first) = chain.first() else { return "A program".into() };
    // Of "ssh, git, Code" the one that says most is git.
    let own = chain.iter().take_while(|name| carries(name)).find(|name| short(name).eq_ignore_ascii_case("git")).unwrap_or(first);
    match chain.iter().find(|name| !carries(name)) {
        Some(behind) if carries(own) => format!("{} (from {})", short(own), short(behind)),
        _ => short(own),
    }
}
// --------------------------------------------------------------------------- The page's side
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStatus {
    on: bool,
    listening: bool,
    /// Another program holds the pipe: Windows' own agent, mostly.
    taken: bool,
    windows_agent: bool,
    /// Windows' own OpenSSH is on this PC.
    windows_ssh: bool,
    /// `None`: Git is not installed.
    git: Option<GitSsh>,
}
#[derive(Serialize)]
pub struct GitSsh {
    /// It asks this agent, through Windows' ssh.
    ready: bool,
    /// What the user told it to use, if that is something else.
    other: Option<String>,
}
fn windows_ssh() -> Option<std::path::PathBuf> {
    let root = std::env::var_os("SystemRoot")?;
    Some(std::path::Path::new(&root).join(r"System32\OpenSSH\ssh.exe")).filter(|path| path.is_file())
}
/// The same as Git writes a path in its settings.
fn git_wants() -> Option<String> {
    Some(windows_ssh()?.to_string_lossy().replace('\\', "/"))
}
/// `None`: Git could not be started. `Some(None)`: it says no, or nothing.
async fn git(args: &[&str]) -> Option<Option<String>> {
    let output = crate::apps::process::hidden("git").args(args).kill_on_drop(true).output();
    let output = tokio::time::timeout(Duration::from_secs(10), output).await.ok()?.ok()?;
    let said = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Some(output.status.success().then_some(said).filter(|said| !said.is_empty()))
}
/// Whether what Git was told to use is Windows' ssh, however it was written.
fn same_command(said: &str, wanted: &str) -> bool {
    let plain = |text: &str| text.trim().trim_matches(['"', '\'']).replace('\\', "/").replace("//", "/").to_lowercase();
    plain(said) == plain(wanted)
}
async fn git_ssh() -> Option<GitSsh> {
    git(&["--version"]).await?;
    let said = git(&["config", "--global", "--get", "core.sshCommand"]).await?;
    let ready = said.as_deref().zip(git_wants()).is_some_and(|(said, wanted)| same_command(said, &wanted));
    Some(GitSsh { ready, other: said.filter(|_| !ready) })
}
#[tauri::command]
pub async fn passwords_ssh_agent(state: State<'_, PasswordsState>) -> Result<AgentStatus, String> {
    let on = state.with_quiet(|vault| Ok(vault.prefs().ssh_agent))?;
    let git = git_ssh().await;
    let windows_agent = matches!(crate::cleaner::health::sys::service_state("ssh-agent"), Ok(Some(RUNS)));
    let running = running();
    Ok(AgentStatus { on, listening: running.listening, taken: running.taken, windows_agent, windows_ssh: windows_ssh().is_some(), git })
}
#[tauri::command]
pub async fn passwords_ssh_agent_set(app: AppHandle, state: State<'_, PasswordsState>, on: bool) -> Result<AgentStatus, String> {
    state.with(|vault| vault.set_prefs(Prefs { ssh_agent: on, ..vault.prefs() }))?;
    if on {
        start(&app, &state);
        // Whether the pipe is ours shows in a moment.
        tokio::time::sleep(Duration::from_millis(300)).await;
    } else {
        stop();
    }
    passwords_ssh_agent(state).await
}
/// A new Ed25519 key, as an entry: its id.
#[tauri::command]
pub async fn passwords_ssh_make(state: State<'_, PasswordsState>, title: String, comment: String) -> Result<String, String> {
    state.with_blocking(move |vault| vault.ssh_make(&title, &comment)).await
}
/// A key the user has, from its file's text. One locked with a passphrase
/// answers `needsPassphrase` until it is given.
#[tauri::command]
pub async fn passwords_ssh_import(state: State<'_, PasswordsState>, title: String, text: String, passphrase: String) -> Result<String, String> {
    let (text, passphrase) = (zeroize::Zeroizing::new(text), zeroize::Zeroizing::new(passphrase));
    state.with_blocking(move |vault| vault.ssh_import(&title, &text, &passphrase)).await
}
/// Git uses Windows' ssh, which asks this agent, or its own again. Only what
/// MYLE wrote is ever taken back.
#[tauri::command]
pub async fn passwords_ssh_git(state: State<'_, PasswordsState>, on: bool) -> Result<AgentStatus, String> {
    let wanted = git_wants().ok_or("Windows' own OpenSSH is not on this PC. Add “OpenSSH Client” in Windows' optional features.")?;
    let now = git_ssh().await.ok_or("Git was not found on this PC.")?;
    if on && !now.ready {
        git(&["config", "--global", "core.sshCommand", &wanted]).await;
    } else if !on && now.ready {
        git(&["config", "--global", "--unset", "core.sshCommand"]).await;
    }
    if git_ssh().await.is_none_or(|git| git.ready != on) {
        return Err("Git did not take the change. Its settings file may be read-only.".into());
    }
    passwords_ssh_agent(state).await
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn messages_are_read_whole_or_not_at_all() {
        let mut request = Vec::new();
        put(&mut request, b"key");
        put(&mut request, b"data");
        request.extend_from_slice(&4u32.to_be_bytes());
        assert_eq!(read_sign_request(&request), Some((b"key".as_slice(), b"data".as_slice(), 4)));
        for cut in 0..request.len() {
            assert_eq!(read_sign_request(&request[..cut]), None, "{cut}");
        }
        assert_eq!(take(&[0xff, 0xff, 0xff, 0xff, 1]), None);
        let key = Offered { id: "a".into(), title: "T".into(), blob: b"blob".to_vec(), comment: "me".into() };
        assert_eq!(identities(&[key]), [&[12, 0, 0, 0, 1, 0, 0, 0, 4][..], b"blob", &[0, 0, 0, 2], b"me"].concat());
        assert_eq!(identities(&[]), [12, 0, 0, 0, 0]);
    }
    #[tokio::test]
    async fn a_message_too_long_or_cut_short_ends_the_talk() {
        assert_eq!(read_message(&mut [0, 0, 0, 2, 11, 7].as_slice()).await, Some(vec![11, 7]));
        for bad in [vec![0, 0, 0, 0], vec![0, 0, 0, 2, 11], vec![0xff; 8], vec![0, 0]] {
            assert_eq!(read_message(&mut bad.as_slice()).await, None);
        }
    }
    #[test]
    fn the_question_says_who_asks_and_what_for() {
        let mut login = Vec::new();
        put(&mut login, &[7; 32]);
        login.push(50);
        put(&mut login, b"git\n");
        put(&mut login, b"ssh-connection");
        assert_eq!(purpose(&login), "sign in as “git”");
        let signed = |namespace: &[u8]| {
            let mut data = b"SSHSIG".to_vec();
            put(&mut data, namespace);
            purpose(&data)
        };
        assert_eq!((signed(b"git").as_str(), signed(b"file").as_str()), ("sign a Git commit", "sign a file (“file”)"));
        assert_eq!(signed("a”\u{202e}\"\nΑρχείο 1".as_bytes()), "sign a file (“aΑρχείο 1”)", "nothing in it turns the question around");
        assert_eq!((purpose(b""), purpose(&[0xff; 9])), ("sign something".into(), "sign something".into()));
        let named = |chain: &[&str]| name_of(&chain.iter().map(|name| name.to_string()).collect::<Vec<_>>());
        assert_eq!(named(&["ssh.exe", "git.exe", "Code.exe", "explorer.exe"]), "git (from Code)");
        assert_eq!(named(&["ssh.exe", "pwsh.exe", "WindowsTerminal.exe"]), "ssh (from pwsh)");
        assert_eq!((named(&["FileZilla.exe"]), named(&["ssh.exe"]), named(&[])), ("FileZilla".into(), "ssh".into(), "A program".into()));
    }
    /// PKCS #1 v1.5 signs the same data the same way every time: these are SHA-256 of what OpenSSL makes with the same key.
    #[test]
    fn windows_signs_with_an_rsa_key_as_any_other_would() {
        let key = format!("-----BEGIN OPENSSH PRIVATE KEY-----\n{}-----END OPENSSH PRIVATE KEY-----\n", include_str!("../../vault/src/ssh_test_rsa.txt"));
        for (flags, name, expected) in [(4, "rsa-sha2-512", "d1168439812f096263bbcbdcec61efd75e619921fc3eed77c9528cccfc32f8e3"), (2, "rsa-sha2-256", "16ce6488ee7783c017325a24bb4b2bcff9e2cec61fff626afd20566a1605caf1")] {
            let Signature::Rsa(mut rsa) = ssh::sign(&key, b"what is signed", flags).unwrap() else { panic!() };
            let made = rsa_signature(&rsa, b"what is signed").unwrap();
            let (algorithm, rest) = take(&made).unwrap();
            let (signature, rest) = take(rest).unwrap();
            assert_eq!((algorithm, signature.len(), rest.len()), (name.as_bytes(), 256, 0));
            assert_eq!(sha2::Sha256::digest(signature).iter().map(|b| format!("{b:02x}")).collect::<String>(), expected);
            rsa.primes.swap(0, 1);
            rsa.modulus[3] ^= 1;
            assert!(rsa_signature(&rsa, b"x").is_err(), "numbers that are no key");
        }
    }
    #[test]
    fn gits_command_is_known_however_it_is_written() {
        let wanted = "C:/Windows/System32/OpenSSH/ssh.exe";
        for said in [wanted, "\"C:\\\\Windows\\\\System32\\\\OpenSSH\\\\ssh.exe\"", r"c:\windows\system32\openssh\ssh.exe"] {
            assert!(same_command(said, wanted), "{said}");
        }
        assert!(!same_command("ssh -i key", wanted));
    }
}
