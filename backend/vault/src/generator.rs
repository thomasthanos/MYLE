//! Strong passwords and passphrases from the operating system's random
//! source.
//!
//! Passphrases use the EFF's large wordlist (7,776 words, CC BY 3.0 US,
//! https://www.eff.org/dice): its four hyphenated words are written without
//! the hyphen, and "yoyo" appears once, so 7,775 words of about 12.9 bits
//! each.

use chacha20poly1305::aead::{OsRng, rand_core::RngCore};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &str = "0123456789";
const SYMBOLS: &str = "!@#$%^&*()-_=+[]{};:,.?/~";
/// Easy to mistake for one another when read or typed by hand.
const AMBIGUOUS: &str = "Il1O0o|`'\";:,.";
const WORDLIST: &str = include_str!("eff_large_wordlist.txt");

/// What kind of secret to make.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// Random characters.
    #[default]
    Password,
    /// Random words, easier to read out and type.
    Passphrase,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    #[serde(default)]
    pub kind: Kind,
    pub length: usize,
    pub lower: bool,
    pub upper: bool,
    pub digits: bool,
    pub symbols: bool,
    #[serde(default)]
    pub avoid_ambiguous: bool,
    /// Passphrases: how many words (3 to 12).
    #[serde(default = "default_words")]
    pub words: usize,
    /// Passphrases: what goes between the words (up to 3 characters).
    #[serde(default = "default_separator")]
    pub separator: String,
    /// Passphrases: every word starts with a capital.
    #[serde(default)]
    pub capitalize: bool,
    /// Passphrases: one word gets a digit after it.
    #[serde(default)]
    pub number: bool,
}

fn default_words() -> usize {
    5
}

fn default_separator() -> String {
    "-".into()
}

impl Default for Options {
    fn default() -> Self {
        Self {
            kind: Kind::Password,
            length: 20,
            lower: true,
            upper: true,
            digits: true,
            symbols: true,
            avoid_ambiguous: false,
            words: default_words(),
            separator: default_separator(),
            capitalize: false,
            number: false,
        }
    }
}

fn words() -> impl Iterator<Item = &'static str> {
    WORDLIST.lines().map(str::trim).filter(|word| !word.is_empty())
}

/// A uniformly random number below `bound`, without modulo bias.
fn below(bound: usize) -> usize {
    let bound = bound as u64;
    let zone = u64::MAX - (u64::MAX % bound);
    loop {
        let value = OsRng.next_u64();
        if value < zone {
            return (value % bound) as usize;
        }
    }
}

pub fn generate(options: &Options) -> Result<Zeroizing<String>, String> {
    match options.kind {
        Kind::Password => password(options),
        Kind::Passphrase => passphrase(options),
    }
}

/// A user name nobody would tie to the user: two words and a number, in
/// letters every website takes ("olivecanyon47").
/// The `n`th word of the list, round and round.
pub(crate) fn word(n: u64) -> &'static str {
    let count = words().count() as u64;
    words().nth((n % count) as usize).unwrap_or_default()
}

pub fn username() -> String {
    let list: Vec<&str> = words().filter(|word| word.len() <= 8 && word.bytes().all(|b| b.is_ascii_lowercase())).collect();
    format!("{}{}{}", list[below(list.len())], list[below(list.len())], 10 + below(90))
}

/// Words from the list, joined by the separator.
fn passphrase(options: &Options) -> Result<Zeroizing<String>, String> {
    let list: Vec<&str> = words().collect();
    let count = options.words.clamp(3, 12);
    // Up to 3 characters, and none that would be hard to type or see
    // (spaces, which some sites trim, included).
    let separator: String = options
        .separator
        .chars()
        .filter(|c| !c.is_control() && !c.is_whitespace() && !c.is_alphanumeric())
        .take(3)
        .collect();
    let with_number = options.number.then(|| below(count));
    let mut phrase = Zeroizing::new(String::new());
    for i in 0..count {
        if i > 0 {
            phrase.push_str(&separator);
        }
        let word = list[below(list.len())];
        if options.capitalize {
            let mut chars = word.chars();
            if let Some(first) = chars.next() {
                phrase.extend(first.to_uppercase());
                phrase.push_str(chars.as_str());
            }
        } else {
            phrase.push_str(word);
        }
        if with_number == Some(i) {
            phrase.push(char::from(b'0' + below(10) as u8));
        }
    }
    Ok(phrase)
}

