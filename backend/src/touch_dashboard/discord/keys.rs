//! What lets MYLE talk to your Discord: your own application's number and
//! secret, and what Discord gave for your OK. Sealed for this Windows user
//! (DPAPI), and never shown again: not to a page, not in a log.
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Mutex;
use crate::account::vault;

/// What the OK is for: the voice of the Discord on this PC, and who you are.
pub(super) const FOR: [&str; 2] = ["rpc", "identify"];
/// The other OK, for who writes to you. It is asked for by itself: without it everything else works.
pub(super) const FOR_MESSAGES: [&str; 3] = ["rpc", "identify", READS_MESSAGES];
pub(super) const READS_MESSAGES: &str = "rpc.notifications.read";
/// Got anew this long before it ends, in seconds.
const EARLY: i64 = 10 * 60;
const TOKENS: &str = "https://discord.com/api/oauth2/token";
const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Trouble {
    /// Never given, taken back, or for another account.
    NeedsOk,
    /// Discord does not know the application, or its secret is another one.
    WrongApplication,
    /// Discord's website cannot be reached now.
    NoInternet,
}

/// The names are those of the old Touch, whose file this can take over.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Session {
    client_id: String,
    client_secret: String,
    access_token: String,
    refresh_token: String,
    /// Unix seconds.
    expires_at: i64,
    user_id: String,
}
impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Session(sealed)")
    }
}
impl Session {
    /// `Err`: that cannot be an application of Discord's.
    pub(super) fn new(application: &str, secret: &str) -> Result<Self, String> {
        let (application, secret) = (application.trim(), secret.trim());
        if !(15..=20).contains(&application.len()) || !application.bytes().all(|b| b.is_ascii_digit()) {
            return Err("The application ID is a long number. It is on the page \"General Information\" of your application.".into());
        }
        if !(16..=128).contains(&secret.len()) || !secret.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("That does not look like a client secret. It is on the page \"OAuth2\" of your application.".into());
        }
        Ok(Self { client_id: application.into(), client_secret: secret.into(), ..Default::default() })
    }
    /// From a file that somebody else may have written.
    pub(in crate::touch_dashboard) fn read(plain: &[u8]) -> Option<Self> {
        let session: Self = serde_json::from_slice(plain).ok()?;
        Self::new(&session.client_id, &session.client_secret).ok().map(|_| session)
    }
    fn has_ok(&self) -> bool {
        !self.access_token.is_empty()
    }
}
fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs() as i64)
}

