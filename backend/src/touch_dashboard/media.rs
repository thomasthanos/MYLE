//! What plays on this PC, and the buttons for it. Spotify, browsers and
//! players tell Windows themselves, for the media keys of a keyboard, and are
//! told by way of it: no window comes to the front. Nothing of it is written
//! down.
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use base64::Engine;
use serde::{Deserialize, Serialize};
use tauri::State;
use tauri::ipc::Channel;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Player, GlobalSystemMediaTransportControlsSessionManager as Players,
    GlobalSystemMediaTransportControlsSessionPlaybackControls as Controls, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY};
use windows::core::{HSTRING, Interface, RuntimeType};
use windows_future::{AsyncStatus, IAsyncOperation};
use super::Dashboard;
use crate::com::Com;

/// One that does not answer is not waited for.
const PATIENCE: Duration = Duration::from_secs(2);
/// A new song is told in several pieces. They are taken together, and somebody who never stops talking is interrupted.
const TOGETHER: Duration = Duration::from_millis(40);
const ENOUGH: Duration = Duration::from_millis(250);
/// It looks anyway, should one of them have said nothing.
const ANYWAY: Duration = Duration::from_secs(10);
const LONGEST: usize = 200;
const LARGEST_PICTURE: u64 = 3 * 1024 * 1024;

/// What the program takes now: there is no next one in a single video.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
struct Can {
    /// Or pause.
    play: bool,
    next: bool,
    previous: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub(crate) struct Playing {
    title: String,
    by: String,
    /// The program, as Windows calls it.
    from: String,
    plays: bool,
    can: Can,
}
#[derive(Debug, Serialize)]
pub(crate) struct Told {
    /// `None`: nobody plays anything.
    playing: Option<Playing>,
    /// Only when it is another one than before; `null` if there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    picture: Option<Option<String>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Press {
    Play,
    Pause,
    Next,
    Previous,
}

enum Event {
    /// Somebody plays, or does not any more.
    Look,
    /// It is another song, or has its picture now.
    Song,
    /// A program has come, or gone.
    Players,
    Press(Press, Sender<Result<(), String>>),
    End,
}
/// For as long as the page is there.
struct Watch(Sender<Event>);
impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.0.send(Event::End);
    }
}
#[derive(Default)]
pub(super) struct Media(Mutex<Option<Watch>>);
impl Media {
    fn watch(&self) -> MutexGuard<'_, Option<Watch>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }
    pub(super) fn end(&self) {
        *self.watch() = None;
    }
}

/// The page has a card for it, and wants to know what plays: now, and whenever that changes.
#[tauri::command]
pub(crate) fn touch_dashboard_media(state: State<'_, Dashboard>, media: Channel<Told>) -> Result<(), String> {
    let (tell, events) = mpsc::channel();
    let again = tell.clone();
    std::thread::Builder::new()
        .name("touch-media".into())
        .spawn(move || follow(&events, &again, |told| media.send(told).is_ok()))
        .map_err(|error| error.to_string())?;
    *state.media.watch() = Some(Watch(tell));
    Ok(())
}
#[tauri::command(async)]
pub(crate) fn touch_dashboard_press(state: State<'_, Dashboard>, what: Press) -> Result<(), String> {
    let (answer, answered) = mpsc::channel();
    let asked = state.media.watch().as_ref().is_some_and(|watch| watch.0.send(Event::Press(what, answer)).is_ok());
    if !asked {
        return Err("Nothing plays.".into());
    }
    answered.recv_timeout(2 * PATIENCE).unwrap_or_else(|_| Err("There was no answer. Try again.".into()))
}

