//! Discord on the dashboard: you, your friends, and how loud they are. MYLE
//! talks to the Discord app on this PC, as the user's own application there,
//! and to Discord's website only for the key to that. It is the one place
//! that knows whether that works; the pages ask here and are told of changes.
mod channels;
mod keys;
mod link;
mod messages;
mod rpc;
mod voice;
mod volumes;

pub(super) use channels::{Favourite, MOST_FAVOURITES};
pub(super) use keys::Session;
pub(super) use messages::Shows;

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::net::windows::named_pipe::ClientOptions;
use tokio::sync::{Notify, mpsc};
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::Instant;
use super::microphone::Ear;
use super::{CHANGED, Dashboard, import, life, owner, store};
use channels::{Place, Server};
use keys::{Keys, Website};
use link::{End, News, Order, Reads, Start};
use messages::{Message, Messages};
use rpc::{Failure, Pipe, Rpc};
use voice::Voice;
use volumes::Volumes;

/// Each Discord that runs takes the first of these that is free.
const PIPES: Range<u8> = 0..10;
const LOOK_EVERY: Duration = Duration::from_secs(2);
/// While Discord starts again, the last voice stays for so long, faded.
const STAYS: Duration = Duration::from_secs(5);
/// Before another try at a Discord that somebody else is signed in to, and without the internet.
const WHILE_ANOTHER: Duration = Duration::from_secs(30);
const WHILE_OFFLINE: Duration = Duration::from_secs(15);
const FOLDER: &str = "touch-dashboard";
const KEYS: &str = "discord.bin";
const NOT_NOW: &str = "Discord is not connected right now.";

/// Debug copies (`MYLE_COPY`): `MYLE_DISCORD=<name of the pipes>,<address for the keys>`, a Discord that is made up.
fn trial() -> Option<(String, String)> {
    crate::one_copy::trial()?;
    // A trial never touches the user's real Discord.
    let given = std::env::var("MYLE_DISCORD").unwrap_or_default();
    let (pipes, address) = given.split_once(',').unwrap_or(("myle-no-discord", "http://127.0.0.1:9/"));
    Some((pipes.into(), address.into()))
}
fn open_pipe(index: u8) -> Option<Box<dyn Pipe>> {
    let name = trial().map_or_else(|| "discord-ipc".into(), |(name, _)| name);
    ClientOptions::new().open(format!(r"\\.\pipe\{name}-{index}")).ok().map(|pipe| Box::new(pipe) as Box<dyn Pipe>)
}

/// How it stands between MYLE and Discord.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Standing {
    /// Never connected.
    #[default]
    Off,
    Connecting,
    /// No Discord runs. It connects by itself as soon as one does.
    Closed,
    /// Discord asks the user on its own window.
    Asking,
    /// The user's yes is needed, and MYLE does not ask for it unasked.
    NeedsOk,
    Denied,
    Another,
    WrongApplication,
    NoInternet,
    On,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Shown {
    standing: Standing,
    /// The connection of the old Touch can be taken over.
    old: bool,
    /// From a moment ago: Discord is starting again.
    faded: bool,
    /// You are muted, and talk.
    talking: bool,
    /// Discord does not take what is changed here, and the old Touch runs: only one program may, and it was first.
    rival: bool,
    voice: Option<Voice>,
}

/// How it stands with who writes to you.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Reading {
    /// You do not want to see them.
    Off,
    /// Discord is not there to tell.
    Waiting,
    /// It takes an OK of its own.
    NeedsOk,
    Asking,
    Denied,
    On,
}
/// The last of them, the newest first.
#[derive(Clone, Serialize)]
pub(crate) struct Inbox {
    standing: Reading,
    list: Vec<Message>,
}

struct Link {
    number: u64,
    task: AbortHandle,
    orders: mpsc::UnboundedSender<Order>,
    /// To ask it something else, once somebody is signed in.
    rpc: Option<Rpc>,
    voice: Option<Voice>,
    microphone: Option<String>,
    reads: Reads,
    asks: bool,
    /// In the channel since then.
    since: Instant,
}
/// What is not on the list any more must not use up a key, or ask the user something.
impl Drop for Link {
    fn drop(&mut self) {
        self.task.abort();
    }
}
#[derive(Default)]
struct Now {
    links: BTreeMap<u8, Link>,
    /// There is an application to connect as.
    known: bool,
    /// Every pipe was looked at.
    looked: bool,
    trouble: Option<Standing>,
    /// How often each of them ended before it had said anything.
    failed: BTreeMap<u8, u32>,
    /// Muted and deafened, for the link that takes the place of one with an older key.
    own: BTreeMap<u8, (bool, bool)>,
    last: Option<(Instant, Voice)>,
    /// The user has just asked for it: the next Discord may ask them for their yes, and nothing waits any longer.
    asked: bool,
}
impl Now {
    /// The Discord with the user in a channel counts, and of two such the later one; with none of them, the first.
    fn active(&self) -> Option<&Link> {
        let within = self.links.values().filter(|link| link.voice.as_ref().is_some_and(|voice| voice.channel.is_some()));
        within.max_by_key(|link| link.since).or_else(|| self.links.values().find(|link| link.voice.is_some()))
    }
}

