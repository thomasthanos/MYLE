//! Emergency access: someone the user trusts can ask for their passwords, and
//! gets them if the user does not say no within the days they chose.
//!
//! The contact never gets the key of the vault: that would open whatever is
//! put in it later as well. They get a copy, made on the user's device with a
//! key of its own each time, and that key locked to them alone (`people`). The
//! account (`docs/supabase/password-emergency.sql`) keeps the copy and gives
//! it out only when the time is up or the user has said yes. It can read
//! nothing of it; that it waits is its word, and the page says so.
//!
//! A copy has what one needs to go on: passwords, 2FA keys, cards, notes. Not
//! in it: private keys of passkeys and SSH keys, files, what is in shared
//! vaults, and what the user left out (`Entry::left_out`).
//!
//! Asking goes through a function of the account's that writes the user an
//! email first (`supabase/functions/emergency`): without it nobody can ask.

use std::collections::BTreeMap;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::VaultCell;
use crate::account::Cloud;
use crate::activity::What;
use crate::crypto::{self, Key};
use crate::people::{Card, Person, Purpose, framed};
use crate::sharing::{self, Invitation, News, call, erase, rows};
use crate::totp::{Code, Totp};
use crate::vault::{Beside, Entry, Summary, Vault, home_of, now};

pub const EMERGENCY: &str = "emergency";
/// Kept in the user's own vault: whom they chose, and whose contact they are.
const CHOSEN: &str = "emergency.out.";
const CHOSEN_BY: &str = "emergency.in.";
const BUCKET: &str = "password-emergency";
/// A changed vault is copied again at most this often.
const EVERY: u64 = 24 * 60 * 60;
/// What storage takes (the bucket's limit), with some to spare.
const LARGEST: usize = 20 * 1024 * 1024;
pub const MOST_DAYS: u32 = 30;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
struct Known {
    card: Card,
}

#[derive(Clone, Debug, Deserialize)]
struct Row {
    id: String,
    owner: String,
    contact: String,
    wait_days: u32,
    state: String,
    asked_at: Option<String>,
    opens_at: Option<String>,
    copy_name: Option<String>,
    copy_at: Option<String>,
}

const COLUMNS: &str = "id,owner,contact,wait_days,state,asked_at,opens_at,copy_name,copy_at";

/// One emergency access, as the page lists it. Times are the account's own.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Access {
    pub id: String,
    /// The other person.
    pub name: String,
    /// They can ask for the user's passwords; else the user for theirs.
    pub mine: bool,
    pub days: u32,
    /// `ready`, `asked` or `open`.
    pub state: String,
    pub asked_at: Option<String>,
    pub opens_at: Option<String>,
    /// Since when there is a copy for them.
    pub copy_at: Option<String>,
}

/// Somebody waits for the user's answer: known also while the vault is locked.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub id: String,
    pub opens_at: Option<String>,
}

/// What a contact is given.
#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
struct Copy {
    made_at: u64,
    entries: Vec<Entry>,
}

/// Goes before the sealed copy, on a line of its own.
#[derive(Deserialize, Serialize)]
struct Head {
    /// The copy's key, locked to the contact.
    key: String,
    signature: String,
}

/// Another person's passwords, while the user looks at them.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Opened {
    pub made_at: u64,
    /// Under ids of their own: they are in no vault of the user's.
    pub entries: Vec<Summary>,
}

/// What this device last copied for a contact.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
struct Last {
    digest: String,
    left_out: String,
    at: u64,
}

fn about_copy(id: &str, contact: &str) -> String {
    framed(&["myle-emergency-copy|v1", id, contact])
}

fn about_key(id: &str, contact: &str, sealed: &str) -> String {
    framed(&["myle-emergency-key|v1", id, contact, &B64.encode(Sha256::digest(sealed.as_bytes()))])
}

fn signed_text(about: &str, key: &str) -> String {
    framed(&["myle-emergency-signature|v1", about, key])
}

