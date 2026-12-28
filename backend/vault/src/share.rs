//! Sending something from the vault with a link that works a few times and
//! then is gone.
//!
//! What is sent is encrypted here, with AES-256-GCM, which every browser opens
//! by itself. The link holds the key after its `#`: a browser never sends that
//! part to a server, so neither the account nor the website can read it. The
//! account (`docs/supabase/password-shares.sql`) keeps the ciphertext and a
//! hash of a token made from the same key, and gives the ciphertext out only
//! to who has the token, counting. A password set for the link is mixed into
//! both, so a wrong one is refused before anything is given out.
//!
//! The page that opens it is `site/share/`; the two must agree on every step
//! below (`a_link_opens_on_the_page_as_well`).

use aes_gcm::aead::{Aead, KeyInit, OsRng, Payload, rand_core::RngCore};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::account::Cloud;
use crate::activity::What;
use crate::cell::VaultCell;
use crate::crypto;
use crate::vault::Vault;

/// The page a link opens.
pub const PAGE: &str = "https://make-your-life-easier.pages.dev/share/";
/// Guesses at a link's password cost this much each.
const PASSWORD_ROUNDS: u32 = 600_000;
/// The most that is sent, before it is encrypted.
const MOST: usize = 40_000;
const MOST_HOURS: u32 = 7 * 24;
const MOST_OPENS: u32 = 10;

/// What the user wants sent.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Order {
    /// The entry it is from; `None` for a text of its own.
    pub id: Option<String>,
    pub title: String,
    pub parts: Vec<Wanted>,
    /// Said along with it, or all there is.
    pub text: String,
    pub opens: u32,
    pub hours: u32,
    /// Asked for on the page; empty for none.
    pub password: String,
}

/// One of an entry's values: `username`, `password`, `website`, `notes` or a
/// field's id, and what the page calls it.
#[derive(Deserialize)]
pub struct Wanted {
    pub field: String,
    pub name: String,
}

#[derive(Serialize)]
struct Part {
    name: String,
    value: Zeroizing<String>,
    hidden: bool,
}

#[derive(Serialize)]
struct Content<'a> {
    v: u8,
    title: &'a str,
    parts: Vec<Part>,
    text: &'a str,
}

/// What MYLE keeps of a link it made, sealed with the vault's key: enough to
/// name it in the list and to copy it again.
#[derive(Deserialize, Serialize)]
struct Kept {
    title: String,
    key: String,
    password: bool,
}

/// A link that was sent, for the list of them.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Sent {
    pub id: String,
    pub title: String,
    pub password: bool,
    pub opens_left: u32,
    pub opened: u32,
    pub opened_at: Option<String>,
    /// Wrong passwords tried on it.
    pub wrong: u32,
    pub created_at: String,
    pub expires_at: String,
}

#[derive(Deserialize)]
struct Row {
    id: String,
    sealed: String,
    opens_left: u32,
    opened: u32,
    #[serde(default)]
    opened_at: Option<String>,
    #[serde(default)]
    wrong: u32,
    created_at: String,
    expires_at: String,
}

/// The two things made from a link: what opens it, and what is shown to the
/// account to be given it.
struct Made {
    cipher: Aes256Gcm,
    token: Zeroizing<[u8; 32]>,
}

fn derive(id: &str, key: &[u8], password: &str, rounds: u32) -> Result<Made, String> {
    let mut from = Zeroizing::new(key.to_vec());
    if !password.is_empty() {
        let mut stretched = Zeroizing::new([0u8; 32]);
        pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), format!("myle-share|{id}").as_bytes(), rounds, stretched.as_mut());
        from.extend_from_slice(stretched.as_ref());
    }
    let hkdf = hkdf::Hkdf::<Sha256>::new(Some(id.as_bytes()), &from);
    let (mut own, mut token) = (Zeroizing::new([0u8; 32]), Zeroizing::new([0u8; 32]));
    hkdf.expand(b"myle-share-key", own.as_mut()).map_err(|e| e.to_string())?;
    hkdf.expand(b"myle-share-token", token.as_mut()).map_err(|e| e.to_string())?;
    let cipher = Aes256Gcm::new_from_slice(own.as_ref()).map_err(|e| e.to_string())?;
    Ok(Made { cipher, token })
}

