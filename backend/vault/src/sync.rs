//! Keeps the vault the same on every device signed in to the account.
//!
//! The account (Supabase) holds the vault's header in `password_vault` and
//! one row per entry in `password_items`, only ever as ciphertext
//! (`docs/supabase/password-manager.sql`, row security per user).
//!
//! Every change is sent with compare-and-swap: a row is replaced only if the
//! account still has the revision this PC last saw. When another PC got
//! there first, the next pass merges the two (`Vault::merge`).
//!
//! The header carries a seal made with the vault key (`header_seal`), so a
//! device takes in a changed header (a new master password) only if someone
//! with the vault key made it (`Vault::take_header`).

use reqwest::{Method, StatusCode};
use serde::Serialize;
use serde_json::json;

use crate::VaultCell;
use crate::account::Cloud;
use crate::http::err;
use crate::vault::{HeaderStep, Record, RemoteHeader, RemoteItem, Vault};

const PAGE: usize = 1000;
/// Bound progress lost to a crash, without rewriting the vault for every row.
const ACK_BATCH: usize = 20;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum SyncResult {
    /// Nobody is signed in: the vault stays on this PC.
    SignedOut,
    /// The account has no vault and neither has this PC.
    Nothing,
    /// Everything is the same here and in the account.
    Synced {
        sent: usize,
        pending: usize,
        /// Entries from the account that did not open with the vault key
        /// (damaged, or not made with it) and were left out.
        rejected: usize,
    },
    /// This PC took the account's vault: open it with its master password.
    Adopted,
    /// The account holds another vault than this PC.
    OtherVault,
}

/// The account's answer when the tables have not been created yet.
fn explain(status: StatusCode, body: &str) -> String {
    if status == StatusCode::NOT_FOUND || body.contains("PGRST205") || body.contains("does not exist") {
        "Password sync is not set up in the account's database yet.".into()
    } else if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        "The account refused the request. Sign in again.".into()
    } else {
        format!("The account could not sync the passwords ({status}).")
    }
}

async fn send(request: reqwest::RequestBuilder) -> Result<(StatusCode, String), String> {
    let response = request.send().await.map_err(err)?;
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    Ok((status, body))
}

/// The account's database was set up before header seals: `password_vault`
/// has no `header_seal` column yet (Postgres 42703 on reading it, PostgREST
/// PGRST204 on writing it). The header then goes without its seal, as from
/// an older build, until the column is added.
fn no_seal_column(status: StatusCode, body: &str) -> bool {
    status == StatusCode::BAD_REQUEST && body.contains("header_seal")
}

async fn get_header(cloud: &Cloud) -> Result<Option<RemoteHeader>, String> {
    let read = |columns: &str| -> Result<reqwest::RequestBuilder, String> {
        let url = cloud.url(
            "password_vault",
            &[("select", columns.into()), ("user_id", format!("eq.{}", cloud.user_id))],
        )?;
        Ok(cloud.request(Method::GET, url))
    };
    const COLUMNS: &str = "vault_id,kdf,wrapped_key,recovery_wrapped_key";
    let (mut status, mut body) = send(read(&format!("{COLUMNS},header_seal"))?).await?;
    if no_seal_column(status, &body) {
        (status, body) = send(read(COLUMNS)?).await?;
    }
    if !status.is_success() {
        return Err(explain(status, &body));
    }
    let rows: Vec<RemoteHeader> = serde_json::from_str(&body).map_err(err)?;
    Ok(rows.into_iter().next())
}

async fn put_header(cloud: &Cloud, header: &RemoteHeader, exists: bool) -> Result<(), String> {
    let write = |with_seal: bool| -> Result<reqwest::RequestBuilder, String> {
        let mut body = json!({
            "user_id": cloud.user_id,
            "vault_id": header.vault_id,
            "kdf": header.kdf,
            "wrapped_key": header.wrapped_key,
            "recovery_wrapped_key": header.recovery_wrapped_key,
        });
        if with_seal {
            // Null too: a seal left from an earlier header would not fit.
            body["header_seal"] = json!(header.header_seal);
        }
        let request = if exists {
            // Only this vault's row: never another vault's by mistake.
            let url = cloud.url(
                "password_vault",
                &[
                    ("user_id", format!("eq.{}", cloud.user_id)),
                    ("vault_id", format!("eq.{}", header.vault_id)),
                ],
            )?;
            cloud.request(Method::PATCH, url)
        } else {
            cloud.request(Method::POST, cloud.url("password_vault", &[])?)
        };
        Ok(request.header("Prefer", "return=minimal").json(&body))
    };
    let (mut status, mut text) = send(write(true)?).await?;
    if no_seal_column(status, &text) {
        (status, text) = send(write(false)?).await?;
    }
    if status.is_success() {
        Ok(())
    } else {
        Err(explain(status, &text))
    }
}