fn password(options: &Options) -> Result<Zeroizing<String>, String> {
    let length = options.length.clamp(8, 128);
    let keep = |set: &str| -> Vec<char> {
        set.chars()
            .filter(|c| !options.avoid_ambiguous || !AMBIGUOUS.contains(*c))
            .collect()
    };
    let sets: Vec<Vec<char>> = [
        (options.lower, LOWER),
        (options.upper, UPPER),
        (options.digits, DIGITS),
        (options.symbols, SYMBOLS),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, set)| keep(set))
    .filter(|set| !set.is_empty())
    .collect();
    if sets.is_empty() {
        return Err("Choose at least one kind of character.".into());
    }
    let all: Vec<char> = sets.iter().flatten().copied().collect();

    // One from every chosen kind, the rest from all of them, then shuffled.
    let mut chars: Zeroizing<Vec<char>> = Zeroizing::new(Vec::with_capacity(length));
    for set in &sets {
        chars.push(set[below(set.len())]);
    }
    while chars.len() < length {
        chars.push(all[below(all.len())]);
    }
    for i in (1..chars.len()).rev() {
        chars.swap(i, below(i + 1));
    }
    Ok(Zeroizing::new(chars.iter().collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strength::{Strength, strength};

    fn options(length: usize) -> Options {
        Options {
            length,
            ..Options::default()
        }
    }

    #[test]
    fn a_user_name_is_two_words_and_a_number_every_website_takes() {
        let made: std::collections::HashSet<String> = (0..50).map(|_| username()).collect();
        assert!(made.len() > 45, "each its own");
        for name in made {
            assert!((8..=18).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()), "{name}");
            assert!(name[name.len() - 2..].parse::<u8>().is_ok_and(|n| n >= 10), "{name}");
        }
    }

    fn phrase(words: usize) -> Options {
        Options {
            kind: Kind::Passphrase,
            words,
            ..Options::default()
        }
    }

    #[test]
    fn the_wordlist_has_7775_distinct_plain_words() {
        let list: Vec<&str> = words().collect();
        assert_eq!(list.len(), 7775);
        assert!(list.iter().all(|w| !w.is_empty() && w.chars().all(|c| c.is_ascii_lowercase())));
        let distinct: std::collections::HashSet<&&str> = list.iter().collect();
        assert_eq!(distinct.len(), list.len());
    }

    #[test]
    fn passphrases_have_the_asked_words_separator_and_options() {
        let list: std::collections::HashSet<&str> = words().collect();
        for _ in 0..100 {
            let plain = generate(&phrase(5)).unwrap();
            let parts: Vec<&str> = plain.split('-').collect();
            assert_eq!(parts.len(), 5, "{}", plain.as_str());
            assert!(parts.iter().all(|w| list.contains(w)));
        }
        assert_eq!(generate(&phrase(1)).unwrap().split('-').count(), 3, "at least 3 words");
        assert_eq!(generate(&phrase(40)).unwrap().split('-').count(), 12, "at most 12 words");

        let fancy = Options {
            separator: " . ".into(),
            capitalize: true,
            number: true,
            ..phrase(4)
        };
        for _ in 0..100 {
            let value = generate(&fancy).unwrap();
            // Spaces and letters are dropped from the separator: only "." stays.
            let parts: Vec<&str> = value.split('.').collect();
            assert_eq!(parts.len(), 4, "{}", value.as_str());
            assert!(parts.iter().all(|w| w.chars().next().unwrap().is_ascii_uppercase()));
            assert_eq!(parts.iter().filter(|w| w.ends_with(|c: char| c.is_ascii_digit())).count(), 1);
            assert_ne!(strength(&value), Strength::Weak);
        }
        let joined = Options {
            separator: String::new(),
            ..phrase(3)
        };
        assert!(generate(&joined).unwrap().chars().all(|c| c.is_ascii_lowercase()));
    }

    #[test]
    fn options_from_older_pages_still_make_passwords() {
        let old: Options = serde_json::from_str(
            r#"{"length":16,"lower":true,"upper":true,"digits":true,"symbols":false,"avoidAmbiguous":true}"#,
        )
        .unwrap();
        assert_eq!(old.kind, Kind::Password);
        assert_eq!(generate(&old).unwrap().chars().count(), 16);
        let new: Options = serde_json::from_str(
            r#"{"kind":"passphrase","length":16,"lower":true,"upper":true,"digits":true,"symbols":false,"words":6,"separator":"_","capitalize":false,"number":false}"#,
        )
        .unwrap();
        assert_eq!(generate(&new).unwrap().split('_').count(), 6);
    }

    #[test]
    fn generated_passwords_have_every_chosen_kind_and_the_asked_length() {
        for _ in 0..200 {
            let password = generate(&options(12)).unwrap();
            assert_eq!(password.chars().count(), 12);
            assert!(password.chars().any(|c| c.is_ascii_lowercase()));
            assert!(password.chars().any(|c| c.is_ascii_uppercase()));
            assert!(password.chars().any(|c| c.is_ascii_digit()));
            assert!(password.chars().any(|c| SYMBOLS.contains(c)));
        }
        let mut plain = options(200);
        plain.symbols = false;
        plain.avoid_ambiguous = true;
        let password = generate(&plain).unwrap();
        assert_eq!(password.chars().count(), 128, "clamped");
        assert!(
            !password
                .chars()
                .any(|c| AMBIGUOUS.contains(c) || SYMBOLS.contains(c))
        );
        let none = Options {
            lower: false,
            upper: false,
            digits: false,
            symbols: false,
            ..options(16)
        };
        assert!(generate(&none).is_err());
    }
}