/// Keeps a link to every Discord that runs on this PC.
struct Center {
    keys: Arc<Keys>,
    volumes: Arc<Volumes>,
    messages: Mutex<Messages>,
    now: Mutex<Now>,
    wake: Notify,
    next: AtomicU64,
    open: Box<dyn Fn(u8) -> Option<Box<dyn Pipe>> + Send + Sync>,
    changed: Box<dyn Fn() + Send + Sync>,
}
impl Center {
    fn new(keys: Arc<Keys>, volumes: Arc<Volumes>, shows: Shows, open: impl Fn(u8) -> Option<Box<dyn Pipe>> + Send + Sync + 'static, changed: impl Fn() + Send + Sync + 'static) -> Arc<Self> {
        let mut messages = Messages::default();
        messages.show(shows);
        Arc::new(Self { keys, volumes, messages: Mutex::new(messages), now: Mutex::default(), wake: Notify::new(), next: AtomicU64::new(0), open: Box::new(open), changed: Box::new(changed) })
    }
    fn lock(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(|p| p.into_inner())
    }
    async fn run(self: Arc<Self>) {
        let mut links = JoinSet::new();
        let mut not_before = HashMap::<u8, Instant>::new();
        loop {
            let known = self.keys.application().await.is_some();
            let has_ok = self.keys.has_ok().await;
            let looks = {
                let mut now = self.lock();
                now.known = known;
                if now.asked || !now.looked {
                    not_before.clear();
                }
                if known && !has_ok && !now.asked && now.links.is_empty() {
                    now.trouble.get_or_insert(Standing::NeedsOk);
                }
                // Only the user can do something about the application.
                known && (has_ok || now.asked) && now.trouble != Some(Standing::WrongApplication)
            };
            if looks {
                for index in PIPES {
                    let waits = not_before.get(&index).is_some_and(|until| *until > Instant::now());
                    if waits || self.lock().links.contains_key(&index) {
                        continue;
                    }
                    if let Some(pipe) = (self.open)(index) {
                        self.clone().begin(index, pipe, &mut links);
                    }
                }
                let mut now = self.lock();
                now.looked = true;
                // The Discord that made the trouble is closed.
                if now.links.is_empty() && not_before.values().all(|until| *until <= Instant::now()) {
                    now.trouble = None;
                }
            }
            (self.changed)();
            let fades = self.lock().last.as_ref().map(|(since, _)| *since + STAYS).filter(|until| *until > Instant::now());
            let next = Instant::now() + LOOK_EVERY;
            tokio::select! {
                () = self.wake.notified() => {}
                Some(ended) = links.join_next() => if let Ok((index, number, end)) = ended && let Some(wait) = self.ended(index, number, end) {
                    not_before.insert(index, Instant::now() + wait);
                },
                () = tokio::time::sleep_until(fades.map_or(next, |fades| fades.min(next))), if known || fades.is_some() => {}
            }
        }
    }
    fn begin(self: Arc<Self>, index: u8, pipe: Box<dyn Pipe>, links: &mut JoinSet<(u8, u64, End)>) {
        let (orders, ordered) = mpsc::unbounded_channel();
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        let messages = lock(&self.messages).wanted();
        // What it has to say waits until it is on the list.
        let mut now = self.lock();
        // Only one of them asks the user.
        let start = Start { approve: std::mem::take(&mut now.asked), messages, own: now.own.remove(&index) };
        let center = self.clone();
        let task = links.spawn(async move {
            let (keys, volumes) = (center.keys.clone(), center.volumes.clone());
            (index, number, link::run(pipe, keys, start, ordered, volumes, |news| center.news(index, number, news)).await)
        });
        now.links.insert(index, Link { number, task, orders, rpc: None, voice: None, microphone: None, reads: Reads::NeedsOk, asks: false, since: Instant::now() });
    }
    fn news(&self, index: u8, number: u64, news: News) {
        let mut now = self.lock();
        let Some(link) = now.links.get_mut(&index).filter(|link| link.number == number) else { return };
        match news {
            News::Asking => link.asks = true,
            News::Ready(rpc) => link.rpc = Some(rpc),
            News::Reads(reads) => link.reads = reads,
            News::Message(message) => {
                drop(now);
                lock(&self.messages).arrived(message);
                return (self.changed)();
            }
            News::Voice(voice, microphone) => {
                if link.voice.as_ref().is_none_or(|before| before.channel.is_none() && voice.channel.is_some()) {
                    link.since = Instant::now();
                }
                link.asks = false;
                (link.voice, link.microphone) = (Some(voice), microphone);
                (now.trouble, now.last, now.asked) = (None, None, false);
                now.failed.remove(&index);
            }
        }
        drop(now);
        (self.changed)();
    }
    /// Gives how long that Discord is left alone.
    fn ended(&self, index: u8, number: u64, end: End) -> Option<Duration> {
        let mut now = self.lock();
        // Another one has its place, or nobody wants to know any more.
        if now.links.get(&index).is_none_or(|link| link.number != number) {
            return None;
        }
        let voice = now.links.remove(&index).and_then(|mut link| link.voice.take());
        let failed = now.failed.entry(index).or_default();
        *failed = if voice.is_some() { 0 } else { *failed + 1 };
        // Discord shuts out whoever knocks too often.
        let gone = (LOOK_EVERY * 2u32.pow(failed.saturating_sub(1).min(4))).min(WHILE_ANOTHER);
        if let (End::Again, Some(me)) = (end, voice.as_ref().map(|voice| &voice.me).filter(|me| !me.by_server)) {
            now.own.insert(index, (me.muted, me.deafened));
        }
        if let Some(voice) = voice
            && now.active().is_none()
        {
            now.last = Some((Instant::now(), voice));
        }
        let (trouble, wait) = match end {
            End::Gone => (None, gone),
            End::Again => (None, Duration::ZERO),
            End::NeedsOk => (Some(Standing::NeedsOk), LOOK_EVERY),
            End::Denied => (Some(Standing::Denied), LOOK_EVERY),
            End::WrongApplication => (Some(Standing::WrongApplication), WHILE_ANOTHER),
            End::Another => (Some(Standing::Another), WHILE_ANOTHER),
            End::NoInternet => (Some(Standing::NoInternet), WHILE_OFFLINE),
        };
        // One Discord that works is enough.
        if now.active().is_none() && trouble.is_some() {
            now.trouble = trouble;
        }
        Some(wait)
    }
    /// The user wants it now. `ask`: Discord may ask them for their yes.
    fn again(&self, ask: bool) {
        let mut now = self.lock();
        now.trouble = None;
        now.looked = false;
        now.asked = ask;
        drop(now);
        self.wake.notify_one();
        (self.changed)();
    }
    /// Every link ends. `known`: there is still an application to connect as.
    fn let_go(&self, known: bool) {
        *self.lock() = Now { known, ..Default::default() };
    }
    fn order(&self, order: Order) -> Result<(), String> {
        self.lock().active().and_then(|link| link.orders.send(order).ok()).ok_or_else(|| NOT_NOW.into())
    }
    /// The Discord that counts, to be asked something.
    fn rpc(&self) -> Result<Rpc, String> {
        self.lock().active().and_then(|link| link.rpc.clone()).ok_or_else(|| NOT_NOW.into())
    }
    /// How much of the messages is to be seen from now on.
    fn show_messages(&self, shows: Shows) {
        let mut messages = lock(&self.messages);
        messages.show(shows);
        let wanted = messages.wanted();
        drop(messages);
        for link in self.lock().links.values() {
            let _ = link.orders.send(Order::Messages(wanted));
        }
        (self.changed)();
    }
    fn inbox(&self) -> (Reading, u64) {
        let reads = self.lock().active().map(|link| link.reads);
        let messages = lock(&self.messages);
        let standing = match reads {
            _ if !messages.wanted() => Reading::Off,
            None => Reading::Waiting,
            Some(Reads::NeedsOk) => Reading::NeedsOk,
            Some(Reads::Asking) => Reading::Asking,
            Some(Reads::Denied) => Reading::Denied,
            Some(Reads::Yes) => Reading::On,
        };
        (standing, messages.version)
    }
    fn shown(&self) -> (Shown, Option<String>) {
        let now = self.lock();
        if let Some(link) = now.active() {
            return (Shown { standing: Standing::On, voice: link.voice.clone(), ..Default::default() }, link.microphone.clone());
        }
        let standing = if now.links.values().any(|link| link.asks) {
            Standing::Asking
        } else if let Some(trouble) = now.trouble {
            trouble
        } else if !now.known {
            Standing::Off
        } else if now.links.is_empty() && now.looked {
            Standing::Closed
        } else {
            Standing::Connecting
        };
        let last = now.last.as_ref().filter(|(since, _)| since.elapsed() < STAYS).map(|(_, voice)| voice.clone());
        (Shown { standing, faded: last.is_some(), voice: last, ..Default::default() }, None)
    }
}