/// An entry as a contact gets it: what is needed to sign in, and nothing that
/// signs by itself.
fn for_contact(entry: &Entry) -> Entry {
    Entry {
        kind: entry.kind.clone(),
        title: entry.title.clone(),
        username: entry.username.clone(),
        password: entry.password.clone(),
        urls: entry.urls.clone(),
        notes: entry.notes.clone(),
        folder: entry.folder.clone(),
        totp: entry.totp.clone(),
        fields: entry.fields.iter().filter(|field| field.id != crate::ssh::PRIVATE).cloned().collect(),
        tags: entry.tags.clone(),
        created_at: entry.created_at,
        updated_at: entry.updated_at,
        ..Entry::default()
    }
}

fn seal_copy(id: &str, contact: &Card, person: &Person, copy: &Copy) -> Result<String, String> {
    let key = Key::random();
    let plain = Zeroizing::new(serde_json::to_vec(copy).map_err(|e| e.to_string())?);
    let sealed = crypto::seal(&key, &about_copy(id, &contact.id), &plain)?;
    let about = about_key(id, &contact.id, &sealed);
    let key = contact.hand(&about, key.as_slice())?;
    let head = Head { signature: person.sign(&signed_text(&about, &key)), key };
    Ok(format!("{}\n{sealed}", serde_json::to_string(&head).map_err(|e| e.to_string())?))
}

fn open_copy(id: &str, me: &str, person: &Person, owner: &Card, text: &str) -> Result<Copy, String> {
    let wrong = || "This copy was not made for you by them, or it was changed.".to_string();
    let (head, sealed) = text.split_once('\n').ok_or_else(wrong)?;
    let head: Head = serde_json::from_str(head).map_err(|_| wrong())?;
    let about = about_key(id, me, sealed);
    if !owner.signed(&signed_text(&about, &head.key), &head.signature) {
        return Err(wrong());
    }
    let key = Key::from_slice(&person.take(&about, &head.key)?)?;
    let plain = crypto::open(&key, &about_copy(id, me), sealed).map_err(|_| wrong())?;
    serde_json::from_slice(&plain).map_err(|_| "This copy is from a newer MYLE. Update yours.".into())
}

impl Vault {
    fn known(&mut self, kind: &str) -> Result<BTreeMap<String, Known>, String> {
        Ok(self.notes_of(kind)?.into_iter().filter_map(|(id, text)| Some((id, serde_json::from_str(&text).ok()?))).collect())
    }

    /// A new copy for this contact, if the vault has changed since the last
    /// one from this device: at most once a day, but at once when something
    /// was left out or put back, or when `now` asks for it.
    fn emergency_copy(&mut self, id: &str, contact: &Card, at_once: bool) -> Result<Option<(String, Last)>, String> {
        let kept: BTreeMap<String, Last> = self.read_beside(Beside::Emergency)?.and_then(|plain| serde_json::from_slice(&plain).ok()).unwrap_or_default();
        let last = kept.get(id).cloned().unwrap_or_default();
        let (mut all, mut left_out) = (Sha256::new(), Sha256::new());
        let mut entries = Vec::new();
        let revisions = self.own_revisions();
        for (entry_id, entry) in self.each()?.filter(|(id, _)| home_of(id).0.is_none()) {
            if entry.left_out {
                left_out.update(entry_id);
            } else {
                all.update(framed(&[entry_id, &revisions.get(entry_id).copied().unwrap_or_default().to_string()]));
                entries.push(for_contact(entry));
            }
        }
        let copy = Zeroizing::new(entries);
        let next = Last { digest: B64.encode(all.finalize()), left_out: B64.encode(left_out.finalize()), at: now() };
        let due = at_once || last.left_out != next.left_out || last.digest != next.digest && now().saturating_sub(last.at) >= EVERY;
        if !due {
            return Ok(None);
        }
        let person = self.person()?.ok_or("Your sharing keys are not here yet.")?;
        let mut copy = Copy { made_at: now(), entries: copy.to_vec() };
        let sealed = seal_copy(id, contact, &person, &copy);
        zeroize::Zeroize::zeroize(&mut copy.entries);
        Ok(Some((sealed?, next)))
    }

