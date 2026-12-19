// ! Everything that talks to Discord for the Quests page. ! ! The quest endpoints are the ones Discord's own client uses: the list, ! accepting a quest, a video timestamp, a game heartbeat and claiming a ! reward. Two of them carry telemetry that says which client is asking: a ! video quest posts with `X-Super-Properties` of a Windows desktop, and a ! mobile-only video quest with those of an Android phone, which is the whole ! reason a phone quest can be finished from a PC.
use std::sync::OnceLock;
use std::time::Duration;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use reqwest::Method;
use serde_json::{Value, json};
use zeroize::Zeroizing;
use super::models::{AccountInfo, ClaimOutcome, QuestPage};
use super::parser;
const API: &str = "https://discord.com/api/v9";
/// The token is copied from Discord's browser client, so the ordinary API
/// requests say they are that browser. A browser token used with desktop
/// telemetry is a mismatch Discord can end the session over.
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/152.0.7977.169 Safari/537.36";
const WEB_VERSION: &str = "152.0.7977.169";
/// Only the video-progress route needs the Windows desktop client's identity.
const CLIENT_VERSION: &str = "1.0.9274";
const ELECTRON_VERSION: &str = "44.12.1";
const DESKTOP_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) discord/1.0.9274 Chrome/152.0.7977.169 Electron/44.12.1 Safari/537.36";
const LOCALE: &str = "en-US";
/// Where Discord publishes the build number of its current client.
const WEB_APP: &str = "https://discord.com/app";
/// Used until the real one is read from the web app; verified against Discord
/// Stable for Windows x64 on 2026-12-18.
const FALLBACK_BUILD_NUMBER: u64 = 696_846;
const NATIVE_BUILD_NUMBER: u64 = 101_645;
/// Discord answers a request whose client build number is wrong with an **empty
/// quest list**, not an error: measured on 2026-11-25 as 28 quests (no
/// telemetry at all) and 63 **with** `WATCH_VIDEO` and `WATCH_VIDEO_ON_MOBILE`
/// once the number was current. So it is read from Discord's own web app and
/// kept for the run.
static BUILD_NUMBER: std::sync::OnceLock<std::sync::atomic::AtomicU64> = std::sync::OnceLock::new();
static CLIENT_LAUNCH_ID: OnceLock<String> = OnceLock::new();
static CLIENT_SESSION_ID: OnceLock<String> = OnceLock::new();
static LAUNCH_SIGNATURE: OnceLock<String> = OnceLock::new();
fn build_number() -> u64 {
    BUILD_NUMBER
        .get()
        .map(|number| number.load(std::sync::atomic::Ordering::Relaxed))
        .filter(|number| *number > 0)
        .unwrap_or(FALLBACK_BUILD_NUMBER)
}
fn store_build_number(number: u64) {
    let cell = BUILD_NUMBER.get_or_init(|| std::sync::atomic::AtomicU64::new(0));
    cell.store(number, std::sync::atomic::Ordering::Relaxed);
}
/// The build number Discord's web app reports, or `None` when it cannot be read.
async fn read_build_number(http: &reqwest::Client) -> Option<u64> {
    parse_build_number(&http.get(WEB_APP).send().await.ok()?.text().await.ok()?)
}
/// `"BUILD_NUMBER":"681034"` anywhere in Discord's page, as one number.
fn parse_build_number(page: &str) -> Option<u64> {
    let at = page.find("BUILD_NUMBER")?;
    let after = &page[at + "BUILD_NUMBER".len()..];
    let after = &after[after.find(':')? + 1..];
    let digits: String = after
        .trim_start()
        .trim_start_matches('"')
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok().filter(|number| *number > 1000)
}
/// A copy of Discord's detectable-games list, which the C# app used too: smaller
/// and quicker than the API, and it needs no login.
const DETECTABLE_MIRROR: &str = "https://markterence.github.io/discord-quest-completer/detectable.json";
/// What Discord answered, in the words the page can show.
#[derive(Clone, Debug, PartialEq)]
pub struct ApiError {
    /// The HTTP status, when available.
    pub status: Option<u16>,
    pub message: String,
    /// Discord wants a captcha, which this page does not solve.
    pub captcha: bool,
    /// Seconds Discord asked to wait, from a 429.
    pub retry_after: Option<f64>,
    /// The token was refused: the page has to be given a new one.
    pub unauthorized: bool,
}
impl ApiError {
    fn network(error: reqwest::Error) -> Self {
        ApiError {
            status: None,
            message: if error.is_timeout() {
                "Discord took too long to answer.".into()
            } else if error.is_connect() {
                "Discord could not be reached. Check the connection, or a VPN or proxy in the way.".into()
            } else {
                format!("The request to Discord failed: {error}")
            },
            captcha: false,
            retry_after: None,
            unauthorized: false,
        }
    }
    /// From a refused response: Discord's own `message` and `code` when it sent them.
    fn refused(status: u16, body: &str) -> Self {
        let parsed: Value = serde_json::from_str(body).unwrap_or(Value::Null);
        let captcha = parsed.get("captcha_key").is_some_and(|key| !key.is_null())
            || parsed.get("captcha_sitekey").is_some_and(|key| !key.is_null());
        let message = parsed
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_string)
            .filter(|message| !message.trim().is_empty());
        let code = parsed.get("code").and_then(Value::as_i64);
        let described = match (message, code) {
            (Some(message), Some(code)) => format!("{message} (code {code})"),
            (Some(message), None) => message,
            (None, Some(code)) => format!("Discord refused the request (code {code})."),
            (None, None) => match status {
                401 => "Discord did not accept the token. Paste a fresh one.".into(),
                403 => "This Discord account is not allowed to do that.".into(),
                404 => "Discord does not know that quest any more.".into(),
                _ => format!("Discord refused the request (HTTP {status})."),
            },
        };
        ApiError {
            status: Some(status),
            message: if captcha { format!("{described} It needs a captcha.") } else { described },
            captcha,
            retry_after: parsed.get("retry_after").and_then(Value::as_f64),
            unauthorized: status == 401,
        }
    }
}
impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
/// Discord, with the user's own token.
pub struct DiscordApi {
    http: reqwest::Client,
    token: Zeroizing<String>,
}
impl DiscordApi {
    pub fn new(token: Zeroizing<String>) -> Result<Self, ApiError> {
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().first().is_some_and(is_discord_api_url)
                    && !is_discord_api_url(attempt.url())
                {
                    return attempt.stop();
                }
                if attempt.previous().len() >= 10 {
                    return attempt.error("Too many redirects");
                }
                attempt.follow()
            }))
            .build()
            .map_err(ApiError::network)?;
        Ok(DiscordApi { http, token })
    }
    /// The signed-in user: this is what a pasted token is checked with.
    pub async fn account(&self) -> Result<AccountInfo, ApiError> {
        let me = self.get_json(&format!("{API}/users/@me")).await?;
        let id = text(&me, "id").unwrap_or_default();
        let username = text(&me, "username").unwrap_or_else(|| "?".into());
        let display_name = text(&me, "global_name").unwrap_or_else(|| username.clone());
        let avatar_url = match (id.is_empty(), text(&me, "avatar")) {
            (false, Some(hash)) => {
                let extension = if hash.starts_with("a_") { "gif" } else { "png" };
                Some(format!("https://cdn.discordapp.com/avatars/{id}/{hash}.{extension}?size=128"))
            }
            _ => None,
        };
        Ok(AccountInfo { id, username, display_name, avatar_url })
    }
    /// Every quest Discord is showing this account, finished or not, with what
    /// Discord says about the account own access. The client build number is
    /// read first, and asked for again when the answer comes back empty: a stale
    /// one is exactly what makes Discord answer with no quests at all.
    pub async fn quests(&self, now: i64) -> Result<QuestPage, ApiError> {
        self.ensure_build_number().await;
        let mut page = self.quest_page(now).await?;
        if page.quests.is_empty() {
            self.refresh_build_number().await;
            page = self.quest_page(now).await?;
        }
        Ok(page)
    }
    async fn quest_page(&self, now: i64) -> Result<QuestPage, ApiError> {
        let root = self.get_json(&format!("{API}/quests/@me")).await?;
        parser::parse_page(&root, now).map_err(|message| ApiError {
            status: Some(200),
            message: message.into(),
            captcha: false,
            retry_after: None,
            unauthorized: false,
        })
    }
    /// Reads the build number once for the run, unless it is already known.
    async fn ensure_build_number(&self) {
        if BUILD_NUMBER
            .get()
            .is_some_and(|number| number.load(std::sync::atomic::Ordering::Relaxed) > 0)
        {
            return;
        }
        self.refresh_build_number().await;
    }
    async fn refresh_build_number(&self) {
        if let Some(number) = read_build_number(&self.http).await {
            store_build_number(number);
        }
    }
    /// Accepts a quest, so that its progress is counted at all. The route is
    /// `enroll`, not `accept` (that one is 404), and it wants a `location`:
    /// `0` is what Discord's own client sends from the quests page.
    pub async fn accept(&self, quest_id: &str) -> Result<(), ApiError> {
        let url = format!("{API}/quests/{}/enroll", quest_path(quest_id)?);
        self.send(self.request(Method::POST, &url).json(&json!({ "location": 0 })), false)
            .await
            .map(|_| ())
    }
    /// One video timestamp. The desktop client's telemetry is the only shape
    /// Discord answers here — a phone's, or none at all, is a 404 — and a
    /// mobile-only quest is finished by exactly this call. The answer says
    /// whether Discord now counts the quest as finished.
    pub async fn video_progress(&self, quest_id: &str, timestamp_seconds: i64) -> Result<bool, ApiError> {
        let url = format!("{API}/quests/{}/video-progress", quest_path(quest_id)?);
        // Exactly what Discord's client posts: a timestamp, and nothing else.
        let body = json!({ "timestamp": timestamp_seconds.max(0) });
        let answer = self.send(self.request_desktop(Method::POST, &url).json(&body), false).await?;
        let parsed: Value = serde_json::from_str(&answer).unwrap_or(Value::Null);
        Ok(parsed.get("completed_at").is_some_and(|completed| !completed.is_null()))
    }
    /// Claims a reward. A captcha, or a reward already claimed, is answered as such
    /// rather than raised: both are ordinary outcomes of this page.
    pub async fn claim(&self, quest_id: &str) -> Result<ClaimOutcome, ApiError> {
        let url = format!("{API}/quests/{}/claim-reward", quest_path(quest_id)?);
        let body = json!({ "platform": 0, "location": 1 });
        match self.send(self.request(Method::POST, &url).json(&body), true).await {
            Ok(_) => Ok(ClaimOutcome {
                claimed: true,
                needs_captcha: false,
                message: "Reward claimed.".into(),
            }),
            Err(error) if error.status == Some(409) => Ok(ClaimOutcome {
                claimed: true,
                needs_captcha: false,
                message: "Discord says the reward was already claimed.".into(),
            }),
            Err(error) if error.captcha => Ok(ClaimOutcome {
                claimed: false,
                needs_captcha: true,
                message: "Discord wants a captcha to claim this one. Claim it in Discord.".into(),
            }),
            Err(error) => Err(error),
        }
    }
    /// The executable names Discord looks for, for a few applications at once.
    /// Twenty-five to a request, as the C# app did, so a long list never makes a
    /// URL Discord refuses.
    pub async fn applications_public(&self, application_ids: &[String]) -> Result<Vec<Value>, ApiError> {
        let mut seen = std::collections::HashSet::new();
        let ids: Vec<&str> = application_ids
            .iter()
            .map(String::as_str)
            .filter(|id| is_numeric(id) && seen.insert(*id))
            .collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut items = Vec::new();
        for chunk in ids.chunks(25) {
            let query: Vec<String> = chunk.iter().map(|id| format!("application_ids={id}")).collect();
            let url = format!("{API}/applications/public?{}", query.join("&"));
            match self.get_json(&url).await {
                Ok(Value::Array(mut page)) => items.append(&mut page),
                Ok(_) => {}
                // A batch that fails must not throw away the ones that worked.
                Err(error) if items.is_empty() => return Err(error),
                Err(_) => break,
            }
        }
        Ok(items)
    }
    /// Discord's list of detectable games: the mirror first, the API as a fallback.
    pub async fn detectable(&self) -> Result<String, ApiError> {
        match self.send(self.http.get(DETECTABLE_MIRROR), false).await {
            Ok(body) if !body.trim().is_empty() => Ok(body),
            _ => {
                let body = self
                    .send(self.request(Method::GET, &format!("{API}/applications/detectable")), false)
                    .await?;
                Ok(body)
            }
        }
    }
    /// A GET, with exactly the headers Discord's API answers to. There is no
    /// flag to make it carry client telemetry: that is what hid the quest list,
    /// so the one request that may carry it is a mobile video's progress.
    async fn get_json(&self, url: &str) -> Result<Value, ApiError> {
        let body = self.send(self.request(Method::GET, url), false).await?;
        if body.trim().is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&body).map_err(|error| ApiError {
            status: Some(200),
            message: format!("Discord answered something this page could not read ({error})."),
            captcha: false,
            retry_after: None,
            unauthorized: false,
        })
    }
    /// A request as the browser the token came from. Discord's web client is
    /// what the token belongs to; claiming to be the desktop client can make
    /// Discord end that browser session.
    fn request(&self, method: Method, url: &str) -> reqwest::RequestBuilder {
        self.authorized(method, url)
            .header("X-Super-Properties", web_properties())
    }
    /// The video-progress route needs the Windows desktop client's telemetry.
    fn request_desktop(&self, method: Method, url: &str) -> reqwest::RequestBuilder {
        self.authorized(method, url)
            .header(reqwest::header::USER_AGENT, DESKTOP_USER_AGENT)
            .header("X-Super-Properties", super_properties(false))
    }
    fn authorized(&self, method: Method, url: &str) -> reqwest::RequestBuilder {
        let request = self.http
            .request(method, url)
            .header("Accept", "*/*")
            .header("Accept-Language", "en-US,en;q=0.9")
            .header("X-Discord-Locale", LOCALE);
        if reqwest::Url::parse(url).is_ok_and(|url| is_discord_api_url(&url)) {
            request.header("Authorization", self.token.as_str())
        } else {
            request
        }
    }
    /// Sends it, and turns a refusal into an [`ApiError`]. `claiming` also reads a
    /// captcha's own key, so the page can say what went wrong.
    async fn send(&self, request: reqwest::RequestBuilder, claiming: bool) -> Result<String, ApiError> {
        let response = request.send().await.map_err(ApiError::network)?;
        let status = response.status().as_u16();
        let body = response.text().await.unwrap_or_default();
        if (200..300).contains(&status) {
            return Ok(body);
        }
        let mut error = ApiError::refused(status, &body);
        if claiming && error.captcha {
            error.message = "Discord wants a captcha to claim this one. Claim it in Discord.".into();
        }
        Err(error)
    }
}
fn is_discord_api_url(url: &reqwest::Url) -> bool {
    url.scheme() == "https"
        && url.host_str() == Some("discord.com")
        && url.port_or_known_default() == Some(443)
        && url.username().is_empty()
        && url.password().is_none()
        && url.path().starts_with("/api/")
}
/// The client telemetry a request carries, base64 of JSON as Discord's client
/// sends it: a Windows desktop, or an Android phone for the mobile quests.
pub fn super_properties(mobile: bool) -> String {
    let properties = if mobile {
        json!({
            "os": "Android",
            "browser": "Discord Android",
            "device": "Pixel 7",
            "system_locale": LOCALE,
            "client_version": "253.19",
            "os_version": "14",
            "client_build_number": 253_019,
            "client_event_source": Value::Null,
            "design_id": 0,
            "release_channel": "googleRelease",
            "app_arch": "arm64-v8a",
            "os_arch": "arm64-v8a",
        })
    } else {
        json!({
            "os": "Windows",
            "browser": "Discord Client",
            "device": "",
            "system_locale": LOCALE,
            "client_version": CLIENT_VERSION,
            "os_version": "10.0.26100",
            "os_arch": "x64",
            "app_arch": "x64",
            "client_build_number": build_number(),
            "native_build_number": NATIVE_BUILD_NUMBER,
            "client_event_source": Value::Null,
            "release_channel": "stable",
            "has_client_mods": false,
            "browser_user_agent": DESKTOP_USER_AGENT,
            "browser_version": ELECTRON_VERSION,
            "os_sdk_version": "26100",
            "client_app_state": "focused",
            "client_launch_id": CLIENT_LAUNCH_ID.get_or_init(|| uuid::Uuid::new_v4().to_string()),
            "client_heartbeat_session_id": CLIENT_SESSION_ID.get_or_init(|| uuid::Uuid::new_v4().to_string()),
            "launch_signature": LAUNCH_SIGNATURE.get_or_init(|| uuid::Uuid::new_v4().to_string()),
        })
    };
    BASE64.encode(properties.to_string())
}
/// The browser client's telemetry: what Discord's web client sends for the
/// session token the page copies out of the browser.
pub fn web_properties() -> String {
    BASE64.encode(
        json!({
            "os": "Windows",
            "browser": "Chrome",
            "device": "",
            "system_locale": LOCALE,
            "browser_user_agent": USER_AGENT,
            "browser_version": WEB_VERSION,
            "os_version": "10",
            "referrer": "",
            "referring_domain": "",
            "release_channel": "stable",
            "client_build_number": build_number(),
            "client_event_source": Value::Null,
        })
        .to_string(),
    )
}
/// A quest id as Discord writes one: digits only, so a page cannot name a path.
pub fn quest_path(quest_id: &str) -> Result<&str, ApiError> {
    let quest_id = quest_id.trim();
    if !is_numeric(quest_id) || quest_id.len() > 32 {
        return Err(ApiError {
            status: None,
            message: "That is not a quest id.".into(),
            captcha: false,
            retry_after: None,
            unauthorized: false,
        });
    }
    Ok(quest_id)
}
/// Whether a string is what a Discord id or application id looks like.
pub fn is_numeric(value: &str) -> bool {
    !value.is_empty() && value.len() <= 32 && value.bytes().all(|byte| byte.is_ascii_digit())
}
fn text(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn decode(properties: &str) -> Value {
        serde_json::from_slice(&BASE64.decode(properties).unwrap()).unwrap()
    }

    #[test]
    fn authorization_is_only_sent_to_the_discord_api_over_https() {
        let api = DiscordApi::new(Zeroizing::new("test-only-credential".into())).unwrap();
        let has_auth = |url| api.request(Method::GET, url).build().unwrap().headers().contains_key(reqwest::header::AUTHORIZATION);
        assert!(has_auth("https://discord.com/api/v9/users/@me"));
        for url in [DETECTABLE_MIRROR, WEB_APP, "http://discord.com/api/v9/users/@me", "https://discord.com:8443/api/v9/users/@me", "https://discord.com.example/api/v9/users/@me"] {
            assert!(!has_auth(url), "Authorization must stay within the Discord API");
        }
    }
    #[test]
    fn the_desktop_telemetry_says_windows_and_the_mobile_one_says_android() {
        let desktop = decode(&super_properties(false));
        assert_eq!(desktop["os"], "Windows");
        assert_eq!(desktop["browser"], "Discord Client");
        assert_eq!(desktop["browser_user_agent"].as_str(), Some(DESKTOP_USER_AGENT));
        assert_eq!(desktop["client_version"].as_str(), Some(CLIENT_VERSION));
        assert_eq!(desktop["native_build_number"].as_u64(), Some(NATIVE_BUILD_NUMBER));
        assert!(DESKTOP_USER_AGENT.contains(&format!("discord/{CLIENT_VERSION}")));
        let mobile = decode(&super_properties(true));
        assert_eq!(mobile["os"], "Android");
        assert_eq!(mobile["browser"], "Discord Android");
        assert_ne!(super_properties(true), super_properties(false));
    }
    #[test]
    fn a_quest_id_is_digits_and_nothing_else() {
        assert_eq!(quest_path(" 1200000000000000001 ").unwrap(), "1200000000000000001");
        for bad in ["", "../users/@me", "123/claim-reward", "1234567890123456789012345678901234", "abc"] {
            assert!(quest_path(bad).is_err(), "{bad} was accepted");
        }
        assert!(!is_numeric("12a") && is_numeric("12"));
    }
    #[test]
    fn a_refusal_keeps_discords_own_words_and_code() {
        let error = ApiError::refused(400, r#"{"message":"Invalid Form Body","code":50035}"#);
        assert_eq!(error.message, "Invalid Form Body (code 50035)");
        assert_eq!(error.status, Some(400));
        assert!(!error.captcha && !error.unauthorized);
    }
    #[test]
    fn an_expired_token_is_told_apart_so_the_page_can_ask_for_a_new_one() {
        let error = ApiError::refused(401, r#"{"message":"401: Unauthorized","code":0}"#);
        assert!(error.unauthorized);
        assert_eq!(error.message, "401: Unauthorized (code 0)");
    }
    #[test]
    fn a_captcha_is_recognised_when_discord_asks_for_one() {
        let error = ApiError::refused(
            400,
            r#"{"captcha_key":["captcha-required"],"captcha_sitekey":"abc","message":"captcha required"}"#,
        );
        assert!(error.captcha);
        assert!(error.message.contains("captcha"));
    }
    #[test]
    fn a_rate_limit_carries_how_long_to_wait() {
        let error = ApiError::refused(429, r#"{"message":"You are being rate limited.","retry_after":4.25}"#);
        assert_eq!(error.retry_after, Some(4.25));
    }
    #[test]
    fn a_refusal_without_a_body_still_says_something_useful() {
        assert_eq!(ApiError::refused(404, "").message, "Discord does not know that quest any more.");
        assert!(ApiError::refused(500, "").message.contains("HTTP 500"));
        assert!(ApiError::refused(403, "").message.contains("not allowed"));
    }
    /// One header of a probe request.
    type Header<'a> = (&'a str, &'a str);
    /// Asks the real Discord, with the token this PC has, and prints only the
    /// shape of each answer: run it by hand when Discord changes something.
    /// `cargo test live_discord_quests -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "asks the real Discord, with the token stored on this PC"]
    async fn live_discord_quests_still_answer() {
        let Some(token) = crate::discord_quests::settings::token() else {
            println!("no token on this PC");
            return;
        };
        let api = DiscordApi::new(token).unwrap();
        match api.account().await {
            Ok(account) => println!("account: @{} ({})", account.username, account.display_name),
            Err(error) => println!("account refused: {:?} {}", error.status, error.message),
        }
        // The path the page itself takes: this is what the app will see.
        match api.quests(crate::discord_quests::unix_seconds()).await {
            Ok(page) => {
                println!("through the app's own path: {} quests", page.quests.len());
                println!("access: {:?}", page.access);
            }
            Err(error) => println!("through the app's own path: refused ({})", error.message),
        }
        // Where the video quests the advert page shows come from, and why the
        // desktop client's own telemetry is the one thing that hides everything.
        let desktop = super_properties(false);
        let phone = super_properties(true);
        let web = web_properties();
        let advert = [("Referer", "https://discord.com/ads/quests"), ("Origin", "https://discord.com")];
        let mut advert_web: Vec<Header> = advert.to_vec();
        advert_web.push(("X-Super-Properties", web.as_str()));
        let mut advert_desktop: Vec<Header> = advert.to_vec();
        advert_desktop.push(("X-Super-Properties", desktop.as_str()));
        let me = format!("{API}/quests/@me");
        let variants: Vec<(&str, String, Vec<Header>)> = vec![
            ("plain @me", me.clone(), Vec::new()),
            ("@me + desktop telemetry", me.clone(), vec![("X-Super-Properties", desktop.as_str())]),
            ("@me + web telemetry", me.clone(), vec![("X-Super-Properties", web.as_str())]),
            ("@me + phone telemetry", me.clone(), vec![("X-Super-Properties", phone.as_str())]),
            ("@me + advert page, web telemetry", me.clone(), advert_web),
            ("@me + advert page, desktop telemetry", me.clone(), advert_desktop),
            ("@me?include_unaccepted=true", format!("{me}?include_unaccepted=true"), Vec::new()),
            ("/quests/@me/home", format!("{API}/quests/@me/home"), Vec::new()),
            ("/quests/available", format!("{API}/quests/available"), Vec::new()),
            ("/quests", format!("{API}/quests"), Vec::new()),
            ("/users/@me/quests", format!("{API}/users/@me/quests"), Vec::new()),
        ];
        for (name, url, headers) in variants {
            match fetch(&api, &url, &headers).await {
                Ok(root) => println!("{name}: {}", describe(&root)),
                Err(error) => println!("{name}: refused ({error})"),
            }
        }
    }
    /// What `/quests/available` wants. It answers `Invalid Form Body` with no
    /// parameters, so the refusal names the fields it needs.
    /// `cargo test live_discord_available -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "asks the real Discord, with the token stored on this PC"]
    async fn live_discord_available_endpoint() {
        let Some(token) = crate::discord_quests::settings::token() else {
            println!("no token on this PC");
            return;
        };
        let api = DiscordApi::new(token).unwrap();
        for (name, method, url, body) in [
            ("GET plain", Method::GET, format!("{API}/quests/available"), None),
            ("GET ?location=11", Method::GET, format!("{API}/quests/available?location=11"), None),
            ("GET ?platform=desktop", Method::GET, format!("{API}/quests/available?platform=desktop"), None),
            ("GET ?game_id=all", Method::GET, format!("{API}/quests/available?game_id=all"), None),
            ("POST empty", Method::POST, format!("{API}/quests/available"), Some("{}".to_string())),
            ("POST location", Method::POST, format!("{API}/quests/available"), Some(r#"{"location":11}"#.to_string())),
        ] {
            let http = reqwest::Client::builder().user_agent(USER_AGENT).timeout(Duration::from_secs(20)).build().unwrap();
            let mut request = http
                .request(method, &url)
                .header("Authorization", api.token.as_str())
                .header("Accept", "*/*")
                .header("Accept-Language", "en-US,en;q=0.9");
            if let Some(body) = body {
                request = request.header("Content-Type", "application/json").body(body);
            }
            match request.send().await {
                Ok(response) => {
                    let status = response.status().as_u16();
                    let text = response.text().await.unwrap_or_default();
                    let short: String = text.chars().take(400).collect();
                    println!("{name}: HTTP {status} {short}");
                }
                Err(error) => println!("{name}: failed ({error})"),
            }
        }
    }
    /// The route a game quest's heartbeat lives on. `/{id}/heartbeat` is 404
    /// code 0 with telemetry, which is what an unknown route answers, so the
    /// name has changed. Anything that does not answer 404 code 0 is real.
    /// `cargo test live_discord_heartbeat_route -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "asks the real Discord, with the token stored on this PC"]
    async fn live_discord_heartbeat_route() {
        let Some(token) = crate::discord_quests::settings::token() else {
            println!("no token on this PC");
            return;
        };
        let api = DiscordApi::new(token).unwrap();
        let now = crate::discord_quests::unix_seconds();
        let Ok(page) = api.quests(now).await else {
            println!("the list could not be read");
            return;
        };
        let Some(quest) = page
            .quests
            .iter()
            .find(|quest| quest.enrolled && !quest.completed && !quest.claimed && !quest.is_expired(now))
        else {
            println!("no accepted, unexpired quest to try");
            return;
        };
        println!("using \"{}\" ({})", quest.game_name, quest.id);
        let desktop = super_properties(false);
        let plain = "{}".to_string();
        let with_key = r#"{"stream_key":null,"terminal":false}"#.to_string();
        let routes = [
            "heartbeat",
            "heartbeat/game",
            "game-heartbeat",
            "stream-heartbeat",
            "quest-heartbeat",
            "activity-heartbeat",
            "progress",
            "game-progress",
            "play-progress",
            "stream-progress",
            "presence",
            "detectable",
        ];
        for route in routes {
            for (body_name, body) in [("empty", plain.clone()), ("stream key", with_key.clone())] {
                let http = reqwest::Client::builder().user_agent(USER_AGENT).timeout(Duration::from_secs(20)).build().unwrap();
                let response = http
                    .post(format!("{API}/quests/{}/{route}", quest.id))
                    .header("Authorization", api.token.as_str())
                    .header("Accept", "*/*")
                    .header("Accept-Language", "en-US,en;q=0.9")
                    .header("Content-Type", "application/json")
                    .header("X-Super-Properties", &desktop)
                    .body(body)
                    .send()
                    .await;
                match response {
                    Ok(response) => {
                        let status = response.status().as_u16();
                        let text = response.text().await.unwrap_or_default();
                        let unknown = status == 404 && text.contains("\"code\": 0");
                        if !unknown {
                            let short: String = text.chars().take(200).collect();
                            println!("/{route} ({body_name}): HTTP {status} {short}");
                        }
                    }
                    Err(error) => println!("/{route} ({body_name}): failed ({error})"),
                }
                tokio::time::sleep(Duration::from_millis(700)).await;
            }
        }
        println!("done: anything printed above is a real route");
    }
    /// How to read a POST's refusal: an unknown route answers 401 without
    /// telemetry and 404 with it, so a known route is asked both ways.
    /// `cargo test live_discord_post_calibration -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "asks the real Discord, with the token stored on this PC"]
    async fn live_discord_post_calibration() {
        let Some(token) = crate::discord_quests::settings::token() else {
            println!("no token on this PC");
            return;
        };
        let api = DiscordApi::new(token).unwrap();
        let now = crate::discord_quests::unix_seconds();
        let Ok(page) = api.quests(now).await else {
            println!("the list could not be read");
            return;
        };
        let Some(quest) = page.quests.iter().find(|quest| !quest.claimed) else {
            println!("no quest to try");
            return;
        };
        println!("using \"{}\" ({})", quest.game_name, quest.id);
        let desktop = super_properties(false);
        let attempts = [
            ("enroll, no telemetry", format!("{API}/quests/{}/enroll", quest.id), r#"{"location":0}"#.to_string(), None),
            ("enroll, desktop telemetry", format!("{API}/quests/{}/enroll", quest.id), r#"{"location":0}"#.to_string(), Some(desktop.clone())),
            ("video-progress, no telemetry", format!("{API}/quests/{}/video-progress", quest.id), r#"{"timestamp":0}"#.to_string(), None),
            ("video-progress, desktop telemetry", format!("{API}/quests/{}/video-progress", quest.id), r#"{"timestamp":0}"#.to_string(), Some(desktop.clone())),
            ("claim-reward, no telemetry", format!("{API}/quests/{}/claim-reward", quest.id), r#"{"platform":0,"location":1}"#.to_string(), None),
            ("an invented route, no telemetry", format!("{API}/quests/{}/nothing-here", quest.id), "{}".to_string(), None),
            ("an invented route, desktop telemetry", format!("{API}/quests/{}/nothing-here", quest.id), "{}".to_string(), Some(desktop)),
        ];
        for (name, url, body, properties) in attempts {
            let http = reqwest::Client::builder().user_agent(USER_AGENT).timeout(Duration::from_secs(20)).build().unwrap();
            let mut request = http
                .post(&url)
                .header("Authorization", api.token.as_str())
                .header("Accept", "*/*")
                .header("Accept-Language", "en-US,en;q=0.9")
                .header("Content-Type", "application/json")
                .body(body);
            if let Some(properties) = &properties {
                request = request.header("X-Super-Properties", properties);
            }
            match request.send().await {
                Ok(response) => {
                    let status = response.status().as_u16();
                    let text = response.text().await.unwrap_or_default();
                    let short: String = text.chars().take(200).collect();
                    println!("{name}: HTTP {status} {short}");
                }
                Err(error) => println!("{name}: failed ({error})"),
            }
            tokio::time::sleep(Duration::from_millis(1500)).await;
        }
    }
    /// What a heartbeat may be missing. `40001 Unauthorized` came back from one
    /// of these while the token itself still read the quest list.
    /// `cargo test live_discord_heartbeat -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "asks the real Discord, with the token stored on this PC"]
    async fn live_discord_heartbeat() {
        let Some(token) = crate::discord_quests::settings::token() else {
            println!("no token on this PC");
            return;
        };
        let api = DiscordApi::new(token).unwrap();
        let now = crate::discord_quests::unix_seconds();
        let Ok(page) = api.quests(now).await else {
            println!("the list could not be read");
            return;
        };
        let Some(quest) = page
            .quests
            .iter()
            .find(|quest| quest.enrolled && !quest.completed && !quest.claimed && !quest.is_expired(now))
        else {
            println!("no accepted quest to heartbeat");
            return;
        };
        println!("heartbeating \"{}\" ({})", quest.game_name, quest.id);
        let desktop = super_properties(false);
        let phone = super_properties(true);
        let plain = r#"{"stream_key":null,"terminal":false}"#.to_string();
        let variants: Vec<(&str, Vec<Header>, String)> = vec![
            ("no telemetry, null key", Vec::new(), plain.clone()),
            ("no telemetry, empty body", Vec::new(), "{}".to_string()),
            ("desktop telemetry, null key", vec![("X-Super-Properties", desktop.as_str())], plain.clone()),
            ("phone telemetry, null key", vec![("X-Super-Properties", phone.as_str())], plain.clone()),
            (
                "no telemetry, call key",
                Vec::new(),
                format!(r#"{{"stream_key":"call:{}:1","terminal":false}}"#, quest.id),
            ),
        ];
        for (name, headers, body) in variants {
            let http = reqwest::Client::builder().user_agent(USER_AGENT).timeout(Duration::from_secs(20)).build().unwrap();
            let mut request = http
                .post(format!("{API}/quests/{}/heartbeat", quest.id))
                .header("Authorization", api.token.as_str())
                .header("Accept", "*/*")
                .header("Accept-Language", "en-US,en;q=0.9")
                .header("Content-Type", "application/json")
                .body(body);
            for (header, value) in headers {
                request = request.header(header, value);
            }
            match request.send().await {
                Ok(response) => {
                    let status = response.status().as_u16();
                    let text = response.text().await.unwrap_or_default();
                    let short: String = text.chars().take(240).collect();
                    println!("{name}: HTTP {status} {short}");
                }
                Err(error) => println!("{name}: failed ({error})"),
            }
            tokio::time::sleep(Duration::from_millis(1500)).await;
        }
    }
    /// Which route accepts a quest. `POST /quests/{id}/accept` answers 404, and
    /// the refusal of each other candidate says whether it exists.
    /// `cargo test live_discord_accept -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "asks the real Discord, with the token stored on this PC"]
    async fn live_discord_accept_route() {
        let Some(token) = crate::discord_quests::settings::token() else {
            println!("no token on this PC");
            return;
        };
        let api = DiscordApi::new(token).unwrap();
        let now = crate::discord_quests::unix_seconds();
        let Ok(page) = api.quests(now).await else {
            println!("the list could not be read");
            return;
        };
        let Some(quest) = page
            .quests
            .iter()
            .find(|quest| !quest.enrolled && !quest.claimed && !quest.completed && !quest.is_expired(now))
        else {
            println!("every quest on this account is already accepted");
            return;
        };
        println!("trying to accept \"{}\" ({})", quest.game_name, quest.id);
        // `enroll` exists and wants a location; the rest do not exist at all.
        for location in [0, 1, 2, 3, 4, 5, 11, 12, 13, 20] {
            let body = format!(r#"{{"location":{location}}}"#);
            let http = reqwest::Client::builder().user_agent(USER_AGENT).timeout(Duration::from_secs(20)).build().unwrap();
            let response = http
                .post(format!("{API}/quests/{}/enroll", quest.id))
                .header("Authorization", api.token.as_str())
                .header("Accept", "*/*")
                .header("Accept-Language", "en-US,en;q=0.9")
                .header("Content-Type", "application/json")
                .body(body)
                .send()
                .await;
            match response {
                Ok(response) => {
                    let status = response.status().as_u16();
                    let text = response.text().await.unwrap_or_default();
                    let short: String = text.chars().take(220).collect();
                    println!("enroll location={location}: HTTP {status} {short}");
                    if (200..300).contains(&status) {
                        println!("  accepted with location={location}");
                        break;
                    }
                }
                Err(error) => println!("enroll location={location}: failed ({error})"),
            }
            tokio::time::sleep(Duration::from_millis(1500)).await;
        }
    }
    /// Whether a video quest really moves: accepts one, posts timestamps the way
    /// the engine does, and reads Discord's own progress back.
    /// `cargo test live_discord_video_progress -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "accepts a video quest and posts progress for it"]
    async fn live_discord_video_progress() {
        use crate::discord_quests::models::QuestTask;
        let Some(token) = crate::discord_quests::settings::token() else {
            println!("no token on this PC");
            return;
        };
        let api = DiscordApi::new(token).unwrap();
        let now = crate::discord_quests::unix_seconds();
        let Ok(page) = api.quests(now).await else {
            println!("the list could not be read");
            return;
        };
        let Some(quest) = page
            .quests
            .iter()
            .find(|quest| {
                quest.task == QuestTask::WatchVideoOnMobile
                    && !quest.claimed
                    && !quest.completed
                    && !quest.is_expired(now)
                    && quest.target_seconds > 0
            })
            .cloned()
        else {
            println!("no video quest to try");
            return;
        };
        println!(
            "\"{}\" {} target {}s progress {}s enrolled {}",
            quest.game_name, quest.id, quest.target_seconds, quest.progress_seconds, quest.enrolled
        );
        if !quest.enrolled {
            match api.accept(&quest.id).await {
                Ok(()) => println!("accepted"),
                Err(error) => println!("could not accept it: {}", error.message),
            }
        }
        let http = reqwest::Client::builder().user_agent(USER_AGENT).timeout(Duration::from_secs(20)).build().unwrap();
        let desktop = super_properties(false);
        let phone = super_properties(true);
        for (name, properties) in [
            ("desktop telemetry", Some(desktop.clone())),
            ("phone telemetry", Some(phone.clone())),
            ("no telemetry", None),
        ] {
            let mut request = http
                .post(format!("{API}/quests/{}/video-progress", quest.id))
                .header("Authorization", api.token.as_str())
                .header("Accept", "*/*")
                .header("Accept-Language", "en-US,en;q=0.9")
                .header("Content-Type", "application/json")
                .body(r#"{"timestamp":5}"#);
            if let Some(properties) = &properties {
                request = request.header("X-Super-Properties", properties);
            }
            match request.send().await {
                Ok(response) => {
                    let status = response.status().as_u16();
                    let body = response.text().await.unwrap_or_default();
                    println!("{name}: HTTP {status} {}", body.chars().take(180).collect::<String>());
                }
                Err(error) => println!("{name}: failed ({error})"),
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        // The engine's own call, headers and all, is the thing that has to work.
        match api.video_progress(&quest.id, 10).await {
            Ok(completed) => println!("through the engine's own call: posted, completed {completed}"),
            Err(error) => println!("through the engine's own call: refused ({})", error.message),
        }
        match api.quests(crate::discord_quests::unix_seconds()).await {
            Ok(page) => match page.quests.iter().find(|fresh| fresh.id == quest.id) {
                Some(fresh) => println!(
                    "Discord now says {}s of {}s (completed {})",
                    fresh.progress_seconds, fresh.target_seconds, fresh.completed
                ),
                None => println!("the quest is not in the list any more"),
            },
            Err(error) => println!("the list could not be read back: {}", error.message),
        }
    }
    /// What artwork the quest list itself carries, so the cards can show a real
    /// banner instead of an icon.
    /// `cargo test live_discord_artwork -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "asks the real Discord, with the token stored on this PC"]
    async fn live_discord_artwork() {
        let Some(token) = crate::discord_quests::settings::token() else {
            println!("no token on this PC");
            return;
        };
        let api = DiscordApi::new(token).unwrap();
        let Ok(root) = api.get_json(&format!("{API}/quests/@me")).await else {
            println!("the list could not be read");
            return;
        };
        let quests = root.get("quests").and_then(Value::as_array).cloned().unwrap_or_default();
        for quest in quests.iter().take(4) {
            let config = quest.get("config").unwrap_or(&Value::Null);
            println!(
                "quest {:?} config keys: {:?}",
                quest.get("id").and_then(Value::as_str),
                config.as_object().map(|map| map.keys().cloned().collect::<Vec<_>>())
            );
            println!("   assets: {}", config.get("assets").map(shape).unwrap_or_else(|| "absent".into()));
            if let Some(assets) = config.get("assets") {
                for (key, value) in assets.as_object().into_iter().flatten() {
                    println!("   {key} = {}", value.to_string().chars().take(90).collect::<String>());
                }
            }
        }
    }
    /// Which quests of the activity kind this account really has, and in what
    /// state. `cargo test live_discord_activity_quests -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "asks the real Discord, with the token stored on this PC"]
    async fn live_discord_activity_quests() {
        use crate::discord_quests::models::QuestTask;
        let Some(token) = crate::discord_quests::settings::token() else {
            println!("no token on this PC");
            return;
        };
        let api = DiscordApi::new(token).unwrap();
        let now = crate::discord_quests::unix_seconds();
        let Ok(page) = api.quests(now).await else {
            println!("the list could not be read");
            return;
        };
        println!("{} quests", page.quests.len());
        for task in [
            QuestTask::PlayActivity,
            QuestTask::AchievementInActivity,
            QuestTask::WatchVideo,
            QuestTask::WatchVideoOnMobile,
        ] {
            let of_kind: Vec<_> = page.quests.iter().filter(|quest| quest.task == task).collect();
            println!("{:?}: {}", task, of_kind.len());
            for quest in of_kind.iter().take(6) {
                println!(
                    "   \"{}\" {:?} target {}s progress {}s enrolled {} completed {} expires {:?}",
                    quest.game_name,
                    quest.status,
                    quest.target_seconds,
                    quest.progress_seconds,
                    quest.enrolled,
                    quest.completed,
                    quest.expires_at
                );
            }
        }
    }
    /// Whether Discord really counts a fake game: starts the app as the game,
    /// then watches the quest's own progress for a minute and a half.
    /// `cargo test live_discord_counts_a_fake_game -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "starts a fake game and waits for Discord to count it"]
    async fn live_discord_counts_a_fake_game() {
        use crate::discord_quests::games::{self, GameList};
        use crate::discord_quests::models::QuestMethod;
        let Some(token) = crate::discord_quests::settings::token() else {
            println!("no token on this PC");
            return;
        };
        let api = DiscordApi::new(token).unwrap();
        let now = crate::discord_quests::unix_seconds();
        let Ok(page) = api.quests(now).await else {
            println!("the list could not be read");
            return;
        };
        println!(
            "{} quests on this account; looking for an accepted one Discord's game list knows",
            page.quests.len()
        );
        let mut game_list = GameList::default();
        game_list.ensure(&api, now as u64).await;
        // Any accepted game quest whose game Discord's list actually knows.
        let mut chosen = None;
        for candidate in page.quests.iter().filter(|quest| {
            quest.enrolled
                && !quest.completed
                && !quest.claimed
                && !quest.is_expired(now)
                && quest.task.method() == QuestMethod::GameProcess
        }) {
            if let Some(game) = game_list.find(&candidate.application_id, &candidate.game_name)
                && let Some(executable) = games::pick_executable(game)
            {
                chosen = Some((candidate, executable.name.clone()));
                break;
            }
        }
        let Some((quest, executable)) = chosen else {
            println!("no accepted game quest with a known Windows executable");
            return;
        };
        println!(
            "\"{}\" {} — target {}s, already counted {}s",
            quest.game_name, quest.id, quest.target_seconds, quest.progress_seconds
        );
        println!(
            "\"{}\" {} — target {}s, already counted {}s",
            quest.game_name, quest.id, quest.target_seconds, quest.progress_seconds
        );
        let Some(target) = crate::discord_quests::spoof::build_target(
            &quest.application_id,
            &quest.game_name,
            Some(&executable),
        ) else {
            println!("that executable name cannot be used");
            return;
        };
        println!("fake game: {} at {}", target.file_name(), target.relative_path);
        let Ok(path) = target.full_path() else {
            println!("the helper's folder is not available");
            return;
        };
        // The app itself, from target/debug, is what the helper runs.
        let app = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|deps| deps.parent().map(|debug| debug.join("make-your-life-easier.exe"))))
            .flatten();
        let Some(app) = app.filter(|path| path.is_file()) else {
            println!("the app's own exe was not found next to the test");
            return;
        };
        let _executable = match crate::discord_quests::spoof::materialize_from(&app, &path) {
            Ok(executable) => executable,
            Err(error) => {
                println!("the cached executable could not be verified: {error}");
                return;
            }
        };
        let mut child = match std::process::Command::new(&path)
            .arg("--discord-quest-dummy=1")
            .arg(format!("--title={}", target.game_name))
            .arg(format!("--parent={}", std::process::id()))
            .arg("--max-minutes=2")
            .current_dir(path.parent().unwrap_or(&path))
            .spawn()
        {
            Ok(child) => child,
            Err(error) => {
                println!("the fake game did not start: {error}");
                return;
            }
        };
        println!("running as PID {} — watching Discord's own count", child.id());
        // The app sets Rich Presence for the game; this test must do the same or
        // it measures a different setup than the page runs.
        let mut presence = match crate::discord_quests::ipc::connect(&quest.application_id).await {
            Ok(mut presence) => {
                match presence.set_activity(child.id(), Some(&quest.game_name), Some(&quest.quest_name)).await {
                    Ok(()) => {
                        println!("Rich Presence set for {}", quest.application_id);
                        Some(presence)
                    }
                    Err(error) => {
                        println!("Rich Presence failed: {error}");
                        None
                    }
                }
            }
            Err(error) => {
                println!("Rich Presence unavailable: {error}");
                None
            }
        };
        for step in 1..=10 {
            tokio::time::sleep(Duration::from_secs(30)).await;
            match api.quests(crate::discord_quests::unix_seconds()).await {
                Ok(page) => match page.quests.iter().find(|fresh| fresh.id == quest.id) {
                    Some(fresh) => println!(
                        "after {:>3}s: Discord counted {:>4}s of {}s{}",
                        step * 30,
                        fresh.progress_seconds,
                        fresh.target_seconds,
                        if fresh.completed { " — completed" } else { "" }
                    ),
                    None => println!("after {:>3}s: the quest is gone from the list", step * 30),
                },
                Err(error) => println!("after {:>3}s: the list could not be read ({})", step * 30, error.message),
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        if let Some(presence) = presence.as_mut() {
            let _ = presence.clear_activity(0).await;
        }
        println!("stopped");
    }
    /// The exact shape of a decision, and the parameters `get-decisions` wants.
    /// `cargo test live_discord_decision_shape -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "asks the real Discord, with the token stored on this PC"]
    async fn live_discord_decision_shape() {
        let Some(token) = crate::discord_quests::settings::token() else {
            println!("no token on this PC");
            return;
        };
        let api = DiscordApi::new(token).unwrap();
        let http = reqwest::Client::builder().user_agent(USER_AGENT).timeout(Duration::from_secs(20)).build().unwrap();
        let call = |url: String| {
            let http = http.clone();
            let token = api.token.as_str().to_string();
            async move {
                let response = http
                    .get(url)
                    .header("Authorization", token)
                    .header("Accept", "*/*")
                    .header("Accept-Language", "en-US,en;q=0.9")
                    .send()
                    .await
                    .map_err(|error| error.to_string())?;
                let status = response.status().as_u16();
                let body = response.text().await.unwrap_or_default();
                Ok::<(u16, String), String>((status, body))
            }
        };
        // What one decision carries in full.
        match call(format!("{API}/quests/decision?placement=1&client_heartbeat_session_id=0")).await {
            Ok((status, body)) => {
                println!("decision HTTP {status}, {} bytes:", body.len());
                println!("{}", body.chars().take(1400).collect::<String>());
            }
            Err(error) => println!("decision failed: {error}"),
        }
        // The parameters `get-decisions` insists on, named by its refusal.
        let session = uuid::Uuid::new_v4().to_string();
        let attempts = [
            format!("{API}/quests/get-decisions?placement=3&num_decisions_requested=15"),
            format!("{API}/quests/get-decisions?placement=3&num_decisions_requested=15&client_heartbeat_session_id={session}"),
            format!("{API}/quests/get-decisions?placement=1&num_decisions_requested=15&client_heartbeat_session_id={session}"),
            format!("{API}/quests/get-decisions?placement=3&num_decisions_requested=15&session_id={session}"),
        ];
        for url in attempts {
            match call(url.clone()).await {
                Ok((status, body)) => {
                    let short: String = body.chars().take(300).collect();
                    println!("{url}\n  -> HTTP {status} {short}");
                }
                Err(error) => println!("{url}\n  -> failed {error}"),
            }
            tokio::time::sleep(Duration::from_millis(1200)).await;
        }
    }
    /// What the ad-decision endpoints hand over: one quest per decision, and a
    /// list per placement. This is the surface the web quests page uses, and the
    /// place video quests may live.
    /// `cargo test live_discord_decision_quests -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "asks the real Discord, with the token stored on this PC"]
    async fn live_discord_decision_quests() {
        let Some(token) = crate::discord_quests::settings::token() else {
            println!("no token on this PC");
            return;
        };
        let api = DiscordApi::new(token).unwrap();
        let now = crate::discord_quests::unix_seconds();
        for placement in 1..=8 {
            let url = format!("{API}/quests/decision?placement={placement}&client_heartbeat_session_id=0");
            match api.get_json(&url).await {
                Ok(decision) => {
                    let quest = decision.get("quest").unwrap_or(&Value::Null);
                    let name = quest
                        .get("config")
                        .and_then(|config| config.get("messages"))
                        .and_then(|messages| messages.get("game_title"))
                        .and_then(Value::as_str)
                        .or_else(|| quest.get("config").and_then(|c| c.get("application")).and_then(|a| a.get("name")).and_then(Value::as_str))
                        .unwrap_or("?");
                    let tasks = quest
                        .get("config")
                        .and_then(|config| config.get("task_config_v2").or_else(|| config.get("task_config")))
                        .and_then(|tasks| tasks.get("tasks"))
                        .and_then(Value::as_object)
                        .map(|map| map.keys().cloned().collect::<Vec<_>>());
                    println!(
                        "decision placement {placement}: request_id {:?}, quest {:?} \"{name}\" tasks {:?}",
                        decision.get("request_id").and_then(Value::as_str),
                        quest.get("id").and_then(Value::as_str),
                        tasks
                    );
                }
                Err(error) => println!("decision placement {placement}: refused ({})", error.message),
            }
            tokio::time::sleep(Duration::from_millis(1200)).await;
        }
        for placement in 1..=8 {
            let url = format!(
                "{API}/quests/get-decisions?placement={placement}&num_decisions_requested=15&client_heartbeat_session_id=0"
            );
            match api.get_json(&url).await {
                Ok(answer) => {
                    let decisions = answer.get("decisions").and_then(Value::as_array).cloned().unwrap_or_default();
                    println!("get-decisions placement {placement}: {} decisions", decisions.len());
                    if let Some(first) = decisions.first() {
                        println!("   first decision: {}", first.to_string().chars().take(1500).collect::<String>());
                    }
                    for decision in decisions.iter().take(10) {
                        let quest = decision.get("quest").unwrap_or(&Value::Null);
                        let name = quest
                            .get("config")
                            .and_then(|config| config.get("messages"))
                            .and_then(|messages| messages.get("game_title"))
                            .and_then(Value::as_str)
                            .unwrap_or("?");
                        let tasks = quest
                            .get("config")
                            .and_then(|config| config.get("task_config_v2").or_else(|| config.get("task_config")))
                            .and_then(|tasks| tasks.get("tasks"))
                            .and_then(Value::as_object)
                            .map(|map| map.keys().cloned().collect::<Vec<_>>());
                        println!(
                            "   id {:?} \"{name}\" tasks {:?}",
                            quest.get("id").and_then(Value::as_str),
                            tasks
                        );
                        if let Some(parsed) = super::parser::parse_quest(quest, now) {
                            println!("   parsed as {} ({:?})", parsed.task.label(), parsed.status);
                        }
                    }
                }
                Err(error) => println!("get-decisions placement {placement}: refused ({})", error.message),
            }
            tokio::time::sleep(Duration::from_millis(1200)).await;
        }
    }
    /// The quest-ad endpoints the web page calls (`decision`, `get-decisions`):
    /// which of these routes Discord actually has, with the token this PC holds.
    /// `cargo test live_discord_decisions -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "asks the real Discord, with the token stored on this PC"]
    async fn live_discord_decisions() {
        let Some(token) = crate::discord_quests::settings::token() else {
            println!("no token on this PC");
            return;
        };
        let api = DiscordApi::new(token).unwrap();
        let attempts = [
            ("GET /quests/decision", Method::GET, format!("{API}/quests/decision?placement=1&client_heartbeat_session_id=0"), None),
            ("GET /quests/get-decisions", Method::GET, format!("{API}/quests/get-decisions?placement=3&num_decisions_requested=5"), None),
            ("POST /quests/decision", Method::POST, format!("{API}/quests/decision?placement=1"), Some(r#"{"placement":1}"#.to_string())),
            ("POST /quests/get-decisions", Method::POST, format!("{API}/quests/get-decisions?placement=3&num_decisions_requested=5"), Some(r#"{"placement":3,"num_decisions_requested":5}"#.to_string())),
            ("GET /quests/decisions", Method::GET, format!("{API}/quests/decisions?placement=1"), None),
            ("GET /ads/decision", Method::GET, format!("{API}/ads/decision?placement=1"), None),
            ("GET /ads/get-decisions", Method::GET, format!("{API}/ads/get-decisions?placement=3&num_decisions_requested=5"), None),
            ("GET /quests/home", Method::GET, format!("{API}/quests/home"), None),
            ("GET /quests/@me/decision", Method::GET, format!("{API}/quests/@me/decision?placement=1"), None),
            ("GET /promotions/decision", Method::GET, format!("{API}/promotions/decision?placement=1"), None),
            ("GET /quest-home", Method::GET, "https://discord.com/quest-home".to_string(), None),
        ];
        for (name, method, url, body) in attempts {
            let http = reqwest::Client::builder().user_agent(USER_AGENT).timeout(Duration::from_secs(20)).build().unwrap();
            let mut request = http
                .request(method, &url)
                .header("Authorization", api.token.as_str())
                .header("Accept", "*/*")
                .header("Accept-Language", "en-US,en;q=0.9");
            if let Some(body) = body {
                request = request.header("Content-Type", "application/json").body(body);
            }
            match request.send().await {
                Ok(response) => {
                    let status = response.status().as_u16();
                    let text = response.text().await.unwrap_or_default();
                    let short: String = text.chars().take(260).collect();
                    println!("{name}: HTTP {status} {short}");
                }
                Err(error) => println!("{name}: failed ({error})"),
            }
            tokio::time::sleep(Duration::from_millis(1200)).await;
        }
    }
    /// What Discord is holding back, and what the game detector cannot name.
    /// `excluded_quests` are quests the answer deliberately left out; this reads
    /// each one by its own id to see what they are, and prints the executable
    /// every quest's game resolves to.
    /// `cargo test live_discord_held_back -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "asks the real Discord, with the token stored on this PC"]
    async fn live_discord_held_back() {
        use crate::discord_quests::games::{self, GameList};
        let Some(token) = crate::discord_quests::settings::token() else {
            println!("no token on this PC");
            return;
        };
        let api = DiscordApi::new(token).unwrap();
        let now = crate::discord_quests::unix_seconds();
        let raw = match api.get_json(&format!("{API}/quests/@me")).await {
            Ok(raw) => raw,
            Err(error) => {
                println!("the list was refused: {}", error.message);
                return;
            }
        };
        let excluded: Vec<String> = raw
            .get("excluded_quests")
            .and_then(Value::as_array)
            .map(|ids| ids.iter().filter_map(|id| id.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        println!("{} quests listed, {} held back", super::parser::parse_page(&raw, now).map(|page| page.quests.len()).unwrap_or(0), excluded.len());
        for id in excluded.iter().take(6) {
            let url = format!("{API}/quests/{id}");
            match api.get_json(&url).await {
                Ok(one) => {
                    let parsed = super::parser::parse_quest(&one, now);
                    match parsed {
                        Some(quest) => println!(
                            "  held back {id}: \"{}\" {} ({})",
                            quest.game_name,
                            quest.task.label(),
                            quest.task_raw
                        ),
                        None => println!("  held back {id}: {}", shape(&one)),
                    }
                }
                Err(error) => println!("  held back {id}: refused ({})", error.message),
            }
            tokio::time::sleep(Duration::from_millis(900)).await;
        }
        // Which executable each quest's game would run, and where it came from.
        let Ok(page) = super::parser::parse_page(&raw, now) else {
            println!("this build cannot read that list");
            return;
        };
        let mut game_list = GameList::default();
        game_list.ensure(&api, now as u64).await;
        for quest in &page.quests {
            let from_list = game_list
                .find(&quest.application_id, &quest.game_name)
                .and_then(games::pick_executable)
                .map(|executable| executable.name.clone());
            let from_api = if from_list.is_none() {
                match api.applications_public(std::slice::from_ref(&quest.application_id)).await {
                    Ok(items) => items
                        .iter()
                        .filter_map(games::from_node)
                        .find(|game| game.id == quest.application_id)
                        .and_then(|game| games::pick_executable(&game).map(|executable| executable.name.clone())),
                    Err(_) => None,
                }
            } else {
                None
            };
            let resolved = from_list.clone().or(from_api.clone());
            println!(
                "  {:<28} app {:<20} list {:<40} api {:<40} -> {}",
                quest.game_name.chars().take(28).collect::<String>(),
                if quest.application_id.is_empty() { "(none)" } else { &quest.application_id },
                from_list.unwrap_or_else(|| "-".into()),
                from_api.unwrap_or_else(|| "-".into()),
                resolved.unwrap_or_else(|| "NONE".into())
            );
        }
    }
    /// The quest list's shape: how many, and which task ids, without trusting
    /// this build's parser to find them.
    fn describe(root: &Value) -> String {
        let list = root
            .as_array()
            .cloned()
            .or_else(|| root.get("quests").and_then(Value::as_array).cloned())
            .unwrap_or_default();
        let mut tasks: Vec<String> = Vec::new();
        for quest in &list {
            let config = quest.get("config").unwrap_or(&Value::Null);
            let of_quest = config
                .get("task_config_v2")
                .or_else(|| config.get("task_config"))
                .and_then(|tasks| tasks.get("tasks"))
                .and_then(Value::as_object);
            match of_quest {
                Some(map) => tasks.extend(map.keys().cloned()),
                None => tasks.push("(no tasks)".into()),
            }
        }
        tasks.sort();
        tasks.dedup();
        format!("{} quests, tasks {:?}, {}", list.len(), tasks, shape(root))
    }
    /// A GET with programmatic headers, returning the JSON.
    async fn fetch(api: &DiscordApi, url: &str, headers: &[Header<'_>]) -> Result<Value, String> {
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|error| error.to_string())?;
        let mut request = http
            .get(url)
            .header("Authorization", api.token.as_str())
            .header("Accept", "*/*")
            .header("Accept-Language", "en-US,en;q=0.9");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = request.send().await.map_err(|error| error.to_string())?;
        let status = response.status().as_u16();
        let body = response.text().await.unwrap_or_default();
        if !(200..300).contains(&status) {
            return Err(format!("HTTP {status} {}", ApiError::refused(status, &body).message));
        }
        serde_json::from_str(&body).map_err(|error| error.to_string())
    }
    /// A browser token is used by a browser-shaped request; only video progress
    /// carries the desktop client's telemetry. Both carry a current build number.
    #[test]
    fn requests_say_which_client_they_are_with_a_real_build_number() {
        let api = DiscordApi::new(zeroize::Zeroizing::new("MTIzNDU2Nzg5MDEyMzQ1Ng.Ga4TcD.token-for-a-header-test".to_string())).unwrap();
        let url = format!("{API}/quests/@me");
        let web = api.request(Method::GET, &url).build().unwrap();
        let properties = web.headers().get("x-super-properties").expect("the list carries web telemetry");
        let decoded: Value = serde_json::from_slice(&BASE64.decode(properties.as_bytes()).unwrap()).unwrap();
        assert_eq!(decoded["os"], "Windows");
        assert_eq!(decoded["browser"], "Chrome");
        assert_eq!(decoded["browser_user_agent"].as_str(), Some(USER_AGENT));
        assert!(decoded["client_build_number"].as_u64().unwrap() > 1000);
        assert_eq!(web.headers().get("authorization").unwrap(), api.token.as_str());

        let video = api.request_desktop(Method::POST, &url).build().unwrap();
        let properties = video.headers().get("x-super-properties").expect("video progress carries desktop telemetry");
        let decoded: Value = serde_json::from_slice(&BASE64.decode(properties.as_bytes()).unwrap()).unwrap();
        assert_eq!(decoded["os"], "Windows");
        assert_eq!(decoded["browser"], "Discord Client");
        assert_eq!(decoded["browser_user_agent"].as_str(), Some(DESKTOP_USER_AGENT));
        assert_eq!(video.headers().get("user-agent").unwrap(), DESKTOP_USER_AGENT);
        assert!(decoded["client_build_number"].as_u64().unwrap() > 1000);
        assert_eq!(video.headers().get("authorization").unwrap(), api.token.as_str());
    }
    #[test]
    fn the_build_number_is_read_out_of_discords_own_page() {
        let page = r#"<script>window.GLOBAL_ENV = {"RELEASE_CHANNEL":"stable","BUILD_NUMBER":"681034"};</script>"#;
        assert_eq!(parse_build_number(page), Some(681_034));
        assert_eq!(parse_build_number(r#"{"BUILD_NUMBER": 681034}"#), Some(681_034));
        assert_eq!(parse_build_number("<html>nothing here</html>"), None);
        assert_eq!(parse_build_number(r#"{"BUILD_NUMBER":"12"}"#), None, "a number too small is not one");
    }    /// Keys and types only, never the values: a shape, not a payload.
    fn shape(value: &Value) -> String {
        match value {
            Value::Object(map) => format!("object{{{}}}", map.keys().cloned().collect::<Vec<_>>().join(", ")),
            Value::Array(items) => format!("array[{}]", items.len()),
            Value::String(_) => "string".into(),
            Value::Number(_) => "number".into(),
            Value::Bool(_) => "bool".into(),
            Value::Null => "null".into(),
        }
    }
}
