//! A new email address for each website: one that forwards to the user's own
//! and can be turned off by itself, made at their account with addy.io or
//! SimpleLogin. The key to that account is kept in the vault, sealed and
//! synced like an entry, and never goes to the page or the browser again.
//!
//! The requests are the ones both services document: https://app.addy.io/docs
//! and https://github.com/simple-login/app/blob/master/docs/api.md.

use reqwest::{Method, RequestBuilder, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::cell::VaultCell;
use crate::kinds::Field;
use crate::vault::Vault;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Service {
    Addy,
    SimpleLogin,
}

impl Service {
    fn id(self) -> &'static str {
        match self {
            Self::Addy => "addy",
            Self::SimpleLogin => "simplelogin",
        }
    }
    fn of(id: &str) -> Option<Self> {
        [Self::Addy, Self::SimpleLogin].into_iter().find(|service| service.id() == id)
    }
    fn name(self) -> &'static str {
        match self {
            Self::Addy => "addy.io",
            Self::SimpleLogin => "SimpleLogin",
        }
    }
    fn base(self) -> &'static str {
        match self {
            Self::Addy => "https://app.addy.io",
            Self::SimpleLogin => "https://app.simplelogin.io",
        }
    }
}

/// The service in use, as the page shows it: never its key.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub service: Service,
    /// addy.io: the domain new addresses are under, and the ones there are.
    pub domain: String,
    pub domains: Vec<String>,
}

struct Setup {
    info: Info,
    key: Zeroizing<String>,
    /// addy.io: how the address is made up, as the account is set.
    format: String,
}

/// The names of what is kept, among the vault's own notes (`Vault::own_field`).
const FIELDS: [&str; 5] = ["alias.service", "alias.key", "alias.domain", "alias.domains", "alias.format"];

impl Vault {
    fn alias_setup(&mut self) -> Result<Option<Setup>, String> {
        let mut had = Vec::new();
        for name in FIELDS {
            had.push(self.own_field(name)?.unwrap_or_default());
        }
        let Some(service) = Service::of(&had[0]).filter(|_| !had[1].is_empty()) else { return Ok(None) };
        let format = had.remove(4).to_string();
        let domains = had.remove(3).split('\n').filter(|domain| !domain.is_empty()).map(str::to_string).collect();
        let domain = had.remove(2).to_string();
        Ok(Some(Setup { info: Info { service, domain, domains }, key: had.remove(1), format }))
    }

    /// The alias service in use, if one was set up.
    pub fn alias_info(&mut self) -> Result<Option<Info>, String> {
        Ok(self.alias_setup()?.map(|setup| setup.info))
    }

    /// New addresses are under `domain` from now on: one of the account's.
    pub fn alias_use_domain(&mut self, domain: &str) -> Result<Info, String> {
        let mut info = self.alias_info()?.ok_or("No email alias service is set up.")?;
        if !info.domains.iter().any(|had| had == domain) {
            return Err("That domain is not one of your account's.".into());
        }
        self.set_own_fields(&[own("alias.domain", domain)])?;
        info.domain = domain.into();
        Ok(info)
    }

    /// The key and the rest are forgotten, here and on the other devices.
    pub fn alias_forget(&mut self) -> Result<(), String> {
        self.set_own_fields(&FIELDS.map(|name| own(name, "")))
    }

    fn keep_alias(&mut self, setup: &Setup) -> Result<(), String> {
        self.set_own_fields(&[
            own("alias.service", setup.info.service.id()),
            Field { hidden: true, ..own("alias.key", &setup.key) },
            own("alias.domain", &setup.info.domain),
            own("alias.domains", &setup.info.domains.join("\n")),
            own("alias.format", &setup.format),
        ])
    }
}

fn own(id: &str, value: &str) -> Field {
    Field { id: id.into(), value: value.into(), ..Field::default() }
}

/// Checks `key` with the service and keeps it.
pub async fn connect(client: &reqwest::Client, cell: &VaultCell, service: Service, key: &str) -> Result<Info, String> {
    let setup = check(client, service.base(), service, key).await?;
    cell.with(|vault| vault.keep_alias(&setup))?;
    Ok(setup.info)
}

/// A new address for `site`, from the service that is set up.
pub async fn make(client: &reqwest::Client, cell: &VaultCell, site: &str) -> Result<String, String> {
    let setup = cell.with(Vault::alias_setup)?.ok_or("No email alias service is set up.")?;
    make_at(client, setup.info.service.base(), &setup, site).await
}

fn request(client: &reqwest::Client, method: Method, base: &str, path: &str, service: Service, key: &str) -> RequestBuilder {
    let request = client.request(method, format!("{base}{path}")).header("Accept", "application/json");
    match service {
        Service::Addy => request.bearer_auth(key).header("X-Requested-With", "XMLHttpRequest"),
        // Its own header, and the key as it is.
        Service::SimpleLogin => request.header("Authentication", key),
    }
}