    fn emergency_copied(&mut self, id: &str, last: Last) -> Result<(), String> {
        let mut kept: BTreeMap<String, Last> = self.read_beside(Beside::Emergency)?.and_then(|plain| serde_json::from_slice(&plain).ok()).unwrap_or_default();
        kept.insert(id.into(), last);
        self.write_beside(Beside::Emergency, &serde_json::to_vec(&kept).map_err(|e| e.to_string())?)
    }

    /// Whether the user has anyone who can ask, as far as is known while the
    /// vault is locked.
    fn note_contacts(&mut self) -> Result<(), String> {
        let any = !self.known(CHOSEN)?.is_empty();
        self.set_has_contacts(any)
    }

    fn guest(&mut self, entry: &str) -> Result<&Entry, String> {
        let open = self.unlocked()?;
        let at: usize = entry.parse().map_err(|_| "That entry is not there.".to_string())?;
        open.guest.get(at).map(|entry| &**entry).ok_or_else(|| "That entry is not there.".into())
    }

    /// One value of an entry in the copy the user looks at.
    pub fn emergency_value(&mut self, entry: &str, field: &str) -> Result<Zeroizing<String>, String> {
        let found = self.guest(entry)?;
        let text = match field {
            "password" => found.password.clone(),
            "username" => found.username.clone(),
            "notes" => found.notes.clone(),
            "totp" => Totp::parse(&found.totp)?.now().code,
            field => found.fields.iter().find(|had| had.id == field).map(|had| had.value.clone()).ok_or("That field is not there.")?,
        };
        Ok(Zeroizing::new(text))
    }

    pub fn emergency_code(&mut self, entry: &str) -> Result<Code, String> {
        Ok(Totp::parse(&self.guest(entry)?.totp)?.now())
    }

    /// The user is done looking at someone's copy.
    pub fn emergency_close(&mut self) -> Result<(), String> {
        self.unlocked()?.guest.clear();
        Ok(())
    }
}

/// What the function says, in words.
fn refusal(status: StatusCode, body: &str) -> String {
    let said: Value = serde_json::from_str(body).unwrap_or_default();
    match said["error"].as_str().unwrap_or_default() {
        "gone" => "You are no longer their emergency contact.",
        "asked" => "You have asked already.",
        "denied" => "They said no. You can ask again three days after that.",
        "empty" => "There is no copy for you yet: their MYLE makes one when it is next open.",
        "mail" => "They could not be written to, so nothing was asked. Try again later.",
        "signIn" => "The account refused the request. Sign in again.",
        "notSetUp" => NOT_SET_UP,
        _ if status == StatusCode::NOT_FOUND => NOT_SET_UP,
        _ => "The account could not answer just now. Try again later.",
    }
    .into()
}
const NOT_SET_UP: &str = "Emergency access is not set up in your account yet: it could not tell anyone by email.";

async fn function(cloud: &Cloud, body: Value) -> Result<Value, String> {
    let response = cloud.request(Method::POST, cloud.function_url("emergency")?).json(&body).send().await.map_err(|e| e.without_url().to_string())?;
    let (status, text) = (response.status(), response.text().await.unwrap_or_default());
    if status.is_success() { serde_json::from_str(&text).map_err(|e| e.to_string()) } else { Err(refusal(status, &text)) }
}

/// Whether the account can write emails, so whether anyone could ask at all.
pub async fn ready(cloud: &Cloud) -> Result<bool, String> {
    match function(cloud, json!({ "action": "ready" })).await {
        Ok(said) => Ok(said["ready"] == true),
        Err(error) if error == NOT_SET_UP => Ok(false),
        Err(error) => Err(error),
    }
}

async fn all(cloud: &Cloud) -> Result<Vec<Row>, String> {
    rows(cloud, "password_emergency", &[("select", COLUMNS.into()), ("order", "created_at".into())]).await
}

