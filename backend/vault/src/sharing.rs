//! Sharing, through the account: keeping the shared vaults the same for
//! everyone in them, letting people in and taking them out.
//!
//! The account's tables are in `docs/supabase/password-spaces.sql`. What it
//! says is never taken at its word: keys, members and entries prove themselves
//! (`people`, `sealing`, `spaces`), and an invitation's two sides know each
//! other by the secret in its code and by six words both screens show.

use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::VaultCell;
use crate::account::Cloud;
use crate::people::{Answer, Card, Offer, Purpose, Secret};
use crate::sealing::Role;
use crate::spaces::Change;
use crate::sync::{Place, get_items, push_item, push_outgoing};
use crate::vault::{Vault, now};

/// Kept in the user's own vault: an invitation they made, by its id, and one
/// they answered and wait on.
const INVITE: &str = "invite.";
const JOINING: &str = "joining.";
/// As long as the account keeps an invitation.
const INVITED_FOR: u64 = 48 * 60 * 60;
/// How long an answered one waits here for the other side.
const WAIT_FOR: u64 = 14 * 24 * 60 * 60;

pub const SPACE: &str = "space";

/// What the page is told when the account cannot.
pub(crate) fn explain(status: StatusCode, body: &str) -> String {
    let said: Value = serde_json::from_str(body).unwrap_or_default();
    match said["code"].as_str().unwrap_or_default() {
        // In our own words (`raise exception` in the SQL).
        "P0001" => said["message"].as_str().unwrap_or("The account refused it.").to_string(),
        "40001" => "Something changed on another device just now. Try again.".into(),
        "PGRST202" | "PGRST205" | "42P01" | "42883" => "Sharing is not set up in your account yet.".into(),
        "42501" => "The account refused it: only the owner of a shared vault may do that.".into(),
        _ if status == StatusCode::NOT_FOUND => "Sharing is not set up in your account yet.".into(),
        _ if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN => "The account refused the request. Sign in again.".into(),
        _ => format!("The account could not answer ({status})."),
    }
}

async fn send(request: reqwest::RequestBuilder) -> Result<String, String> {
    let response = request.send().await.map_err(|e| e.without_url().to_string())?;
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    if status.is_success() { Ok(body) } else { Err(explain(status, &body)) }
}

pub(crate) async fn call<T: DeserializeOwned>(cloud: &Cloud, name: &str, args: Value) -> Result<T, String> {
    let body = send(cloud.request(Method::POST, cloud.url(&format!("rpc/{name}"), &[])?).json(&args)).await?;
    let body = if body.trim().is_empty() { "null" } else { &body };
    serde_json::from_str(body).map_err(|e| e.to_string())
}

pub(crate) async fn rows<T: DeserializeOwned>(cloud: &Cloud, table: &str, query: &[(&str, String)]) -> Result<Vec<T>, String> {
    let body = send(cloud.request(Method::GET, cloud.url(table, query)?)).await?;
    serde_json::from_str(&body).map_err(|e| e.to_string())
}

pub(crate) async fn erase(cloud: &Cloud, table: &str, query: &[(&str, String)]) -> Result<(), String> {
    send(cloud.request(Method::DELETE, cloud.url(table, query)?).header("Prefer", "return=minimal")).await.map(drop)
}

#[derive(Deserialize)]
struct MemberRow {
    space_id: String,
    role: String,
    grant_key: String,
}

#[derive(Deserialize)]
struct SpaceRow {
    id: String,
    roster: String,
}

/// What a sync has to tell the user.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum News {
    /// The other side said yes: this shared vault is here now.
    Joined { name: String },
    /// Its owner took the user out; its copy here is gone.
    Out { name: String },
    /// The user is this person's emergency contact now.
    Contact { name: String },
}

/// Keeps the shared vaults the same as in the account, after the user's own
/// (`sync::run`). Nothing is asked when there are none; locked: another time.
pub async fn sync(cloud: &Cloud, cell: &VaultCell) -> Result<Vec<News>, String> {
    let mut news = Vec::new();
    // Once more when there is something new to fetch.
    for _ in 0..2 {
        if !pass(cloud, cell, &mut news).await? {
            break;
        }
    }
    Ok(news)
}