fn aad(id: &str) -> String {
    format!("myle-share|1|{id}")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `nonce | ciphertext`, as text.
fn encrypt(made: &Made, id: &str, plain: &[u8]) -> Result<String, String> {
    let mut nonce = [0u8; 12];
    OsRng.fill_bytes(&mut nonce);
    let aad = aad(id);
    let sealed = made.cipher.encrypt(Nonce::from_slice(&nonce), Payload { msg: plain, aad: aad.as_bytes() }).map_err(|_| "It could not be encrypted.".to_string())?;
    Ok(B64.encode([&nonce[..], &sealed].concat()))
}

fn link(id: &str, key: &str, password: bool) -> Zeroizing<String> {
    Zeroizing::new(format!("{PAGE}#{id}.{key}{}", if password { ".p" } else { "" }))
}

fn sealed_aad(vault: &str, id: &str) -> String {
    format!("myle-share-kept|{vault}|{id}")
}

/// The values that were asked for, from the vault. A guarded entry asks first,
/// as for anything else it gives out.
fn pick(vault: &mut Vault, order: &Order) -> Result<Vec<Part>, String> {
    let Some(id) = &order.id else { return Ok(Vec::new()) };
    let entry = vault.summary(id)?.ok_or("That entry no longer exists.")?;
    if vault.needs_confirming(id)? {
        return Err(crate::vault::CONFIRM_FIRST.into());
    }
    let mut parts = Vec::new();
    for Wanted { field, name } in &order.parts {
        let (value, hidden) = match field.as_str() {
            "username" => (Zeroizing::new(vault.username(id)?), false),
            "password" => (vault.password(id)?, true),
            "website" => (Zeroizing::new(entry.urls.join("\n")), false),
            "notes" => (vault.notes(id)?, false),
            field => {
                let known = entry.fields.iter().find(|had| had.id == field).ok_or("That field is no longer there.")?;
                (vault.field(id, field)?, known.hidden)
            }
        };
        if !value.is_empty() {
            parts.push(Part { name: name.trim().chars().take(100).collect(), value, hidden });
        }
    }
    Ok(parts)
}

/// Encrypts it, puts it in the account, and answers with the link.
pub async fn send(cloud: &Cloud, cell: &VaultCell, order: Order) -> Result<(Sent, Zeroizing<String>), String> {
    let order = Order { text: order.text.trim().to_string(), ..order };
    if !(1..=MOST_OPENS).contains(&order.opens) || !(1..=MOST_HOURS).contains(&order.hours) {
        return Err("A link opens 1 to 10 times, and lasts an hour to a week.".into());
    }
    let id = uuid::Uuid::new_v4().to_string();
    let mut key = Zeroizing::new([0u8; 32]);
    OsRng.fill_bytes(key.as_mut());
    let kept = Kept { title: order.title.trim().chars().take(200).collect(), key: B64.encode(key.as_ref()), password: !order.password.is_empty() };
    let (vault_id, plain, sealed) = cell.with(|vault| {
        let parts = pick(vault, &order)?;
        if parts.is_empty() && order.text.is_empty() {
            return Err("There is nothing to send yet.".into());
        }
        let plain = Zeroizing::new(serde_json::to_vec(&Content { v: 1, title: &kept.title, parts, text: &order.text }).map_err(|e| e.to_string())?);
        let (vault_id, _) = vault.device()?;
        let sealed = crypto::seal(&vault.key_copy()?, &sealed_aad(&vault_id, &id), &serde_json::to_vec(&kept).map_err(|e| e.to_string())?)?;
        Ok((vault_id, plain, sealed))
    })?;
    if plain.len() > MOST {
        return Err("That is too long to send by a link.".into());
    }
    let (at, from, password) = (id.clone(), key.clone(), Zeroizing::new(order.password.clone()));
    // Stretching a password takes a moment: not on the runtime's own threads.
    let made = tokio::task::spawn_blocking(move || derive(&at, from.as_ref(), &password, PASSWORD_ROUNDS)).await.map_err(|e| e.to_string())??;
    let body = json!({
        "p_id": id, "p_vault": vault_id, "p_token_hash": hex(&Sha256::digest(made.token.as_ref())), "p_ciphertext": encrypt(&made, &id, &plain)?,
        "p_sealed": sealed, "p_opens": order.opens, "p_hours": order.hours,
    });
    let answer = ask(cloud.request(Method::POST, cloud.url("rpc/share_send", &[])?).json(&body)).await?;
    let row: Value = serde_json::from_str(&answer).map_err(|e| e.to_string())?;
    let said = |name: &str| row[name].as_str().unwrap_or_default().to_string();
    let sent = Sent {
        title: kept.title.clone(), password: kept.password, opens_left: order.opens, opened: 0, opened_at: None, wrong: 0,
        created_at: said("created_at"), expires_at: said("expires_at"), id: id.clone(),
    };
    if let Some(entry) = &order.id {
        let _ = cell.with_quiet(|vault| {
            for wanted in &order.parts {
                vault.note(What::Sent, entry, &wanted.field, "");
            }
            Ok(())
        });
    }
    Ok((sent, link(&id, &kept.key, kept.password)))
}

/// The links made with this vault, newest first, the ones that are over among
/// them for a week.
pub async fn list(cloud: &Cloud, cell: &VaultCell) -> Result<Vec<Sent>, String> {
    let (rows, key, vault) = rows(cloud, cell, None).await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let kept = open_kept(&key, &vault, &row)?;
            Some(Sent {
                title: kept.title.clone(), password: kept.password, id: row.id, opens_left: row.opens_left, opened: row.opened, opened_at: row.opened_at, wrong: row.wrong,
                created_at: row.created_at, expires_at: row.expires_at,
            })
        })
        .collect())
}

