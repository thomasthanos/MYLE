//! The voice channels of your servers, and who is in them. Discord is asked
//! only while somebody looks, and the page gets names and numbers, nothing else.
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use super::rpc::{Failure, Rpc};
use super::voice::{called, is_number};

/// Discord's number for "a voice channel".
const VOICE: u64 = 2;
/// Its answer about a channel that is not there, or not for you.
const NO_SUCH_CHANNEL: i64 = 4005;
/// Of a server with more channels than this, the rest come without who is in them.
const LOOKED_INTO: usize = 25;
/// So many names of who is in a channel; the page has no room for more.
const NAMES: usize = 4;
pub(in crate::touch_dashboard) const MOST_FAVOURITES: usize = 12;

/// A channel that is one tap away. It is called what it was called when it was last seen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(in crate::touch_dashboard) struct Favourite {
    pub(in crate::touch_dashboard) id: String,
    pub(in crate::touch_dashboard) name: String,
    /// The name of its server.
    pub(in crate::touch_dashboard) server: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Place {
    id: String,
    name: String,
    server: String,
    favourite: bool,
    /// The first of those who are in it.
    who: Vec<String>,
    /// How many there are. Discord may say nothing of a channel that you are not in: then it is 0, as for an empty one.
    count: usize,
    /// No more than so many may be in it; 0 is any number.
    limit: u64,
    /// Discord does not know it any more.
    gone: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct Server {
    id: String,
    name: String,
}

/// What Discord says of one channel.
#[derive(Debug, Default)]
struct Channel {
    name: String,
    server: Option<String>,
    position: i64,
    limit: u64,
    who: Vec<String>,
    count: usize,
}
async fn look(rpc: &Rpc, id: &str) -> Result<Channel, Failure> {
    let data = rpc.ask("GET_CHANNEL", json!({ "channel_id": id })).await?;
    let there = data["voice_states"].as_array().map(Vec::as_slice).unwrap_or_default();
    Ok(Channel {
        name: name(&data["name"]),
        server: data["guild_id"].as_str().filter(|id| is_number(id)).map(str::to_owned),
        position: data["position"].as_i64().unwrap_or(i64::MAX),
        limit: data["user_limit"].as_u64().unwrap_or(0),
        who: there.iter().filter_map(called).take(NAMES).collect(),
        count: there.len(),
    })
}
fn name(value: &Value) -> String {
    let name: String = value.as_str().unwrap_or_default().trim().chars().take(100).collect();
    if name.is_empty() { "Without a name".into() } else { name }
}

/// The favourites as they are now, in the order they were chosen in.
pub(super) async fn favourites(rpc: &Rpc, all: &[Favourite]) -> Vec<Place> {
    join_all(all.iter().map(|one| async {
        let as_before = Place { id: one.id.clone(), name: one.name.clone(), server: one.server.clone(), favourite: true, ..Default::default() };
        match look(rpc, &one.id).await {
            Ok(Channel { name, who, count, limit, .. }) => Place { name, who, count, limit, ..as_before },
            Err(Failure::Refused(NO_SUCH_CHANNEL)) => Place { gone: true, ..as_before },
            // It may well be there: Discord did not answer in time, or says no to being asked.
            Err(_) => as_before,
        }
    }))
    .await
}
pub(super) async fn servers(rpc: &Rpc) -> Result<Vec<Server>, Failure> {
    let data = rpc.ask("GET_GUILDS", json!({})).await?;
    let one = |guild: &Value| guild["id"].as_str().filter(|id| is_number(id)).map(|id| Server { id: id.into(), name: name(&guild["name"]) });
    let mut all: Vec<_> = data["guilds"].as_array().into_iter().flatten().filter_map(one).collect();
    all.sort_by_cached_key(|server| server.name.to_lowercase());
    Ok(all)
}
/// The voice channels of one server, as they stand in Discord.
pub(super) async fn of_server(rpc: &Rpc, server: &str, favourites: &[Favourite]) -> Result<Vec<Place>, Failure> {
    let data = rpc.ask("GET_CHANNELS", json!({ "guild_id": server })).await?;
    let known = data["channels"].as_array().into_iter().flatten().filter(|channel| channel["type"] == VOICE);
    let known: Vec<_> = known.filter_map(|channel| Some((channel["id"].as_str().filter(|id| is_number(id))?.to_owned(), name(&channel["name"])))).collect();
    let mut all = join_all(known.into_iter().enumerate().map(|(index, (id, name))| async move {
        let is = if index < LOOKED_INTO { look(rpc, &id).await.unwrap_or(Channel { position: i64::MAX, ..Default::default() }) } else { Channel { position: i64::MAX, ..Default::default() } };
        let favourite = favourites.iter().any(|one| one.id == id);
        (is.position, Place { id, name, favourite, who: is.who, count: is.count, limit: is.limit, ..Default::default() })
    }))
    .await;
    all.sort_by_key(|(position, _)| *position);
    Ok(all.into_iter().map(|(_, place)| place).collect())
}
/// A channel that becomes a favourite, with what it is called now.
pub(super) async fn favourite(rpc: &Rpc, id: &str) -> Result<Favourite, Failure> {
    let channel = look(rpc, id).await?;
    let server = match &channel.server {
        Some(server) => rpc.ask("GET_GUILD", json!({ "guild_id": server, "timeout": 5 })).await.map(|data| name(&data["name"])).unwrap_or_default(),
        None => String::new(),
    };
    Ok(Favourite { id: id.into(), name: channel.name, server })
}
/// What a favourite is called now, where that is something else than before.
pub(super) fn renamed(before: &[Favourite], now: &[Place]) -> Option<Vec<Favourite>> {
    let after: Vec<_> = before
        .iter()
        .map(|one| match now.iter().find(|place| place.id == one.id && !place.gone) {
            Some(place) => Favourite { name: place.name.clone(), ..one.clone() },
            None => one.clone(),
        })
        .collect();
    (after != before).then_some(after)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use super::super::link::fake::{Answers, channels, general, serve};
    use super::super::rpc::peer::Peer;
    use super::*;

    async fn signed_in() -> (Rpc, tokio::sync::mpsc::UnboundedSender<(&'static str, Value)>, impl Sized) {
        let (ours, peer) = Peer::pair();
        let (tell, told) = tokio::sync::mpsc::unbounded_channel();
        let answers = Answers { user: "1", channel: general(), channels: channels(), ..Default::default() };
        tokio::spawn(serve(peer, Arc::new(Mutex::new(answers)), told));
        let (rpc, events, _) = Rpc::open(ours, "42").await.unwrap();
        (rpc, tell, events)
    }

    #[tokio::test]
    async fn the_favourites_say_who_is_there_and_which_is_gone() {
        let (rpc, _tell, _events) = signed_in().await;
        let one = |id: &str| Favourite { id: id.into(), name: "as it was called".into(), server: "My server".into() };
        let all = favourites(&rpc, &[one("11"), one("99"), one("10")]).await;
        let said: Vec<_> = all.iter().map(|place| (place.name.as_str(), place.count, place.limit, place.gone)).collect();
        assert_eq!(said, [("Gaming", 1, 5, false), ("as it was called", 0, 0, true), ("General", 3, 0, false)], "in the order they were chosen in");
        assert_eq!(all[2].who, ["me", "Alex", "Maria"]);
        assert_eq!(favourite(&rpc, "11").await, Ok(Favourite { id: "11".into(), name: "Gaming".into(), server: "My server".into() }));
        assert_eq!(favourite(&rpc, "99").await, Err(Failure::Refused(NO_SUCH_CHANNEL)));
    }
    #[tokio::test]
    async fn a_server_shows_its_voice_channels_as_they_stand_in_discord() {
        let (rpc, _tell, _events) = signed_in().await;
        assert_eq!(servers(&rpc).await.unwrap().iter().map(|server| server.name.as_str()).collect::<Vec<_>>(), ["My server", "the other one"]);
        let gaming = Favourite { id: "11".into(), ..Default::default() };
        let all = of_server(&rpc, "7", &[gaming]).await.unwrap();
        assert_eq!(all.iter().map(|place| (place.name.as_str(), place.favourite)).collect::<Vec<_>>(), [("Gaming", true), ("General", false), ("Full", false), ("Secret", false)]);
        assert_eq!(of_server(&rpc, "8", &[]).await.unwrap().len(), 1);
    }
    #[test]
    fn a_favourite_that_was_renamed_is_called_so_the_next_time() {
        let one = |id: &str, name: &str| Favourite { id: id.into(), name: name.into(), server: "My server".into() };
        let now = |id: &str, name: &str, gone| Place { id: id.into(), name: name.into(), gone, ..Default::default() };
        let before = [one("10", "General"), one("11", "Gaming")];
        assert_eq!(renamed(&before, &[now("10", "General", false), now("11", "Gaming", false)]), None);
        assert_eq!(renamed(&before, &[now("10", "Lounge", false), now("11", "", true)]), Some(vec![one("10", "Lounge"), one("11", "Gaming")]), "one that is gone keeps its name");
    }
}