async fn pass(cloud: &Cloud, cell: &VaultCell, news: &mut Vec<News>) -> Result<bool, String> {
    let Ok((ids, joining)) = cell.with_quiet(|vault| {
        vault.spaces_tidy()?;
        Ok((vault.space_ids()?, vault.joinings()?))
    }) else { return Ok(false) };
    if ids.is_empty() && joining.is_empty() {
        return Ok(false);
    }
    let mut again = false;
    for id in &ids {
        if let Some((roster, grant)) = cell.with_quiet(|vault| Ok(vault.space_unsent(id).ok().flatten()))? {
            call::<()>(cloud, "password_space_make", json!({ "p_id": id, "p_roster": roster, "p_grant": grant })).await.or_else(|error| if error.contains("409") { Ok(()) } else { Err(error) })?;
            cell.with_quiet(|vault| vault.space_sent(id))?;
        }
    }
    // The entries before the members: whoever wrote one of these was in the list by then.
    let mut items = Vec::new();
    for id in &ids {
        items.push(get_items(cloud, &Place::shared(id)).await);
    }
    let members: Vec<MemberRow> = rows(cloud, "password_space_members", &[("select", "space_id,role,grant_key".into()), ("user_id", format!("eq.{}", cloud.user_id))]).await?;
    let spaces: Vec<SpaceRow> = rows(cloud, "password_spaces", &[("select", "id,roster".into())]).await?;
    for (id, items) in ids.iter().zip(items) {
        let row = members.iter().find(|row| row.space_id == *id);
        let list = spaces.iter().find(|space| space.id == *id);
        let done = match (row, list) {
            (Some(row), _) if row.role == "removed" => taken_out(cloud, cell, id, &row.grant_key, news).await,
            (Some(row), Some(list)) => one(cloud, cell, id, &row.grant_key, &list.roster, items).await,
            _ => cell.with_quiet(|vault| vault.space_gone(id)),
        };
        // One in trouble does not hold the others up; the page says which.
        cell.with_quiet(|vault| vault.space_trouble(id, done.err()))?;
    }
    for wait in joining.iter().filter(|wait| wait.purpose.kind == SPACE) {
        if members.iter().any(|row| row.space_id == wait.purpose.id && row.role != "removed") {
            cell.with_quiet(|vault| {
                vault.space_joined(&wait.purpose.id, wait.owner.clone())?;
                vault.keep_note(JOINING, &wait.id, None)
            })?;
            news.push(News::Joined { name: wait.purpose.name.clone() });
            again = true;
        }
    }
    Ok(again)
}

async fn one(cloud: &Cloud, cell: &VaultCell, id: &str, grant: &str, roster: &str, items: Result<Vec<crate::vault::RemoteItem>, String>) -> Result<(), String> {
    cell.with_quiet(|vault| vault.space_take(id, &cloud.user_id, grant, roster))?;
    let merged = cell.with_quiet(|vault| vault.space_merge(id, items?))?;
    push(cloud, cell, id, &merged.outgoing).await
}

async fn push(cloud: &Cloud, cell: &VaultCell, id: &str, outgoing: &[crate::vault::Record]) -> Result<(), String> {
    let place = Place::shared(id);
    push_outgoing(cell, outgoing, |record| push_item(cloud, &place, record), |vault, pushed| vault.space_pushed(id, pushed)).await.map(drop)
}

/// The account says the user is out. Their copy goes only on its owner's word.
async fn taken_out(cloud: &Cloud, cell: &VaultCell, id: &str, note: &str, news: &mut Vec<News>) -> Result<(), String> {
    let name = cell.with_quiet(|vault| Ok(vault.space_name(id)))?;
    if !cell.with_quiet(|vault| vault.space_removed(id, &cloud.user_id, note))? {
        return cell.with_quiet(|vault| vault.space_gone(id));
    }
    cell.with_quiet(|vault| vault.space_forget(id))?;
    news.extend(name.map(|name| News::Out { name }));
    leave_row(cloud, id).await
}

async fn leave_row(cloud: &Cloud, id: &str) -> Result<(), String> {
    erase(cloud, "password_space_members", &[("space_id", format!("eq.{id}")), ("user_id", format!("eq.{}", cloud.user_id))]).await
}

// --------------------------------------------------------------------------- The owner's side

/// The user's keys for sharing. Before new ones are made, whatever another of
/// their devices may have made comes in; after, these go up at once.
pub(crate) async fn ready(cloud: &Cloud, cell: &VaultCell) -> Result<(), String> {
    if cell.with_quiet(Vault::person)?.is_some() {
        return Ok(());
    }
    crate::sync::run(Some(cloud.clone()), cell).await?;
    cell.with_quiet(|vault| vault.make_person().map(drop))?;
    crate::sync::run(Some(cloud.clone()), cell).await.map(drop)
}