/// One's link once more.
pub async fn again(cloud: &Cloud, cell: &VaultCell, id: &str) -> Result<Zeroizing<String>, String> {
    let (rows, key, vault) = rows(cloud, cell, Some(id)).await?;
    let kept = rows.first().and_then(|row| open_kept(&key, &vault, row)).ok_or("That link is gone.")?;
    Ok(link(id, &kept.key, kept.password))
}

/// Ends it: from now on the link opens nothing.
pub async fn end(cloud: &Cloud, id: &str) -> Result<(), String> {
    let query = [("user_id", format!("eq.{}", cloud.user_id)), ("id", format!("eq.{id}"))];
    ask(cloud.request(Method::DELETE, cloud.url("password_shares", &query)?)).await.map(|_| ())
}

async fn rows(cloud: &Cloud, cell: &VaultCell, id: Option<&str>) -> Result<(Vec<Row>, crypto::Key, String), String> {
    let (vault, _) = cell.with_quiet(Vault::device)?;
    let key = cell.with_quiet(Vault::key_copy)?;
    let mut query = vec![
        ("user_id", format!("eq.{}", cloud.user_id)),
        ("vault_id", format!("eq.{vault}")),
        ("select", "id,sealed,opens_left,opened,opened_at,wrong,created_at,expires_at".into()),
        ("order", "created_at.desc".into()),
    ];
    query.extend(id.map(|id| ("id", format!("eq.{id}"))));
    let rows = serde_json::from_str(&ask(cloud.request(Method::GET, cloud.url("password_shares", &query)?)).await?).map_err(|e| e.to_string())?;
    Ok((rows, key, vault))
}

/// What MYLE wrote of a link; a row it did not write does not open.
fn open_kept(key: &crypto::Key, vault: &str, row: &Row) -> Option<Kept> {
    serde_json::from_slice(&crypto::open(key, &sealed_aad(vault, &row.id), &row.sealed).ok()?).ok()
}

async fn ask(request: reqwest::RequestBuilder) -> Result<String, String> {
    let response = request.send().await.map_err(|e| e.without_url().to_string())?;
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    if status.is_success() { Ok(body) } else { Err(explain(status, &body)) }
}

