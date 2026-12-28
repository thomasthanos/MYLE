//! Whether a saved password is in a known leak, by Have I Been Pwned's range
//! search. Only the first five characters of its SHA-1 leave the device: the
//! answer is every leaked password that starts so (hundreds of them, with
//! some made up so its size says nothing), and they are compared here.

use std::collections::{BTreeMap, HashMap};

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use zeroize::Zeroizing;

use crate::cell::VaultCell;
use crate::vault::{Beside, Status, Vault, now};

const RANGES: &str = "https://api.pwnedpasswords.com/range/";
/// Asked at the same time.
const AT_ONCE: usize = 6;

/// How often MYLE looks by itself, when the user turned that on.
const EVERY: u64 = 7 * 24 * 60 * 60;

/// One leaked password: how often it was seen, and since when its login had
/// it. One changed since is another password.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Leak {
    pub count: u64,
    pub since: u64,
}

/// What the last check found, by entry. Kept beside the vault, sealed.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Record {
    pub checked_at: u64,
    pub found: BTreeMap<String, Leak>,
}

impl Vault {
    pub fn leak_record(&self) -> Result<Option<Record>, String> {
        Ok(self.read_beside(Beside::Leaks)?.and_then(|plain| serde_json::from_slice(&plain).ok()))
    }

    /// Whether it is time to look again by itself.
    pub fn leaks_due(&self) -> bool {
        self.prefs().weekly_leak_check
            && self.status() == Status::Unlocked
            && self.leak_record().is_ok_and(|last| now().saturating_sub(last.map_or(0, |last| last.checked_at)) >= EVERY)
    }

    /// Keeps what was found; how many of them the check before did not know.
    fn keep_leaks(&mut self, record: &Record) -> Result<usize, String> {
        let before = self.leak_record()?.unwrap_or_default();
        self.write_beside(Beside::Leaks, &serde_json::to_vec(record).map_err(|e| e.to_string())?)?;
        Ok(record.found.iter().filter(|(id, leak)| before.found.get(*id).is_none_or(|had| had.since != leak.since)).count())
    }
}

/// Looks every password up, and keeps what was found: that, and how many
/// leaks are new since the last time. It never counts as using the vault.
pub async fn look(client: &reqwest::Client, cell: &VaultCell, progress: impl Fn(usize, usize)) -> Result<(Record, usize), String> {
    let (passwords, since) = cell.with_quiet(|vault| Ok((vault.passwords()?, vault.password_times()?)))?;
    let seen = check(client, passwords, progress).await?;
    let found = seen.into_iter().map(|(id, count)| (id.clone(), Leak { count, since: since.get(&id).copied().unwrap_or(0) })).collect();
    let record = Record { checked_at: now(), found };
    let new = cell.with_quiet(|vault| vault.keep_leaks(&record))?;
    Ok((record, new))
}

/// The end of a password's hash, and the entries that use it, under the five characters that are asked for.
type Wanted = BTreeMap<String, Vec<(String, String)>>;

fn wanted(passwords: &[(String, Zeroizing<String>)]) -> Wanted {
    let mut all = Wanted::new();
    for (id, password) in passwords.iter().filter(|(_, password)| !password.is_empty()) {
        let hash: String = Sha1::digest(password.as_bytes()).iter().map(|byte| format!("{byte:02X}")).collect();
        let (start, end) = hash.split_at(5);
        all.entry(start.to_string()).or_default().push((end.to_string(), id.clone()));
    }
    all
}

/// How often each of these was seen, from an answer's lines (`<end of hash>:<count>`). The made-up ones count 0.
fn found(answer: &str, wanted: &[(String, String)]) -> Vec<(String, u64)> {
    let seen: HashMap<&str, u64> = answer
        .lines()
        .filter_map(|line| line.trim().split_once(':'))
        .filter_map(|(end, count)| Some((end, count.trim().parse().ok()?)))
        .collect();
    let count = |end: &str| seen.get(end).copied().filter(|count| *count > 0);
    wanted.iter().filter_map(|(end, id)| Some((id.clone(), count(end)?))).collect()
}