pub async fn make(cloud: &Cloud, cell: &VaultCell, name: &str, my_name: &str) -> Result<String, String> {
    ready(cloud, cell).await?;
    let id = cell.with(|vault| vault.space_make(name, &cloud.user_id, my_name))?;
    // It is here already: the account hears of it now, or with the next sync.
    let _ = sync(cloud, cell).await;
    Ok(id)
}

/// Sends the owner's next list of members.
async fn change(cloud: &Cloud, cell: &VaultCell, space: &str, change: Change, invite: Option<&str>) -> Result<(), String> {
    let cut = matches!(change, Change::Role(_, Role::View));
    let next = cell.with(|vault| vault.space_next(space, change))?;
    let roles: serde_json::Map<String, Value> = next.roster.members.iter().map(|m| (m.card.id.clone(), json!(m.role.text()))).collect();
    let args = json!({ "p_space": space, "p_version": next.roster.version, "p_roster": next.sealed, "p_roles": roles, "p_grants": next.grants, "p_invite": invite });
    call::<()>(cloud, "password_space_change", args).await?;
    if cut {
        // From here on the account takes nothing more of theirs: what they had sent is still taken on their word.
        catch_up(cloud, cell, space).await?;
    }
    cell.with(|vault| vault.space_apply(space, next))?;
    let outgoing = cell.with_quiet(|vault| vault.space_merge(space, Vec::new()))?.outgoing;
    push(cloud, cell, space, &outgoing).await
}

/// Takes in what the others have written, by the list of members as it was.
async fn catch_up(cloud: &Cloud, cell: &VaultCell, space: &str) -> Result<(), String> {
    let items = get_items(cloud, &Place::shared(space)).await?;
    cell.with_quiet(|vault| vault.space_merge(space, items)).map(drop)
}

/// Takes someone out: at once in the account, then with a new key for the
/// others and everything sealed again.
pub async fn take_out(cloud: &Cloud, cell: &VaultCell, space: &str, member: &str) -> Result<(), String> {
    let note = cell.with(|vault| vault.space_removal(space, member))?;
    call::<()>(cloud, "password_space_remove", json!({ "p_space": space, "p_user": member, "p_note": note })).await?;
    catch_up(cloud, cell, space).await?;
    change(cloud, cell, space, Change::Remove(member.into()), None).await
}

pub async fn set_role(cloud: &Cloud, cell: &VaultCell, space: &str, member: &str, role: Role) -> Result<(), String> {
    change(cloud, cell, space, Change::Role(member.into(), role), None).await
}

pub async fn rename(cloud: &Cloud, cell: &VaultCell, space: &str, name: &str) -> Result<(), String> {
    change(cloud, cell, space, Change::Rename(name.into()), None).await
}

/// The user leaves it; its owner ends it for everyone.
pub async fn leave(cloud: Option<&Cloud>, cell: &VaultCell, space: &str) -> Result<(), String> {
    let info = cell.with(Vault::spaces)?.into_iter().find(|info| info.id == space).ok_or("That shared vault is no longer here.")?;
    if !info.gone {
        let cloud = cloud.ok_or("Sign in first.")?;
        let owner = cell.with_quiet(|vault| vault.space_is_mine(space))?;
        if owner {
            // Nothing in the account would take them away with the vault.
            crate::files::erase_shared(cloud, cell, space).await;
            erase(cloud, "password_spaces", &[("id", format!("eq.{space}"))]).await?;
        } else {
            leave_row(cloud, space).await?;
        }
    }
    cell.with(|vault| vault.space_forget(space))
}

// --------------------------------------------------------------------------- Invitations

#[derive(Deserialize, Serialize)]
struct Made {
    secret: String,
    offer: Offer,
    until: u64,
}

/// An invitation the user answered, until the other side has said yes.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Joining {
    pub id: String,
    pub purpose: Purpose,
    /// Who invited them.
    pub owner: Card,
    pub words: String,
    pub at: u64,
}

/// An invitation the user made.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Invitation {
    pub id: String,
    pub purpose: Purpose,
    pub code: String,
    pub until: u64,
    /// Who answered, and the words their screen shows too.
    pub answered: Option<Answered>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Answered {
    pub name: String,
    pub words: String,
}