/// What the dashboard has of it.
#[derive(Default)]
pub(super) struct Discord {
    running: Mutex<Option<(Arc<Center>, AbortHandle)>>,
    page: Mutex<Page>,
}
#[derive(Default)]
struct Page {
    voice: Option<Channel<Shown>>,
    told: Option<Shown>,
    /// Listens, to this microphone.
    ear: Option<(Option<String>, Ear)>,
    talking: bool,
    old: bool,
    /// Whether the old Touch runs, once Discord has not taken something.
    rival: Option<bool>,
    /// As MYLE's own page knows it.
    standing: Standing,
    messages: Option<Channel<Inbox>>,
    told_messages: Option<(Reading, u64)>,
}
fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|p| p.into_inner())
}
impl Discord {
    fn center(&self) -> Option<Arc<Center>> {
        lock(&self.running).as_ref().map(|(center, _)| center.clone())
    }
    /// It goes on until `stop`, whether the dashboard is open or not.
    fn start(&self, app: &AppHandle) -> Arc<Center> {
        let mut running = lock(&self.running);
        if let Some((center, _)) = running.as_ref() {
            return center.clone();
        }
        let keys = Keys::at(file(KEYS), Box::new(Website::default()));
        let own = app.clone();
        let center = Center::new(keys, Volumes::at(file("volumes.json")), store::load().options.messages(), open_pipe, move || own.state::<Dashboard>().discord.tell(&own));
        let task = tauri::async_runtime::spawn(center.clone().run());
        *running = Some((center.clone(), task.inner().abort_handle()));
        center
    }
    pub(super) fn stop(&self) {
        // Its links end with the task that holds them.
        let ran = lock(&self.running).take();
        if let Some((center, task)) = ran {
            task.abort();
            center.let_go(false);
            center.volumes.save();
        }
        let mut page = lock(&self.page);
        (page.ear, page.talking, page.told) = (None, false, None);
    }
    /// The dashboard's window is gone.
    pub(super) fn window_closed(&self) {
        let mut page = lock(&self.page);
        (page.voice, page.told, page.ear, page.talking) = (None, None, None, false);
        (page.messages, page.told_messages) = (None, None);
        drop(page);
        if !store::load().options.keeps_volumes() {
            self.stop();
        }
    }
    /// Something is different, or may be: whoever wants to know is told, once.
    pub(super) fn tell(&self, app: &AppHandle) {
        // First the page, then what it is told: of two changes at once, the later one is told last.
        let mut page = lock(&self.page);
        let (mut shown, microphone) = self.center().map(|center| center.shown()).unwrap_or_default();
        let unheard = !shown.faded && shown.voice.as_ref().is_some_and(|voice| voice.channel.is_some() && (voice.me.muted || voice.me.deafened));
        if !unheard || page.voice.is_none() || life::resting() {
            (page.ear, page.talking) = (None, false);
        } else if page.ear.as_ref().is_none_or(|(device, _)| *device != microphone) {
            let own = app.clone();
            let ear = Ear::open(microphone.clone(), move |talking| own.state::<Dashboard>().discord.hears(&own, talking));
            (page.ear, page.talking) = (Some((microphone, ear)), false);
        }
        let refused = shown.voice.as_ref().is_some_and(|voice| voice.refused || voice.people.iter().any(|person| person.failed));
        if !refused {
            page.rival = None;
        } else if page.rival.is_none() {
            page.rival = Some(false);
            let own = app.clone();
            tauri::async_runtime::spawn_blocking(move || {
                if import::find().is_some_and(|old| old.runs()) {
                    let state = own.state::<Dashboard>();
                    lock(&state.discord.page).rival = Some(true);
                    state.discord.tell(&own);
                }
            });
        }
        (shown.talking, shown.old, shown.rival) = (page.talking, page.old && shown.standing == Standing::Off, page.rival == Some(true));
        let standing = shown.standing;
        if page.told.as_ref() != Some(&shown) && !life::resting() {
            if let Some(voice) = &page.voice {
                let _ = voice.send(shown.clone());
            }
            page.told = Some(shown);
        }
        if let Some(center) = self.center()
            && !life::resting()
        {
            let now = center.inbox();
            if page.told_messages != Some(now) {
                if let Some(messages) = &page.messages {
                    let _ = messages.send(Inbox { standing: now.0, list: lock(&center.messages).all() });
                }
                page.told_messages = Some(now);
            }
        }
        let changed = std::mem::replace(&mut page.standing, standing) != standing;
        drop(page);
        if changed {
            let _ = app.emit_to("main", CHANGED, ());
        }
    }
    fn hears(&self, app: &AppHandle, talking: bool) {
        lock(&self.page).talking = talking;
        self.tell(app);
    }
    fn order(&self, order: Order) -> Result<(), String> {
        self.center().ok_or(NOT_NOW)?.order(order)
    }
    fn rpc(&self) -> Result<Rpc, String> {
        self.center().ok_or(NOT_NOW)?.rpc()
    }
    /// Something was chosen on the dashboard.
    pub(super) fn chosen(&self, options: &store::Options) {
        if let Some(center) = self.center() {
            center.show_messages(options.messages());
        }
    }
    /// The old Touch's connection becomes MYLE's.
    async fn take_over(&self, app: &AppHandle) -> Result<(), String> {
        let old = blocking(|| import::find().and_then(|old| old.connection())).await?;
        let session = old.ok_or("The connection of the old Touch could not be read. Connect with your application ID and secret instead.")?;
        self.connect_as(app, session).await
    }
    async fn connect_as(&self, app: &AppHandle, session: Session) -> Result<(), String> {
        let center = self.start(app);
        center.keys.set(Some(session)).await?;
        lock(&center.messages).forget();
        center.let_go(true);
        let has_ok = center.keys.has_ok().await;
        center.again(!has_ok);
        Ok(())
    }
}
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|error| error.to_string())
}