/// Until the page is gone, or `tell` says that it is.
fn follow(events: &Receiver<Event>, again: &Sender<Event>, tell: impl Fn(Told) -> bool) {
    let _com = Com::any();
    let Some(players) = soon(Players::RequestAsync()) else {
        tell(Told { playing: None, picture: None });
        return;
    };
    let (came, turned) = (again.clone(), again.clone());
    // Both end with `players`.
    let _ = players.SessionsChanged(&TypedEventHandler::new(move |_, _| { let _ = came.send(Event::Players); Ok(()) }));
    let _ = players.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| { let _ = turned.send(Event::Look); Ok(()) }));
    let (mut all, mut names) = (Vec::new(), HashMap::new());
    let (mut shown, mut picture, mut first, mut next) = (None::<Shown>, None, true, Some(Event::Players));
    loop {
        let (mut another, began) = (false, Instant::now());
        while let Some(event) = next {
            match event {
                Event::End => return,
                Event::Look => {}
                Event::Song => another = true,
                Event::Players => all = every(&players, again),
                Event::Press(what, answer) => {
                    let _ = answer.send(press(shown.as_ref().and_then(|shown| all.iter().find(|one| one.app == shown.app)), what, &names));
                }
            }
            next = if began.elapsed() < ENOUGH { events.recv_timeout(TOGETHER).ok() } else { None };
        }
        let now = look(&players, &all, shown.as_ref(), &mut names);
        let same_song = matches!((&now, &shown), (Some(now), Some(shown)) if now.app == shown.app && now.playing.title == shown.playing.title && now.playing.by == shown.playing.by);
        let new = (!same_song || another).then(|| now.as_ref().and_then(|now| now.picture.as_ref()).and_then(read_picture)).filter(|new| first || *new != picture);
        if first || new.is_some() || now.as_ref().map(|now| &now.playing) != shown.as_ref().map(|shown| &shown.playing) {
            if let Some(new) = &new {
                picture.clone_from(new);
            }
            if !tell(Told { playing: now.as_ref().map(|now| now.playing.clone()), picture: new }) {
                return;
            }
        }
        (shown, first) = (now, false);
        next = match events.recv_timeout(ANYWAY) {
            Ok(event) => Some(event),
            Err(RecvTimeoutError::Timeout) => Some(Event::Look),
            Err(RecvTimeoutError::Disconnected) => return,
        };
    }
}

/// A program that plays, or could. It says when something about it changes.
struct Heard {
    player: Player,
    /// Windows' mark for the program.
    app: String,
    words: [windows::core::Result<i64>; 2],
}
impl Heard {
    fn new(player: Player, again: &Sender<Event>) -> Option<Self> {
        let app = player.SourceAppUserModelId().ok()?.to_string_lossy();
        if !ours(&app) {
            return None;
        }
        let (plays, song) = (again.clone(), again.clone());
        let words = [
            player.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| { let _ = plays.send(Event::Look); Ok(()) })),
            player.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| { let _ = song.send(Event::Song); Ok(()) })),
        ];
        Some(Self { player, app, words })
    }
}
impl Drop for Heard {
    fn drop(&mut self) {
        let [plays, song] = &self.words;
        let _ = plays.as_ref().map(|word| self.player.RemovePlaybackInfoChanged(*word));
        let _ = song.as_ref().map(|word| self.player.RemoveMediaPropertiesChanged(*word));
    }
}
/// Debug copies (`MYLE_COPY`) leave alone what the user plays: they know only the program that `MYLE_MEDIA` names.
fn ours(app: &str) -> bool {
    crate::one_copy::trial().is_none() || std::env::var("MYLE_MEDIA").is_ok_and(|name| name == app)
}
fn every(players: &Players, again: &Sender<Event>) -> Vec<Heard> {
    let Ok(all) = players.GetSessions() else { return Vec::new() };
    all.into_iter().filter_map(|player| Heard::new(player, again)).collect()
}