#[derive(Deserialize)]
struct InviteRow {
    id: String,
    answer: Option<String>,
    answered_by: Option<String>,
}

impl Vault {
    pub fn joinings(&mut self) -> Result<Vec<Joining>, String> {
        let since = now().saturating_sub(WAIT_FOR);
        let all = self.notes_of(JOINING)?.into_iter().filter_map(|(id, text)| Some(Joining { id, ..serde_json::from_str(&text).ok()? }));
        Ok(all.filter(|joining| joining.at >= since).collect())
    }

    pub(crate) fn forget_invitation(&mut self, id: &str) -> Result<(), String> {
        self.keep_note(INVITE, id, None)
    }

    /// The user no longer waits on an answered invitation.
    pub fn forget_joining(&mut self, id: &str) -> Result<(), String> {
        self.keep_note(JOINING, id, None)
    }
}

/// Invites someone. `purpose` says to what; its code is all they need.
pub async fn invite(cloud: &Cloud, cell: &VaultCell, purpose: Purpose, my_name: &str) -> Result<Invitation, String> {
    ready(cloud, cell).await?;
    let secret = Secret::new();
    let (offer, sealed) = cell.with(|vault| {
        let card = vault.make_person()?.card(&cloud.user_id, my_name)?;
        secret.seal_offer(purpose, card)
    })?;
    let id = secret.id();
    let _: Value = call(cloud, "password_invite_make", json!({ "p_id": id, "p_kind": offer.purpose.kind, "p_target": offer.purpose.id, "p_offer": sealed })).await?;
    let made = Made { secret: secret.to_text().to_string(), offer, until: now() + INVITED_FOR };
    let kept = zeroize::Zeroizing::new(serde_json::to_string(&made).map_err(|e| e.to_string())?);
    cell.with(|vault| vault.keep_note(INVITE, &id, Some(&kept)))?;
    Ok(Invitation { id, purpose: made.offer.purpose, code: secret.code().to_string(), until: made.until, answered: None })
}

/// For one into a shared vault of the user's.
pub async fn invite_to_space(cloud: &Cloud, cell: &VaultCell, space: &str, role: Role, my_name: &str) -> Result<Invitation, String> {
    let name = cell.with(|vault| if vault.space_is_mine(space)? { Ok(vault.space_name(space)) } else { Err("Only its owner decides who is in a shared vault.".into()) })?;
    let purpose = Purpose { kind: SPACE.into(), id: space.into(), name: name.unwrap_or_default(), role: role.text().into(), days: 0 };
    invite(cloud, cell, purpose, my_name).await
}

/// The invitations the user made, and who has answered.
pub async fn invitations(cloud: &Cloud, cell: &VaultCell) -> Result<Vec<Invitation>, String> {
    let made = cell.with_quiet(|vault| vault.notes_of(INVITE))?;
    if made.is_empty() {
        return Ok(Vec::new());
    }
    let there: Vec<InviteRow> = rows(cloud, "password_invites", &[("select", "id,answer,answered_by".into()), ("owner", format!("eq.{}", cloud.user_id))]).await?;
    let mut all = Vec::new();
    for (id, text) in made {
        let row = there.iter().find(|row| row.id == id);
        let made = serde_json::from_str::<Made>(&text).ok().filter(|made| row.is_some() && (made.until > now() || row.is_some_and(|row| row.answer.is_some())));
        let (Some(made), Some(row)) = (made, row) else {
            // Used, taken back on another device, or over.
            cell.with_quiet(|vault| vault.keep_note(INVITE, &id, None))?;
            continue;
        };
        let secret = Secret::from_text(&made.secret)?;
        let answered = answer_of(&secret, &made.offer, row).transpose()?.map(|answer| Answered { name: answer.card.name.clone(), words: secret.words(&made.offer, &answer) });
        all.push(Invitation { id, purpose: made.offer.purpose, code: secret.code().to_string(), until: made.until, answered });
    }
    all.sort_by_key(|invitation| std::cmp::Reverse(invitation.until));
    Ok(all)
}

fn answer_of(secret: &Secret, offer: &Offer, row: &InviteRow) -> Option<Result<Answer, String>> {
    let (answer, by) = row.answer.as_ref().zip(row.answered_by.as_ref())?;
    Some(secret.open_answer(offer, by, answer))
}

