//! Whether a saved password is in a known leak, by Have I Been Pwned's range
//! search. Only the first five characters of its SHA-1 leave the device: the
//! answer is every leaked password that starts so (hundreds of them, with
//! some made up so its size says nothing), and they are compared here.

use std::collections::{BTreeMap, HashMap};

use futures_util::StreamExt;
use sha1::{Digest, Sha1};
use zeroize::Zeroizing;

const RANGES: &str = "https://api.pwnedpasswords.com/range/";
/// Asked at the same time.
const AT_ONCE: usize = 6;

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