/// Sends this device's seal for the header the account holds already, and
/// only while the account still holds exactly that header: a master
/// password changed meanwhile on another device is never overwritten.
async fn put_seal(cloud: &Cloud, header: &RemoteHeader) -> Result<(), String> {
    let url = cloud.url(
        "password_vault",
        &[
            ("user_id", format!("eq.{}", cloud.user_id)),
            ("vault_id", format!("eq.{}", header.vault_id)),
            ("wrapped_key", format!("eq.{}", header.wrapped_key)),
            ("recovery_wrapped_key", format!("eq.{}", header.recovery_wrapped_key)),
        ],
    )?;
    let body = json!({ "header_seal": header.header_seal });
    let (status, text) = send(cloud.request(Method::PATCH, url).header("Prefer", "return=minimal").json(&body)).await?;
    if status.is_success() || no_seal_column(status, &text) {
        Ok(())
    } else {
        Err(explain(status, &text))
    }
}

/// Where the account keeps a vault's entries.
pub(crate) struct Place {
    table: &'static str,
    /// The column that says whose, and its value.
    of: (&'static str, String),
}

impl Place {
    pub fn own(cloud: &Cloud) -> Self {
        Self { table: "password_items", of: ("user_id", cloud.user_id.clone()) }
    }

    pub fn shared(space: &str) -> Self {
        Self { table: "password_space_items", of: ("space_id", space.to_string()) }
    }
}

pub(crate) async fn get_items(cloud: &Cloud, place: &Place) -> Result<Vec<RemoteItem>, String> {
    let mut items = Vec::new();
    loop {
        let url = cloud.url(
            place.table,
            &[
                ("select", "id,revision,deleted,ciphertext,updated_at".into()),
                (place.of.0, format!("eq.{}", place.of.1)),
                ("order", "id".into()),
                ("limit", PAGE.to_string()),
                ("offset", items.len().to_string()),
            ],
        )?;
        let (status, body) = send(cloud.request(Method::GET, url)).await?;
        if !status.is_success() {
            return Err(explain(status, &body));
        }
        let page: Vec<RemoteItem> = serde_json::from_str(&body).map_err(err)?;
        // A project may answer fewer rows than asked (its own row limit):
        // only an empty page means there is nothing more.
        let done = page.is_empty();
        items.extend(page);
        if done {
            return Ok(items);
        }
    }
}

/// Sends one entry. `false` when another PC changed it first: the next
/// pass merges.
pub(crate) async fn push_item(cloud: &Cloud, place: &Place, record: &Record) -> Result<bool, String> {
    let item = RemoteItem::from_record(record);
    let row = json!({
        place.of.0: place.of.1,
        "id": item.id,
        "revision": item.revision,
        "deleted": item.deleted,
        "ciphertext": item.ciphertext,
        "updated_at": item.updated_at,
    });
    let (status, body) = match record.base_revision {
        // Never sent: a new row, refused if one exists already.
        None => {
            let url = cloud.url(place.table, &[])?;
            send(cloud.request(Method::POST, url).header("Prefer", "return=minimal").json(&row)).await?
        }
        // Replace only the revision this PC last saw.
        Some(base) => {
            let url = cloud.url(
                place.table,
                &[
                    (place.of.0, format!("eq.{}", place.of.1)),
                    ("id", format!("eq.{}", item.id)),
                    ("revision", format!("eq.{base}")),
                ],
            )?;
            send(cloud.request(Method::PATCH, url).header("Prefer", "return=representation").json(&row)).await?
        }
    };
    match status {
        StatusCode::CONFLICT => Ok(false),
        // The database refused this one row (Postgres check violation: an
        // entry over the size limit, saved before the app checked it). It
        // stays unsent; the rows after it still go.
        StatusCode::BAD_REQUEST if body.contains("23514") => Ok(false),
        StatusCode::PAYLOAD_TOO_LARGE => Ok(false),
        s if s.is_success() => Ok(record.base_revision.is_none() || body.trim() != "[]"),
        s => Err(explain(s, &body)),
    }
}

/// One full pass. Safe to run at any time; while locked it still sends and
/// receives, and merges what needs the key once unlocked.
/// `cloud`: `None` when nobody is signed in.
pub async fn run(cloud: Option<Cloud>, state: &VaultCell) -> Result<SyncResult, String> {
    let Some(cloud) = cloud else {
        return Ok(SyncResult::SignedOut);
    };
    let remote = get_header(&cloud).await?;
    let local = state.with_quiet(|vault| Ok(vault.sync_header()))?;
    match (local, remote) {
        (None, None) => return Ok(SyncResult::Nothing),
        (None, Some(header)) => {
            let items = get_items(&cloud, &Place::own(&cloud)).await?;
            state.with_quiet(|vault| vault.adopt(header, items))?;
            return Ok(SyncResult::Adopted);
        }
        (Some((header, _)), None) => {
            put_header(&cloud, &header, false).await?;
            state.with_quiet(|vault| vault.header_synced(&header))?;
        }
        (Some((local, dirty)), Some(remote)) => {
            if local.vault_id != remote.vault_id {
                // An empty vault here gives way; one with entries asks first.
                if state.with_quiet(|vault| Ok(vault.live_count()))? > 0 {
                    return Ok(SyncResult::OtherVault);
                }
                let items = get_items(&cloud, &Place::own(&cloud)).await?;
                state.with_quiet(|vault| vault.adopt(remote, items))?;
                return Ok(SyncResult::Adopted);
            }
            let step = if dirty {
                state.with_quiet(|vault| vault.join_header(&remote))?;
                HeaderStep::Nothing
            } else {
                // Taken in only if sealed with the vault key (take_header).
                state.with_quiet(|vault| vault.take_header(remote))?
            };
            if let Some((ours, to_send)) = state.with_quiet(|vault| Ok(vault.sync_header()))? {
                if to_send {
                    put_header(&cloud, &ours, true).await?;
                    state.with_quiet(|vault| vault.header_synced(&ours))?;
                } else if step == HeaderStep::SendSeal {
                    // A header from before seals gets this device's seal.
                    put_seal(&cloud, &ours).await?;
                }
            }
        }
    }

    let place = Place::own(&cloud);
    let items = get_items(&cloud, &place).await?;
    let merged = state.with_quiet(|vault| vault.merge(items))?;
    let (sent, pending) = push_outgoing(state, &merged.outgoing, |record| push_item(&cloud, &place, record), Vault::mark_pushed_many).await?;
    Ok(SyncResult::Synced {
        sent,
        pending,
        rejected: merged.rejected,
    })
}

/// `done`: notes in the vault what the account now has.
pub(crate) async fn push_outgoing<'a, F, Fut>(state: &VaultCell, outgoing: &'a [Record], mut push: F, done: impl Fn(&mut Vault, &[&Record]) -> Result<(), String>) -> Result<(usize, usize), String>
where
    F: FnMut(&'a Record) -> Fut,
    Fut: std::future::Future<Output = Result<bool, String>>,
{
    let mut sent = 0;
    let mut pending = 0;
    let mut acknowledged: Vec<&Record> = Vec::with_capacity(ACK_BATCH);
    for record in outgoing {
        match push(record).await {
            Ok(true) => {
                acknowledged.push(record);
                sent += 1;
                if acknowledged.len() == ACK_BATCH {
                    state.with_quiet(|vault| done(vault, &acknowledged))?;
                    acknowledged.clear();
                }
            }
            Ok(false) => pending += 1,
            Err(error) => {
                // A later network failure cannot discard earlier successes.
                state.with_quiet(|vault| done(vault, &acknowledged))?;
                return Err(error);
            }
        }
    }
    state.with_quiet(|vault| done(vault, &acknowledged))?;
    Ok((sent, pending))
}

/// The user chose the account's vault over the one on this PC.
pub async fn use_account_vault(cloud: Option<Cloud>, state: &VaultCell) -> Result<(), String> {
    let cloud = cloud.ok_or("You are not signed in.")?;
    let header = get_header(&cloud).await?.ok_or("Your account has no password vault.")?;
    let items = get_items(&cloud, &Place::own(&cloud)).await?;
    state.with_quiet(|vault| vault.adopt(header, items))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::KdfParams;
    use crate::vault::{EntryInput, VaultFile};

    struct Fixture {
        path: std::path::PathBuf,
        state: VaultCell,
        outgoing: Vec<Record>,
    }

    impl Fixture {
        fn new(count: usize) -> Self {
            let path = std::env::temp_dir().join(format!("myle-sync-test-{}.json", uuid::Uuid::new_v4()));
            let cell_path = path.clone();
            let state = VaultCell::new(move || Ok(cell_path.clone()));
            state.with(|vault| {
                vault.create("fixture master", KdfParams::cheap_for_tests())?;
                for i in 0..count {
                    let entry: EntryInput = serde_json::from_value(json!({ "title": format!("Entry {i}"), "password": "fixture" })).unwrap();
                    vault.save(&entry)?;
                }
                Ok(())
            }).unwrap();
            let outgoing = state.with_quiet(|vault| Ok(vault.merge(Vec::new())?.outgoing)).unwrap();
            Self { path, state, outgoing }
        }

        fn on_disk(&self) -> Vec<Record> {
            serde_json::from_slice::<VaultFile>(&std::fs::read(&self.path).unwrap()).unwrap().records
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    #[tokio::test]
    async fn uploads_acknowledge_in_bounded_batches_and_flush_the_final_batch() {
        let fixture = Fixture::new(21);
        let mut call = 0;
        let result = push_outgoing(&fixture.state, &fixture.outgoing, |_| {
            if call == 1 {
                assert!(fixture.on_disk()[0].dirty, "one upload must not rewrite the whole vault");
            }
            if call == 20 {
                assert!(fixture.on_disk()[..20].iter().all(|r| !r.dirty), "a full batch is durable before more uploads");
            }
            call += 1;
            std::future::ready(Ok(true))
        }, Vault::mark_pushed_many).await.unwrap();
        assert_eq!(result, (21, 0));
        assert!(fixture.on_disk().iter().all(|r| !r.dirty));
    }

    #[tokio::test]
    async fn an_upload_error_keeps_successful_acknowledgements_durable_and_conflicts_pending() {
        let fixture = Fixture::new(3);
        let mut call = 0;
        let result = push_outgoing(&fixture.state, &fixture.outgoing, |_| {
            call += 1;
            std::future::ready(match call {
                1 => Ok(true),
                2 => Ok(false),
                _ => Err("fixture network failure".to_string()),
            })
        }, Vault::mark_pushed_many).await;
        assert_eq!(result.unwrap_err(), "fixture network failure");
        let disk = fixture.on_disk();
        assert!(!disk[0].dirty);
        assert_eq!(disk[0].base_revision, Some(1));
        assert!(disk[1].dirty, "a conflict was not acknowledged");
        assert!(disk[2].dirty, "a failed upload was not acknowledged");
    }

    #[tokio::test]
    async fn a_batch_acknowledges_the_uploaded_revision_without_clearing_a_concurrent_edit() {
        let fixture = Fixture::new(2);
        let edited = fixture.outgoing[0].id.clone();
        let mut call = 0;
        push_outgoing(&fixture.state, &fixture.outgoing, |_| {
            if call == 0 {
                fixture.state.with(|vault| {
                    let entry: EntryInput = serde_json::from_value(json!({ "id": edited, "title": "Edited during upload", "password": "new fixture" })).unwrap();
                    vault.save(&entry)?;
                    Ok(())
                }).unwrap();
            }
            call += 1;
            std::future::ready(Ok(true))
        }, Vault::mark_pushed_many).await.unwrap();
        let disk = fixture.on_disk();
        assert_eq!(disk[0].revision, 2);
        assert_eq!(disk[0].base_revision, Some(1));
        assert!(disk[0].dirty);
        assert!(!disk[1].dirty);
        assert_eq!(fixture.state.with(|vault| Ok(vault.password(&edited)?.to_string())).unwrap(), "new fixture");
    }
}