/// The card of who answered, if the user's screen still shows the words it
/// showed when they said these are the same.
pub(crate) async fn answered(cloud: &Cloud, cell: &VaultCell, id: &str, words: &str) -> Result<(Purpose, Card), String> {
    let text = cell.with(|vault| vault.notes_of(INVITE))?.into_iter().find(|(known, _)| known == id).ok_or("That invitation is no longer here.")?.1;
    let made: Made = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let secret = Secret::from_text(&made.secret)?;
    let there: Vec<InviteRow> = rows(cloud, "password_invites", &[("select", "id,answer,answered_by".into()), ("id", format!("eq.{id}"))]).await?;
    let answer = there.first().and_then(|row| answer_of(&secret, &made.offer, row)).ok_or("Nobody has answered this invitation yet.")??;
    if secret.words(&made.offer, &answer) != words {
        return Err("The words are other ones now. Look at both screens again.".into());
    }
    Ok((made.offer.purpose, answer.card))
}

/// The user has compared the words: whoever answered is let in.
pub async fn let_in(cloud: &Cloud, cell: &VaultCell, id: &str, words: &str) -> Result<(), String> {
    let (purpose, card) = answered(cloud, cell, id, words).await?;
    if purpose.kind != SPACE {
        return Err("That invitation is to something else.".into());
    }
    let role = if purpose.role == Role::Edit.text() { Role::Edit } else { Role::View };
    change(cloud, cell, &purpose.id, Change::Admit(card, role), Some(id)).await?;
    cell.with(|vault| vault.keep_note(INVITE, id, None))
}

/// Takes an invitation back: it was not wanted any more, or the words differ.
pub async fn take_back(cloud: &Cloud, cell: &VaultCell, id: &str) -> Result<(), String> {
    erase(cloud, "password_invites", &[("id", format!("eq.{id}"))]).await?;
    cell.with(|vault| vault.keep_note(INVITE, id, None))
}

const OVER: &str = "This invitation is over, was answered already, or is your own. Ask for a new one.";

/// What a code invites to, and who it is from, before the user says yes.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub purpose: Purpose,
    pub from: String,
}

pub async fn look(cloud: &Cloud, code: &str) -> Result<Preview, String> {
    let offer = read(cloud, &Secret::from_code(code)?).await?;
    Ok(Preview { purpose: offer.purpose, from: offer.from.name })
}

async fn read(cloud: &Cloud, secret: &Secret) -> Result<Offer, String> {
    let sealed: Option<String> = call(cloud, "password_invite_read", json!({ "p_id": secret.id() })).await?;
    let offer = secret.open_offer(&sealed.ok_or(OVER)?)?;
    if offer.from.id == cloud.user_id { Err(OVER.into()) } else { Ok(offer) }
}

