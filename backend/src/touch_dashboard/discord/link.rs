//! One Discord on this PC: signed in to, kept up to date, and told what was
//! changed here. What was changed shows at once; a change that Discord does
//! not take is tried once more, and then only that one goes back.
use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio::time::Instant;
use super::keys::{self, Keys, Trouble};
use super::messages::Message;
use super::rpc::{Event, Failure, Pipe, Rpc};
use super::voice::{LOUDEST, Room, Sound, Stuck, Voice, Why, loudness};
use super::volumes::Volumes;

const ALWAYS: [&str; 4] = ["VOICE_CHANNEL_SELECT", "VOICE_SETTINGS_UPDATE", "VOICE_CONNECTION_STATUS", "CURRENT_USER_UPDATE"];
/// These are asked for one channel.
const IN_A_CHANNEL: [&str; 5] = ["VOICE_STATE_CREATE", "VOICE_STATE_UPDATE", "VOICE_STATE_DELETE", "SPEAKING_START", "SPEAKING_STOP"];
/// So long the user has to answer Discord's question.
const FOR_THE_OK: Duration = Duration::from_secs(120);
/// Between two changes for one person, however fast a finger is.
const BETWEEN: Duration = Duration::from_millis(40);
const ONCE_MORE_AFTER: Duration = Duration::from_millis(300);
/// So long the page says that a change was not taken.
const SAID_FOR: Duration = Duration::from_secs(4);
const LOOK_AT_THE_KEYS: Duration = Duration::from_secs(5 * 60);
const MESSAGES: &str = "NOTIFICATION_CREATE";
/// So many seconds Discord itself has to get into a channel, and so long after its yes you have to be there.
const GET_IN: u64 = 5;
const BE_THERE: Duration = Duration::from_millis(1200);

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Order {
    Mute(bool),
    Deafen(bool),
    Volume(String, u16),
    Silence(String, bool),
    /// Something else that the page shows has changed: who is a favourite.
    Show,
    /// Into this channel, or out of the one you are in. `moves`: you are in another one, and want to leave it for this.
    Go { channel: Option<String>, moves: bool },
    /// Whether to be told who writes to you.
    Messages(bool),
    /// Discord may ask the user whether MYLE may be told.
    AskForMessages,
}
/// Whether Discord tells MYLE who writes to you.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Reads {
    /// That needs an OK of its own.
    #[default]
    NeedsOk,
    Asking,
    Denied,
    Yes,
}
#[derive(Clone)]
pub(super) enum News {
    /// Discord asks the user whether MYLE may.
    Asking,
    /// Signed in: other questions may be asked now, too.
    Ready(Rpc),
    Voice(Voice, Option<String>),
    Reads(Reads),
    Message(Message),
}
/// Why there is no link any more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    /// Discord was closed, or lost its patience. A new try may do.
    Gone,
    NeedsOk,
    /// The user said no, or nothing.
    Denied,
    /// Somebody else is signed in to this Discord.
    Another,
    WrongApplication,
    NoInternet,
    /// There is a better key: it begins anew with that, at once.
    Again,
}
impl From<Trouble> for End {
    fn from(trouble: Trouble) -> Self {
        match trouble {
            Trouble::NeedsOk => Self::NeedsOk,
            Trouble::WrongApplication => Self::WrongApplication,
            Trouble::NoInternet => Self::NoInternet,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Start {
    /// The user is there and has just asked for it, so Discord may ask them.
    pub(super) approve: bool,
    /// The user wants to see who writes to them.
    pub(super) messages: bool,
    /// Muted and deafened, as they were with the link a moment ago. Discord may forget with a link what that one has
    /// changed, and nobody should be heard again without knowing it.
    pub(super) own: Option<(bool, bool)>,
}
/// Until the pipe ends, or `orders` does.
pub(super) async fn run(pipe: impl Pipe, keys: Arc<Keys>, start: Start, mut orders: mpsc::UnboundedReceiver<Order>, volumes: Arc<Volumes>, tell: impl Fn(News) + Send) -> End {
    let Some(application) = keys.application().await else { return End::NeedsOk };
    let (rpc, mut events, ready) = match Rpc::open(pipe, &application).await {
        Ok(open) => open,
        // Its own numbers for "invalid client ID": as it closes, and as it answers.
        Err(Failure::Closed(4000) | Failure::Refused(4007)) => return End::WrongApplication,
        Err(_) => return End::Gone,
    };
    let (token, signed_in) = match sign_in(&rpc, &keys, &application, &ready, start.approve, &tell).await {
        Ok(signed_in) => signed_in,
        Err(end) => return end,
    };
    let mut link = Link::new(rpc.clone(), volumes, token);
    if !link.room.signed_in(&signed_in["user"]) {
        return End::Gone;
    }
    keys.belongs_to(signed_in["user"]["id"].as_str().unwrap_or_default()).await;
    if signed_in["scopes"].as_array().is_some_and(|all| all.iter().any(|one| one == keys::READS_MESSAGES)) {
        link.reads = Reads::Yes;
    }
    tell(News::Ready(rpc));
    link.as_before = start.own;
    link.begin(start.messages);
    let mut look = tokio::time::interval_at(Instant::now() + LOOK_AT_THE_KEYS, LOOK_AT_THE_KEYS);
    look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let (mut told, mut told_reads) = (None, None);
    loop {
        if told_reads != Some(link.reads) {
            told_reads = Some(link.reads);
            tell(News::Reads(link.reads));
        }
        let due = link.due();
        let end = tokio::select! {
            event = events.recv() => match event {
                Some(event) => link.heard(event),
                None => Some(End::Gone),
            },
            Some(Ok((job, answer))) = link.jobs.join_next() => link.done(job, answer),
            order = orders.recv() => match order {
                Some(Order::AskForMessages) => link.ask_for_messages(&keys, &application),
                Some(order) => link.order(order),
                None => Some(End::Gone),
            },
            () = tokio::time::sleep_until(due.unwrap_or_else(Instant::now)), if due.is_some() => None,
            _ = look.tick() => link.look_at(&keys),
        };
        if let Some(end) = end {
            return end;
        }
        link.send_what_waits();
        link.messages.drain(..).for_each(|message| tell(News::Message(message)));
        let now = link.shows();
        if now.is_some() && now != told {
            tell(News::Voice(now.clone().unwrap_or_default(), link.room.microphone.clone()));
            told = now;
        }
    }
}

/// Gives the token that Discord took, and what it says of it: whose it is, and what it is good for.
async fn sign_in(rpc: &Rpc, keys: &Keys, application: &str, ready: &Value, approve: bool, tell: &impl Fn(News)) -> Result<(String, Value), End> {
    if keys.is_for_another(ready["user"]["id"].as_str().unwrap_or_default()).await && ready["user"]["id"].is_string() {
        if !approve {
            return Err(End::Another);
        }
        keys.lost_ok().await;
    }
    let mut token = match keys.token().await {
        Err(Trouble::NeedsOk) if approve => {
            tell(News::Asking);
            let question = json!({ "client_id": application, "scopes": keys::FOR });
            let code = match rpc.ask_user("AUTHORIZE", question, FOR_THE_OK).await {
                Ok(data) => data["code"].as_str().unwrap_or_default().to_owned(),
                Err(Failure::Refused(4007)) => return Err(End::WrongApplication),
                Err(Failure::Refused(_) | Failure::Slow) => return Err(End::Denied),
                Err(_) => return Err(End::Gone),
            };
            keys.approved(&code, &keys::FOR).await?
        }
        token => token?,
    };
    for first in [true, false] {
        match authenticate(rpc, &token).await {
            Ok(data) => return Ok((token, data)),
            // It can have been taken back, or used up by another program.
            Err(Failure::Refused(_)) if first => {
                token = match keys.instead_of(&token).await {
                    Err(Trouble::NeedsOk) => break,
                    token => token?,
                };
            }
            Err(Failure::Refused(_)) => break,
            Err(_) => return Err(End::Gone),
        }
    }
    keys.lost_ok().await;
    Err(End::NeedsOk)
}
fn authenticate(rpc: &Rpc, token: &str) -> impl Future<Output = Result<Value, Failure>> + Send + 'static {
    rpc.ask("AUTHENTICATE", json!({ "access_token": token }))
}

/// What an answer is for.
enum Job {
    Nothing,
    Settings,
    /// In which try to follow the user from channel to channel.
    Channel(u64),
    Server(u64),
    /// The how manieth change of mute and deafen, and what it was.
    Own(u64, Value),
    Person(String),
    Key(String),
    /// The how manieth way into another channel, or out: Discord's answer, and where the user is a moment later.
    Go(u64),
    There(u64),
    /// The OK for the messages, and the key that came of it.
    Messages,
}
/// On the way into a channel, or out of one.
struct Way {
    number: u64,
    to: Option<String>,
}
/// What somebody is to sound like, until Discord says that they do.
struct Wanted {
    sound: Sound,
    /// On its way.
    sent: Option<Sound>,
    /// Not before.
    after: Instant,
    failed_once: bool,
    /// By the user, just now. Otherwise it is what they chose some day.
    now: bool,
}
struct Link {
    rpc: Rpc,
    token: String,
    volumes: Arc<Volumes>,
    room: Room,
    jobs: JoinSet<(Job, Result<Value, Failure>)>,
    round: u64,
    /// The channel whose events are asked for.
    follows: Option<String>,
    /// The first answers are here. Until then there is nothing to show.
    knows_settings: bool,
    knows_place: bool,
    wanted: HashMap<String, Wanted>,
    /// When something was last sent for somebody.
    sent: HashMap<String, Instant>,
    failed: HashMap<String, Instant>,
    mute: Option<bool>,
    deafen: Option<bool>,
    as_before: Option<(bool, bool)>,
    own: u64,
    refused: Option<Instant>,
    ways: u64,
    way: Option<Way>,
    stuck: Option<(Stuck, Instant)>,
    reads: Reads,
    /// Asked for, and Discord tells.
    told_of_messages: bool,
    messages: Vec<Message>,
}
impl Link {
    fn new(rpc: Rpc, volumes: Arc<Volumes>, token: String) -> Self {
        Self {
            rpc, token, volumes,
            room: Room::default(),
            jobs: JoinSet::new(),
            round: 0,
            follows: None,
            knows_settings: false,
            knows_place: false,
            wanted: HashMap::new(),
            sent: HashMap::new(),
            failed: HashMap::new(),
            mute: None,
            deafen: None,
            as_before: None,
            own: 0,
            refused: None,
            ways: 0,
            way: None,
            stuck: None,
            reads: Reads::NeedsOk,
            told_of_messages: false,
            messages: Vec::new(),
        }
    }
    fn job(&mut self, job: Job, answer: impl Future<Output = Result<Value, Failure>> + Send + 'static) {
        self.jobs.spawn(async move { (job, answer.await) });
    }
    fn begin(&mut self, messages: bool) {
        self.read(messages);
        for event in ALWAYS {
            self.job(Job::Nothing, self.rpc.subscribe(event, json!({})));
        }
        self.job(Job::Settings, self.rpc.ask("GET_VOICE_SETTINGS", json!({})));
        self.job(Job::Channel(0), self.rpc.ask("GET_SELECTED_VOICE_CHANNEL", json!({})));
    }

    /// To be told of messages, or not any more.
    fn read(&mut self, wanted: bool) {
        if wanted == self.told_of_messages || self.reads != Reads::Yes {
            return;
        }
        self.told_of_messages = wanted;
        if wanted {
            self.job(Job::Nothing, self.rpc.subscribe(MESSAGES, json!({})));
        } else {
            self.job(Job::Nothing, self.rpc.unsubscribe(MESSAGES, json!({})));
        }
    }
    fn ask_for_messages(&mut self, keys: &Arc<Keys>, application: &str) -> Option<End> {
        if matches!(self.reads, Reads::Yes | Reads::Asking) {
            return None;
        }
        self.reads = Reads::Asking;
        let question = json!({ "client_id": application, "scopes": keys::FOR_MESSAGES });
        let (keys, answer) = (keys.clone(), self.rpc.ask_user("AUTHORIZE", question, FOR_THE_OK));
        self.job(Job::Messages, async move {
            let code = answer.await?["code"].as_str().unwrap_or_default().to_owned();
            // Whatever is wrong with it, the OK from before is as good as ever.
            keys.approved(&code, &keys::FOR_MESSAGES).await.map(|_| Value::Null).map_err(|_| Failure::Refused(0))
        });
        None
    }
    fn go(&mut self, channel: Option<String>, moves: bool) {
        let same = channel == self.follows;
        // Already there, or on the way.
        if same || self.way.as_ref().is_some_and(|way| way.to == channel) {
            return;
        }
        self.ways += 1;
        self.stuck = None;
        let mut what = json!({ "channel_id": channel, "timeout": GET_IN });
        // Only with the user's word: Discord says no otherwise, and that is right.
        if moves && channel.is_some() {
            what["force"] = json!(true);
        }
        self.way = Some(Way { number: self.ways, to: channel });
        self.job(Job::Go(self.ways), self.rpc.ask("SELECT_VOICE_CHANNEL", what));
    }
    fn led_nowhere(&mut self, why: Why) {
        if let Some(way) = self.way.take() {
            self.stuck = Some((Stuck { channel: way.to, why }, Instant::now() + SAID_FOR));
        }
    }

    /// The user is in this channel now, or in none.
    fn go_to(&mut self, channel: Option<&str>) {
        if let Some(before) = std::mem::replace(&mut self.follows, channel.map(str::to_owned)) {
            for event in IN_A_CHANNEL {
                self.job(Job::Nothing, self.rpc.unsubscribe(event, json!({ "channel_id": before })));
            }
        }
        self.room.leave();
        self.wanted.clear();
        self.failed.clear();
        self.round += 1;
        let Some(channel) = channel else { return };
        // First to be told of every change, then to be told who is there: nobody is missed in between.
        for event in IN_A_CHANNEL {
            self.job(Job::Nothing, self.rpc.subscribe(event, json!({ "channel_id": channel })));
        }
        self.job(Job::Channel(self.round), self.rpc.ask("GET_SELECTED_VOICE_CHANNEL", json!({})));
    }
    fn heard(&mut self, Event { name, data }: Event) -> Option<End> {
        match name.as_str() {
            "VOICE_CHANNEL_SELECT" => {
                let channel = data["channel_id"].as_str();
                if self.way.as_ref().is_some_and(|way| way.to.as_deref() == channel) {
                    self.way = None;
                }
                if channel != self.follows.as_deref() {
                    self.go_to(channel);
                    // Nowhere is a place, too.
                    self.knows_place |= channel.is_none();
                }
            }
            "VOICE_SETTINGS_UPDATE" => self.room.settings(&data),
            "VOICE_CONNECTION_STATUS" => self.room.connection(&data),
            "CURRENT_USER_UPDATE" if !self.room.renamed(&data) => return Some(End::Another),
            "VOICE_STATE_CREATE" | "VOICE_STATE_UPDATE" => match self.room.arrived(&data) {
                Some((id, None)) => self.meet(&id),
                // Changed in Discord itself: that is the latest wish.
                Some((id, Some(before))) if !self.wanted.contains_key(&id) => {
                    if let Some(sound) = self.room.sound(&id).filter(|sound| *sound != before) {
                        self.volumes.follow(&id, sound);
                    }
                }
                _ => {}
            },
            "VOICE_STATE_DELETE" => {
                if let Some(id) = self.room.left(&data) {
                    self.wanted.remove(&id);
                    self.failed.remove(&id);
                }
            }
            "SPEAKING_START" => self.room.speaks(&data, true),
            "SPEAKING_STOP" => self.room.speaks(&data, false),
            MESSAGES if self.told_of_messages => self.messages.extend(Message::from(&data)),
            _ => {}
        }
        None
    }
    fn done(&mut self, job: Job, answer: Result<Value, Failure>) -> Option<End> {
        match (job, answer) {
            (_, Err(Failure::Gone | Failure::Closed(_))) => return Some(End::Gone),
            (Job::Settings, answer) => {
                self.knows_settings = true;
                self.room.settings(&answer.unwrap_or_default());
                let me = self.room.show(None, None).me;
                if let Some((mute, deafen)) = self.as_before.take().filter(|before| *before != (me.muted, me.deafened)) {
                    self.change_own(Some(mute), Some(deafen));
                }
            }
            (Job::Channel(round), answer) if round == self.round => {
                let channel = answer.unwrap_or_default();
                match channel["id"].as_str() {
                    // The first time it only says where the user is.
                    Some(id) if round == 0 => self.go_to(Some(id)),
                    id => {
                        self.knows_place = true;
                        self.entered(&channel, id.is_some());
                    }
                }
            }
            (Job::Server(round), Ok(data)) if round == self.round => self.room.server = data["name"].as_str().map(str::to_owned),
            (Job::Own(number, asked), answer) => {
                match &answer {
                    Ok(data) => {
                        self.room.settings(&asked);
                        self.room.settings(data);
                    }
                    Err(_) if number == self.own => self.refused = Some(Instant::now() + SAID_FOR),
                    Err(_) => {}
                }
                if number == self.own {
                    (self.mute, self.deafen) = (None, None);
                }
            }
            (Job::Person(id), answer) => self.person(&id, answer),
            (Job::Key(token), Ok(_)) => self.token = token,
            // With the new key it begins anew.
            (Job::Key(_), Err(_)) => return Some(End::Again),
            (Job::Messages, Ok(_)) => return Some(End::Again),
            (Job::Messages, Err(_)) => self.reads = Reads::Denied,
            (Job::Go(number), answer) if self.way.as_ref().is_some_and(|way| way.number == number) => match answer {
                // Its yes is not yet being there: into a full channel it says yes as well.
                Ok(_) => {
                    let where_to = self.rpc.clone();
                    self.job(Job::There(number), async move {
                        tokio::time::sleep(BE_THERE).await;
                        where_to.ask("GET_SELECTED_VOICE_CHANNEL", json!({})).await
                    });
                }
                Err(Failure::Refused(4005)) => self.led_nowhere(Why::Gone),
                Err(Failure::Refused(4006)) => self.led_nowhere(Why::Forbidden),
                Err(Failure::Refused(5003)) => self.led_nowhere(Why::Elsewhere),
                Err(Failure::Refused(5001) | Failure::Slow) => self.led_nowhere(Why::NotIn),
                Err(_) => self.led_nowhere(Why::Refused),
            },
            (Job::There(number), answer) if self.way.as_ref().is_some_and(|way| way.number == number) => {
                let is = answer.unwrap_or_default()["id"].as_str().map(str::to_owned);
                if self.way.as_ref().is_some_and(|way| way.to == is) {
                    self.way = None;
                    if is != self.follows {
                        self.go_to(is.as_deref());
                    }
                } else {
                    self.led_nowhere(Why::NotIn);
                }
            }
            _ => {}
        }
        None
    }
    fn entered(&mut self, channel: &Value, somewhere: bool) {
        if !somewhere {
            return self.room.leave();
        }
        self.room.enter(channel);
        for id in self.room.people().cloned().collect::<Vec<_>>() {
            self.meet(&id);
        }
        if let Some(server) = channel["guild_id"].as_str() {
            self.job(Job::Server(self.round), self.rpc.ask("GET_GUILD", json!({ "guild_id": server, "timeout": 5 })));
        }
    }

    /// Somebody is there who was not: as loud as they were chosen to be.
    fn meet(&mut self, id: &str) {
        if let Some(sound) = self.volumes.of(id).filter(|sound| self.room.sound(id) != Some(*sound)) {
            self.want(id, false, |wanted| *wanted = sound);
        }
    }
    fn order(&mut self, order: Order) -> Option<End> {
        match order {
            // As in Discord: whoever turns the microphone on wants to hear again, too.
            Order::Mute(on) => {
                let deafened = self.room.show(self.mute, self.deafen).me.deafened;
                self.change_own(Some(on), (!on && deafened).then_some(false));
            }
            Order::Deafen(on) => self.change_own(None, Some(on)),
            Order::Volume(id, volume) => self.want(&id, true, |sound| sound.volume = volume.min(LOUDEST)),
            Order::Silence(id, on) => self.want(&id, true, |sound| sound.silenced = on),
            Order::Go { channel, moves } => self.go(channel, moves),
            Order::Messages(wanted) => self.read(wanted),
            Order::Show | Order::AskForMessages => {}
        }
        None
    }
    fn change_own(&mut self, mute: Option<bool>, deafen: Option<bool>) {
        let mut what = json!({});
        for (name, on) in [("mute", mute), ("deaf", deafen)] {
            if let Some(on) = on {
                what[name] = json!(on);
            }
        }
        (self.mute, self.deafen) = (mute.or(self.mute), deafen.or(self.deafen));
        self.refused = None;
        self.own += 1;
        self.job(Job::Own(self.own, what.clone()), self.rpc.ask("SET_VOICE_SETTINGS", what));
    }
    fn want(&mut self, id: &str, now: bool, change: impl FnOnce(&mut Sound)) {
        let Some(is) = self.room.sound(id) else { return };
        let after = self.sent.get(id).map_or_else(Instant::now, |sent| *sent + BETWEEN);
        let wanted = self.wanted.entry(id.to_owned()).or_insert(Wanted { sound: is, sent: None, after, failed_once: false, now });
        change(&mut wanted.sound);
        wanted.now |= now;
        wanted.failed_once = false;
        self.failed.remove(id);
    }
    /// Only the latest wish goes out, one at a time for each person.
    fn send_what_waits(&mut self) {
        let now = Instant::now();
        self.failed.retain(|_, until| *until > now);
        self.refused = self.refused.filter(|until| *until > now);
        self.stuck.take_if(|(_, until)| *until <= now);
        for (id, wanted) in self.wanted.iter_mut().filter(|(_, wanted)| wanted.sent.is_none() && wanted.after <= now) {
            let Sound { volume, silenced } = wanted.sound;
            wanted.sent = Some(wanted.sound);
            self.sent.insert(id.clone(), now);
            let answer = self.rpc.ask("SET_USER_VOICE_SETTINGS", json!({ "user_id": id, "volume": volume, "mute": silenced }));
            let job = Job::Person(id.clone());
            self.jobs.spawn(async move { (job, answer.await) });
        }
    }
    fn person(&mut self, id: &str, answer: Result<Value, Failure>) {
        // Gone in the meantime, or not in this channel any more.
        let Some(wanted) = self.wanted.get_mut(id) else { return };
        let Some(sent) = wanted.sent.take() else { return };
        match answer {
            Ok(data) => {
                let volume = data["volume"].as_f64().map_or(sent.volume, loudness);
                self.room.sounds(id, Sound { volume, silenced: data["mute"].as_bool().unwrap_or(sent.silenced) });
                if wanted.sound == sent {
                    if wanted.now {
                        self.volumes.choose(id, sent);
                    }
                    self.wanted.remove(id);
                } else {
                    wanted.after = self.sent.get(id).map_or_else(Instant::now, |sent| *sent + BETWEEN);
                }
            }
            Err(_) if !wanted.failed_once => {
                wanted.failed_once = true;
                wanted.after = Instant::now() + ONCE_MORE_AFTER;
            }
            Err(_) => {
                if wanted.now {
                    self.failed.insert(id.to_owned(), Instant::now() + SAID_FOR);
                }
                self.wanted.remove(id);
            }
        }
    }
    /// When something has to be done without anybody saying so.
    fn due(&self) -> Option<Instant> {
        let waits = self.wanted.values().filter(|wanted| wanted.sent.is_none()).map(|wanted| wanted.after);
        waits.chain(self.failed.values().copied()).chain(self.refused).chain(self.stuck.as_ref().map(|(_, until)| *until)).min()
    }
    fn look_at(&mut self, keys: &Arc<Keys>) -> Option<End> {
        let (keys, rpc, before) = (keys.clone(), self.rpc.clone(), self.token.clone());
        self.jobs.spawn(async move {
            match keys.token().await {
                Ok(token) if token != before => {
                    let answer = authenticate(&rpc, &token).await;
                    (Job::Key(token), answer)
                }
                _ => (Job::Nothing, Ok(Value::Null)),
            }
        });
        None
    }

    /// `None` until it is known where the user is.
    fn shows(&self) -> Option<Voice> {
        if !(self.knows_settings && self.knows_place) {
            return None;
        }
        let mut voice = self.room.show(self.mute, self.deafen);
        voice.refused = self.refused.is_some();
        voice.going = self.way.as_ref().and_then(|way| way.to.clone());
        voice.leaving = self.way.as_ref().is_some_and(|way| way.to.is_none());
        voice.stuck = self.stuck.as_ref().map(|(stuck, _)| stuck.clone());
        for person in &mut voice.people {
            if let Some(wanted) = self.wanted.get(&person.id) {
                (person.volume, person.silenced) = (wanted.sound.volume, wanted.sound.silenced);
            }
            person.failed = self.failed.contains_key(&person.id);
            person.favourite = self.volumes.is_favourite(&person.id);
        }
        voice.sort();
        Some(voice)
    }
}

/// For the tests of the whole connection.
#[cfg(test)]
pub(super) mod fake {
    use std::sync::Mutex;
    use tokio::sync::mpsc::UnboundedReceiver;
    use super::super::rpc::peer::Peer;
    use super::super::voice::made_up;
    use super::*;

    /// A Discord that answers by itself, and remembers what it was asked.
    #[derive(Default)]
    pub(in super::super) struct Answers {
        /// The user in it.
        pub(in super::super) user: &'static str,
        pub(in super::super) channel: Value,
        /// The tokens it takes; without any it takes every one.
        pub(in super::super) takes: Vec<&'static str>,
        /// How often it says no to this from now on, or does not answer at all.
        pub(in super::super) refuses: HashMap<&'static str, u32>,
        pub(in super::super) ignores: HashMap<&'static str, u32>,
        pub(in super::super) asked: Vec<Value>,
        /// The channels there are, as `GET_CHANNEL` tells of them. One with `"secret": true` is not for the user.
        pub(in super::super) channels: Vec<Value>,
        /// What the last OK was for.
        pub(in super::super) scopes: Value,
    }
    impl Answers {
        fn channel(&self, id: &Value) -> Result<Value, i64> {
            self.channels.iter().find(|channel| channel["id"] == *id).cloned().ok_or(4005)
        }
        /// Gives what Discord tells by itself afterwards, too.
        fn go_to(&mut self, asked: &Value) -> (Result<Value, i64>, Option<Value>) {
            let to = &asked["channel_id"];
            let selected = json!({ "channel_id": to, "guild_id": null });
            if to.is_null() {
                self.channel = Value::Null;
                return (Ok(Value::Null), Some(selected));
            }
            if !self.channel.is_null() && self.channel["id"] != *to && asked["force"] != true {
                return (Err(5003), None);
            }
            match self.channel(to) {
                Ok(channel) if channel["secret"] == true => (Err(4006), None),
                // The user gets a word about it in Discord's own window, and MYLE none.
                Ok(channel) if channel["user_limit"] != 0 && channel["user_limit"].as_u64() == channel["voice_states"].as_array().map(|all| all.len() as u64) => (Ok(channel), None),
                Ok(channel) => {
                    self.channel = channel.clone();
                    (Ok(channel), Some(selected))
                }
                no => (no, None),
            }
        }
    }
    pub(in super::super) fn general() -> Value {
        json!({ "id": "10", "name": "General", "type": 2, "guild_id": "7", "position": 1, "user_limit": 0, "voice_states": [made_up("1", "me", 100), made_up("2", "Alex", 100), made_up("3", "Maria", 70)] })
    }
    /// The channels of two servers.
    pub(in super::super) fn channels() -> Vec<Value> {
        let voice = |id: &str, name: &str, position: u32, limit: u32, who: &[Value]| json!({ "id": id, "name": name, "type": 2, "guild_id": "7", "position": position, "user_limit": limit, "voice_states": who });
        let mut secret = voice("13", "Secret", 4, 0, &[]);
        secret["secret"] = json!(true);
        vec![
            voice("11", "Gaming", 0, 5, &[made_up("5", "Sofia", 100)]),
            general(),
            voice("12", "Full", 3, 1, &[made_up("6", "Petros", 100)]),
            secret,
            json!({ "id": "14", "name": "a-text-channel", "type": 0, "guild_id": "7" }),
            json!({ "id": "20", "name": "Elsewhere", "type": 2, "guild_id": "8" }),
        ]
    }
    /// Until `tell` ends, or MYLE lets go of the pipe.
    pub(in super::super) async fn serve(mut peer: Peer, answers: Arc<Mutex<Answers>>, mut tell: UnboundedReceiver<(&'static str, Value)>) {
        loop {
            let question = tokio::select! {
                question = peer.hear() => match question { Some(question) => question, None => return },
                event = tell.recv() => match event {
                    // Discord is closed.
                    None => return,
                    Some((event, data)) => { peer.tell(event, data).await; continue; }
                },
            };
            let command = question["cmd"].as_str().unwrap().to_owned();
            let mut then = None;
            let answer = {
                let mut answers = answers.lock().unwrap();
                answers.asked.push(question.clone());
                let mut takes_one = |all: &str| {
                    let left = if all == "refuses" { &mut answers.refuses } else { &mut answers.ignores };
                    left.get_mut(command.as_str()).filter(|left| **left > 0).map(|left| *left -= 1).is_some()
                };
                if takes_one("ignores") {
                    continue;
                }
                let refused = takes_one("refuses");
                let user = json!({ "id": answers.user, "username": "me", "global_name": "Θωμάς", "avatar": null });
                let asked = &question["args"];
                match command.as_str() {
                    _ if refused => Err(4009),
                    "HANDSHAKE" => Ok(json!({ "user": user })),
                    "AUTHORIZE" => {
                        answers.scopes = asked["scopes"].clone();
                        Ok(json!({ "code": "yes" }))
                    }
                    "AUTHENTICATE" => {
                        let token = asked["access_token"].as_str().unwrap();
                        if answers.takes.is_empty() || answers.takes.contains(&token) { Ok(json!({ "user": user, "scopes": answers.scopes })) } else { Err(4009) }
                    }
                    "GET_SELECTED_VOICE_CHANNEL" => Ok(answers.channel.clone()),
                    "GET_VOICE_SETTINGS" => Ok(json!({ "mute": false, "deaf": false, "input": { "device_id": "mic" } })),
                    "GET_GUILDS" => Ok(json!({ "guilds": [{ "id": "8", "name": "the other one" }, { "id": "7", "name": "My server" }, { "name": "without a number" }] })),
                    "GET_GUILD" => Ok(json!({ "id": "7", "name": "My server" })),
                    "GET_CHANNELS" => {
                        let of_it = answers.channels.iter().filter(|channel| channel["guild_id"] == asked["guild_id"]);
                        Ok(json!({ "channels": of_it.map(|channel| json!({ "id": channel["id"], "name": channel["name"], "type": channel["type"] })).collect::<Vec<_>>() }))
                    }
                    "GET_CHANNEL" => answers.channel(&asked["channel_id"]),
                    "SELECT_VOICE_CHANNEL" => {
                        let (answer, told) = answers.go_to(asked);
                        then = told;
                        answer
                    }
                    "SET_USER_VOICE_SETTINGS" | "SET_VOICE_SETTINGS" => Ok(asked.clone()),
                    _ => Ok(json!({ "evt": question["evt"] })),
                }
            };
            match answer {
                Ok(data) if command == "HANDSHAKE" => peer.tell("READY", data).await,
                Ok(data) => peer.answer(&question, data).await,
                Err(code) => peer.refuse(&question, code).await,
            }
            if let Some(selected) = then {
                peer.tell("VOICE_CHANNEL_SELECT", selected).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
    use super::super::keys::made_up::{MadeUp, session, tokens, tokens_for_messages};
    use super::super::messages;
    use super::super::rpc::peer::Peer;
    use super::super::voice::made_up;
    use super::fake::{Answers, channels, general, serve};
    use super::*;

    struct Fake {
        answers: Arc<Mutex<Answers>>,
        tell: UnboundedSender<(&'static str, Value)>,
        orders: UnboundedSender<Order>,
        news: UnboundedReceiver<News>,
        link: tokio::task::JoinHandle<End>,
        volumes: Arc<Volumes>,
        web: MadeUp,
    }
    impl Fake {
        fn with(answers: Answers, ok: Option<&str>, approve: bool, volumes: Arc<Volumes>) -> Self {
            Self::after(None, answers, ok, approve, volumes)
        }
        fn after(own: Option<(bool, bool)>, answers: Answers, ok: Option<&str>, approve: bool, volumes: Arc<Volumes>) -> Self {
            let (ours, peer) = Peer::pair();
            let answers = Arc::new(Mutex::new(Answers { user: if answers.user.is_empty() { "1" } else { answers.user }, ..answers }));
            let (tell, told) = mpsc::unbounded_channel();
            let (orders, ordered) = mpsc::unbounded_channel();
            let (news_out, news) = mpsc::unbounded_channel();
            let web = MadeUp::default();
            tokio::spawn(serve(peer, answers.clone(), told));
            let link = {
                let (web, volumes, one) = (web.clone(), volumes.clone(), session(ok, 90_000));
                tokio::spawn(async move {
                    let keys = Keys::at(None, Box::new(web));
                    keys.set(Some(one)).await.unwrap();
                    run(ours, keys, Start { approve, messages: true, own }, ordered, volumes, move |news| drop(news_out.send(news))).await
                })
            };
            Self { answers, tell, orders, news, link, volumes, web }
        }
        fn in_general() -> Self {
            Self::with(Answers { channel: general(), ..Default::default() }, Some("one"), false, Volumes::at(None))
        }
        /// The next voice for which this is so.
        async fn until(&mut self, what: &str, is_so: impl Fn(&Voice) -> bool) -> Voice {
            let news = &mut self.news;
            let found = async {
                loop {
                    match news.recv().await {
                        Some(News::Voice(voice, _)) if is_so(&voice) => return voice,
                        Some(_) => {}
                        None => panic!("the link ended before: {what}"),
                    }
                }
            };
            tokio::time::timeout(Duration::from_secs(20), found).await.unwrap_or_else(|_| panic!("never: {what}"))
        }
        async fn until_reads(&mut self, reads: Reads) {
            let news = &mut self.news;
            let found = async { while !matches!(news.recv().await.expect("the link goes on"), News::Reads(now) if now == reads) {} };
            tokio::time::timeout(Duration::from_secs(20), found).await.unwrap_or_else(|_| panic!("never {reads:?}"));
        }
        fn go(&self, channel: Option<&str>, moves: bool) {
            self.orders.send(Order::Go { channel: channel.map(str::to_owned), moves }).unwrap();
        }
        async fn ready(&mut self) -> Voice {
            self.until("the server's name", |voice| voice.server.is_some()).await
        }
        fn asked(&self, command: &str) -> Vec<Value> {
            self.answers.lock().unwrap().asked.iter().filter(|question| question["cmd"] == command).map(|question| question["args"].clone()).collect()
        }
        fn refuse(&self, command: &'static str, times: u32) {
            self.answers.lock().unwrap().refuses.insert(command, times);
        }
        fn say(&self, event: &'static str, data: Value) {
            self.tell.send((event, data)).unwrap();
        }
    }
    fn person<'a>(voice: &'a Voice, id: &str) -> &'a super::super::voice::Person {
        voice.people.iter().find(|person| person.id == id).unwrap_or_else(|| panic!("{id} in {voice:?}"))
    }

    #[tokio::test]
    async fn it_shows_where_you_are_and_who_is_there() {
        let mut discord = Fake::in_general();
        let voice = discord.ready().await;
        assert_eq!((voice.channel.as_deref(), voice.server.as_deref(), voice.me.name.as_str()), (Some("General"), Some("My server"), "Θωμάς"));
        assert_eq!(voice.people.iter().map(|person| (person.name.as_str(), person.volume)).collect::<Vec<_>>(), [("Alex", 100), ("Maria", 70)]);
        // Nobody can come in between being asked for and being told.
        let asked: Vec<_> = discord.answers.lock().unwrap().asked.iter().map(|question| format!("{} {}", question["cmd"].as_str().unwrap(), question["args"]["channel_id"].as_str().unwrap_or_default()).trim().to_owned()).collect();
        let last_subscription = asked.iter().rposition(|asked| asked == "SUBSCRIBE 10").unwrap();
        assert!(asked[last_subscription..].iter().any(|asked| asked == "GET_SELECTED_VOICE_CHANNEL"), "{asked:?}");

        discord.say("SPEAKING_START", json!({ "user_id": "2" }));
        discord.until("Alex speaks", |voice| person(voice, "2").speaking).await;
        discord.say("SPEAKING_START", json!({ "user_id": "1" }));
        discord.until("you speak", |voice| voice.me.speaking).await;
        discord.say("VOICE_STATE_CREATE", made_up("4", "Nikos", 100));
        discord.until("Nikos came", |voice| voice.people.len() == 3).await;
        discord.say("VOICE_STATE_DELETE", made_up("2", "Alex", 100));
        discord.until("Alex left", |voice| voice.people.len() == 2).await;
        discord.say("VOICE_CONNECTION_STATUS", json!({ "state": "VOICE_CONNECTED", "last_ping": 24 }));
        discord.until("the ping", |voice| voice.ping == Some(24)).await;
        // Muted in Discord, or by a key.
        discord.say("VOICE_SETTINGS_UPDATE", json!({ "mute": true, "deaf": false }));
        discord.until("muted there", |voice| voice.me.muted).await;
    }
    #[tokio::test]
    async fn in_another_channel_the_people_of_the_last_one_are_gone() {
        let mut discord = Fake::in_general();
        discord.ready().await;
        discord.answers.lock().unwrap().channel = json!({ "id": "11", "name": "Gaming", "voice_states": [made_up("1", "me", 100), made_up("5", "Sofia", 100)] });
        discord.say("VOICE_CHANNEL_SELECT", json!({ "channel_id": "11", "guild_id": null }));
        // Still on its way from the last one.
        discord.say("VOICE_STATE_UPDATE", made_up("2", "Alex", 100));
        let voice = discord.until("the other channel", |voice| voice.channel.as_deref() == Some("Gaming")).await;
        assert_eq!(voice.people.iter().map(|person| person.name.as_str()).collect::<Vec<_>>(), ["Sofia"]);
        assert_eq!(discord.asked("UNSUBSCRIBE").len(), IN_A_CHANNEL.len());
        discord.say("VOICE_CHANNEL_SELECT", json!({ "channel_id": null }));
        let voice = discord.until("in none", |voice| voice.channel.is_none()).await;
        assert!(voice.people.is_empty() && voice.server.is_none());
    }
    #[tokio::test]
    async fn a_finger_on_a_slider_is_followed_and_the_last_place_counts() {
        let mut discord = Fake::in_general();
        discord.ready().await;
        for volume in 71..=150 {
            discord.orders.send(Order::Volume("3".into(), volume)).unwrap();
        }
        assert_eq!(person(&discord.until("at once", |voice| person(voice, "3").volume > 70).await, "3").volume, 71, "it shows before Discord has answered");
        tokio::time::sleep(Duration::from_millis(300)).await;
        let sent: Vec<_> = discord.asked("SET_USER_VOICE_SETTINGS").iter().map(|asked| asked["volume"].as_u64().unwrap()).collect();
        assert!(sent.last() == Some(&150) && sent.len() < 6, "{sent:?}");
        assert_eq!(discord.volumes.of("3"), Some(Sound { volume: 150, silenced: false }), "and is remembered");
        discord.orders.send(Order::Volume("99".into(), 50)).unwrap();
        discord.orders.send(Order::Silence("3".into(), true)).unwrap();
        let voice = discord.until("silenced", |voice| person(voice, "3").silenced).await;
        assert_eq!(person(&voice, "3").volume, 150);
    }
    #[tokio::test(start_paused = true)]
    async fn a_change_that_discord_does_not_take_goes_back_alone() {
        let mut discord = Fake::in_general();
        discord.ready().await;
        discord.refuse("SET_USER_VOICE_SETTINGS", 1);
        discord.orders.send(Order::Volume("3".into(), 40)).unwrap();
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!((discord.asked("SET_USER_VOICE_SETTINGS").len(), discord.volumes.of("3").map(|sound| sound.volume)), (2, Some(40)), "the second time it was taken");

        discord.refuse("SET_USER_VOICE_SETTINGS", 2);
        discord.orders.send(Order::Volume("3".into(), 90)).unwrap();
        let voice = discord.until("it says so", |voice| person(voice, "3").failed).await;
        assert_eq!((person(&voice, "3").volume, person(&voice, "2").failed), (40, false), "as loud as before, and nobody else");
        assert_eq!(discord.volumes.of("3").map(|sound| sound.volume), Some(40), "what was not taken is not remembered");
        discord.until("and then it is over", |voice| !person(voice, "3").failed).await;
        assert!(!discord.link.is_finished());
        discord.say("SPEAKING_START", json!({ "user_id": "2" }));
        discord.until("the link is as good as before", |voice| person(voice, "2").speaking).await;
    }
    #[tokio::test(start_paused = true)]
    async fn an_answer_that_never_comes_holds_up_nothing() {
        let mut discord = Fake::in_general();
        discord.ready().await;
        discord.answers.lock().unwrap().ignores.insert("SET_USER_VOICE_SETTINGS", 9);
        discord.orders.send(Order::Volume("3".into(), 40)).unwrap();
        discord.orders.send(Order::Mute(true)).unwrap();
        discord.say("SPEAKING_START", json!({ "user_id": "2" }));
        let before = Instant::now();
        let voice = discord.until("speaking and muted", |voice| person(voice, "2").speaking && voice.me.muted).await;
        assert!(before.elapsed() < Duration::from_secs(1) && person(&voice, "3").volume == 40);
        let voice = discord.until("given up", |voice| person(voice, "3").failed).await;
        assert_eq!(person(&voice, "3").volume, 70);
    }
    #[tokio::test]
    async fn mute_and_deafen_show_at_once_and_go_back_if_discord_says_no() {
        let mut discord = Fake::in_general();
        discord.ready().await;
        discord.orders.send(Order::Deafen(true)).unwrap();
        discord.until("deafened", |voice| voice.me.deafened).await;
        discord.orders.send(Order::Mute(false)).unwrap();
        discord.until("heard and hearing", |voice| !voice.me.deafened && !voice.me.muted).await;
        assert_eq!(discord.asked("SET_VOICE_SETTINGS"), [json!({ "deaf": true }), json!({ "mute": false, "deaf": false })], "only what was changed");
        tokio::time::sleep(Duration::from_millis(50)).await;
        discord.refuse("SET_VOICE_SETTINGS", 1);
        discord.orders.send(Order::Mute(true)).unwrap();
        discord.until("muted", |voice| voice.me.muted).await;
        let voice = discord.until("no", |voice| voice.refused).await;
        assert!(!voice.me.muted, "never shown as muted when you are not");
    }
    #[tokio::test]
    async fn who_was_muted_a_moment_ago_still_is() {
        let muted = Some((true, false));
        let mut discord = Fake::after(muted, Answers { channel: general(), ..Default::default() }, Some("one"), false, Volumes::at(None));
        let voice = discord.until("the first that is said", |_| true).await;
        assert!(voice.me.muted && !voice.me.deafened, "not for a moment anything else");
        discord.ready().await;
        assert_eq!(discord.asked("SET_VOICE_SETTINGS"), [json!({ "mute": true, "deaf": false })]);
        let mut discord = Fake::after(Some((false, false)), Answers { channel: general(), ..Default::default() }, Some("one"), false, Volumes::at(None));
        discord.ready().await;
        assert!(discord.asked("SET_VOICE_SETTINGS").is_empty(), "Discord has it right by itself");
    }
    #[tokio::test(start_paused = true)]
    async fn one_word_takes_you_into_a_channel_and_another_one_out() {
        let mut discord = Fake::with(Answers { channels: channels(), ..Default::default() }, Some("one"), false, Volumes::at(None));
        discord.until("in none", |voice| voice.channel.is_none()).await;
        discord.go(Some("10"), false);
        discord.until("on the way", |voice| voice.going.as_deref() == Some("10")).await;
        let voice = discord.until("in it", |voice| voice.server.is_some()).await;
        assert_eq!((voice.channel_id.as_deref(), voice.channel.as_deref(), voice.going, voice.people.len()), (Some("10"), Some("General"), None, 2));

        // Out of a channel into another one: only with the user's word.
        discord.go(Some("11"), false);
        let voice = discord.until("no", |voice| voice.stuck.is_some()).await;
        assert_eq!((voice.stuck, voice.channel.as_deref()), (Some(Stuck { channel: Some("11".into()), why: Why::Elsewhere }), Some("General")));
        discord.go(Some("11"), true);
        let voice = discord.until("moved", |voice| voice.channel.as_deref() == Some("Gaming")).await;
        assert_eq!((voice.stuck, voice.going), (None, None));
        assert_eq!(discord.asked("SELECT_VOICE_CHANNEL").iter().map(|asked| asked["force"] == true).collect::<Vec<_>>(), [false, false, true]);
        // Where you are already, nothing is asked for.
        discord.go(Some("11"), true);
        discord.go(None, false);
        discord.until("on the way out", |voice| voice.leaving).await;
        let voice = discord.until("out", |voice| voice.channel.is_none()).await;
        assert!(!voice.leaving && voice.people.is_empty() && voice.channel_id.is_none());
        assert_eq!(discord.asked("SELECT_VOICE_CHANNEL").len(), 4);
    }
    #[tokio::test(start_paused = true)]
    async fn a_way_that_leads_nowhere_is_said_why_and_you_stay_where_you_were() {
        let mut discord = Fake::with(Answers { channels: channels(), channel: general(), ..Default::default() }, Some("one"), false, Volumes::at(None));
        discord.ready().await;
        for (channel, why) in [("99", Why::Gone), ("13", Why::Forbidden), ("12", Why::NotIn)] {
            discord.go(Some(channel), true);
            let voice = discord.until("it says so", |voice| voice.stuck.is_some()).await;
            assert_eq!((voice.stuck.as_ref().unwrap(), voice.channel.as_deref()), (&Stuck { channel: Some(channel.into()), why }, Some("General")));
            assert!(voice.going.is_none() && voice.people.len() == 2);
            discord.until("and then it is over", |voice| voice.stuck.is_none()).await;
        }
        discord.answers.lock().unwrap().ignores.insert("SELECT_VOICE_CHANNEL", 1);
        discord.go(Some("11"), true);
        discord.until("on the way", |voice| voice.going.is_some()).await;
        // Another tap, on another one: what comes of the first is of no interest.
        discord.go(None, false);
        discord.until("out", |voice| voice.channel.is_none()).await;
        tokio::time::sleep(Duration::from_secs(20)).await;
        discord.orders.send(Order::Deafen(true)).unwrap();
        let voice = discord.until("deafened", |voice| voice.me.deafened).await;
        assert_eq!((voice.stuck, voice.going), (None, None));
    }
    #[tokio::test(start_paused = true)]
    async fn who_writes_to_you_takes_an_ok_of_its_own_and_nothing_else_waits_for_it() {
        let mut discord = Fake::with(Answers { channel: general(), scopes: json!(["rpc", "identify"]), ..Default::default() }, Some("one"), false, Volumes::at(None));
        discord.until_reads(Reads::NeedsOk).await;
        discord.ready().await;
        discord.say("NOTIFICATION_CREATE", messages::made_up("1", "Maria", "hello"));
        assert!(discord.asked("AUTHORIZE").is_empty(), "never by itself");
        // The user says no, and then Discord gives less than was asked for.
        discord.refuse("AUTHORIZE", 1);
        *discord.web.answers.lock().unwrap() = vec![tokens("less"), tokens_for_messages("more")];
        for _ in 0..2 {
            discord.orders.send(Order::AskForMessages).unwrap();
            discord.until_reads(Reads::Asking).await;
            discord.until_reads(Reads::Denied).await;
        }
        discord.orders.send(Order::Mute(true)).unwrap();
        discord.until("everything else works", |voice| voice.me.muted).await;
        discord.orders.send(Order::AskForMessages).unwrap();
        assert_eq!(discord.link.await.unwrap(), End::Again, "with the better key it begins anew");

        let answers = Answers { channel: general(), scopes: json!(keys::FOR_MESSAGES), ..Default::default() };
        let mut discord = Fake::with(answers, Some("more"), false, Volumes::at(None));
        discord.until_reads(Reads::Yes).await;
        discord.ready().await;
        discord.say("NOTIFICATION_CREATE", messages::made_up("2", "Maria", "hello"));
        let news = tokio::time::timeout(Duration::from_secs(5), async { loop { if let News::Message(message) = discord.news.recv().await.unwrap() { return message; } } }).await.unwrap();
        assert_eq!(serde_json::to_value(&news).unwrap()["title"], "Maria (#general)");
        discord.orders.send(Order::Messages(false)).unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(discord.answers.lock().unwrap().asked.iter().any(|asked| asked["cmd"] == "UNSUBSCRIBE" && asked["evt"] == "NOTIFICATION_CREATE"));
        discord.say("NOTIFICATION_CREATE", messages::made_up("3", "Maria", "still on its way"));
        tokio::time::sleep(Duration::from_millis(50)).await;
        while let Ok(news) = discord.news.try_recv() {
            assert!(!matches!(news, News::Message(_)));
        }
    }
    #[tokio::test]
    async fn everybody_is_as_loud_as_they_were_chosen_to_be() {
        let volumes = Volumes::at(None);
        volumes.choose("2", Sound { volume: 30, silenced: false });
        volumes.choose("4", Sound { volume: 100, silenced: true });
        volumes.set_favourite("3", true);
        // Discord has forgotten: it was closed, or the PC was.
        let mut discord = Fake::with(Answers { channel: general(), ..Default::default() }, Some("one"), false, volumes);
        let voice = discord.until("Alex as before", |voice| person(voice, "2").volume == 30).await;
        assert_eq!(voice.people[0].id, "3", "the favourite is first");
        discord.ready().await;
        discord.say("VOICE_STATE_CREATE", made_up("4", "Nikos", 100));
        discord.until("Nikos as before", |voice| voice.people.len() == 3 && person(voice, "4").silenced).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(discord.asked("SET_USER_VOICE_SETTINGS"), [json!({ "user_id": "2", "volume": 30, "mute": false }), json!({ "user_id": "4", "volume": 100, "mute": true })], "nobody else is touched");
        // Changed in Discord itself, that is what counts from now on.
        discord.say("VOICE_STATE_UPDATE", made_up("2", "Alex", 60));
        discord.until("louder there", |voice| person(voice, "2").volume == 60).await;
        assert_eq!(discord.volumes.of("2").map(|sound| sound.volume), Some(60));
    }
    #[tokio::test]
    async fn the_first_time_discord_asks_the_user_and_never_by_itself() {
        let mut discord = Fake::with(Answers { channel: general(), ..Default::default() }, None, true, Volumes::at(None));
        *discord.web.answers.lock().unwrap() = vec![tokens("new")];
        assert!(matches!(discord.news.recv().await, Some(News::Asking)));
        discord.ready().await;
        assert_eq!(discord.asked("AUTHORIZE"), [json!({ "client_id": "123456789012345678", "scopes": ["rpc", "identify"] })]);
        assert_eq!(discord.asked("AUTHENTICATE"), [json!({ "access_token": "access-new" })]);

        let discord = Fake::with(Answers::default(), None, false, Volumes::at(None));
        assert_eq!(discord.link.await.unwrap(), End::NeedsOk);
        assert!(discord.answers.lock().unwrap().asked.iter().all(|asked| asked["cmd"] != "AUTHORIZE"), "nobody has asked for it");

        let discord = Fake::with(Answers { refuses: HashMap::from([("AUTHORIZE", 1)]), ..Default::default() }, None, true, Volumes::at(None));
        assert_eq!(discord.link.await.unwrap(), End::Denied);
    }
    #[tokio::test]
    async fn a_token_that_is_not_taken_is_renewed_once_and_then_the_user_is_needed() {
        let mut discord = Fake::with(Answers { channel: general(), takes: vec!["access-two"], ..Default::default() }, Some("one"), false, Volumes::at(None));
        *discord.web.answers.lock().unwrap() = vec![tokens("two")];
        discord.ready().await;

        let discord = Fake::with(Answers { takes: vec!["none"], ..Default::default() }, Some("one"), false, Volumes::at(None));
        *discord.web.answers.lock().unwrap() = vec![tokens("two")];
        assert_eq!(discord.link.await.unwrap(), End::NeedsOk);

        let discord = Fake::with(Answers { takes: vec!["none"], ..Default::default() }, Some("one"), false, Volumes::at(None));
        assert_eq!(discord.link.await.unwrap(), End::NoInternet, "that is no reason to ask anybody");
    }
    #[tokio::test]
    async fn another_account_needs_its_own_yes() {
        let discord = Fake::with(Answers { user: "8", ..Default::default() }, Some("one"), false, Volumes::at(None));
        assert_eq!(discord.link.await.unwrap(), End::Another);
        assert!(discord.answers.lock().unwrap().asked.iter().all(|asked| asked["cmd"] != "AUTHENTICATE"), "the token of one is not shown to another");
        let mut discord = Fake::with(Answers { user: "8", channel: general(), ..Default::default() }, Some("one"), true, Volumes::at(None));
        *discord.web.answers.lock().unwrap() = vec![tokens("theirs")];
        assert!(matches!(discord.news.recv().await, Some(News::Asking)));
        discord.until("it works for them", |voice| voice.channel.is_some()).await;
        discord.say("CURRENT_USER_UPDATE", json!({ "id": "1", "username": "another" }));
        assert_eq!(discord.link.await.unwrap(), End::Another);
    }
    #[tokio::test]
    async fn it_ends_with_discord_and_with_whoever_wanted_it() {
        let mut discord = Fake::in_general();
        discord.ready().await;
        drop(discord.tell);
        assert_eq!(discord.link.await.unwrap(), End::Gone);
        let mut discord = Fake::in_general();
        discord.ready().await;
        drop(discord.orders);
        assert_eq!(discord.link.await.unwrap(), End::Gone);
    }
}