/// Both sides of it: who can ask the user, and whom the user can ask.
pub async fn list(cloud: &Cloud, cell: &VaultCell) -> Result<Vec<Access>, String> {
    let (mut chosen, mut chosen_by) = cell.with_quiet(|vault| Ok((vault.known(CHOSEN)?, vault.known(CHOSEN_BY)?)))?;
    if chosen.is_empty() && chosen_by.is_empty() {
        return Ok(Vec::new());
    }
    let listed = |row: Row| {
        let mine = row.owner == cloud.user_id;
        // One the user's own vault knows nothing of is not theirs to believe in.
        let known = if mine { chosen.remove(&row.id) } else { chosen_by.remove(&row.id) }?;
        let other = if mine { &row.contact } else { &row.owner };
        (known.card.id == *other).then_some(Access {
            id: row.id,
            name: known.card.name,
            mine,
            days: row.wait_days,
            state: row.state,
            asked_at: row.asked_at,
            opens_at: row.opens_at,
            copy_at: row.copy_at,
        })
    };
    Ok(all(cloud).await?.into_iter().filter_map(listed).collect())
}

/// The requests that wait for the user. Works while the vault is locked, and
/// asks nothing of the account for a user who never had a contact.
pub async fn requests(cloud: &Cloud, cell: &VaultCell) -> Result<Vec<Request>, String> {
    if !cell.with_quiet(|vault| Ok(vault.has_contacts()))? {
        return Ok(Vec::new());
    }
    let asked = all(cloud).await?.into_iter().filter(|row| row.owner == cloud.user_id && row.state == "asked");
    Ok(asked.map(|row| Request { id: row.id, opens_at: row.opens_at }).collect())
}

/// After a sync: keeps the contacts' copies fresh, and learns who is one by now
/// or no longer. Locked: another time.
pub async fn sync(cloud: &Cloud, cell: &VaultCell) -> Result<Vec<News>, String> {
    let known = cell.with_quiet(|vault| {
        vault.note_contacts()?;
        let joining: Vec<_> = vault.joinings()?.into_iter().filter(|joining| joining.purpose.kind == EMERGENCY).collect();
        Ok((vault.known(CHOSEN)?, vault.known(CHOSEN_BY)?, joining))
    });
    let Ok((chosen, chosen_by, joining)) = known else { return Ok(Vec::new()) };
    let mut news = Vec::new();
    if chosen.is_empty() && chosen_by.is_empty() && joining.is_empty() {
        return Ok(news);
    }
    let there = all(cloud).await?;
    for wait in joining {
        if there.iter().any(|row| row.id == wait.purpose.id && row.owner == wait.owner.id && row.contact == cloud.user_id) {
            let known = serde_json::to_string(&Known { card: wait.owner.clone() }).map_err(|e| e.to_string())?;
            cell.with_quiet(|vault| {
                vault.keep_note(CHOSEN_BY, &wait.purpose.id, Some(&known))?;
                vault.forget_joining(&wait.id)
            })?;
            news.push(News::Contact { name: wait.owner.name });
        }
    }
    for (kind, known) in [(CHOSEN, &chosen), (CHOSEN_BY, &chosen_by)] {
        for (id, _) in known.iter().filter(|(id, _)| !there.iter().any(|row| row.id == **id)) {
            // Ended by the other side, or on another device.
            cell.with_quiet(|vault| vault.keep_note(kind, id, None))?;
        }
    }
    let mut failed = None;
    for row in there.iter().filter(|row| row.owner == cloud.user_id) {
        if let Some(known) = chosen.get(&row.id)
            && let Err(error) = renew(cloud, cell, &row.id, &known.card, row.copy_name.is_none()).await
        {
            failed = Some(error);
        }
    }
    failed.map_or(Ok(news), Err)
}

