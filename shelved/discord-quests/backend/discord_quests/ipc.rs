// ! Discord's own client, found two ways: the processes, and the local IPC pipe ! it opens for Rich Presence (`\\.\pipe\discord-ipc-0` … `-9`). ! ! The pipe carries length-prefixed JSON frames — a 4-byte opcode and a 4-byte ! length, little-endian, then the body — with a handshake first. MYLE only ! needs it for Rich Presence while a game quest runs: video quests go straight ! to the API and need neither the client nor this pipe.
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};
use super::models::Presence;
const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;
/// Larger than any frame Discord sends; anything longer is a broken pipe, not a message.
const MAX_FRAME: u32 = 1024 * 1024;
/// The pipes Discord tries, one per running client instance.
const PIPES: usize = 10;
/// Stable, PTB, Canary and Development, the four that open a pipe.
const PROGRAMS: [&str; 4] = ["Discord.exe", "DiscordPTB.exe", "DiscordCanary.exe", "DiscordDevelopment.exe"];
/// A connected Rich Presence pipe.
pub struct DiscordIpc {
    pipe: NamedPipeClient,
}
/// Whether Discord is there and whether its pipe answers, which is what the
/// page's status pill shows. It never connects as a client, so it cannot
/// take the pipe from a running game or from Discord itself.
pub async fn presence() -> Presence {
    let pid = discord_process();
    let ipc = reachable().await;
    let note = match (pid.is_some(), ipc) {
        (true, true) => None,
        (false, _) => Some("Discord is not running. Game and stream quests need it open; video quests do not.".into()),
        (true, false) => {
            Some("Discord is running but its Rich Presence pipe did not answer. Game quests still work.".into())
        }
    };
    Presence { running: pid.is_some(), ipc, pid, note }
}
/// The id of the Discord process in this user's session, if one is running.
pub fn discord_process() -> Option<u32> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    let mut mine = 0u32;
    // SAFETY: plain Win32 calls on a zeroed entry with its size set; the snapshot handle is closed below.
    unsafe {
        ProcessIdToSessionId(std::process::id(), &mut mine);
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot.is_null() || snapshot as isize == -1 {
            return None;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        let mut found = None;
        while more && found.is_none() {
            let length = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..length]);
            if PROGRAMS.iter().any(|program| name.eq_ignore_ascii_case(program)) {
                let mut session = u32::MAX;
                ProcessIdToSessionId(entry.th32ProcessID, &mut session);
                if session == mine {
                    found = Some(entry.th32ProcessID);
                }
            }
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
        found
    }
}
/// Whether any of Discord's pipes can be opened at all.
async fn reachable() -> bool {
    (0..PIPES).any(|index| open(index).is_some())
}
/// Opens `discord-ipc-<index>`; a pipe that is busy is retried once, as the
/// C# client did, since Discord holds it for a moment at a time.
fn open(index: usize) -> Option<NamedPipeClient> {
    let path = format!(r"\\.\pipe\discord-ipc-{index}");
    match ClientOptions::new().open(&path) {
        Ok(pipe) => Some(pipe),
        Err(_) => {
            // A busy pipe answers the next attempt; anything else is not there.
            ClientOptions::new().open(&path).ok()
        }
    }
}
/// Connects as `client_id`: the handshake Discord accepts for a game.
pub async fn connect(client_id: &str) -> Result<DiscordIpc, String> {
    let not_there = |index: usize| format!("No Discord IPC pipe answered (tried discord-ipc-{index}). Is Discord open?");
    for index in 0..PIPES {
        let Some(pipe) = open(index) else {
            continue;
        };
        let mut ipc = DiscordIpc { pipe };
        ipc.write_frame(OP_HANDSHAKE, &json!({ "v": 1, "client_id": client_id }))
            .await
            .map_err(|error| format!("The Discord IPC handshake could not be sent: {error}"))?;
        match ipc.read_frame().await {
            Ok((OP_CLOSE, payload)) => {
                return Err(format!("Discord refused the Rich Presence handshake: {payload}"));
            }
            Ok(_) => return Ok(ipc),
            Err(error) => return Err(format!("Discord did not answer the Rich Presence handshake: {error}")),
        }
    }
    Err(not_there(0))
}
impl DiscordIpc {
    /// Shows "Playing <game>" on the user's profile for a running process.
    pub async fn set_activity(&mut self, pid: u32, details: Option<&str>, state: Option<&str>) -> Result<(), String> {
        let mut activity = json!({ "type": 0 });
        if let Some(details) = details {
            activity["details"] = Value::String(details.into());
        }
        if let Some(state) = state {
            activity["state"] = Value::String(state.into());
        }
        self.send_activity(pid, activity).await
    }
    /// Takes it back down; a closed Discord is not an error here.
    pub async fn clear_activity(&mut self, pid: u32) -> Result<(), String> {
        self.send_activity(pid, Value::Null).await
    }
    async fn send_activity(&mut self, pid: u32, activity: Value) -> Result<(), String> {
        let frame = json!({
            "cmd": "SET_ACTIVITY",
            "nonce": uuid::Uuid::new_v4().to_string(),
            "args": { "pid": pid, "activity": activity },
        });
        self.write_frame(OP_FRAME, &frame).await
    }
    async fn write_frame(&mut self, opcode: u32, payload: &Value) -> Result<(), String> {
        let frame = frame_bytes(opcode, &payload.to_string());
        self.pipe.write_all(&frame).await.map_err(|error| error.to_string())?;
        self.pipe.flush().await.map_err(|error| error.to_string())
    }
    /// One frame. Discord answers every frame with one, so a caller that writes
    /// without reading can fall behind — `set_activity` does not wait for it, and
    /// nothing else writes often enough for that to matter.
    pub async fn read_frame(&mut self) -> Result<(u32, String), String> {
        let mut header = [0u8; 8];
        self.pipe.read_exact(&mut header).await.map_err(|error| error.to_string())?;
        let opcode = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
        if length > MAX_FRAME {
            return Err("Discord sent an IPC frame of an impossible size.".into());
        }
        let mut body = vec![0u8; length as usize];
        if length > 0 {
            self.pipe.read_exact(&mut body).await.map_err(|error| error.to_string())?;
        }
        Ok((opcode, String::from_utf8_lossy(&body).into_owned()))
    }
}
/// One whole frame: a 4-byte opcode, a 4-byte length, then the body, all little-endian.
fn frame_bytes(opcode: u32, body: &str) -> Vec<u8> {
    let mut frame = Vec::with_capacity(8 + body.len());
    frame.extend_from_slice(&opcode.to_le_bytes());
    frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
    frame.extend_from_slice(body.as_bytes());
    frame
}
/// Opens Discord at its own Quests page, which is the one place a reward's
/// captcha can be answered and an activity launched. `discord://-/quest-home`
/// is the route its client answers — measured on 2026-11-26, the window titles
/// itself "Quests - Discord" — and the browser page is the fallback for a PC
/// without the app.
pub fn open_quests_page() -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    /// A shell execute returns a value above 32 when it worked.
    fn shell_execute(url: &str) -> bool {
        let operation: Vec<u16> = "open\0".encode_utf16().collect();
        let target: Vec<u16> = url.encode_utf16().chain(Some(0)).collect();
        // SAFETY: both strings are NUL-terminated and outlive the call; a null
        // window and parameters are what a plain "open this" call needs.
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                operation.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        result as isize > 32
    }
    if shell_execute("discord://-/quest-home") {
        return true;
    }
    shell_execute("https://discord.com/quest-home")
}
/// Brings Discord's own window to the front, which is as close as this page can
/// get to a quest: an activity is launched by Discord itself, and no deep link
/// opens its Quests tab (`discord://-/quests` and `…/ads/quests` both leave it
/// on whatever page it was on, measured on 2026-11-25).
pub fn focus_discord() -> bool {
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindow,
    };
    static FOUND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
    /// Takes the first visible top-level window of the Discord process.
    unsafe extern "system" fn find(window: HWND, wanted: LPARAM) -> BOOL {
        let mut owner = 0u32;
        // SAFETY: `window` is one Windows is enumerating; the pid is written into `owner`.
        unsafe { GetWindowThreadProcessId(window, &mut owner) };
        // SAFETY: `wanted` carries the pid this call was started with.
        if owner == wanted as u32 && unsafe { IsWindowVisible(window) } != 0 {
            FOUND.store(window as isize, std::sync::atomic::Ordering::SeqCst);
            return 0;
        }
        1
    }
    let Some(pid) = discord_process() else {
        return false;
    };
    FOUND.store(0, std::sync::atomic::Ordering::SeqCst);
    // SAFETY: plain Win32 enumeration; the callback only reads `wanted`.
    unsafe { EnumWindows(Some(find), pid as LPARAM) };
    let handle = FOUND.load(std::sync::atomic::Ordering::SeqCst) as HWND;
    if handle.is_null() {
        return false;
    }
    // SAFETY: the handle came from EnumWindows, so it is a live top-level window.
    unsafe {
        ShowWindow(handle, SW_RESTORE);
        SetForegroundWindow(handle);
    }
    true
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_programs_are_the_four_discord_clients() {
        assert_eq!(PROGRAMS.len(), 4);
        assert!(PROGRAMS.iter().any(|name| name.eq_ignore_ascii_case("discord.exe")));
    }
    #[test]
    fn a_frame_is_a_little_endian_opcode_and_length_before_its_body() {
        let frame = frame_bytes(OP_HANDSHAKE, r#"{"v":1}"#);
        assert_eq!(&frame[..4], &[0, 0, 0, 0], "the handshake opcode");
        assert_eq!(&frame[4..8], &[7, 0, 0, 0], "seven bytes follow");
        assert_eq!(std::str::from_utf8(&frame[8..]).unwrap(), r#"{"v":1}"#);
        assert_eq!(frame.len(), 8 + 7);
    }
}