/// The user says yes. What it answers with has the words to compare.
pub async fn accept(cloud: &Cloud, cell: &VaultCell, code: &str, my_name: &str) -> Result<Joining, String> {
    let secret = Secret::from_code(code)?;
    ready(cloud, cell).await?;
    let offer = read(cloud, &secret).await?;
    if cell.with(|vault| Ok(vault.space_ids()?.contains(&offer.purpose.id)))? && cell.with(Vault::spaces)?.iter().any(|space| space.id == offer.purpose.id && !space.gone) {
        return Err("You are in that shared vault already.".into());
    }
    let (answer, sealed) = cell.with(|vault| {
        let card = vault.make_person()?.card(&cloud.user_id, my_name)?;
        secret.seal_answer(&offer, card)
    })?;
    if !call::<bool>(cloud, "password_invite_answer", json!({ "p_id": secret.id(), "p_answer": sealed })).await? {
        return Err(OVER.into());
    }
    let joining = Joining { id: secret.id(), words: secret.words(&offer, &answer), purpose: offer.purpose, owner: offer.from, at: now() };
    let kept = serde_json::to_string(&joining).map_err(|e| e.to_string())?;
    cell.with(|vault| vault.keep_note(JOINING, &joining.id, Some(&kept)))?;
    Ok(joining)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::KdfParams;
    use crate::files;
    use std::path::PathBuf;

    struct Device {
        cloud: Cloud,
        cell: VaultCell,
        dir: PathBuf,
        name: &'static str,
    }

    impl Device {
        async fn new(base: &str, id: &str, name: &'static str) -> Self {
            let dir = std::env::temp_dir().join(format!("myle-sharing-{}", uuid::Uuid::new_v4()));
            let path = dir.join("passwords.vault");
            let device = Self { cloud: Cloud::at(base, id), cell: VaultCell::new(move || Ok(path.clone())), dir, name };
            // Another device of the same account takes the vault that is there.
            if device.pass().await == crate::sync::SyncResult::Nothing {
                device.cell.with(|vault| vault.create("correct horse battery", KdfParams::cheap_for_tests()).map(drop)).unwrap();
            } else {
                device.cell.with(|vault| vault.unlock("correct horse battery")).unwrap();
            }
            device.sync().await;
            device
        }
        async fn pass(&self) -> crate::sync::SyncResult {
            crate::sync::run(Some(self.cloud.clone()), &self.cell).await.unwrap()
        }
        async fn sync(&self) -> Vec<News> {
            self.pass().await;
            let news = sync(&self.cloud, &self.cell).await.unwrap();
            files::sync(&self.cloud, &self.cell).await.unwrap();
            news
        }
        fn save(&self, entry: Value) -> String {
            self.cell.with(|vault| vault.save(&serde_json::from_value(entry).unwrap())).unwrap()
        }
        fn titles(&self) -> Vec<String> {
            let mut all: Vec<String> = self.cell.with(|vault| vault.summaries()).unwrap().into_iter().map(|s| s.title).collect();
            all.sort();
            all
        }
        fn password(&self, id: &str) -> String {
            self.cell.with(|vault| vault.password(id)).map_or_else(|e| e, |p| p.to_string())
        }
        fn space(&self) -> crate::spaces::SpaceInfo {
            let mut all = self.cell.with(Vault::spaces).unwrap();
            assert_eq!(all.len(), 1);
            all.remove(0)
        }
    }

    impl Drop for Device {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// Invites `guest`, compares the words as two people would, and lets them in.
    async fn let_one_in(owner: &Device, guest: &Device, space: &str, role: Role) {
        let made = invite_to_space(&owner.cloud, &owner.cell, space, role, owner.name).await.unwrap();
        assert!(invitations(&owner.cloud, &owner.cell).await.unwrap()[0].answered.is_none());
        let seen = look(&guest.cloud, &made.code).await.unwrap();
        assert_eq!((seen.from.as_str(), seen.purpose.name.as_str(), seen.purpose.role.as_str()), (owner.name, "Family", role.text()));
        assert!(look(&owner.cloud, &made.code).await.is_err(), "one's own");
        let joining = accept(&guest.cloud, &guest.cell, &made.code, guest.name).await.unwrap();
        assert_eq!(guest.sync().await, [], "not in before the owner says so");
        let answered = invitations(&owner.cloud, &owner.cell).await.unwrap()[0].answered.clone().unwrap();
        assert_eq!((&answered.name, &answered.words), (&guest.name.to_string(), &joining.words));
        assert!(let_in(&owner.cloud, &owner.cell, &made.id, "some other six words said here").await.is_err());
        let_in(&owner.cloud, &owner.cell, &made.id, &answered.words).await.unwrap();
        assert!(invitations(&owner.cloud, &owner.cell).await.unwrap().is_empty());
        assert_eq!(guest.sync().await, [News::Joined { name: "Family".into() }]);
        assert!(guest.cell.with(Vault::joinings).unwrap().is_empty());
        assert!(look(&guest.cloud, &made.code).await.is_err(), "used up");
    }

    /// Needs an account to talk to: `MYLE_TEST_ACCOUNT=http://…` (Postgres with the SQL of `docs/supabase`, where the bearer token is the user's id).
    #[tokio::test]
    #[ignore = "needs an account to talk to"]
    async fn people_share_a_vault_through_the_account() {
        let base = std::env::var("MYLE_TEST_ACCOUNT").unwrap();
        let ids: Vec<String> = (0..4).map(|_| uuid::Uuid::new_v4().to_string()).collect();
        let (ana, ben, eva) = (Device::new(&base, &ids[0], "Ana").await, Device::new(&base, &ids[1], "Ben").await, Device::new(&base, &ids[2], "Eva").await);
        let space = make(&ana.cloud, &ana.cell, "Family", "Ana").await.unwrap();
        let_one_in(&ana, &ben, &space, Role::Edit).await;
        let_one_in(&ana, &eva, &space, Role::View).await;
        let own = ana.save(json!({ "title": "Router", "password": "s3cret" }));
        ana.save(json!({ "title": "Mine" }));
        ana.cell.with(|vault| vault.file_add(&own, "photo.png", b"a picture")).unwrap();
        ana.sync().await;
        // Ana's other device has the shared vault too, from her own vault alone.
        let laptop = Device::new(&base, &ids[0], "Ana").await;
        assert_eq!((laptop.titles(), laptop.space().role), (vec!["Mine".into(), "Router".into()], Role::Owner));
        // Moved to the shared vault from there, where the file has never been.
        assert_eq!(files::move_entries(Some(&laptop.cloud), &laptop.cell, std::slice::from_ref(&own), Some(&space), false).await.unwrap(), 1);
        laptop.sync().await;
        for one in [&ana, &ben, &eva] {
            one.sync().await;
        }
        assert_eq!((ana.titles(), ben.titles(), eva.titles()), (vec!["Mine".into(), "Router".into()], vec!["Router".to_string()], vec!["Router".to_string()]));
        let shared = eva.cell.with(|vault| vault.summaries()).unwrap().remove(0);
        let (name, bytes) = files::read(Some(&eva.cloud), &eva.cell, &shared.id, &shared.files[0].id).await.unwrap();
        assert_eq!((name.as_str(), bytes.as_slice()), ("photo.png", b"a picture".as_slice()));
        // Both change the same entry between two syncs: nothing is lost.
        ben.save(json!({ "id": shared.id, "title": "Router", "password": "by ben" }));
        ana.save(json!({ "id": shared.id, "title": "Router", "username": "admin" }));
        for one in [&ana, &ben, &ana, &laptop, &eva] {
            one.sync().await;
        }
        for one in [&ana, &laptop, &ben, &eva] {
            assert_eq!((one.password(&shared.id).as_str(), one.cell.with(|vault| vault.username(&shared.id)).unwrap().as_str()), ("by ben", "admin"));
        }
        // Eva may change things for a while; what she sent last is kept when that ends, and when she goes.
        set_role(&ana.cloud, &ana.cell, &space, &ids[2], Role::Edit).await.unwrap();
        eva.sync().await;
        let hers = eva.save(json!({ "title": "From Eva", "password": "e", "vault": space }));
        eva.sync().await;
        set_role(&ana.cloud, &ana.cell, &space, &ids[2], Role::View).await.unwrap();
        assert_eq!(ana.password(&hers), "e");
        eva.sync().await;
        assert_eq!((eva.space().role, eva.space().trouble), (Role::View, None));
        rename(&laptop.cloud, &laptop.cell, &space, "Home").await.unwrap_err();
        laptop.sync().await;
        rename(&laptop.cloud, &laptop.cell, &space, "Home").await.unwrap();
        ben.save(json!({ "title": "Offline", "vault": space }));
        ana.sync().await;
        take_out(&ana.cloud, &ana.cell, &space, &ids[2]).await.unwrap();
        assert_eq!(eva.sync().await, [News::Out { name: "Family".into() }], "she had not heard of the new name");
        assert!(eva.titles().is_empty() && eva.cell.with(Vault::spaces).unwrap().is_empty());
        assert_eq!(eva.sync().await, []);
        for one in [&ben, &ana, &laptop, &ben] {
            one.sync().await;
        }
        for one in [&ana, &laptop, &ben] {
            let seen = one.space();
            assert_eq!((seen.name.as_str(), seen.members.len(), seen.waiting, seen.trouble), ("Home", 2, 0, None), "{}", one.name);
            assert!(one.titles().ends_with(&["Offline".into(), "Router".into()]) && one.titles().contains(&"From Eva".to_string()));
            assert_eq!(one.password(&shared.id), "by ben");
        }
        // The one who made it ends it: the others keep a copy to look at, and take what they need.
        leave(Some(&ana.cloud), &ana.cell, &space).await.unwrap();
        ana.sync().await;
        ben.sync().await;
        assert!(ben.space().gone && ben.password(&shared.id) == "by ben");
        // The file was never opened on this device, and is gone with the vault: the rest is not held up by it.
        assert_eq!(files::move_entries(Some(&ben.cloud), &ben.cell, &[shared.id.clone(), hers], None, true).await.unwrap(), 2);
        leave(None, &ben.cell, &space).await.unwrap();
        ben.sync().await;
        assert_eq!(ben.titles(), ["From Eva", "Router"]);
        // The other device of the one who ended it follows by itself.
        laptop.sync().await;
        assert_eq!(laptop.titles(), ["Mine"]);
    }
}