/// Puts a new copy in the account, if one is due, and takes the old one away.
async fn renew(cloud: &Cloud, cell: &VaultCell, id: &str, contact: &Card, at_once: bool) -> Result<(), String> {
    let Some((sealed, last)) = cell.with_quiet(|vault| vault.emergency_copy(id, contact, at_once))? else { return Ok(()) };
    if sealed.len() > LARGEST {
        return Err("Your vault is too large for an emergency copy.".into());
    }
    let name = uuid::Uuid::new_v4().to_string();
    let object = |name: &str| cloud.storage_url(&format!("object/{BUCKET}/{id}/{name}"));
    let request = cloud.request(Method::POST, object(&name)?).header("Content-Type", "application/octet-stream").timeout(std::time::Duration::from_secs(120)).body(sealed);
    let response = request.send().await.map_err(|e| e.without_url().to_string())?;
    if !response.status().is_success() {
        let status = response.status();
        return Err(format!("The emergency copy could not be kept ({status})."));
    }
    let before: Option<String> = call(cloud, "password_emergency_copy", json!({ "p_id": id, "p_name": name })).await?;
    cell.with_quiet(|vault| vault.emergency_copied(id, last))?;
    if let Some(before) = before {
        let _ = cloud.request(Method::DELETE, object(&before)?).send().await;
    }
    Ok(())
}

/// Invites someone to be a contact who waits `days`.
pub async fn invite(cloud: &Cloud, cell: &VaultCell, days: u32, my_name: &str) -> Result<Invitation, String> {
    if !(1..=MOST_DAYS).contains(&days) {
        return Err("They can wait from 1 to 30 days.".into());
    }
    let purpose = Purpose { kind: EMERGENCY.into(), id: uuid::Uuid::new_v4().to_string(), days, ..Purpose::default() };
    sharing::invite(cloud, cell, purpose, my_name).await
}

/// The user has compared the words: whoever answered is a contact now.
pub async fn confirm(cloud: &Cloud, cell: &VaultCell, invitation: &str, words: &str) -> Result<(), String> {
    let (purpose, card) = sharing::answered(cloud, cell, invitation, words).await?;
    if purpose.kind != EMERGENCY {
        return Err("That invitation is to something else.".into());
    }
    call::<()>(cloud, "password_emergency_make", json!({ "p_id": purpose.id, "p_days": purpose.days, "p_invite": invitation })).await?;
    let known = serde_json::to_string(&Known { card: card.clone() }).map_err(|e| e.to_string())?;
    cell.with(|vault| {
        vault.keep_note(CHOSEN, &purpose.id, Some(&known))?;
        vault.forget_invitation(invitation)?;
        vault.note_contacts()
    })?;
    renew(cloud, cell, &purpose.id, &card, true).await
}

pub async fn set_days(cloud: &Cloud, id: &str, days: u32) -> Result<(), String> {
    call(cloud, "password_emergency_days", json!({ "p_id": id, "p_days": days })).await
}

/// The user's answer to a request; a "no" also closes one that is open.
pub async fn answer(cloud: &Cloud, id: &str, yes: bool) -> Result<(), String> {
    call(cloud, "password_emergency_answer", json!({ "p_id": id, "p_yes": yes })).await
}

/// Either side ends it.
pub async fn end(cloud: &Cloud, cell: &VaultCell, id: &str) -> Result<(), String> {
    let row = all(cloud).await?.into_iter().find(|row| row.id == id);
    if let Some(copy) = row.as_ref().filter(|row| row.owner == cloud.user_id).and_then(|row| row.copy_name.as_ref()) {
        let _ = cloud.request(Method::DELETE, cloud.storage_url(&format!("object/{BUCKET}/{id}/{copy}"))?).send().await;
    }
    erase(cloud, "password_emergency", &[("id", format!("eq.{id}"))]).await?;
    cell.with(|vault| {
        vault.keep_note(CHOSEN, id, None)?;
        vault.keep_note(CHOSEN_BY, id, None)?;
        vault.note_contacts()
    })
}