/// Discord's website: a form, and its answer with the HTTP status. `None`: not reached.
pub(super) trait Web: Send + Sync {
    fn ask(&self, form: Vec<(&'static str, String)>) -> BoxFuture<'_, Option<(u16, Value)>>;
}
pub(super) struct Website(String);
impl Default for Website {
    fn default() -> Self {
        Self(super::trial().map_or_else(|| TOKENS.into(), |(_, address)| address))
    }
}
impl Web for Website {
    fn ask(&self, form: Vec<(&'static str, String)>) -> BoxFuture<'_, Option<(u16, Value)>> {
        Box::pin(async move {
            // The way to write a form is the one of an address behind its question mark.
            let body = reqwest::Url::parse_with_params("https://localhost/", &form).ok()?.query()?.to_owned();
            let client = reqwest::Client::builder().timeout(PATIENCE).redirect(reqwest::redirect::Policy::none()).build().ok()?;
            let request = client.post(&self.0).header("Content-Type", "application/x-www-form-urlencoded").body(body);
            let response = request.send().await.ok()?;
            let status = response.status().as_u16();
            Some((status, response.json().await.unwrap_or_default()))
        })
    }
}

pub(super) struct Keys {
    path: Option<PathBuf>,
    /// Held while Discord's website is asked: two Discords at once would each use up the other's.
    session: Mutex<Option<Session>>,
    web: Box<dyn Web>,
}
impl Keys {
    pub(super) fn at(path: Option<PathBuf>, web: Box<dyn Web>) -> Arc<Self> {
        let session = path.as_deref().and_then(vault::load).and_then(|plain| Session::read(&plain));
        Arc::new(Self { path, session: Mutex::new(session), web })
    }
    fn keep(&self, session: Option<&Session>) -> Result<(), String> {
        let Some(path) = &self.path else { return Ok(()) };
        match session {
            Some(session) => vault::save(path, &serde_json::to_vec(session).map_err(|error| error.to_string())?),
            None => {
                vault::remove(path);
                if path.exists() { Err("Windows did not let the connection to Discord be removed.".into()) } else { Ok(()) }
            }
        }
    }
    /// The number of the application, if there is one.
    pub(super) async fn application(&self) -> Option<String> {
        self.session.lock().await.as_ref().map(|session| session.client_id.clone())
    }
    pub(super) async fn has_ok(&self) -> bool {
        self.session.lock().await.as_ref().is_some_and(Session::has_ok)
    }
    /// Another application, or the old Touch's connection; `None` forgets it.
    pub(super) async fn set(&self, new: Option<Session>) -> Result<(), String> {
        let mut session = self.session.lock().await;
        self.keep(new.as_ref())?;
        *session = new;
        Ok(())
    }
    /// The OK is of no use any more. The application stays, so that one tap is enough for a new one.
    pub(super) async fn lost_ok(&self) {
        let mut session = self.session.lock().await;
        if let Some(session) = session.as_mut() {
            *session = Session { client_id: session.client_id.clone(), client_secret: session.client_secret.clone(), ..Default::default() };
            let _ = self.keep(Some(session));
        }
    }
    /// A token that is good for a while yet.
    pub(super) async fn token(&self) -> Result<String, Trouble> {
        let mut session = self.session.lock().await;
        let one = session.as_mut().filter(|session| session.has_ok()).ok_or(Trouble::NeedsOk)?;
        if one.expires_at <= now() + EARLY {
            self.renew(one).await?;
        }
        Ok(one.access_token.clone())
    }
    /// Discord did not take this token.
    pub(super) async fn instead_of(&self, refused: &str) -> Result<String, Trouble> {
        let mut session = self.session.lock().await;
        let one = session.as_mut().filter(|session| session.has_ok()).ok_or(Trouble::NeedsOk)?;
        // Another Discord on this PC may have been here first.
        if one.access_token == refused {
            self.renew(one).await?;
        }
        Ok(one.access_token.clone())
    }
    async fn renew(&self, session: &mut Session) -> Result<(), Trouble> {
        let refresh = session.refresh_token.clone();
        self.exchange(session, "refresh_token", "refresh_token", refresh, &FOR).await
    }
    /// The user said yes in Discord to `what`, and Discord gave this for it. If it comes to nothing, the OK from before stays.
    pub(super) async fn approved(&self, code: &str, what: &[&str]) -> Result<String, Trouble> {
        let mut session = self.session.lock().await;
        let one = session.as_mut().ok_or(Trouble::NeedsOk)?;
        self.exchange(one, "authorization_code", "code", code.to_owned(), what).await?;
        Ok(one.access_token.clone())
    }
    async fn exchange(&self, session: &mut Session, grant: &str, name: &'static str, value: String, what: &[&str]) -> Result<(), Trouble> {
        if value.is_empty() {
            return Err(Trouble::NeedsOk);
        }
        let form = vec![("client_id", session.client_id.clone()), ("client_secret", session.client_secret.clone()), ("grant_type", grant.to_owned()), (name, value)];
        let (status, answer) = self.web.ask(form).await.ok_or(Trouble::NoInternet)?;
        match status {
            200..=299 => {}
            401 => return Err(Trouble::WrongApplication),
            400 | 403 => return Err(if answer["error"] == "invalid_client" { Trouble::WrongApplication } else { Trouble::NeedsOk }),
            _ => return Err(Trouble::NoInternet),
        }
        let text = |name: &str| answer[name].as_str().filter(|text| !text.is_empty() && text.len() <= 4096).map(str::to_owned);
        let given = answer["scope"].as_str().unwrap_or_default();
        if !what.iter().all(|one| given.split_whitespace().any(|part| part == *one)) {
            return Err(Trouble::NeedsOk);
        }
        session.access_token = text("access_token").ok_or(Trouble::NoInternet)?;
        // Without a new one the old one stays good.
        session.refresh_token = text("refresh_token").unwrap_or_else(|| std::mem::take(&mut session.refresh_token));
        session.expires_at = now() + answer["expires_in"].as_i64().unwrap_or(0).clamp(0, 366 * 24 * 3600);
        // It works now, and that is what counts; the next start would ask once more.
        if let Err(error) = self.keep(Some(session)) {
            crate::crash_log::note("Touch Dashboard", &format!("The connection to Discord was not kept: {error}"));
        }
        Ok(())
    }
    /// It is this account that said yes.
    pub(super) async fn belongs_to(&self, user: &str) {
        let mut session = self.session.lock().await;
        if let Some(session) = session.as_mut().filter(|session| session.user_id != user) {
            session.user_id = user.to_owned();
            let _ = self.keep(Some(session));
        }
    }
    /// Whether another account than the one that said yes is signed in to that Discord.
    pub(super) async fn is_for_another(&self, user: &str) -> bool {
        self.session.lock().await.as_ref().is_some_and(|session| session.has_ok() && !session.user_id.is_empty() && session.user_id != user)
    }
}

/// For the tests of the whole connection.
#[cfg(test)]
pub(super) mod made_up {
    use std::sync::Mutex as StdMutex;
    use serde_json::json;
    use super::*;

    type Answers = Vec<Option<(u16, Value)>>;
    /// Answers with what it was given, one after the other, and remembers what it was asked for.
    #[derive(Clone, Default)]
    pub(in super::super) struct MadeUp {
        pub(in super::super) answers: Arc<StdMutex<Answers>>,
        pub(in super::super) asked: Arc<StdMutex<Vec<String>>>,
    }
    impl Web for MadeUp {
        fn ask(&self, form: Vec<(&'static str, String)>) -> BoxFuture<'_, Option<(u16, Value)>> {
            let text = |name: &str| form.iter().find(|(known, _)| *known == name).map(|(_, value)| value.clone()).unwrap_or_default();
            self.asked.lock().unwrap().push(format!("{} {}{}", text("grant_type"), text("code"), text("refresh_token")));
            let mut answers = self.answers.lock().unwrap();
            let answer = if answers.is_empty() { None } else { answers.remove(0) };
            Box::pin(async move { answer })
        }
    }
    pub(in super::super) fn tokens(name: &str) -> Option<(u16, Value)> {
        Some((200, json!({ "access_token": format!("access-{name}"), "refresh_token": format!("refresh-{name}"), "expires_in": 604_800, "scope": "rpc identify", "token_type": "Bearer" })))
    }
    pub(in super::super) fn tokens_for_messages(name: &str) -> Option<(u16, Value)> {
        tokens(name).map(|(status, mut answer)| {
            answer["scope"] = json!("rpc identify rpc.notifications.read");
            (status, answer)
        })
    }
    pub(in super::super) fn session(ok: Option<&str>, expires_in: i64) -> Session {
        let mut session = Session::new("123456789012345678", "a-secret-of-an-application").unwrap();
        if let Some(name) = ok {
            session.access_token = format!("access-{name}");
            session.refresh_token = format!("refresh-{name}");
            session.expires_at = now() + expires_in;
            session.user_id = "1".into();
        }
        session
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use super::made_up::{MadeUp, session, tokens};
    use super::*;

    fn keys(web: &MadeUp, answers: Vec<Option<(u16, Value)>>, one: Session) -> Arc<Keys> {
        *web.answers.lock().unwrap() = answers;
        Arc::new(Keys { path: None, session: Mutex::new(Some(one)), web: Box::new(web.clone()) })
    }

    #[tokio::test]
    async fn a_token_that_ends_soon_is_renewed_and_only_once_for_two_who_ask() {
        let web = MadeUp::default();
        let keys = keys(&web, vec![tokens("new"), tokens("newer")], session(Some("old"), 60));
        let (first, second) = tokio::join!(keys.token(), keys.token());
        assert_eq!((first.as_deref(), second.as_deref()), (Ok("access-new"), Ok("access-new")));
        assert_eq!(*web.asked.lock().unwrap(), ["refresh_token refresh-old"]);
        assert_eq!(keys.instead_of("access-old").await.as_deref(), Ok("access-new"), "somebody else has renewed it already");
        assert_eq!(keys.instead_of("access-new").await.as_deref(), Ok("access-newer"));
    }
    #[tokio::test]
    async fn a_no_of_the_website_says_what_has_to_be_done() {
        for (answer, trouble) in [
            (Some((400, json!({ "error": "invalid_grant" }))), Trouble::NeedsOk),
            (Some((401, json!({ "error": "invalid_client" }))), Trouble::WrongApplication),
            (Some((400, json!({ "error": "invalid_client" }))), Trouble::WrongApplication),
            (Some((502, Value::Null)), Trouble::NoInternet),
            (Some((429, Value::Null)), Trouble::NoInternet),
            (None, Trouble::NoInternet),
        ] {
            let web = MadeUp::default();
            let keys = keys(&web, vec![answer.clone()], session(Some("old"), 0));
            assert_eq!(keys.token().await, Err(trouble), "{answer:?}");
            assert!(keys.has_ok().await, "it may still be good later: only Discord's own no counts");
        }
        let web = MadeUp::default();
        assert_eq!(keys(&web, vec![], session(None, 0)).token().await, Err(Trouble::NeedsOk));
        assert!(web.asked.lock().unwrap().is_empty());
    }
    #[tokio::test]
    async fn an_ok_without_all_that_is_needed_is_none() {
        let web = MadeUp::default();
        let less = Some((200, json!({ "access_token": "a", "refresh_token": "r", "expires_in": 60, "scope": "identify" })));
        assert_eq!(keys(&web, vec![less], session(None, 0)).approved("code", &FOR).await, Err(Trouble::NeedsOk));
        // Without the OK for the messages the one from before is as good as it was.
        let keys = keys(&web, vec![tokens("new")], session(Some("old"), 90_000));
        assert_eq!(keys.approved("code", &FOR_MESSAGES).await, Err(Trouble::NeedsOk));
        assert_eq!(keys.token().await.as_deref(), Ok("access-old"));
    }
    #[tokio::test]
    async fn it_is_kept_sealed_and_a_lost_ok_leaves_the_application() {
        let path = crate::test_dirs::temp_dir("touch-discord").join("discord.bin");
        let web = MadeUp::default();
        *web.answers.lock().unwrap() = vec![tokens("one")];
        let keys = Keys::at(Some(path.clone()), Box::new(web.clone()));
        assert_eq!(keys.application().await, None);
        keys.set(Some(session(None, 0))).await.unwrap();
        keys.approved("code", &FOR).await.unwrap();
        keys.belongs_to("1").await;
        assert_eq!(*web.asked.lock().unwrap(), ["authorization_code code"]);
        let sealed = std::fs::read(&path).unwrap();
        assert!(!String::from_utf8_lossy(&sealed).contains("access"));

        let again = Keys::at(Some(path.clone()), Box::new(web.clone()));
        assert_eq!(again.token().await.as_deref(), Ok("access-one"));
        assert!(again.is_for_another("2").await && !again.is_for_another("1").await);
        again.lost_ok().await;
        assert_eq!((again.has_ok().await, again.application().await.as_deref()), (false, Some("123456789012345678")));
        assert!(!again.is_for_another("2").await, "the next yes may be anybody's");
        again.set(None).await.unwrap();
        assert!(!path.exists());
    }
    #[test]
    fn a_session_is_never_written_down_by_mistake() {
        assert_eq!(format!("{:?}", session(Some("x"), 0)), "Session(sealed)");
    }
    #[test]
    fn what_cannot_be_an_application_is_told_at_once() {
        assert!(Session::new(" 123456789012345678 ", " a-secret-of-an-application ").is_ok());
        for (id, secret) in [("", "a-secret-of-an-application"), ("my app", "a-secret-of-an-application"), ("123456789012345678", ""), ("123456789012345678", "with a space in it")] {
            assert!(Session::new(id, secret).is_err(), "{id} {secret}");
        }
        assert!(Session::read(b"{}").is_none() && Session::read(b"half a fi").is_none());
    }
}