/// MYLE has started. The volumes count also while the dashboard is closed, so the connection does not wait for it.
pub(super) fn begin(app: &AppHandle) {
    if owner(app) && store::load().options.keeps_volumes() && was_connected() {
        app.state::<Dashboard>().discord.start(app);
    }
}
fn file(name: &str) -> Option<PathBuf> {
    crate::storage::local_dir().ok().map(|folder| folder.join("internal").join(FOLDER).join(name))
}
fn was_connected() -> bool {
    file(KEYS).is_some_and(|file| file.exists())
}

/// The page is there, or there again, and wants to know who is in the channel: now, and whenever that changes.
#[tauri::command]
pub(crate) async fn touch_dashboard_voice(app: AppHandle, state: State<'_, Dashboard>, voice: Channel<Shown>) -> Result<(), String> {
    {
        let mut page = lock(&state.discord.page);
        (page.voice, page.told) = (Some(voice), None);
    }
    let known = state.discord.start(&app).keys.application().await.is_some();
    state.discord.tell(&app);
    if !known {
        let old = blocking(|| import::find().is_some_and(|old| old.has_connection())).await?;
        lock(&state.discord.page).old = old;
        state.discord.tell(&app);
    }
    Ok(())
}
#[tauri::command]
pub(crate) fn touch_dashboard_mute(state: State<'_, Dashboard>, on: bool) -> Result<(), String> {
    state.discord.order(Order::Mute(on))
}
#[tauri::command]
pub(crate) fn touch_dashboard_deafen(state: State<'_, Dashboard>, on: bool) -> Result<(), String> {
    state.discord.order(Order::Deafen(on))
}
#[tauri::command]
pub(crate) fn touch_dashboard_volume(state: State<'_, Dashboard>, person: String, percent: u16) -> Result<(), String> {
    state.discord.order(Order::Volume(person, percent))
}
#[tauri::command]
pub(crate) fn touch_dashboard_silence(state: State<'_, Dashboard>, person: String, on: bool) -> Result<(), String> {
    state.discord.order(Order::Silence(person, on))
}
#[tauri::command]
pub(crate) fn touch_dashboard_favourite(state: State<'_, Dashboard>, person: String, on: bool) -> Result<(), String> {
    state.discord.center().ok_or(NOT_NOW)?.volumes.set_favourite(&person, on);
    state.discord.order(Order::Show)
}
fn number(id: &str) -> Result<(), String> {
    if voice::is_number(id) { Ok(()) } else { Err("That is no channel of Discord's.".into()) }
}
fn said(failure: Failure) -> String {
    match failure {
        Failure::Refused(4005) => "That channel is not there any more.".into(),
        Failure::Slow => "Discord does not answer.".into(),
        Failure::Refused(_) => "Discord does not tell.".into(),
        Failure::Gone | Failure::Closed(_) => NOT_NOW.into(),
    }
}
/// The channels that are one tap away, and the servers with all the others.
#[derive(Serialize)]
pub(crate) struct Places {
    favourites: Vec<Place>,
    servers: Vec<Server>,
}
#[tauri::command]
pub(crate) async fn touch_dashboard_channels(state: State<'_, Dashboard>) -> Result<Places, String> {
    let (rpc, chosen) = (state.discord.rpc()?, store::load().channels);
    let (favourites, servers) = tokio::join!(channels::favourites(&rpc, &chosen), channels::servers(&rpc));
    if let Some(now) = channels::renamed(&chosen, &favourites) {
        // Chosen anew in the meantime, it stays as it was chosen.
        store::change(|settings| if settings.channels == chosen { settings.channels = now })?;
    }
    // The favourites are of use without the rest.
    let servers = servers.or_else(|failure| if favourites.is_empty() { Err(said(failure)) } else { Ok(Vec::new()) })?;
    Ok(Places { favourites, servers })
}
#[tauri::command]
pub(crate) async fn touch_dashboard_server(state: State<'_, Dashboard>, server: String) -> Result<Vec<Place>, String> {
    number(&server)?;
    channels::of_server(&state.discord.rpc()?, &server, &store::load().channels).await.map_err(said)
}
#[tauri::command]
pub(crate) async fn touch_dashboard_star(state: State<'_, Dashboard>, channel: String, on: bool) -> Result<(), String> {
    number(&channel)?;
    if !on {
        return store::change(|settings| settings.channels.retain(|one| one.id != channel));
    }
    let one = channels::favourite(&state.discord.rpc()?, &channel).await.map_err(said)?;
    if store::load().channels.len() >= MOST_FAVOURITES {
        return Err(format!("There is room for {MOST_FAVOURITES} favourites. Take one away first."));
    }
    store::change(|settings| if settings.channels.iter().all(|known| known.id != one.id) { settings.channels.push(one) })
}
/// `moves`: you are in another channel, and the button said that this one takes you out of it.
#[tauri::command]
pub(crate) fn touch_dashboard_join(state: State<'_, Dashboard>, channel: String, moves: bool) -> Result<(), String> {
    number(&channel)?;
    state.discord.order(Order::Go { channel: Some(channel), moves })
}
#[tauri::command]
pub(crate) fn touch_dashboard_leave(state: State<'_, Dashboard>) -> Result<(), String> {
    state.discord.order(Order::Go { channel: None, moves: false })
}
/// The page wants to know who writes to you: now, and whenever somebody does.
#[tauri::command]
pub(crate) fn touch_dashboard_messages(app: AppHandle, state: State<'_, Dashboard>, messages: Channel<Inbox>) {
    let mut page = lock(&state.discord.page);
    (page.messages, page.told_messages) = (Some(messages), None);
    drop(page);
    state.discord.tell(&app);
}
/// Discord asks the user whether MYLE may be told.
#[tauri::command]
pub(crate) fn touch_dashboard_read_messages(state: State<'_, Dashboard>) -> Result<(), String> {
    state.discord.order(Order::AskForMessages)
}
/// The one button in the place of Discord: it does whatever is missing.
#[tauri::command]
pub(crate) async fn touch_dashboard_connect(app: AppHandle, state: State<'_, Dashboard>) -> Result<(), String> {
    let center = state.discord.start(&app);
    let standing = center.shown().0.standing;
    match standing {
        Standing::Closed => {
            if trial().is_some() {
                return Err("A trial copy leaves Discord alone.".into());
            }
            // By way of Explorer, so that Discord gets no more rights than it always has.
            std::process::Command::new(crate::apps::process::explorer()).arg("discord://-/").spawn().map(drop).map_err(|error| error.to_string())
        }
        // What is missing has to be typed, in MYLE's own window.
        Standing::Off if lock(&state.discord.page).old => state.discord.take_over(&app).await,
        Standing::Off | Standing::WrongApplication => {
            crate::tray::show_window(&app);
            crate::boot::navigate(&app, "touch-dashboard");
            Ok(())
        }
        Standing::NeedsOk | Standing::Denied | Standing::Another => {
            center.again(true);
            Ok(())
        }
        Standing::NoInternet => {
            center.again(false);
            Ok(())
        }
        Standing::Connecting | Standing::Asking | Standing::On => Ok(()),
    }
}