/// The one that the card is about.
struct Shown {
    app: String,
    playing: Playing,
    picture: Option<IRandomAccessStreamReference>,
}
fn look(players: &Players, all: &[Heard], before: Option<&Shown>, names: &mut HashMap<String, String>) -> Option<Shown> {
    let known: Vec<_> = all.iter().filter_map(|one| Some((one, state(&one.player)?))).collect();
    let keys = players.GetCurrentSession().and_then(|player| player.SourceAppUserModelId()).map(|app| app.to_string_lossy()).ok();
    let marks: Vec<_> = known.iter().map(|(one, (plays, _))| (one.app.as_str(), *plays)).collect();
    let (one, (plays, can)) = &known[pick(&marks, keys.as_deref(), before.map(|shown| shown.app.as_str()))?];
    let said = soon(one.player.TryGetMediaPropertiesAsync());
    let word = |given: Option<windows::core::Result<HSTRING>>| tidy(&given.and_then(Result::ok).unwrap_or_default().to_string_lossy());
    let from = names.entry(one.app.clone()).or_insert_with(|| name_of(&one.app)).clone();
    let (title, by) = (word(said.as_ref().map(|said| said.Title())), word(said.as_ref().map(|said| said.Artist())));
    let playing = Playing { title: if title.is_empty() { from.clone() } else { title }, by, from, plays: *plays, can: *can };
    Some(Shown { app: one.app.clone(), playing, picture: said.and_then(|said| said.Thumbnail().ok()) })
}
/// Whether it plays, and what it takes. `None`: it has nothing to play any more.
fn state(player: &Player) -> Option<(bool, Can)> {
    let info = player.GetPlaybackInfo().ok()?;
    let status = info.PlaybackStatus().ok()?;
    let controls = info.Controls().ok()?;
    let can = Can { play: plays_and_pauses(&controls), next: controls.IsNextEnabled().unwrap_or(false), previous: controls.IsPreviousEnabled().unwrap_or(false) };
    (status != Status::Closed).then_some((status == Status::Playing, can))
}
fn plays_and_pauses(controls: &Controls) -> bool {
    [controls.IsPlayEnabled(), controls.IsPauseEnabled(), controls.IsPlayPauseToggleEnabled()].into_iter().any(|one| one.unwrap_or(false))
}
/// Of several programs, by their marks and whether they play: the one that gets the keyboard's media keys, as long as it
/// plays. While nobody does, the one from before stays, so that "play" goes on with what was paused.
fn pick(all: &[(&str, bool)], keys: Option<&str>, before: Option<&str>) -> Option<usize> {
    let find = |app: Option<&str>, plays: bool| all.iter().position(|one| Some(one.0) == app && (one.1 || !plays));
    let any = || all.iter().position(|one| one.1);
    find(keys, true).or_else(|| find(before, true)).or_else(any).or_else(|| find(before, false)).or_else(|| find(keys, false)).or((!all.is_empty()).then_some(0))
}
fn press(one: Option<&Heard>, what: Press, names: &HashMap<String, String>) -> Result<(), String> {
    let one = one.ok_or("Nothing plays any more.")?;
    let controls = one.player.GetPlaybackInfo().and_then(|info| info.Controls()).map_err(|error| error.message())?;
    let has = |one: windows::core::Result<bool>| one.unwrap_or(false);
    let done = match what {
        Press::Play if has(controls.IsPlayEnabled()) => one.player.TryPlayAsync(),
        Press::Pause if has(controls.IsPauseEnabled()) => one.player.TryPauseAsync(),
        Press::Play | Press::Pause => one.player.TryTogglePlayPauseAsync(),
        Press::Next => one.player.TrySkipNextAsync(),
        Press::Previous => one.player.TrySkipPreviousAsync(),
    };
    if soon(done) == Some(true) { Ok(()) } else { Err(format!("{} did not take that.", names.get(&one.app).map_or("The player", String::as_str))) }
}