async fn answer(service: Service, request: RequestBuilder) -> Result<Value, String> {
    let response = request.send().await.map_err(|_| format!("{} could not be reached. Check your connection and try again.", service.name()))?;
    let status = response.status();
    let body: Value = response.json().await.unwrap_or_default();
    if status.is_success() { Ok(body) } else { Err(explain(service, status, &body)) }
}

/// Why the service would not, in its own words when it has some.
fn explain(service: Service, status: StatusCode, body: &Value) -> String {
    let name = service.name();
    if status == StatusCode::UNAUTHORIZED {
        return format!("{name} does not take that API key. Make a new one there and paste it here.");
    }
    let said: String = body["error"].as_str().or(body["message"].as_str()).unwrap_or_default().chars().filter(|c| !c.is_control()).take(200).collect();
    match (said.trim(), status) {
        ("", StatusCode::TOO_MANY_REQUESTS) => format!("{name} says that is enough for now, or your plan has no more addresses."),
        ("", _) => format!("{name} could not do that ({status})."),
        (said, _) => format!("{name}: {said}"),
    }
}

async fn check(client: &reqwest::Client, base: &str, service: Service, key: &str) -> Result<Setup, String> {
    let key = Zeroizing::new(key.trim().to_string());
    if key.is_empty() || key.len() > 1000 || !key.chars().all(|c| c.is_ascii_graphic()) {
        return Err("Paste the API key as the service shows it.".into());
    }
    let ask = |path| answer(service, request(client, Method::GET, base, path, service, &key));
    let (domain, domains, format) = match service {
        Service::Addy => {
            let options = ask("/api/v1/domain-options").await?;
            let domains: Vec<String> = options["data"].as_array().into_iter().flatten().filter_map(|domain| Some(domain.as_str()?.to_string())).collect();
            let usual = options["defaultAliasDomain"].as_str().filter(|usual| domains.iter().any(|domain| domain == usual));
            let domain = usual.or(domains.first().map(String::as_str)).ok_or("Your addy.io account has no domain to make addresses under.")?.to_string();
            // One made of a name of the user's own needs that name: random characters then.
            let format = options["defaultAliasFormat"].as_str().filter(|format| *format != "custom").unwrap_or("random_characters");
            (domain, domains, format.to_string())
        }
        Service::SimpleLogin => {
            ask("/api/user_info").await?;
            Default::default()
        }
    };
    Ok(Setup { info: Info { service, domain, domains }, key, format })
}