/// For MYLE's own page.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Connection {
    /// There is an application to connect as. Without the dashboard, and with "Keep volumes when closed" off, it waits.
    known: bool,
    standing: Standing,
    /// As whom.
    name: Option<String>,
    old: Option<OldTouch>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OldTouch {
    connection: bool,
    /// It starts with Windows.
    starts: bool,
    runs: bool,
}
#[tauri::command]
pub(crate) async fn touch_dashboard_discord(app: AppHandle, state: State<'_, Dashboard>) -> Result<Connection, String> {
    // Asking does not connect: only a connection that there is already is looked at.
    begin(&app);
    let (known, shown) = match state.discord.center() {
        Some(center) => (center.keys.application().await.is_some(), center.shown().0),
        None => (was_connected(), Shown::default()),
    };
    let old = blocking(|| import::find().map(|old| OldTouch { connection: old.has_connection(), starts: old.starts, runs: old.runs() })).await?;
    Ok(Connection { known, standing: shown.standing, name: shown.voice.map(|voice| voice.me.name), old })
}
#[tauri::command]
pub(crate) async fn touch_dashboard_discord_connect(app: AppHandle, state: State<'_, Dashboard>, application: String, secret: String) -> Result<(), String> {
    state.discord.connect_as(&app, Session::new(&application, &secret)?).await
}
#[tauri::command]
pub(crate) async fn touch_dashboard_discord_use_old(app: AppHandle, state: State<'_, Dashboard>) -> Result<(), String> {
    state.discord.take_over(&app).await
}
/// Discord may ask for the user's yes once more.
#[tauri::command]
pub(crate) fn touch_dashboard_discord_ask(app: AppHandle, state: State<'_, Dashboard>) {
    state.discord.start(&app).again(true);
}
/// Nothing of it is left on this PC, except how loud everybody was.
#[tauri::command]
pub(crate) async fn touch_dashboard_discord_forget(app: AppHandle, state: State<'_, Dashboard>) -> Result<(), String> {
    let center = state.discord.start(&app);
    center.keys.set(None).await?;
    lock(&center.messages).forget();
    center.let_go(false);
    center.again(false);
    Ok(())
}
#[tauri::command(async)]
pub(crate) fn touch_dashboard_old_off() -> Result<(), String> {
    import::turn_off()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use super::keys::made_up::{MadeUp, session, tokens, tokens_for_messages};
    use super::link::fake::{Answers, general, serve};
    use super::rpc::peer::Peer;
    use super::voice::made_up;
    use super::*;

    type Events = mpsc::UnboundedSender<(&'static str, Value)>;
    type OneDiscord = (Arc<Mutex<Answers>>, Option<Events>);
    /// A PC on which Discords are opened and closed.
    #[derive(Default)]
    struct Pc {
        discords: Mutex<BTreeMap<u8, OneDiscord>>,
    }
    impl Pc {
        fn with(keys: Option<Session>, web: &MadeUp) -> (Arc<Self>, Arc<Center>) {
            let pc = Arc::new(Self::default());
            let (here, web, volumes) = (pc.clone(), web.clone(), Volumes::at(None));
            let center = Center::new(Keys::at(None, Box::new(web)), volumes, Shows::Names, move |index| here.pipe(index), || {});
            let runs = center.clone();
            tokio::spawn(async move {
                runs.keys.set(keys).await.unwrap();
                runs.run().await;
            });
            (pc, center)
        }
        fn pipe(&self, index: u8) -> Option<Box<dyn Pipe>> {
            let mut discords = lock(&self.discords);
            let (answers, tell) = discords.get_mut(&index)?;
            let (ours, peer) = Peer::pair();
            let (events, told) = mpsc::unbounded_channel();
            tokio::spawn(serve(peer, answers.clone(), told));
            *tell = Some(events);
            Some(Box::new(ours))
        }
        fn opens(&self, index: u8, channel: Value) -> Arc<Mutex<Answers>> {
            let answers = Arc::new(Mutex::new(Answers { user: "1", channel, ..Default::default() }));
            lock(&self.discords).insert(index, (answers.clone(), None));
            answers
        }
        fn closes(&self, index: u8) {
            lock(&self.discords).remove(&index);
        }
        fn says(&self, index: u8, event: &'static str, data: Value) {
            lock(&self.discords)[&index].1.as_ref().unwrap().send((event, data)).unwrap();
        }
        fn goes_to(&self, index: u8, channel: Value) {
            lock(&lock(&self.discords)[&index].0).channel = channel.clone();
            self.says(index, "VOICE_CHANNEL_SELECT", json!({ "channel_id": channel["id"] }));
        }
    }
    fn gaming() -> Value {
        json!({ "id": "11", "name": "Gaming", "voice_states": [made_up("1", "me", 100), made_up("5", "Sofia", 100)] })
    }
    fn times(answers: &Mutex<Answers>, command: &str) -> usize {
        lock(answers).asked.iter().filter(|question| question["cmd"] == command).count()
    }
    fn place(shown: &Shown) -> Option<&str> {
        shown.voice.as_ref()?.channel.as_deref()
    }
    async fn until(center: &Center, what: &str, is_so: impl Fn(&Shown) -> bool) -> Shown {
        for _ in 0..6000 {
            let (shown, _) = center.shown();
            if is_so(&shown) {
                return shown;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("never: {what}; it is {:?}", center.shown().0);
    }
    async fn is(center: &Center, standing: Standing) -> Shown {
        until(center, &format!("{standing:?}"), |shown| shown.standing == standing).await
    }

    #[tokio::test(start_paused = true)]
    async fn it_connects_by_itself_when_discord_opens_and_the_friends_wait_faded_while_it_restarts() {
        let (pc, center) = Pc::with(Some(session(Some("one"), 90_000)), &MadeUp::default());
        is(&center, Standing::Closed).await;
        pc.opens(0, general());
        let before = Instant::now();
        let shown = is(&center, Standing::On).await;
        assert!(before.elapsed() <= LOOK_EVERY + Duration::from_millis(200) && place(&shown) == Some("General"));

        pc.closes(0);
        let shown = until(&center, "faded", |shown| shown.faded).await;
        assert_eq!((shown.standing, place(&shown)), (Standing::Closed, Some("General")));
        assert!(center.order(Order::Mute(true)).is_err(), "nobody is there to take it");
        pc.opens(0, gaming());
        let shown = is(&center, Standing::On).await;
        assert_eq!((shown.faded, place(&shown)), (false, Some("Gaming")));

        pc.closes(0);
        until(&center, "faded again", |shown| shown.faded).await;
        let before = Instant::now();
        let shown = until(&center, "over", |shown| shown.voice.is_none()).await;
        assert!(before.elapsed() >= STAYS - Duration::from_millis(100) && !shown.faded && shown.standing == Standing::Closed);
    }
    #[tokio::test(start_paused = true)]
    async fn of_two_discords_the_one_with_you_in_a_channel_counts() {
        let (pc, center) = Pc::with(Some(session(Some("one"), 90_000)), &MadeUp::default());
        let (first, second) = (pc.opens(0, Value::Null), pc.opens(3, general()));
        until(&center, "the one with a channel", |shown| place(shown) == Some("General")).await;
        center.order(Order::Mute(true)).unwrap();
        until(&center, "muted there", |shown| shown.voice.as_ref().is_some_and(|voice| voice.me.muted)).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!((times(&first, "SET_VOICE_SETTINGS"), times(&second, "SET_VOICE_SETTINGS")), (0, 1));
        // You go into a channel with the other one, too.
        pc.goes_to(0, gaming());
        until(&center, "the later one", |shown| place(shown) == Some("Gaming")).await;
        pc.goes_to(0, json!({}));
        until(&center, "back to the first", |shown| place(shown) == Some("General")).await;
        // One that closes takes nothing with it.
        pc.closes(3);
        let shown = until(&center, "in none", |shown| place(shown).is_none()).await;
        assert_eq!((shown.standing, shown.faded), (Standing::On, false));
    }
    #[tokio::test(start_paused = true)]
    async fn only_one_discord_asks_for_the_ok_and_only_when_the_user_wants_it() {
        let web = MadeUp::default();
        *web.answers.lock().unwrap() = vec![tokens("one")];
        let (pc, center) = Pc::with(Some(session(None, 0)), &web);
        let (first, second) = (pc.opens(0, general()), pc.opens(1, Value::Null));
        let asked = || times(&first, "AUTHORIZE") + times(&second, "AUTHORIZE");
        is(&center, Standing::NeedsOk).await;
        tokio::time::sleep(Duration::from_secs(60)).await;
        assert_eq!((asked(), center.shown().0.standing), (0, Standing::NeedsOk), "never by itself");

        lock(&first).refuses.insert("AUTHORIZE", 1);
        center.again(true);
        is(&center, Standing::Denied).await;
        tokio::time::sleep(Duration::from_secs(60)).await;
        assert_eq!((asked(), center.shown().0.standing), (1, Standing::Denied), "a no is a no");
        center.again(true);
        is(&center, Standing::On).await;
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(asked(), 2);
        assert_eq!(times(&second, "GET_VOICE_SETTINGS"), 1, "the other one comes in with the same yes");
    }
    #[tokio::test(start_paused = true)]
    async fn another_connection_ends_the_one_before_whatever_it_was_doing() {
        let web = MadeUp::default();
        let (pc, center) = Pc::with(Some(session(None, 0)), &web);
        let discord = pc.opens(0, general());
        lock(&discord).ignores.insert("AUTHORIZE", 1);
        center.again(true);
        is(&center, Standing::Asking).await;
        // While Discord still asks, the user takes over the old connection.
        center.keys.set(Some(session(Some("old"), 90_000))).await.unwrap();
        center.let_go(true);
        center.again(false);
        is(&center, Standing::On).await;
        tokio::time::sleep(Duration::from_secs(300)).await;
        assert_eq!((center.shown().0.standing, center.keys.has_ok().await), (Standing::On, true), "and what comes of the question is of no interest");

        center.keys.set(None).await.unwrap();
        center.let_go(false);
        center.again(false);
        is(&center, Standing::Off).await;
        tokio::time::sleep(Duration::from_secs(10)).await;
        assert_eq!(center.shown().0, Shown::default());
    }
    #[tokio::test(start_paused = true)]
    async fn a_message_is_told_once_and_only_as_much_of_it_as_you_chose() {
        let (pc, center) = Pc::with(Some(session(Some("one"), 90_000)), &MadeUp::default());
        let both = [0, 1].map(|index| pc.opens(index, general()));
        both.iter().for_each(|discord| lock(discord).scopes = json!(keys::FOR_MESSAGES));
        is(&center, Standing::On).await;
        tokio::time::sleep(Duration::from_secs(3)).await;
        assert_eq!(center.inbox().0, Reading::On);
        [0, 1].iter().for_each(|index| pc.says(*index, "NOTIFICATION_CREATE", messages::made_up("1", "Maria", "a secret")));
        tokio::time::sleep(Duration::from_millis(100)).await;
        let told = serde_json::to_value(lock(&center.messages).all()).unwrap();
        assert_eq!((told.as_array().unwrap().len(), &told[0]["title"], &told[0]["words"]), (1, &json!("Maria (#general)"), &Value::Null));

        center.show_messages(Shows::Nothing);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(center.inbox().0 == Reading::Off && lock(&center.messages).all().is_empty());
        for discord in &both {
            assert!(lock(discord).asked.iter().any(|asked| asked["cmd"] == "UNSUBSCRIBE" && asked["evt"] == "NOTIFICATION_CREATE"), "Discord does not even tell MYLE");
        }
    }
    #[tokio::test(start_paused = true)]
    async fn after_the_ok_for_the_messages_it_goes_on_by_itself() {
        let web = MadeUp::default();
        let (pc, center) = Pc::with(Some(session(Some("one"), 90_000)), &web);
        let discord = pc.opens(0, general());
        is(&center, Standing::On).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(center.inbox().0, Reading::NeedsOk);
        *web.answers.lock().unwrap() = vec![tokens_for_messages("more")];
        center.order(Order::Mute(true)).unwrap();
        until(&center, "muted", |shown| shown.voice.as_ref().is_some_and(|voice| voice.me.muted)).await;
        center.order(Order::AskForMessages).unwrap();
        let before = Instant::now();
        while center.inbox().0 != Reading::On {
            assert!(before.elapsed() < Duration::from_secs(1), "{:?}", center.inbox().0);
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let shown = is(&center, Standing::On).await;
        assert_eq!((place(&shown), times(&discord, "AUTHORIZE"), center.keys.token().await.as_deref()), (Some("General"), 1, Ok("access-more")));
        // This Discord has forgotten the mute together with the link.
        assert!(shown.voice.unwrap().me.muted && times(&discord, "SET_VOICE_SETTINGS") == 2);
    }
    #[tokio::test(start_paused = true)]
    async fn a_discord_that_shuts_the_door_is_knocked_at_less_and_less() {
        let (pc, center) = Pc::with(Some(session(Some("one"), 90_000)), &MadeUp::default());
        let discord = pc.opens(0, general());
        lock(&discord).refuses.insert("HANDSHAKE", 1000);
        tokio::time::sleep(Duration::from_secs(300)).await;
        let knocked = times(&discord, "HANDSHAKE");
        assert!((10..=16).contains(&knocked), "{knocked} times in five minutes");
        // As soon as the user wants it, there is no waiting.
        lock(&discord).refuses.clear();
        center.again(false);
        let before = Instant::now();
        is(&center, Standing::On).await;
        assert!(before.elapsed() < Duration::from_millis(200));
    }
    #[tokio::test(start_paused = true)]
    async fn a_trouble_goes_with_the_discord_that_made_it() {
        let web = MadeUp::default();
        let (pc, center) = Pc::with(Some(session(Some("one"), 90_000)), &web);
        lock(&pc.opens(0, general())).user = "2";
        is(&center, Standing::Another).await;
        pc.closes(0);
        is(&center, Standing::Closed).await;
        // Without the internet a token that has ended cannot be had anew. It is tried again by itself.
        center.keys.set(Some(session(Some("ended"), 0))).await.unwrap();
        pc.opens(0, general());
        is(&center, Standing::NoInternet).await;
        *web.answers.lock().unwrap() = vec![tokens("new")];
        is(&center, Standing::On).await;
        // An application that is gone is only the user's to change: Discord's website is not asked over and over.
        pc.closes(0);
        is(&center, Standing::Closed).await;
        center.keys.set(Some(session(Some("ended"), 0))).await.unwrap();
        *web.answers.lock().unwrap() = vec![Some((401, json!({ "error": "invalid_client" })))];
        pc.opens(0, general());
        is(&center, Standing::WrongApplication).await;
        let before = web.asked.lock().unwrap().len();
        tokio::time::sleep(Duration::from_secs(600)).await;
        assert_eq!((web.asked.lock().unwrap().len(), center.shown().0.standing), (before, Standing::WrongApplication));
    }
}