/// What Windows answers, if it does so in time.
fn soon<T: RuntimeType + 'static>(asked: windows::core::Result<IAsyncOperation<T>>) -> Option<T> {
    let (asked, until) = (asked.ok()?, Instant::now() + PATIENCE);
    while asked.Status().ok()? == AsyncStatus::Started {
        if Instant::now() >= until {
            let _ = asked.Cancel();
            return None;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    asked.GetResults().ok()
}
/// In one line, and not without an end.
fn tidy(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|letter| !letter.is_control()).take(LONGEST).collect()
}
/// The program's name from the Start menu, or what its mark says of it.
fn name_of(app: &str) -> String {
    let named = || {
        // SAFETY: the name is copied before it is given back, and once.
        unsafe {
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(format!(r"shell:AppsFolder\{app}")), None).ok()?;
            let given = item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?;
            let name = given.to_string().ok();
            CoTaskMemFree(Some(given.0.cast()));
            name
        }
    };
    named().map(|name| tidy(&name)).filter(|name| !name.is_empty()).unwrap_or_else(|| plain(app))
}
/// "Spotify" of `SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify`, `Vivaldi.Z5S3FK` or `C:\Music\Player.exe`.
fn plain(app: &str) -> String {
    let last = app.rsplit(['!', '\\', '/']).next().unwrap_or(app);
    let name = last.split('.').find(|part| !part.is_empty()).unwrap_or_default();
    if name.is_empty() { "A program".into() } else { tidy(name) }
}
fn read_picture(from: &IRandomAccessStreamReference) -> Option<String> {
    let stream = soon(from.OpenReadAsync())?;
    let size = stream.Size().ok().filter(|size| (1..=LARGEST_PICTURE).contains(size))?;
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    let there = soon(reader.LoadAsync(u32::try_from(size).ok()?).and_then(|load| load.cast::<IAsyncOperation<u32>>()))?;
    let mut bytes = vec![0; there as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    Some(format!("data:{};base64,{}", kind_of(&bytes)?, base64::engine::general_purpose::STANDARD.encode(bytes)))
}
/// By how it begins: what the program says about it is often wrong.
fn kind_of(picture: &[u8]) -> Option<&'static str> {
    match picture {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'B', b'M', ..] => Some("image/bmp"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_is_about_the_one_that_plays() {
        let (spotify, browser, player) = (("Spotify", true), ("Browser", true), ("Player", true));
        let quiet = |one: (&'static str, bool)| (one.0, false);
        let name = |all: &[(&'static str, bool)], keys, before| pick(all, keys, before).map(|at| all[at].0);
        assert_eq!(name(&[], Some("Spotify"), None), None);
        assert_eq!(name(&[quiet(spotify), browser], Some("Spotify"), Some("Spotify")), Some("Browser"), "the keys are still for the one that was paused");
        assert_eq!(name(&[spotify, browser], Some("Browser"), Some("Spotify")), Some("Browser"), "both play, and the keys have gone to the new one");
        assert_eq!(name(&[spotify, browser, player], Some("Gone"), Some("Player")), Some("Player"));
        assert_eq!(name(&[quiet(spotify), quiet(browser)], Some("Browser"), Some("Spotify")), Some("Spotify"), "what was paused can go on");
        assert_eq!(name(&[quiet(spotify), quiet(browser)], Some("Browser"), None), Some("Browser"));
        assert_eq!(name(&[quiet(player)], None, Some("Gone")), Some("Player"));
        // Two windows of one browser have the same mark.
        assert_eq!(pick(&[quiet(browser), browser], Some("Browser"), None), Some(1));
    }
    #[test]
    fn a_program_has_a_name_also_where_the_start_menu_does_not_know_it() {
        for (app, name) in [
            ("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "Spotify"), ("Spotify.exe", "Spotify"), ("Vivaldi.Z5S3FKSIHNY4J2R6HKTPKURD7U", "Vivaldi"),
            (r"C:\Users\Maria\Music\Player.exe", "Player"), ("", "A program"), ("!", "A program"),
        ] {
            assert_eq!(plain(app), name, "{app}");
        }
        assert_eq!(tidy("  A song\r\n of\u{7} two  lines "), "A song of two lines");
        assert_eq!(tidy(&"λ".repeat(999)).chars().count(), LONGEST);
    }
    #[test]
    fn a_picture_is_known_by_how_it_begins() {
        assert_eq!(kind_of(b"\x89PNG\r\n"), Some("image/png"));
        assert_eq!(kind_of(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(kind_of(b"RIFF\x01\x02\x03\x04WEBPVP8 "), Some("image/webp"));
        for other in [&b""[..], b"<svg onload=", b"RIFF\x01\x02\x03\x04WAVE", b"\x89PN"] {
            assert_eq!(kind_of(other), None);
        }
    }
    #[test]
    fn the_page_gets_a_picture_only_when_it_is_another_one() {
        let told = |picture| serde_json::to_value(Told { playing: Some(Playing { title: "A song".into(), plays: true, ..Playing::default() }), picture }).unwrap();
        assert_eq!(told(None), serde_json::json!({ "playing": { "title": "A song", "by": "", "from": "", "plays": true, "can": { "play": false, "next": false, "previous": false } } }));
        assert_eq!(told(Some(None))["picture"], serde_json::Value::Null);
        assert!(told(Some(None)).as_object().unwrap().contains_key("picture"));
        assert_eq!(serde_json::from_str::<Press>("\"previous\"").unwrap(), Press::Previous);
    }
    /// With `node scripts/pretend-player.mjs` beside it: `cargo test -- --ignored a_player_on_this_pc --nocapture`. Only that one is touched.
    #[test]
    #[ignore = "needs the made-up player"]
    fn a_player_on_this_pc_is_shown_and_takes_what_is_pressed() {
        let (tell, events) = mpsc::channel();
        let (say, said) = mpsc::channel::<Told>();
        let again = tell.clone();
        // SAFETY: nothing else in this process reads the environment meanwhile: the test runs alone.
        unsafe {
            std::env::set_var("MYLE_COPY", "media-test");
            std::env::set_var("MYLE_MEDIA", "MSEdge");
        }
        let thread = std::thread::spawn(move || follow(&events, &again, |told| say.send(told).is_ok()));
        let until = |what: &str, right: &dyn Fn(&Playing) -> bool| {
            let began = Instant::now();
            while let Ok(told) = said.recv_timeout(Duration::from_secs(5)) {
                let playing = told.playing.expect("the made-up player runs");
                println!("{:>5} ms {what}: {playing:?}, picture: {:?}", began.elapsed().as_millis(), told.picture.map(|one| one.map(|one| one.len())));
                if right(&playing) {
                    return playing;
                }
            }
            panic!("{what} did not happen");
        };
        let first = until("it plays", &|one| one.plays && one.title.contains("trial"));
        assert!(first.can.play && first.can.next && first.can.previous);
        let press = |what| {
            let (answer, answered) = mpsc::channel();
            tell.send(Event::Press(what, answer)).unwrap();
            answered.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
        };
        press(Press::Pause);
        until("paused", &|one| !one.plays);
        press(Press::Next);
        let second = until("the next one", &|one| one.title != first.title);
        press(Press::Previous);
        until("the one before", &|one| one.title == first.title && one.title != second.title);
        press(Press::Play);
        until("it plays again", &|one| one.plays);
        tell.send(Event::End).unwrap();
        thread.join().unwrap();
    }
}
