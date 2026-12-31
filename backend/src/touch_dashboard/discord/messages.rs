//! Who writes to you. Only in MYLE's memory: in no file, in no log, and gone
//! with MYLE. The words themselves reach the page only if you chose so.
use std::collections::VecDeque;
use std::fmt;
use serde::Serialize;
use serde_json::Value;
use super::voice::Account;

/// The page shows no more than these.
const MOST: usize = 20;
const LONGEST_TITLE: usize = 80;
const LONGEST: usize = 200;

/// How much of a message is shown. Whoever stands beside the screen sees it as well.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::touch_dashboard) enum Shows {
    Nothing,
    #[default]
    Names,
    Everything,
}
#[derive(Clone, PartialEq, Serialize)]
pub(crate) struct Message {
    id: String,
    /// Who wrote, and where, as Discord itself says it: "Maria (#general)".
    title: String,
    /// The first of its words, if they are to be shown.
    words: Option<String>,
    picture: Option<String>,
    /// Unix milliseconds.
    at: u64,
}
/// Nothing of a message is written down, not even by mistake.
impl fmt::Debug for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Message(…)")
    }
}
/// In one line, and not too long.
fn line(text: &str, longest: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.char_indices().nth(longest) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text,
    }
}
impl Message {
    /// From what Discord tells of a notification.
    pub(super) fn from(data: &Value) -> Option<Self> {
        let message = &data["message"];
        let id = message["id"].as_str().filter(|id| !id.is_empty() && id.len() <= 32)?.to_owned();
        let author = Account::from(&message["author"]);
        let title = line(data["title"].as_str().unwrap_or_default(), LONGEST_TITLE);
        let title = if title.is_empty() { author.as_ref().map(|author| line(&author.name, LONGEST_TITLE)).unwrap_or_else(|| "Somebody".into()) } else { title };
        let words = Some(line(data["body"].as_str().unwrap_or_default(), LONGEST)).filter(|words| !words.is_empty());
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64);
        Some(Self { id, title, words, picture: author.and_then(|author| author.picture), at })
    }
}

#[derive(Default)]
pub(super) struct Messages {
    shows: Shows,
    /// The newest first.
    list: VecDeque<Message>,
    /// Goes up with every change.
    pub(super) version: u64,
}
impl Messages {
    pub(super) fn wanted(&self) -> bool {
        self.shows != Shows::Nothing
    }
    /// Less is to be seen from now on, or more. What was not kept does not come back.
    pub(super) fn show(&mut self, shows: Shows) {
        if self.shows == shows {
            return;
        }
        self.shows = shows;
        self.version += 1;
        match shows {
            Shows::Nothing => self.list.clear(),
            Shows::Names => self.list.iter_mut().for_each(|message| message.words = None),
            Shows::Everything => {}
        }
    }
    pub(super) fn arrived(&mut self, mut message: Message) {
        // Two Discords of the same account tell of the same one.
        if !self.wanted() || self.list.iter().any(|known| known.id == message.id) {
            return;
        }
        if self.shows == Shows::Names {
            message.words = None;
        }
        self.list.push_front(message);
        self.list.truncate(MOST);
        self.version += 1;
    }
    /// Another account, or none: these are nobody's any more.
    pub(super) fn forget(&mut self) {
        self.list.clear();
        self.version += 1;
    }
    pub(super) fn all(&self) -> Vec<Message> {
        self.list.iter().cloned().collect()
    }
}

/// A notification that is made up.
#[cfg(test)]
pub(super) fn made_up(id: &str, who: &str, body: &str) -> Value {
    serde_json::json!({
        "channel_id": "12", "title": format!("{who} (#general)"), "body": body, "icon_url": "https://elsewhere.example/picture.gif",
        "message": { "id": id, "content": body, "author": { "id": "2", "username": who, "avatar": "a_0123" } },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(messages: &Messages) -> Vec<Option<String>> {
        messages.all().into_iter().map(|message| message.words).collect()
    }

    #[test]
    fn a_message_is_one_line_from_discord_itself() {
        let message = Message::from(&made_up("1", "Maria", "  come\n\n  here ")).unwrap();
        assert_eq!((message.title.as_str(), message.words.as_deref()), ("Maria (#general)", Some("come here")));
        assert_eq!(message.picture.as_deref(), Some("https://cdn.discordapp.com/avatars/2/a_0123.png?size=128"), "never from an address that somebody sent");
        let long = Message::from(&made_up("1", &"λ".repeat(500), &"λ ".repeat(500))).unwrap();
        assert!(long.title.chars().count() <= LONGEST_TITLE + 1 && long.words.unwrap().chars().count() <= LONGEST + 1);
        assert_eq!(Message::from(&made_up("1", "Maria", "")).unwrap().words, None, "a picture without words");
        assert!(Message::from(&serde_json::json!({ "title": "x" })).is_none());
        assert_eq!(format!("{message:?}"), "Message(…)");
    }
    #[test]
    fn only_as_much_is_kept_as_may_be_shown() {
        let message = |id: usize| Message::from(&made_up(&id.to_string(), "Maria", "secret")).unwrap();
        let mut messages = Messages::default();
        messages.arrived(message(1));
        messages.arrived(message(1));
        assert_eq!(words(&messages), [None], "names only, and each once");
        messages.show(Shows::Everything);
        messages.arrived(message(2));
        assert_eq!(words(&messages), [Some("secret".into()), None], "what was not kept does not come back");
        messages.show(Shows::Names);
        assert_eq!(words(&messages), [None, None]);
        (3..40).for_each(|id| messages.arrived(message(id)));
        assert_eq!((messages.all().len(), messages.all()[0].id.as_str()), (MOST, "39"));
        let before = messages.version;
        messages.show(Shows::Nothing);
        messages.arrived(message(50));
        assert!(messages.all().is_empty() && messages.version == before + 1);
    }
}