/// Why the account would not.
fn explain(status: StatusCode, body: &str) -> String {
    let said: Value = serde_json::from_str(body).unwrap_or_default();
    match said["code"].as_str() {
        // Raised by `share_send` itself, in words for the user.
        Some("P0001") => said["message"].as_str().unwrap_or("The account refused it.").to_string(),
        Some("PGRST202" | "PGRST205" | "42P01" | "42883") => "Sending by link is not set up in the account's database yet.".into(),
        _ if status == StatusCode::NOT_FOUND => "Sending by link is not set up in the account's database yet.".into(),
        _ if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN => "The account refused the request. Sign in again.".into(),
        _ => format!("The account could not answer ({status})."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::KdfParams;

    fn open(made: &Made, id: &str, sealed: &str) -> Option<Vec<u8>> {
        let bytes = B64.decode(sealed).ok()?;
        let (nonce, sealed) = bytes.split_at_checked(12)?;
        let aad = aad(id);
        made.cipher.decrypt(Nonce::from_slice(nonce), Payload { msg: sealed, aad: aad.as_bytes() }).ok()
    }

    /// The same link, token and ciphertext are in `scripts/tests/share-page.test.mjs`, where the page itself opens them.
    #[test]
    fn a_link_opens_on_the_page_as_well() {
        let id = "0f8fad5b-d9cb-469f-a165-70867728950e";
        let key: Vec<u8> = (0..32).collect();
        let plain = derive(id, &key, "", 1).unwrap();
        assert_eq!(hex(plain.token.as_ref()), "4c14819c37745e2de1b29e8bb7cbb512365f6b736c38fd4cfe93ead57e828c08");
        assert_eq!(open(&plain, id, "ZGVmZ2hpamtsbW5vv911eoN_IhjRv6hzKKmQo9XK7Kua1RC4eU1zLKG6oR-U0oF6im2S113jsPZLfuxLALVFhwzw-8CP-tpLsJNILIT3a0E3FYX3d9PxLSWu-2L4EPmmJdmOJSuuxTwJLAqjTTgRU7vmK3Jpcs9bOg").unwrap(), br#"{"v":1,"title":"Test","parts":[{"name":"Password","value":"s3cret","hidden":true}],"text":""}"#);
        let guarded = derive(id, &key, "κωδικός", 1000).unwrap();
        assert_eq!(hex(guarded.token.as_ref()), "10a2acbafd9fe07c436a70041c1034dabfa4bddfe79e81de07becac474cb3001");
        assert_ne!(plain.token, guarded.token);
    }

    #[test]
    fn it_opens_only_with_the_whole_link_and_its_password() {
        let (id, other) = ("a", "b");
        let key = [7u8; 32];
        let made = derive(id, &key, "word", 2).unwrap();
        let sealed = encrypt(&made, id, b"hello").unwrap();
        assert_eq!(open(&made, id, &sealed).unwrap(), b"hello");
        for wrong in [derive(id, &key, "", 2), derive(id, &key, "Word", 2), derive(id, &[8u8; 32], "word", 2), derive(other, &key, "word", 2)] {
            let wrong = wrong.unwrap();
            assert!(open(&wrong, id, &sealed).is_none() && wrong.token != made.token);
        }
        assert!(open(&made, other, &sealed).is_none(), "not under another link's name");
        assert_ne!(encrypt(&made, id, b"hello").unwrap(), sealed);
        assert_eq!(link("i", "k", false).as_str(), format!("{PAGE}#i.k"));
        assert_eq!(link("i", "k", true).as_str(), format!("{PAGE}#i.k.p"));
    }

    #[test]
    fn only_what_was_asked_for_leaves_the_vault_and_a_guarded_entry_asks() {
        let path = std::env::temp_dir().join(format!("myle-share-{}.vault", uuid::Uuid::new_v4()));
        let mut vault = Vault::open(path.clone()).unwrap();
        vault.create("correct horse battery", KdfParams::cheap_for_tests()).unwrap();
        let entry = |more: Value| {
            let mut entry = json!({ "title": "Mail", "username": "ana", "password": "pw", "urls": ["https://mail.example"], "notes": "", "totp": "JBSWY3DPEHPK3PXP",
                "fields": [{ "id": "x", "name": "PIN", "value": "9182", "hidden": true }] });
            for (name, value) in more.as_object().unwrap() {
                entry[name] = value.clone();
            }
            serde_json::from_value(entry).unwrap()
        };
        let id = vault.save(&entry(json!({}))).unwrap();
        let wanted = |fields: &[&str]| Order { id: Some(id.clone()), parts: fields.iter().map(|field| Wanted { field: field.to_string(), name: field.to_uppercase() }).collect(), ..Order::default() };
        let parts = pick(&mut vault, &wanted(&["username", "password", "notes", "x"])).unwrap();
        let got: Vec<_> = parts.iter().map(|part| (part.name.as_str(), part.value.as_str(), part.hidden)).collect();
        assert_eq!(got, [("USERNAME", "ana", false), ("PASSWORD", "pw", true), ("X", "9182", true)], "what is empty is left out");
        assert!(pick(&mut vault, &wanted(&["totp"])).is_err(), "a 2FA key is never sent");
        assert!(pick(&mut vault, &Order::default()).unwrap().is_empty());
        let saved = vault.save(&entry(json!({ "id": id, "password": null, "guarded": true }))).unwrap();
        assert_eq!(pick(&mut vault, &wanted(&["username"])).err().unwrap(), crate::vault::CONFIRM_FIRST);
        vault.confirm(&saved).unwrap();
        assert!(pick(&mut vault, &wanted(&["password"])).is_ok());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_link_is_listed_only_when_this_vault_wrote_it() {
        let (key, other) = (crypto::Key::random(), crypto::Key::random());
        let row = |id: &str, by: &crypto::Key, named: &str| Row {
            id: id.into(), opens_left: 1, opened: 0, opened_at: None, wrong: 0, created_at: String::new(), expires_at: String::new(),
            sealed: crypto::seal(by, &sealed_aad("v", named), &serde_json::to_vec(&Kept { title: "T".into(), key: "k".into(), password: false }).unwrap()).unwrap(),
        };
        assert_eq!(open_kept(&key, "v", &row("a", &key, "a")).unwrap().title, "T");
        assert!(open_kept(&key, "v", &row("a", &other, "a")).is_none());
        assert!(open_kept(&key, "v", &row("a", &key, "b")).is_none(), "one moved to another row");
        assert!(open_kept(&key, "w", &row("a", &key, "a")).is_none());
    }

    /// Against an account of its own with `docs/supabase/password-shares.sql` in it: `MYLE_TEST_ACCOUNT=http://…,<user id>`.
    #[tokio::test]
    #[ignore = "needs a test account"]
    async fn a_link_goes_through_an_account() {
        let account = std::env::var("MYLE_TEST_ACCOUNT").unwrap();
        let (base, user) = account.split_once(',').unwrap();
        let cloud = Cloud::at(base, user);
        let path = std::env::temp_dir().join(format!("myle-share-{}.vault", uuid::Uuid::new_v4()));
        let own = path.clone();
        let cell = VaultCell::new(move || Ok(own.clone()));
        let id = cell
            .with_quiet(|vault| {
                vault.create("correct horse battery", KdfParams::cheap_for_tests())?;
                vault.save(&serde_json::from_value(json!({ "title": "Netflix", "username": "ana@mail.example", "password": "pw & <b>50€</b>", "urls": ["https://netflix.com"] })).unwrap())
            })
            .unwrap();
        let parts = |fields: &[&str]| fields.iter().map(|field| Wanted { field: field.to_string(), name: field.to_uppercase() }).collect();
        let (first, plain) = send(&cloud, &cell, Order { id: Some(id.clone()), title: "Netflix".into(), parts: parts(&["username", "password"]), text: "Καλή διασκέδαση".into(), opens: 2, hours: 24, ..Order::default() }).await.unwrap();
        let (_, guarded) = send(&cloud, &cell, Order { title: "Alarm".into(), text: "1 2 3 4".into(), opens: 1, hours: 1, password: "κλειδί 7".into(), ..Order::default() }).await.unwrap();
        assert!(send(&cloud, &cell, Order { opens: 1, hours: 1, ..Order::default() }).await.unwrap_err().contains("nothing to send"));
        let listed = list(&cloud, &cell).await.unwrap();
        assert_eq!(listed.iter().map(|link| (link.title.as_str(), link.password, link.opens_left)).collect::<Vec<_>>(), [("Alarm", true, 1), ("Netflix", false, 2)]);
        assert_eq!(again(&cloud, &cell, &first.id).await.unwrap(), plain);
        let (third, over) = send(&cloud, &cell, Order { text: "x".into(), opens: 1, hours: 1, ..Order::default() }).await.unwrap();
        end(&cloud, &third.id).await.unwrap();
        assert_eq!(list(&cloud, &cell).await.unwrap().len(), 2);
        assert!(cell.with_quiet(|vault| vault.activity()).unwrap().iter().any(|event| event.what == What::Sent && event.field == "password"));
        println!("LINKS {} {} {}", *plain, *guarded, *over);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_refusal_says_what_to_do() {
        let say = |status: StatusCode, body: &str| explain(status, body);
        assert!(say(StatusCode::NOT_FOUND, r#"{"code":"PGRST202","message":"Could not find the function"}"#).contains("not set up"));
        assert_eq!(say(StatusCode::BAD_REQUEST, r#"{"code":"P0001","message":"Too many links are open."}"#), "Too many links are open.");
        assert!(say(StatusCode::UNAUTHORIZED, "").contains("Sign in"));
        assert!(!say(StatusCode::INTERNAL_SERVER_ERROR, "a secret detail").contains("secret"));
    }
}
