//! Who is in the voice channel, and you: from what Discord says to what the page shows.
use std::collections::{BTreeMap, HashSet};
use serde::Serialize;
use serde_json::Value;

/// Nobody can be louder than this, nor can the page ask for it.
pub(super) const LOUDEST: u16 = 200;
const AS_LOUD_AS_THEY_ARE: u16 = 100;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Person {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) picture: Option<String>,
    pub(super) speaking: bool,
    /// Their microphone is off: by themselves, or by the server.
    pub(super) muted: bool,
    /// They hear nothing.
    pub(super) deafened: bool,
    /// You do not hear them. Nobody else notices.
    pub(super) silenced: bool,
    /// For you, in percent.
    pub(super) volume: u16,
    pub(super) favourite: bool,
    /// The last change was not taken.
    pub(super) failed: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Me {
    pub(super) name: String,
    pub(super) picture: Option<String>,
    pub(super) speaking: bool,
    pub(super) muted: bool,
    pub(super) deafened: bool,
    /// Only the server can undo it.
    pub(super) by_server: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Voice {
    /// `None`: you are in no voice channel.
    pub(super) channel: Option<String>,
    pub(super) channel_id: Option<String>,
    pub(super) server: Option<String>,
    /// In milliseconds.
    pub(super) ping: Option<u32>,
    pub(super) me: Me,
    pub(super) people: Vec<Person>,
    /// Discord did not take the last mute or deafen.
    pub(super) refused: bool,
    /// The channel you are on the way to.
    pub(super) going: Option<String>,
    /// You are on the way out.
    pub(super) leaving: bool,
    /// The way that led nowhere.
    pub(super) stuck: Option<Stuck>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct Stuck {
    /// `None`: out of the one you are in.
    pub(super) channel: Option<String>,
    pub(super) why: Why,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Why {
    /// The channel is not there any more.
    Gone,
    /// It is not for you.
    Forbidden,
    /// You are in another one, and nobody said that you may be moved.
    Elsewhere,
    /// Discord said yes, and you are not in it: it may be full.
    NotIn,
    Refused,
}

/// An account, as every message has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Account {
    id: String,
    pub(super) name: String,
    pub(super) picture: Option<String>,
}
/// What an account, a server or a channel is called by Discord: digits, and not many.
pub(super) fn is_number(id: &str) -> bool {
    (1..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}
impl Account {
    pub(super) fn from(user: &Value) -> Option<Self> {
        let id = user["id"].as_str().filter(|id| is_number(id))?.to_owned();
        let name = [&user["global_name"], &user["username"]].into_iter().filter_map(Value::as_str).find(|name| !name.trim().is_empty()).unwrap_or("Somebody").to_owned();
        // Only what a hash looks like goes into an address. Asked for as a PNG, a picture that moves stands still.
        let hash = user["avatar"].as_str().filter(|hash| !hash.is_empty() && hash.len() <= 128 && hash.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'));
        let picture = hash.map(|hash| format!("https://cdn.discordapp.com/avatars/{id}/{hash}.png?size=128"));
        Some(Self { id, name, picture })
    }
}
/// Somebody in a channel, by the name they have on that server.
fn there(state: &Value) -> Option<Account> {
    let mut account = Account::from(&state["user"])?;
    if let Some(nick) = state["nick"].as_str().filter(|nick| !nick.trim().is_empty()) {
        account.name = nick.to_owned();
    }
    Some(account)
}
pub(super) fn called(state: &Value) -> Option<String> {
    there(state).map(|account| account.name)
}
/// The two kinds of silence: by themselves, and by the server.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Flags {
    mute: bool,
    deaf: bool,
    server_mute: bool,
    server_deaf: bool,
}
impl Flags {
    fn from(state: &Value) -> Self {
        let is = |name: &str| state[name].as_bool().unwrap_or(false);
        Self { mute: is("self_mute"), deaf: is("self_deaf"), server_mute: is("mute"), server_deaf: is("deaf") }
    }
}
struct Member {
    account: Account,
    flags: Flags,
    volume: u16,
    silenced: bool,
}
/// How somebody sounds for you.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sound {
    pub(super) volume: u16,
    pub(super) silenced: bool,
}

/// All that one Discord said.
#[derive(Default)]
pub(super) struct Room {
    me: Account,
    /// What the user's own Discord is set to.
    own: Flags,
    /// How the channel has you.
    mine: Flags,
    /// The microphone that Discord uses, by Windows' name for it.
    pub(super) microphone: Option<String>,
    channel: Option<(String, String)>,
    pub(super) server: Option<String>,
    ping: Option<u32>,
    members: BTreeMap<String, Member>,
    speaking: HashSet<String>,
}
impl Room {
    /// Whether it is somebody at all.
    pub(super) fn signed_in(&mut self, user: &Value) -> bool {
        Account::from(user).map(|me| self.me = me).is_some()
    }
    /// The account was renamed, or has another picture. `false`: it is another account.
    pub(super) fn renamed(&mut self, user: &Value) -> bool {
        match Account::from(user) {
            Some(account) if account.id == self.me.id => {
                self.me = account;
                true
            }
            account => account.is_none(),
        }
    }
    pub(super) fn settings(&mut self, data: &Value) {
        self.own.mute = data["mute"].as_bool().unwrap_or(self.own.mute);
        self.own.deaf = data["deaf"].as_bool().unwrap_or(self.own.deaf);
        if let Some(device) = data["input"]["device_id"].as_str() {
            self.microphone = Some(device.to_owned());
        }
    }
    pub(super) fn leave(&mut self) {
        self.channel = None;
        self.server = None;
        self.ping = None;
        self.mine = Flags::default();
        self.members.clear();
        self.speaking.clear();
    }
    /// The channel with everybody in it.
    pub(super) fn enter(&mut self, data: &Value) {
        let Some(id) = data["id"].as_str() else { return self.leave() };
        // A call has no name of its own.
        let name = data["name"].as_str().filter(|name| !name.trim().is_empty()).unwrap_or("Call");
        self.channel = Some((id.to_owned(), name.to_owned()));
        self.members.clear();
        for state in data["voice_states"].as_array().into_iter().flatten() {
            self.arrived(state);
        }
        let there = |id: &String| self.members.contains_key(id) || *id == self.me.id;
        self.speaking.retain(there);
    }
    /// Somebody is there, or there in another way. Gives who, and how they sounded before, unless it is you.
    pub(super) fn arrived(&mut self, state: &Value) -> Option<(String, Option<Sound>)> {
        self.channel.as_ref()?;
        let account = there(state)?;
        let flags = Flags::from(&state["voice_state"]);
        if account.id == self.me.id {
            self.mine = flags;
            return None;
        }
        let id = account.id.clone();
        let before = self.members.get(&id).map(|member| Sound { volume: member.volume, silenced: member.silenced });
        let volume = state["volume"].as_f64().map(loudness).or(before.map(|sound| sound.volume)).unwrap_or(AS_LOUD_AS_THEY_ARE);
        let silenced = state["mute"].as_bool().or(before.map(|sound| sound.silenced)).unwrap_or(false);
        self.members.insert(id.clone(), Member { account, flags, volume, silenced });
        Some((id, before))
    }
    pub(super) fn left(&mut self, state: &Value) -> Option<String> {
        let id = state["user"]["id"].as_str()?;
        self.speaking.remove(id);
        self.members.remove(id).map(|_| id.to_owned())
    }
    pub(super) fn speaks(&mut self, data: &Value, speaks: bool) {
        let Some(id) = data["user_id"].as_str() else { return };
        if !speaks {
            self.speaking.remove(id);
        } else if id == self.me.id || self.members.contains_key(id) {
            self.speaking.insert(id.to_owned());
        }
    }
    pub(super) fn connection(&mut self, data: &Value) {
        let ping = data["last_ping"].as_f64().or(data["average_ping"].as_f64());
        self.ping = ping.filter(|ping| ping.is_finite() && *ping > 0.0).map(|ping| ping.round() as u32);
    }
    pub(super) fn people(&self) -> impl Iterator<Item = &String> {
        self.members.keys()
    }
    pub(super) fn sound(&self, id: &str) -> Option<Sound> {
        self.members.get(id).map(|member| Sound { volume: member.volume, silenced: member.silenced })
    }
    pub(super) fn sounds(&mut self, id: &str, sound: Sound) {
        if let Some(member) = self.members.get_mut(id) {
            (member.volume, member.silenced) = (sound.volume, sound.silenced);
        }
    }
    /// As the page gets it. `mute` and `deafen`: ordered, and not confirmed yet.
    pub(super) fn show(&self, mute: Option<bool>, deafen: Option<bool>) -> Voice {
        let own = Flags { mute: mute.unwrap_or(self.own.mute), deaf: deafen.unwrap_or(self.own.deaf), ..self.mine };
        let (muted, deafened) = (own.mute || own.server_mute, own.deaf || own.server_deaf);
        Voice {
            channel: self.channel.as_ref().map(|(_, name)| name.clone()),
            channel_id: self.channel.as_ref().map(|(id, _)| id.clone()),
            server: self.server.clone(),
            ping: self.ping,
            me: Me {
                name: self.me.name.clone(),
                picture: self.me.picture.clone(),
                speaking: self.speaking.contains(&self.me.id) && !muted && !deafened,
                muted,
                deafened,
                by_server: if deafened { !own.deaf } else { muted && !own.mute },
            },
            people: self
                .members
                .iter()
                .map(|(id, Member { account, flags, volume, silenced })| Person {
                    id: id.clone(),
                    name: account.name.clone(),
                    picture: account.picture.clone(),
                    speaking: self.speaking.contains(id),
                    muted: flags.mute || flags.server_mute,
                    deafened: flags.deaf || flags.server_deaf,
                    silenced: *silenced,
                    volume: *volume,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }
}
impl Voice {
    /// The favourites first, then by name. Nobody moves because they speak.
    pub(super) fn sort(&mut self) {
        self.people.sort_by_cached_key(|person| (!person.favourite, person.name.to_lowercase(), person.id.clone()));
    }
}
pub(super) fn loudness(percent: f64) -> u16 {
    if percent.is_finite() { percent.round().clamp(0.0, f64::from(LOUDEST)) as u16 } else { AS_LOUD_AS_THEY_ARE }
}

/// Somebody in a channel, as Discord tells of them.
#[cfg(test)]
pub(super) fn made_up(id: &str, name: &str, volume: u16) -> Value {
    serde_json::json!({
        "user": { "id": id, "username": name, "global_name": null, "avatar": "a_0123" }, "nick": null, "volume": volume, "mute": false,
        "voice_state": { "mute": false, "deaf": false, "self_mute": false, "self_deaf": false, "suppress": false },
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use super::made_up as state;
    use super::*;

    fn room() -> Room {
        let mut room = Room::default();
        assert!(room.signed_in(&json!({ "id": "1", "username": "thomas", "global_name": "Θωμάς", "avatar": null })));
        room.enter(&json!({ "id": "10", "name": "General", "voice_states": [state("1", "thomas", 100), state("3", "zoe", 80), state("2", "Alex", 130)] }));
        room
    }
    fn with(mut state: Value, changes: &[(&str, bool)]) -> Value {
        for (name, value) in changes {
            state["voice_state"][*name] = json!(value);
        }
        state
    }

    #[test]
    fn you_are_not_one_of_the_others() {
        let voice = room().show(None, None);
        assert_eq!((voice.channel.as_deref(), voice.me.name.as_str(), voice.me.picture.as_deref()), (Some("General"), "Θωμάς", None));
        assert_eq!(voice.people.iter().map(|person| (person.name.as_str(), person.volume)).collect::<Vec<_>>(), [("Alex", 130), ("zoe", 80)]);
        assert_eq!(voice.people[0].picture.as_deref(), Some("https://cdn.discordapp.com/avatars/2/a_0123.png?size=128"), "one that moves stands still");
    }
    #[test]
    fn muted_by_yourself_and_by_the_server_are_two_things() {
        let mut room = room();
        room.settings(&json!({ "mute": true, "deaf": false, "input": { "device_id": "mic" } }));
        let me = room.show(None, None).me;
        assert!(me.muted && !me.deafened && !me.by_server);
        assert_eq!(room.microphone.as_deref(), Some("mic"));
        // An update without the two, as Discord's own example has it, changes neither.
        room.settings(&json!({ "input": { "volume": 50 } }));
        assert!(room.show(None, None).me.muted);
        assert!(!room.show(Some(false), None).me.muted, "what was ordered shows at once");
        room.settings(&json!({ "mute": false }));
        room.arrived(&with(state("1", "thomas", 100), &[("mute", true)]));
        let me = room.show(None, None).me;
        assert!(me.muted && me.by_server);
        room.settings(&json!({ "mute": true, "deaf": true }));
        let me = room.show(None, None).me;
        assert!(me.deafened && !me.by_server, "deafened by yourself, whatever the server did to the microphone");
    }
    #[test]
    fn only_who_is_there_speaks() {
        let mut room = room();
        for id in ["1", "2", "99"] {
            room.speaks(&json!({ "user_id": id }), true);
        }
        let voice = room.show(None, None);
        assert!(voice.me.speaking && voice.people[0].speaking && !voice.people[1].speaking);
        assert!(!room.show(Some(true), None).me.speaking, "muted, nobody hears you");
        assert_eq!(room.left(&state("2", "Alex", 130)).as_deref(), Some("2"));
        assert_eq!(room.left(&state("99", "x", 0)), None);
        room.arrived(&state("2", "Alex", 130));
        assert!(!room.show(None, None).people[0].speaking, "back, and silent until they speak");
        room.leave();
        assert_eq!(room.arrived(&state("2", "Alex", 130)), None, "nobody arrives where you are not");
        let nowhere = room.show(None, None);
        assert_eq!((nowhere.channel, nowhere.people.len(), nowhere.me.speaking), (None, 0, false));
    }
    #[test]
    fn the_favourites_come_first_and_then_the_alphabet() {
        let mut voice = room().show(None, None);
        voice.people.extend(["Βασίλης", "alex"].map(|name| Person { id: name.into(), name: name.into(), ..Default::default() }));
        voice.people[1].favourite = true;
        voice.sort();
        assert_eq!(voice.people.iter().map(|person| person.name.as_str()).collect::<Vec<_>>(), ["zoe", "Alex", "alex", "Βασίλης"]);
    }
    #[test]
    fn what_makes_no_sense_is_left_out() {
        let mut room = room();
        assert_eq!(room.arrived(&json!({ "user": { "id": "../x", "username": "x" } })), None);
        room.arrived(&json!({ "user": { "id": "5", "username": "", "avatar": "../../evil" }, "volume": 1e9 }));
        let voice = room.show(None, None);
        let strange = voice.people.iter().find(|person| person.id == "5").unwrap();
        assert_eq!((strange.name.as_str(), strange.picture.as_deref(), strange.volume), ("Somebody", None, LOUDEST));
        assert_eq!((loudness(f64::NAN), loudness(-5.0), loudness(69.6)), (100, 0, 70));
        assert!(!room.renamed(&json!({ "id": "7", "username": "another" })) && room.renamed(&Value::Null));
    }
    #[test]
    fn a_call_without_a_name_and_the_time_to_the_server() {
        let mut room = room();
        room.connection(&json!({ "state": "VOICE_CONNECTED", "last_ping": 23.6, "average_ping": 30 }));
        assert_eq!(room.show(None, None).ping, Some(24));
        room.connection(&json!({ "state": "DISCONNECTED", "last_ping": 0 }));
        assert_eq!(room.show(None, None).ping, None);
        room.enter(&json!({ "id": "11", "name": "", "voice_states": [] }));
        assert_eq!(room.show(None, None).channel.as_deref(), Some("Call"));
    }
}