async fn make_at(client: &reqwest::Client, base: &str, setup: &Setup, site: &str) -> Result<String, String> {
    let site: String = site.trim().chars().take(200).collect();
    let service = setup.info.service;
    let made = match service {
        Service::Addy => {
            let body = json!({ "domain": setup.info.domain, "description": site, "format": setup.format });
            answer(service, request(client, Method::POST, base, "/api/v1/aliases", service, &setup.key).json(&body)).await?
        }
        Service::SimpleLogin => {
            let mut url = reqwest::Url::parse(&format!("{base}/api/alias/random/new")).map_err(|e| e.to_string())?;
            if !site.is_empty() {
                url.query_pairs_mut().append_pair("hostname", &site);
            }
            let asked = request(client, Method::POST, "", url.as_str(), service, &setup.key);
            answer(service, asked.json(&json!({ "note": "Made by MYLE" }))).await?
        }
    };
    let address = match service {
        Service::Addy => made["data"]["email"].as_str(),
        Service::SimpleLogin => made["email"].as_str().or(made["alias"].as_str()),
    };
    address
        .filter(|address| address.len() <= 254 && address.split_once('@').is_some_and(|(name, domain)| !name.is_empty() && domain.contains('.')) && address.chars().all(|c| c.is_ascii_graphic()))
        .map(str::to_string)
        .ok_or_else(|| format!("{} answered without an address.", service.name()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::KdfParams;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A service of one answer: what it was asked, and what it says.
    async fn service(status: &str, body: Value) -> (String, tokio::task::JoinHandle<String>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let body = body.to_string();
        let answer = format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        let heard = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut all = Vec::new();
            loop {
                let mut part = [0u8; 4096];
                let read = stream.read(&mut part).await.unwrap();
                all.extend_from_slice(&part[..read]);
                let text = String::from_utf8_lossy(&all).to_lowercase();
                let whole = text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
                    let length = head.lines().find_map(|line| line.strip_prefix("content-length: ")).map_or(0, |n| n.parse().unwrap());
                    body.len() >= length
                });
                if read == 0 || whole {
                    break;
                }
            }
            stream.write_all(answer.as_bytes()).await.unwrap();
            String::from_utf8(all).unwrap()
        });
        (base, heard)
    }
    fn setup(service: Service) -> Setup {
        Setup { info: Info { service, domain: "ana.anonaddy.com".into(), domains: Vec::new() }, key: Zeroizing::new("the-key".into()), format: "random_words".into() }
    }

    #[tokio::test]
    async fn a_key_is_checked_and_the_accounts_own_choices_are_followed() {
        let client = reqwest::Client::new();
        let (base, heard) = service("200 OK", json!({ "data": ["anonaddy.me", "ana.anonaddy.com"], "defaultAliasDomain": "ana.anonaddy.com", "defaultAliasFormat": "random_words" })).await;
        let made = check(&client, &base, Service::Addy, " the-key ").await.unwrap();
        assert_eq!((made.info.domain.as_str(), made.info.domains.len(), made.format.as_str()), ("ana.anonaddy.com", 2, "random_words"));
        let heard = heard.await.unwrap().to_lowercase();
        assert!(heard.starts_with("get /api/v1/domain-options ") && heard.contains("authorization: bearer the-key"), "{heard}");
        let (base, _heard) = service("200 OK", json!({ "data": ["a.me"], "defaultAliasDomain": "gone.me", "defaultAliasFormat": "custom" })).await;
        let made = check(&client, &base, Service::Addy, "k").await.unwrap();
        assert_eq!((made.info.domain.as_str(), made.format.as_str()), ("a.me", "random_characters"));
        let (base, heard) = service("401 Unauthorized", json!({ "error": "Wrong api key" })).await;
        assert!(check(&client, &base, Service::SimpleLogin, "bad").await.err().unwrap().contains("does not take that API key"));
        assert!(heard.await.unwrap().to_lowercase().contains("authentication: bad"));
        assert!(check(&client, "http://127.0.0.1:1", Service::Addy, "two words").await.err().unwrap().contains("Paste"), "never sent");
    }

    #[tokio::test]
    async fn an_address_is_made_for_the_website_and_a_refusal_is_told_in_the_services_words() {
        let client = reqwest::Client::new();
        let (base, heard) = service("201 Created", json!({ "data": { "email": "olive.canyon@ana.anonaddy.com" } })).await;
        assert_eq!(make_at(&client, &base, &setup(Service::Addy), "shop.example").await.unwrap(), "olive.canyon@ana.anonaddy.com");
        let heard = heard.await.unwrap();
        assert!(heard.starts_with("POST /api/v1/aliases ") && heard.contains(r#""description":"shop.example""#) && heard.contains(r#""domain":"ana.anonaddy.com""#), "{heard}");
        let (base, heard) = service("201 Created", json!({ "id": 3, "email": "shop.x1@slmail.me" })).await;
        assert_eq!(make_at(&client, &base, &setup(Service::SimpleLogin), "shop.example").await.unwrap(), "shop.x1@slmail.me");
        assert!(heard.await.unwrap().starts_with("POST /api/alias/random/new?hostname=shop.example "));
        let (base, _heard) = service("400 Bad Request", json!({ "error": "You have reached the limitation of a free account" })).await;
        assert_eq!(make_at(&client, &base, &setup(Service::SimpleLogin), "").await.unwrap_err(), "SimpleLogin: You have reached the limitation of a free account");
        for odd in [json!({}), json!({ "email": "not an address" }), json!({ "email": "a@b" })] {
            let (base, _heard) = service("201 Created", odd).await;
            assert!(make_at(&client, &base, &setup(Service::SimpleLogin), "").await.unwrap_err().contains("without an address"));
        }
    }

    #[test]
    fn the_service_is_kept_in_the_vault_and_the_page_never_gets_its_key() {
        let path = std::env::temp_dir().join(format!("myle-alias-{}.vault", uuid::Uuid::new_v4()));
        let mut vault = Vault::open(path.clone()).unwrap();
        vault.create("correct horse battery", KdfParams::cheap_for_tests()).unwrap();
        assert_eq!(vault.alias_info().unwrap(), None);
        let mut made = setup(Service::Addy);
        made.info.domains = vec!["anonaddy.me".into(), "ana.anonaddy.com".into()];
        vault.set_never("shop.example", true).unwrap();
        vault.keep_alias(&made).unwrap();
        vault.lock();
        vault.unlock("correct horse battery").unwrap();
        let info = vault.alias_info().unwrap().unwrap();
        assert_eq!(info, made.info);
        assert!(!serde_json::to_string(&info).unwrap().contains("the-key"));
        assert!(vault.alias_use_domain("elsewhere.example").is_err());
        assert_eq!(vault.alias_use_domain("anonaddy.me").unwrap().domain, "anonaddy.me");
        let kept = vault.alias_setup().unwrap().unwrap();
        assert_eq!((kept.key.as_str(), kept.info.domain.as_str()), ("the-key", "anonaddy.me"));
        assert!(vault.summaries().unwrap().is_empty(), "it is no entry of the user's");
        vault.alias_forget().unwrap();
        assert_eq!(vault.alias_info().unwrap(), None);
        assert_eq!(vault.never_sites().unwrap(), ["shop.example"], "the rest of the note stays");
        std::fs::remove_file(path).unwrap();
    }
}