/// The entries whose password was leaked, and how often it was seen.
/// `passwords`: by entry id. `progress`: questions answered, of how many.
pub async fn check(
    client: &reqwest::Client,
    passwords: Vec<(String, Zeroizing<String>)>,
    progress: impl Fn(usize, usize),
) -> Result<HashMap<String, u64>, String> {
    let wanted = wanted(&passwords);
    drop(passwords);
    let total = wanted.len();
    let mut answers = futures_util::stream::iter(wanted)
        .map(|(start, entries)| async move {
            // Once more after a slip of the network, before the whole check fails.
            let answer = match ask(client, &start).await {
                Ok(answer) => Ok(answer),
                Err(_) => ask(client, &start).await,
            };
            answer.map(|answer| found(&answer, &entries))
        })
        .buffer_unordered(AT_ONCE);
    let mut leaked = HashMap::new();
    let mut done = 0;
    progress(0, total);
    while let Some(answer) = answers.next().await {
        leaked.extend(answer.map_err(|error| format!("Have I Been Pwned could not be asked: {error}"))?);
        done += 1;
        progress(done, total);
    }
    Ok(leaked)
}

async fn ask(client: &reqwest::Client, start: &str) -> Result<String, String> {
    let answer = client.get(format!("{RANGES}{start}")).header("Add-Padding", "true").send().await;
    let answer = answer.and_then(reqwest::Response::error_for_status).map_err(|e| e.without_url().to_string())?;
    answer.text().await.map_err(|e| e.without_url().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_found_is_kept_and_only_new_leaks_count_as_new() {
        let dir = std::env::temp_dir().join(format!("myle-leaks-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut vault = Vault::open(dir.join("passwords.vault")).unwrap();
        vault.create("correct horse battery", crate::crypto::KdfParams::cheap_for_tests()).unwrap();
        assert!(!vault.leaks_due(), "never by itself unless the user said so");
        vault.set_prefs(crate::vault::Prefs { weekly_leak_check: true, ..vault.prefs() }).unwrap();
        assert!(vault.leaks_due());
        let record = |at: u64, leaks: &[(&str, u64)]| Record {
            checked_at: at,
            found: leaks.iter().map(|(id, since)| (id.to_string(), Leak { count: 3, since: *since })).collect(),
        };
        assert_eq!(vault.keep_leaks(&record(now(), &[("a", 1), ("b", 1)])).unwrap(), 2);
        assert!(!vault.leaks_due());
        assert_eq!(vault.keep_leaks(&record(now() - EVERY, &[("a", 1), ("b", 9), ("c", 1)])).unwrap(), 2, "b has another password now, c is new");
        assert!(vault.leaks_due(), "a week later");
        assert_eq!(vault.leak_record().unwrap().unwrap().found.len(), 3);
        vault.lock();
        assert!(!vault.leaks_due() && vault.leak_record().is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_five_characters_of_a_hash_are_asked_for_and_the_rest_is_compared_here() {
        let entry = |id: &str, password: &str| (id.to_string(), Zeroizing::new(password.to_string()));
        // SHA-1 of "password": 5BAA6 1E4C9B93F3F0682250B6CF8331B7EE68FD8.
        let asked = wanted(&[entry("a", "password"), entry("b", "password"), entry("c", ""), entry("d", "kX9$vQ2#mL7p")]);
        assert_eq!(asked.len(), 2, "the same password is asked for once, and none for an empty one");
        let entries = &asked["5BAA6"];
        assert_eq!(entries.len(), 2);
        let answer = "003D68EB55068C33ACE09247EE4C639306B:3\r\n1E4C9B93F3F0682250B6CF8331B7EE68FD8:10434004\r\n0000000000000000000000000000000000A:0\r\n";
        assert_eq!(found(answer, entries), [("a".to_string(), 10_434_004), ("b".to_string(), 10_434_004)]);
        assert!(found("1E4C9B93F3F0682250B6CF8331B7EE68FD8:0", entries).is_empty(), "a made-up line");
    }

    /// Run by hand: it asks the real service about one well-known password.
    #[tokio::test]
    #[ignore = "uses the network"]
    async fn a_well_known_password_is_found() {
        let client = crate::http::client("MYLE").unwrap();
        let passwords = vec![("a".to_string(), Zeroizing::new("password".to_string()))];
        let leaked = check(&client, passwords, |_, _| {}).await.unwrap();
        assert!(leaked["a"] > 1_000_000);
    }
}
