//! What the extension's toolbar popup and a page's forms get of the whole
//! vault: a search over it, one entry to look at or change, cards and
//! addresses for a form, and whether a website or a typed password belongs
//! somewhere else. The popup is part of the browser, not of a page, and hears
//! names and never a secret: what it copies goes to the clipboard from here.
//! A page's form gets only the fields it has, and only from a click in it.
use std::collections::BTreeMap;
use myle_vault::activity::What;
use myle_vault::kinds::{self, FieldInput};
use myle_vault::lookalike;
use myle_vault::vault::{CONFIRM_FIRST, Entry, EntryInput, Vault};
use serde_json::{Value, json};
use zeroize::Zeroizing;
use super::browser::{PageAddress, fits, icons_for, page_address, site};
/// The most entries one search answers with; the popup says there are more.
const RESULTS: usize = 60;
/// The fields of a card a page's form may get: never its PIN.
const CARD_FIELDS: [&str; 4] = ["card.holder", "card.number", "card.expiry", "card.cvv"];
/// Websites of one owner under several names: a password of one typed in
/// another is no surprise.
const ONE_OWNER: [&[&str]; 9] = [
    &["google.com", "youtube.com", "gmail.com", "android.com"],
    &["microsoft.com", "live.com", "outlook.com", "office.com", "microsoftonline.com", "xbox.com", "skype.com", "hotmail.com", "azure.com"],
    &["apple.com", "icloud.com"],
    &["steampowered.com", "steamcommunity.com"],
    &["facebook.com", "messenger.com", "instagram.com", "meta.com"],
    &["sony.com", "playstation.com", "sonyentertainmentnetwork.com"],
    &["ea.com", "origin.com"],
    &["atlassian.com", "atlassian.net", "bitbucket.org", "trello.com"],
    &["x.com", "twitter.com"],
];
/// Shops with an address in every country, all their own.
const EVERY_COUNTRY: [&str; 3] = ["amazon", "ebay", "google"];
fn one_owner(a: &str, b: &str) -> bool {
    let name = |site: &str| site.split('.').next().unwrap_or_default().to_string();
    a == b
        || ONE_OWNER.iter().any(|group| group.contains(&a) && group.contains(&b))
        || name(a) == name(b) && EVERY_COUNTRY.contains(&name(a).as_str())
}
/// The address of an entry's website that a browser can open.
fn open_url(entry: &Entry) -> Option<String> {
    entry.urls.iter().find_map(|saved| {
        let address = if saved.contains("://") { saved.trim().to_string() } else { format!("https://{}", saved.trim()) };
        let parsed = reqwest::Url::parse(&address).ok()?;
        (matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some()).then(|| parsed.to_string())
    })
}
fn visible<'a>(entry: &'a Entry, id: &str) -> &'a str {
    entry.fields.iter().find(|field| field.id == id && !field.secret()).map_or("", |field| field.value.trim())
}
/// The second line of what is not a login.
fn subtitle(entry: &Entry) -> String {
    match entry.kind() {
        kinds::LOGIN => entry.username.clone(),
        kinds::CARD => match kinds::card_info(&entry.fields) {
            Some(card) if !card.last4.is_empty() => format!("•••• {}", card.last4),
            _ => visible(entry, "card.holder").to_string(),
        },
        kinds::IDENTITY => {
            let name = format!("{} {}", visible(entry, "identity.firstName"), visible(entry, "identity.lastName"));
            if name.trim().is_empty() { visible(entry, "identity.email").to_string() } else { name.trim().to_string() }
        }
        "wifi" => visible(entry, "wifi.name").to_string(),
        "license" => visible(entry, "license.version").to_string(),
        kinds::SSH => visible(entry, "sshKey.fingerprint").to_string(),
        _ => String::new(),
    }
}
/// What the popup copies first of an entry that is not a login.
fn main_field(entry: &Entry) -> Option<&'static str> {
    let id = match entry.kind() {
        kinds::CARD => "card.number",
        "wifi" => "wifi.password",
        "license" => "license.key",
        kinds::SSH => myle_vault::ssh::PUBLIC,
        _ => return None,
    };
    entry.fields.iter().any(|field| field.id == id).then_some(id)
}
/// An entry as the popup lists it: names, never a secret.
fn listed(id: &str, entry: &Entry) -> Value {
    let url = open_url(entry);
    json!({
        "id": id, "kind": entry.kind(), "title": entry.title, "username": entry.username, "sub": subtitle(entry),
        "site": url.as_deref().and_then(myle_vault::sites::saved_host).unwrap_or_default(), "url": url,
        "favorite": entry.favorite, "guarded": entry.guarded, "hasPassword": entry.is_login() && !entry.password.is_empty(),
        "totp": !entry.totp.is_empty(), "main": main_field(entry),
        "brand": kinds::card_info(&entry.fields).filter(|_| entry.kind() == kinds::CARD).map(|card| card.brand),
    })
}
/// The entries every word of `query` is somewhere in, those it starts with
/// first; all of them for none. Secrets are not searched, nor said to match.
pub(super) fn search(vault: &mut Vault, query: &str) -> Result<Value, String> {
    let query = query.trim().to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut found: Vec<(u8, String, &str, &Entry)> = vault
        .each()?
        .filter_map(|(id, entry)| {
            let title = entry.title.to_lowercase();
            let mut text = format!("{title}\n{}\n{}\n{}\n{}\n{}", entry.username, entry.urls.join("\n"), entry.folder, entry.tags.join("\n"), subtitle(entry));
            for field in entry.fields.iter().filter(|field| !field.secret()) {
                text.push('\n');
                text.push_str(&field.value);
            }
            for file in &entry.files {
                text.push('\n');
                text.push_str(&file.name);
            }
            if !entry.is_login() {
                text.push('\n');
                text.push_str(entry.kind());
            }
            let text = text.to_lowercase();
            if !words.iter().all(|word| text.contains(word)) {
                return None;
            }
            let rank = match words.first() {
                Some(word) if title.starts_with(word) => 0,
                Some(word) if title.contains(word) => 1,
                Some(_) => 2,
                None => u8::from(!entry.favorite),
            };
            Some((rank, title, id, entry))
        })
        .collect();
    found.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let total = found.len();
    let mut items: Vec<Value> = found.into_iter().take(RESULTS).map(|(_, _, id, entry)| listed(id, entry)).collect();
    icons_for(vault, &mut items);
    Ok(json!({ "ok": true, "items": items, "total": total }))
}
/// One entry for the popup to show or change.
pub(super) fn item(vault: &mut Vault, id: &str) -> Result<Value, String> {
    let summary = vault.summary(id)?.ok_or("notFound")?;
    let mut shown = vault.each()?.find(|(known, _)| *known == id).map(|(id, entry)| listed(id, entry)).ok_or("notFound")?;
    shown["urls"] = json!(summary.urls);
    shown["fields"] = json!(summary.fields);
    shown["folder"] = json!(summary.folder);
    // In a shared vault, whose, and whether it is only looked at there.
    shown["vault"] = json!(summary.vault.as_ref().and_then(|space| vault.spaces().ok()?.into_iter().find(|info| info.id == *space)).map(|info| info.name));
    shown["fixed"] = json!(vault.may_change(id).is_err());
    shown["hasNotes"] = json!(summary.notes.is_none_or(|notes| !notes.trim().is_empty()));
    let mut items = [shown];
    icons_for(vault, &mut items);
    let [shown] = items;
    Ok(json!({ "ok": true, "item": shown }))
}
/// What `CopyItem` puts on the clipboard. The browser never gets it.
pub(super) fn copied(vault: &mut Vault, id: &str, field: &str) -> Result<Zeroizing<String>, String> {
    let text = match field {
        "username" => Zeroizing::new(vault.username(id).map_err(|_| "notFound".to_string())?),
        "password" => vault.password(id)?,
        "totp" => Zeroizing::new(vault.totp(id).map_err(super::browser::no_totp)?.now().code),
        "notes" => vault.notes(id)?,
        field => vault.field(id, field)?,
    };
    if text.is_empty() {
        return Err("empty".into());
    }
    if field != "username" {
        vault.note(What::Copied, id, field, "");
    }
    vault.touch();
    Ok(text)
}
/// A login made or changed in the popup. What it does not show stays as it is.
pub(super) fn save(vault: &mut Vault, id: Option<&str>, title: &str, username: &str, password: Option<&str>, urls: &[String]) -> Result<Value, String> {
    let title = title.trim();
    if title.is_empty() {
        return Err("noTitle".into());
    }
    let had = match id {
        Some(id) => Some(vault.summary(id)?.filter(|entry| entry.kind == kinds::LOGIN).ok_or("notFound")?),
        None => None,
    };
    if had.is_none() && username.trim().is_empty() && password.is_none_or(str::is_empty) {
        return Err("empty".into());
    }
    let (apps, favorite, folder) = had.map(|had| (had.apps, had.favorite, had.folder)).unwrap_or_default();
    let saved = vault.save(&EntryInput {
        id: id.map(str::to_string),
        kind: String::new(),
        title: title.to_string(),
        username: username.to_string(),
        password: password.map(str::to_string),
        urls: urls.to_vec(),
        apps,
        notes: None,
        favorite,
        folder,
        totp: None,
        fields: None,
        tags: None,
        guarded: None,
        vault: None,
        left_out: None,
    })?;
    vault.touch();
    Ok(json!({ "ok": true, "id": saved }))
}
/// How many logins each website has, for the number on the toolbar button.
pub(super) fn site_counts(vault: &mut Vault) -> Result<Value, String> {
    let mut counts: BTreeMap<String, u32> = BTreeMap::new();
    for (_, entry) in vault.logins()? {
        let mut sites: Vec<String> = entry.urls.iter().filter_map(|url| Some(site(&myle_vault::sites::saved_host(url)?))).collect();
        sites.sort();
        sites.dedup();
        for site in sites {
            *counts.entry(site).or_default() += 1;
        }
    }
    Ok(json!({ "ok": true, "sites": counts }))
}
/// Whether a card's date (`03/2029`) is over.
fn expired(expiry: &str, now: u64) -> bool {
    let Some((month, year)) = expiry.split_once('/').and_then(|(m, y)| Some((m.trim().parse::<i64>().ok()?, y.trim().parse::<i64>().ok()?))) else {
        return false;
    };
    // The first day after it, in days since 1970 (as in `import::time_of`).
    let (y, m) = if month >= 12 { (year + 1, 1) } else { (year, month + 1) };
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 - 719_468;
    u64::try_from(days * 86_400).is_ok_and(|end| end <= now)
}
/// The cards, or the identities, for a form of the page at `url`.
pub(super) fn form_items(vault: &mut Vault, url: &str, kind: &str) -> Result<Value, String> {
    page_address(url).ok_or("insecure")?;
    if !matches!(kind, kinds::CARD | kinds::IDENTITY) {
        return Err("badRequest".into());
    }
    let now = super::vault::now();
    // A favorite first, and one that is over last whatever else it is.
    let mut found: Vec<((bool, bool), String, Value)> = vault
        .each()?
        .filter(|(_, entry)| entry.kind() == kind)
        .map(|(id, entry)| {
            let mut shown = listed(id, entry);
            let over = expired(visible(entry, "card.expiry"), now);
            shown["expired"] = json!(over);
            ((over, !entry.favorite), entry.title.to_lowercase(), shown)
        })
        .collect();
    found.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    Ok(json!({ "ok": true, "items": found.into_iter().take(RESULTS).map(|(_, _, shown)| shown).collect::<Vec<_>>() }))
}
/// The values a form asks for (`wants`, by field), and no others: an address
/// never brings a passport number along, nor a card its PIN.
pub(super) fn form_fill(vault: &mut Vault, url: &str, id: &str, wants: &[String]) -> Result<Value, String> {
    let page = page_address(url).ok_or("insecure")?;
    let entry = vault.summary(id)?.ok_or("notFound")?;
    if vault.needs_confirming(id)? {
        return Err(CONFIRM_FIRST.into());
    }
    let card = entry.kind == kinds::CARD;
    if !card && entry.kind != kinds::IDENTITY {
        return Err("notFound".into());
    }
    let mut values = serde_json::Map::new();
    for field in entry.fields.iter().filter(|field| wants.contains(&field.id)) {
        let allowed = if card { CARD_FIELDS.contains(&field.id.as_str()) } else { field.id.starts_with("identity.") && !field.hidden };
        if allowed {
            values.insert(field.id.clone(), json!(vault.field(id, &field.id)?.as_str()));
        }
    }
    if values.is_empty() {
        return Err("empty".into());
    }
    vault.note(What::Filled, id, if card { "card.number" } else { "" }, &page.host);
    vault.touch();
    Ok(json!({ "ok": true, "values": values }))
}
fn digits(number: &str) -> Zeroizing<String> {
    Zeroizing::new(number.chars().filter(char::is_ascii_digit).collect())
}
/// Whether a card the user typed is in the vault: yes or no to someone who
/// has its number already.
pub(super) fn card_known(vault: &mut Vault, number: &str) -> Result<Value, String> {
    let typed = digits(number);
    let known = vault.each()?.any(|(_, entry)| entry.fields.iter().any(|field| field.id == "card.number" && digits(&field.value) == typed));
    Ok(json!({ "ok": true, "known": known }))
}
/// A card the user typed in a page and chose to keep, its values in the order
/// of `CARD_FIELDS`: the security code is empty unless they asked for it too.
pub(super) fn save_card(vault: &mut Vault, title: &str, values: [&str; 4]) -> Result<Value, String> {
    if digits(values[1]).len() < 12 {
        return Err("empty".into());
    }
    let mut card: EntryInput = serde_json::from_value(json!({ "kind": kinds::CARD, "title": if title.trim().is_empty() { "Card" } else { title.trim() }, "guarded": true }))
        .map_err(|e| e.to_string())?;
    card.fields = Some(
        CARD_FIELDS
            .iter()
            .zip(values)
            .filter(|(_, value)| !value.trim().is_empty())
            .map(|(id, value)| FieldInput { id: (*id).into(), value: Some(value.trim().to_string()), ..FieldInput::default() })
            .collect(),
    );
    let id = vault.save(&card)?;
    vault.touch();
    Ok(json!({ "ok": true, "id": id }))
}
/// The website of a login the page could be taken for, when it is none of
/// the vault's own and the user has not said it is right.
pub(super) fn look_alike(vault: &mut Vault, page: &PageAddress) -> Result<Option<String>, String> {
    let here = site(page.host.trim_start_matches("www."));
    if page.loopback_origin.is_some() || vault.trusts(&here)? {
        return Ok(None);
    }
    let known: Vec<String> = vault.logins()?.flat_map(|(_, entry)| entry.urls.iter()).filter_map(|url| Some(site(&myle_vault::sites::saved_host(url)?))).collect();
    let like = lookalike::of(&page.host, known.iter().map(String::as_str));
    Ok(like.filter(|like| !one_owner(like, &here)).map(str::to_string))
}
/// Whether the password the user typed in this page is one of another
/// website's. Nothing is said on a website the vault knows, where a password
/// typed wrong is only that.
pub(super) fn elsewhere(vault: &mut Vault, url: &str, password: &str) -> Result<Value, String> {
    let page = page_address(url).ok_or("insecure")?;
    let here = site(page.host.trim_start_matches("www."));
    let nothing = json!({ "ok": true, "of": [], "like": null });
    if page.loopback_origin.is_some() || password.is_empty() || vault.trusts(&here)? {
        return Ok(nothing);
    }
    let like = look_alike(vault, &page)?;
    let mut of = Vec::new();
    for (_, entry) in vault.logins()? {
        if entry.urls.iter().any(|saved| fits(saved, &page).is_some()) {
            return Ok(nothing);
        }
        let sites: Vec<String> = entry.urls.iter().filter_map(|saved| Some(site(&myle_vault::sites::saved_host(saved)?))).collect();
        if entry.password == password && !sites.is_empty() && !sites.iter().any(|other| one_owner(other, &here)) {
            of.push((like.as_deref() != Some(&sites[0]), entry.title.clone(), sites[0].clone()));
        }
    }
    // The one this website imitates first.
    of.sort();
    let of: Vec<Value> = of.into_iter().take(3).map(|(_, title, site)| json!({ "title": title, "site": site })).collect();
    Ok(json!({ "ok": true, "of": of, "like": like }))
}
/// The user says the page's website is what it seems.
pub(super) fn trust(vault: &mut Vault, url: &str) -> Result<Value, String> {
    let page = page_address(url).ok_or("insecure")?;
    vault.trust(&site(page.host.trim_start_matches("www.")))?;
    Ok(json!({ "ok": true }))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn vault() -> (std::path::PathBuf, Vault) {
        let dir = std::env::temp_dir().join(format!("myle-browser-items-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut vault = Vault::open(dir.join("passwords.vault")).unwrap();
        let quick = myle_vault::crypto::KdfParams { memory: 256, iterations: 1, ..myle_vault::crypto::KdfParams::new() };
        vault.create("made only for this test", quick).unwrap();
        (dir, vault)
    }
    fn add(vault: &mut Vault, entry: Value) -> String {
        vault.save(&serde_json::from_value(entry).unwrap()).unwrap()
    }
    fn titles(answer: &Value) -> Vec<String> {
        answer["items"].as_array().unwrap().iter().map(|item| item["title"].as_str().unwrap().to_string()).collect()
    }
    #[test]
    fn the_popup_finds_everything_and_hears_no_secret() {
        let (dir, mut vault) = vault();
        let mail = add(&mut vault, json!({ "title": "Mail", "username": "ana", "password": "pw-of-mail", "urls": ["mail.example/login"], "tags": ["Home"], "notes": "a note of mine", "favorite": true,
            "fields": [{ "id": "", "name": "Room", "value": "seven", "hidden": false }, { "id": "", "name": "PIN", "value": "9182", "hidden": true }] }));
        let card = add(&mut vault, json!({ "kind": "card", "title": "Bank", "guarded": true, "fields": [{ "id": "card.number", "value": "4111111111111111" }, { "id": "card.cvv", "value": "737" }] }));
        add(&mut vault, json!({ "title": "Amailer", "username": "ben", "password": "x", "urls": [] }));
        let all = search(&mut vault, "").unwrap();
        assert_eq!(titles(&all), ["Mail", "Amailer", "Bank"], "favorites first");
        assert_eq!(all["total"], 3);
        assert_eq!(titles(&search(&mut vault, "mai").unwrap()), ["Mail", "Amailer"], "what starts with it comes first");
        for (query, found) in [("ana home", 1), ("seven", 1), ("card 1111", 1), ("9182", 0), ("4111", 0), ("pw-of", 0), ("note of mine", 0)] {
            assert_eq!(search(&mut vault, query).unwrap()["total"], found, "{query}");
        }
        assert_eq!(all["items"][0]["url"], "https://mail.example/login");
        assert_eq!((&all["items"][2]["sub"], &all["items"][2]["main"], &all["items"][2]["brand"]), (&json!("•••• 1111"), &json!("card.number"), &json!("visa")));
        let shown = item(&mut vault, &mail).unwrap();
        assert_eq!((&shown["item"]["urls"][0], &shown["item"]["hasNotes"]), (&json!("mail.example/login"), &json!(true)));
        assert_eq!(item(&mut vault, "gone").unwrap_err(), "notFound");
        for answer in [all, shown, item(&mut vault, &card).unwrap()] {
            let text = answer.to_string();
            assert!(!["pw-of-mail", "9182", "4111111111111111", "737", "a note of mine"].iter().any(|secret| text.contains(secret)), "{text}");
        }
        // Copying is by the entry, asks for a guarded one, and says what is not there.
        assert_eq!(copied(&mut vault, &mail, "password").unwrap().as_str(), "pw-of-mail");
        assert_eq!(copied(&mut vault, &card, "card.number").unwrap_err(), CONFIRM_FIRST);
        assert_eq!(copied(&mut vault, &mail, "totp").unwrap_err(), "noTotp");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn a_login_changed_in_the_popup_keeps_what_it_did_not_show() {
        let (dir, mut vault) = vault();
        let id = add(&mut vault, json!({ "title": "Mail", "username": "ana", "password": "first", "urls": ["https://mail.example"], "notes": "mine", "folder": "Work", "favorite": true, "tags": ["a"], "guarded": true, "totp": "JBSWY3DPEHPK3PXP" }));
        save(&mut vault, Some(&id), "Mail 2", "ana2", None, &["https://mail.example".into(), "https://webmail.example".into()]).unwrap();
        let after = vault.summary(&id).unwrap().unwrap();
        assert_eq!((after.title.as_str(), after.username.as_str(), after.folder.as_str(), after.favorite, after.guarded, after.has_totp, after.tags.len(), after.urls.len()), ("Mail 2", "ana2", "Work", true, true, true, 1, 2));
        vault.confirm(&id).unwrap();
        assert_eq!((vault.password(&id).unwrap().as_str(), vault.notes(&id).unwrap().as_str()), ("first", "mine"));
        let new = save(&mut vault, None, " Shop ", "me", Some("pw"), &["https://shop.example".into()]).unwrap();
        assert_eq!(vault.summary(new["id"].as_str().unwrap()).unwrap().unwrap().title, "Shop");
        assert_eq!(save(&mut vault, None, " ", "me", Some("pw"), &[]).unwrap_err(), "noTitle");
        assert_eq!(save(&mut vault, None, "Empty", "", None, &[]).unwrap_err(), "empty");
        let card = add(&mut vault, json!({ "kind": "card", "title": "Bank", "fields": [{ "id": "card.number", "value": "4111111111111111" }] }));
        assert_eq!(save(&mut vault, Some(&card), "Mail", "x", Some("y"), &[]).unwrap_err(), "notFound", "only logins");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn a_form_gets_only_what_it_has_a_field_for_and_never_what_no_form_should() {
        let (dir, mut vault) = vault();
        let card = add(&mut vault, json!({ "kind": "card", "title": "Bank", "guarded": true, "fields": [{ "id": "card.holder", "value": "Ana" }, { "id": "card.number", "value": "4111111111111111" },
            { "id": "card.expiry", "value": "03/2099" }, { "id": "card.cvv", "value": "737" }, { "id": "card.pin", "value": "9999" }] }));
        add(&mut vault, json!({ "kind": "card", "title": "A gone one", "favorite": true, "fields": [{ "id": "card.number", "value": "5555555555554444" }, { "id": "card.expiry", "value": "01/2020" }] }));
        let me = add(&mut vault, json!({ "kind": "identity", "title": "Home", "fields": [{ "id": "identity.city", "value": "Athens" }, { "id": "identity.passport", "value": "AB1" }] }));
        let url = "https://shop.example/pay";
        let cards = form_items(&mut vault, url, "card").unwrap();
        assert_eq!(titles(&cards), ["Bank", "A gone one"], "one that is over comes last");
        assert_eq!((&cards["items"][0]["expired"], &cards["items"][1]["expired"]), (&json!(false), &json!(true)));
        assert!(!cards.to_string().contains("4111111111111111"));
        assert_eq!(form_items(&mut vault, "http://shop.example/", "card").unwrap_err(), "insecure");
        assert_eq!(form_items(&mut vault, url, "login").unwrap_err(), "badRequest");
        let wants = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
        assert_eq!(form_fill(&mut vault, url, &card, &wants(&["card.number"])).unwrap_err(), CONFIRM_FIRST);
        vault.confirm(&card).unwrap();
        let filled = form_fill(&mut vault, url, &card, &wants(&["card.number", "card.expiry", "card.pin", "identity.city"])).unwrap();
        assert_eq!(filled["values"], json!({ "card.number": "4111111111111111", "card.expiry": "03/2099" }), "no code it did not ask for, and no PIN though it did");
        let address = form_fill(&mut vault, url, &me, &wants(&["identity.city", "identity.passport"])).unwrap();
        assert_eq!(address["values"], json!({ "identity.city": "Athens" }));
        let login = add(&mut vault, json!({ "title": "Mail", "password": "pw" }));
        assert_eq!(form_fill(&mut vault, url, &login, &wants(&["password"])).unwrap_err(), "notFound");
        // A card typed in a page: known or not, and kept without a code.
        assert_eq!(card_known(&mut vault, "4111 1111-1111 1111").unwrap()["known"], true);
        assert_eq!(card_known(&mut vault, "4000000000000002").unwrap()["known"], false);
        let kept = save_card(&mut vault, "", ["Ana", "4000 0000 0000 0002", "3/2031", ""]).unwrap();
        let kept = vault.summary(kept["id"].as_str().unwrap()).unwrap().unwrap();
        assert_eq!((kept.title.as_str(), kept.guarded, kept.fields.len()), ("Card", true, 3));
        assert_eq!(card_known(&mut vault, "4000000000000002").unwrap()["known"], true);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn a_card_is_good_to_the_last_day_of_its_month() {
        let day = |days: u64| days * 86_400;
        // 1 April 2029 is day 21 640.
        assert!(!expired("03/2029", day(21_640) - 1));
        assert!(expired("03/2029", day(21_640)));
        assert!(expired("12/1999", day(10_957)) && !expired("12/1999", day(10_957) - 1), "1 January 2000");
        assert!(!expired("", day(30_000)) && !expired("soon", day(30_000)));
    }
    #[test]
    fn a_password_of_another_website_is_told_and_a_look_alike_too() {
        let (dir, mut vault) = vault();
        for (title, url, password) in [("PayPal", "https://www.paypal.com", "pay-password"), ("Shop", "https://amazon.com", "shop-password"), ("Mail", "https://accounts.google.com", "mail-password"), ("Router", "192.168.1.1", "pay-password")] {
            add(&mut vault, json!({ "title": title, "username": "ana", "password": password, "urls": [url] }));
        }
        let mut ask = |url: &str, password: &str| elsewhere(&mut vault, url, password).unwrap();
        let told = ask("https://paypa1.com/login", "pay-password");
        assert_eq!((&told["of"][0], &told["like"]), (&json!({ "title": "PayPal", "site": "paypal.com" }), &json!("paypal.com")));
        assert_eq!(ask("https://forum.example/", "pay-password")["of"][0]["title"], "PayPal");
        let nothing = json!({ "ok": true, "of": [], "like": null });
        for (url, password) in [
            // Its own website, another of its hosts, its other countries and names; one typed wrong where it belongs.
            ("https://www.paypal.com/", "pay-password"), ("https://checkout.paypal.com/", "pay-password"), ("https://www.amazon.de/", "shop-password"),
            ("https://www.youtube.com/", "mail-password"), ("https://www.paypal.com/", "shop-password"),
            // A password nobody has, this PC's own pages.
            ("https://forum.example/", "a new one"), ("http://localhost:3000/", "pay-password"), ("https://forum.example/", ""),
        ] {
            assert_eq!(ask(url, password), nothing, "{url} {password}");
        }
        let page = |url: &str| page_address(url).unwrap();
        assert_eq!(look_alike(&mut vault, &page("https://login.paypall.com/")).unwrap().as_deref(), Some("paypal.com"));
        assert_eq!(look_alike(&mut vault, &page("https://www.paypal.com/")).unwrap(), None);
        // "It is right": not asked about again, on any of its hosts.
        trust(&mut vault, "https://www.paypall.com/x").unwrap();
        assert_eq!(look_alike(&mut vault, &page("https://login.paypall.com/")).unwrap(), None);
        assert_eq!(elsewhere(&mut vault, "https://paypall.com/", "pay-password").unwrap(), nothing);
        assert!(vault.never_sites().unwrap().is_empty() && vault.logins().unwrap().count() == 4, "it is no login, and no website never asked about");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn each_website_is_counted_once_a_login() {
        let (dir, mut vault) = vault();
        add(&mut vault, json!({ "title": "A", "password": "1", "urls": ["https://github.com", "gist.github.com"] }));
        add(&mut vault, json!({ "title": "B", "password": "1", "urls": ["https://github.com/login", "https://a.b.co.uk"] }));
        add(&mut vault, json!({ "kind": "license", "title": "C", "urls": ["https://github.com"] }));
        assert_eq!(site_counts(&mut vault).unwrap()["sites"], json!({ "github.com": 2, "b.co.uk": 1 }));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