/// Asks for the passwords of someone who chose the user. When they open, if
/// nobody says no.
pub async fn ask(cloud: &Cloud, id: &str) -> Result<String, String> {
    let said = function(cloud, json!({ "action": "ask", "id": id })).await?;
    said["opens"].as_str().map(str::to_string).ok_or_else(|| "The account could not answer just now. Try again later.".into())
}

/// Gets the copy, now that the account gives it, for the user to look at until
/// the vault locks or they are done.
pub async fn open(cloud: &Cloud, cell: &VaultCell, id: &str) -> Result<Opened, String> {
    let owner = cell.with(|vault| vault.known(CHOSEN_BY))?.remove(id).ok_or("You are no longer their emergency contact.")?.card;
    let row = all(cloud).await?.into_iter().find(|row| row.id == id).ok_or("You are no longer their emergency contact.")?;
    let name = row.copy_name.ok_or("There is no copy for you yet.")?;
    let request = cloud.request(Method::GET, cloud.storage_url(&format!("object/{BUCKET}/{id}/{name}"))?).timeout(std::time::Duration::from_secs(120));
    let mut response = request.send().await.map_err(|e| e.without_url().to_string())?;
    if !response.status().is_success() {
        return Err("It is not open to you yet.".into());
    }
    let mut body = Vec::new();
    while let Some(part) = response.chunk().await.map_err(|e| e.without_url().to_string())? {
        if body.len() + part.len() > LARGEST + 1024 {
            return Err("The account answered with something that is not their copy.".into());
        }
        body.extend_from_slice(&part);
    }
    let text = String::from_utf8(body).map_err(|_| "The account answered with something that is not their copy.".to_string())?;
    cell.with(|vault| {
        let person = vault.person()?.ok_or("Your sharing keys are not here yet.")?;
        let copy = open_copy(id, &cloud.user_id, &person, &owner, &text)?;
        let entries: Vec<Zeroizing<Entry>> = copy.entries.into_iter().map(Zeroizing::new).collect();
        let shown = entries.iter().enumerate().map(|(at, entry)| crate::vault::guest_summary(&at.to_string(), entry)).collect();
        vault.unlocked()?.guest = entries;
        vault.note(What::Shown, id, EMERGENCY, &owner.name);
        Ok(Opened { made_at: copy.made_at, entries: shown })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::KdfParams;
    use std::path::PathBuf;

    const ANA: &str = "11111111-1111-4111-8111-111111111111";
    const BEN: &str = "22222222-2222-4222-8222-222222222222";

    fn vault() -> (PathBuf, Vault) {
        let dir = std::env::temp_dir().join(format!("myle-emergency-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut vault = Vault::open(dir.join("passwords.vault")).unwrap();
        vault.create("correct horse battery", KdfParams::cheap_for_tests()).unwrap();
        (dir, vault)
    }
    fn save(vault: &mut Vault, entry: Value) -> String {
        vault.save(&serde_json::from_value(entry).unwrap()).unwrap()
    }

    #[test]
    fn a_contact_gets_what_one_needs_and_nothing_that_signs_by_itself_or_was_left_out() {
        let (dir, mut ana) = vault();
        let ben = Person::new().unwrap();
        let card = ben.card(BEN, "Ben").unwrap();
        let me = ana.make_person().unwrap().card(ANA, "Ana").unwrap();
        let totp = "otpauth://totp/Mail?secret=JBSWY3DPEHPK3PXP";
        let mail = save(&mut ana, json!({ "title": "Mail", "username": "ana", "password": "now", "totp": totp, "notes": "the blue one" }));
        save(&mut ana, json!({ "id": mail, "title": "Mail", "username": "ana", "password": "newer", "notes": "the blue one" }));
        ana.file_add(&mail, "scan.png", b"a file").unwrap();
        ana.ssh_make("Server", "").unwrap();
        let diary = save(&mut ana, json!({ "title": "Diary", "kind": "note", "notes": "for nobody", "leftOut": true }));
        let space = ana.space_make("Family", ANA, "Ana").unwrap();
        save(&mut ana, json!({ "title": "Shared", "password": "theirs", "vault": space }));
        assert!(ana.summary(&diary).unwrap().unwrap().left_out);

        let (sealed, last) = ana.emergency_copy("e1", &card, false).unwrap().expect("the first one is due at once");
        assert!(!sealed.contains("Mail") && !sealed.contains("newer"));
        let copy = open_copy("e1", BEN, &ben, &me, &sealed).unwrap();
        let text = serde_json::to_string(&copy).unwrap();
        assert_eq!(copy.entries.iter().map(|e| e.title.as_str()).collect::<std::collections::BTreeSet<_>>(), ["Mail", "Server"].into());
        assert!(text.contains("newer") && text.contains("JBSWY3DPEHPK3PXP") && text.contains("the blue one") && text.contains("ssh-ed25519"));
        for secret in ["PRIVATE KEY", "\"now\"", "scan.png", "for nobody", "theirs"] {
            assert!(!text.contains(secret), "{secret}");
        }
        // For Ben, by Ana, for this and nothing else.
        let eve = Person::new().unwrap();
        assert!(open_copy("e1", BEN, &eve, &me, &sealed).is_err());
        assert!(open_copy("e2", BEN, &ben, &me, &sealed).is_err());
        assert!(open_copy("e1", BEN, &ben, &eve.card(ANA, "Ana").unwrap(), &sealed).is_err());
        let forged = seal_copy("e1", &card, &eve, &Copy::default()).unwrap();
        assert!(open_copy("e1", BEN, &ben, &me, &forged).is_err());
        let (head, _) = sealed.split_once('\n').unwrap();
        let other = forged.split_once('\n').unwrap().1;
        assert!(open_copy("e1", BEN, &ben, &me, &format!("{head}\n{other}")).is_err());

        // Not again before something changes, and then once a day; at once when something is left out.
        ana.emergency_copied("e1", last.clone()).unwrap();
        assert!(ana.emergency_copy("e1", &card, false).unwrap().is_none());
        assert!(ana.emergency_copy("e1", &card, true).unwrap().is_some());
        save(&mut ana, json!({ "title": "Bank", "password": "b" }));
        assert!(ana.emergency_copy("e1", &card, false).unwrap().is_none(), "within the day");
        ana.emergency_copied("e1", Last { at: now() - EVERY - 1, ..last.clone() }).unwrap();
        assert!(ana.emergency_copy("e1", &card, false).unwrap().is_some());
        ana.emergency_copied("e1", Last { at: now(), ..last }).unwrap();
        save(&mut ana, json!({ "id": mail, "title": "Mail", "username": "ana", "leftOut": true }));
        let (sealed, _) = ana.emergency_copy("e1", &card, false).unwrap().expect("left out: at once");
        assert!(!serde_json::to_string(&open_copy("e1", BEN, &ben, &me, &sealed).unwrap()).unwrap().contains("newer"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Needs an account to talk to, with the function and a mail service of its own (`MYLE_TEST_ACCOUNT=http://…`).
    #[tokio::test]
    #[ignore = "needs an account to talk to"]
    async fn a_contact_asks_through_the_account_and_gets_in_only_in_time() {
        let base = std::env::var("MYLE_TEST_ACCOUNT").unwrap();
        let http = reqwest::Client::new();
        let post = |path: &str, body: String| http.post(format!("{base}{path}")).body(body).send();
        let mut people = Vec::new();
        for _ in 0..2 {
            let (dir, vault) = vault();
            let path = vault.path().to_path_buf();
            drop(vault);
            let cell = VaultCell::new(move || Ok(path.clone()));
            cell.with(|vault| vault.unlock("correct horse battery")).unwrap();
            people.push((Cloud::at(&base, &uuid::Uuid::new_v4().to_string()), cell, dir));
        }
        let [(ana, ana_cell, ana_dir), (ben, ben_cell, ben_dir)] = people.try_into().ok().unwrap();
        ana_cell.with(|vault| Ok(save(vault, json!({ "title": "Bank", "username": "ana", "password": "b4nk" })))).unwrap();
        assert!(ready(&ana).await.unwrap());
        assert_eq!(requests(&ana, &ana_cell).await.unwrap(), []);
        let made = invite(&ana, &ana_cell, 7, "Ana").await.unwrap();
        assert_eq!(sharing::look(&ben, &made.code).await.unwrap().purpose.days, 7);
        let joining = sharing::accept(&ben, &ben_cell, &made.code, "Ben").await.unwrap();
        let answered = sharing::invitations(&ana, &ana_cell).await.unwrap()[0].answered.clone().unwrap();
        assert_eq!(answered.words, joining.words);
        confirm(&ana, &ana_cell, &made.id, &answered.words).await.unwrap();
        assert_eq!(sync(&ben, &ben_cell).await.unwrap(), [News::Contact { name: "Ana".into() }]);
        let mine = list(&ana, &ana_cell).await.unwrap().remove(0);
        let theirs = list(&ben, &ben_cell).await.unwrap().remove(0);
        assert_eq!((mine.name.as_str(), mine.mine, mine.state.as_str(), mine.copy_at.is_some()), ("Ben", true, "ready", true));
        assert_eq!((theirs.name.as_str(), theirs.mine, theirs.days, &theirs.id), ("Ana", false, 7, &mine.id));
        let id = mine.id;
        assert!(open(&ben, &ben_cell, &id).await.unwrap_err().contains("not open"));
        // No email, no request.
        post("/mail/refuse", String::new()).await.unwrap();
        assert!(ask(&ben, &id).await.unwrap_err().contains("could not be written to"));
        assert_eq!(requests(&ana, &ana_cell).await.unwrap(), []);
        post("/mail/take", String::new()).await.unwrap();
        ask(&ben, &id).await.unwrap();
        assert!(ask(&ben, &id).await.unwrap_err().contains("already"));
        // Ana hears of it with her vault locked as well.
        ana_cell.with(|vault| { vault.lock(); Ok(()) }).unwrap();
        assert_eq!(requests(&ana, &ana_cell).await.unwrap().len(), 1);
        assert!(open(&ben, &ben_cell, &id).await.is_err());
        answer(&ana, &id, false).await.unwrap();
        assert!(ask(&ben, &id).await.unwrap_err().contains("three days"));
        let admin = |sql: String| post("/admin", sql);
        admin(format!("update public.password_emergency set denied_at = null where id = '{id}'")).await.unwrap();
        ask(&ben, &id).await.unwrap();
        admin(format!("update public.password_emergency set opens_at = now() - interval '1 second' where id = '{id}'")).await.unwrap();
        let opened = open(&ben, &ben_cell, &id).await.unwrap();
        assert_eq!((opened.entries.len(), opened.entries[0].title.as_str(), opened.entries[0].has_password), (1, "Bank", true));
        assert_eq!(ben_cell.with(|vault| vault.emergency_value("0", "password")).unwrap().as_str(), "b4nk");
        assert!(ben_cell.with(|vault| vault.emergency_value("1", "password")).is_err());
        assert_eq!(ben_cell.with(|vault| vault.summaries()).unwrap().len(), 0, "it is in no vault of his");
        // It goes when he is done, or his vault locks.
        ben_cell.with(|vault| vault.emergency_close()).unwrap();
        assert!(ben_cell.with(|vault| vault.emergency_value("0", "password")).is_err());
        answer(&ana, &id, false).await.unwrap();
        assert!(open(&ben, &ben_cell, &id).await.unwrap_err().contains("not open"));
        ana_cell.with(|vault| vault.unlock("correct horse battery")).unwrap();
        end(&ana, &ana_cell, &id).await.unwrap();
        sync(&ben, &ben_cell).await.unwrap();
        assert_eq!((list(&ben, &ben_cell).await.unwrap().len(), list(&ana, &ana_cell).await.unwrap().len()), (0, 0));
        assert!(!ana_cell.with(|vault| Ok(vault.has_contacts())).unwrap());
        for dir in [ana_dir, ben_dir] {
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}
