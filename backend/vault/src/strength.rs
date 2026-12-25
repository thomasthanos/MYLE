//! How hard a password is to guess, by zxcvbn: it knows leaked passwords,
//! names, words, dates, keyboard runs and repeats, however long they make it.

use serde::Serialize;
use zxcvbn::zxcvbn;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Strength {
    None,
    Weak,
    Fair,
    Strong,
}

/// Fewer guesses than this (as a power of ten) are made in an afternoon.
const FAIR: f64 = 8.0;
/// Out of reach even for someone who guesses a stolen, badly kept list at full speed.
const STRONG: f64 = 12.0;

/// What people here build passwords on, beyond zxcvbn's own (English) lists.
const LOCAL: &[&str] = &[
    "myle", "kodikos", "kwdikos", "kalimera", "kalispera", "kalinixta", "efxaristo", "agapi", "sagapo", "sagapw", "zoi",
    "ilios", "thalassa", "ellada", "ellas", "hellas", "athina", "thessaloniki", "patra", "kriti", "kypros", "panathinaikos",
    "olympiakos", "olympiacos", "thrylos", "aris", "paok", "aek", "giorgos", "georgios", "giannis", "ioannis", "kostas",
    "konstantinos", "dimitris", "dimitra", "nikos", "nikolaos", "vasilis", "vasiliki", "panagiotis", "panos", "christos",
    "thanos", "thomas", "stavros", "spyros", "petros", "pavlos", "mitsos", "makis", "eleni", "katerina", "aikaterini",
    "sofia", "georgia", "anastasia", "despoina", "evangelia", "ioanna", "angeliki", "xristina", "christina",
];

pub fn strength(password: &str) -> Strength {
    strength_near(password, &[])
}

/// The same, for a password of a login: one built on its site's or its user's name is an early guess.
pub fn strength_near(password: &str, near: &[&str]) -> Strength {
    if password.is_empty() {
        return Strength::None;
    }
    let known: Vec<&str> = near.iter().filter(|word| word.chars().count() > 2).chain(LOCAL).copied().collect();
    match zxcvbn(password, &known).guesses_log10() {
        guesses if guesses < FAIR => Strength::Weak,
        guesses if guesses < STRONG => Strength::Fair,
        _ => Strength::Strong,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generator::{Kind, Options, generate};

    #[test]
    fn length_alone_makes_no_password_strong() {
        for weak in [
            "password", "password123", "Password123!", "P@ssw0rd!", "Summer2024!", "qwerty123", "iloveyou2", "1234asdf", "Welcome1",
            "aaaaaaaaaab", "aaaaaaaaaaaaaaaaaaaa", "abcdefghijklmnop", "abcabcabcabcabc", "zxcvbnm,./", "19780512", "letmein12345",
            "panathinaikos13", "Giorgos1985", "Kodikos123", "pAssword123",
        ] {
            assert_eq!(strength(weak), Strength::Weak, "{weak}");
        }
        assert_eq!(strength(""), Strength::None);
    }

    #[test]
    fn what_cannot_be_looked_up_counts_by_its_length() {
        assert_eq!(strength("Tr0ub4dor&3"), Strength::Fair);
        assert_eq!(strength("aB3dE6gH9j"), Strength::Fair);
        for strong in ["kX9$vQ2#mL7p", "river-copper-lantern-orbit-1234", "correcthorsebatterystaple"] {
            assert_eq!(strength(strong), Strength::Strong, "{strong}");
        }
        for _ in 0..50 {
            assert_eq!(strength(&generate(&Options { length: 16, ..Options::default() }).unwrap()), Strength::Strong);
            assert_eq!(strength(&generate(&Options { kind: Kind::Passphrase, ..Options::default() }).unwrap()), Strength::Strong);
        }
    }

    #[test]
    fn a_password_made_of_its_own_site_or_user_is_weak() {
        for password in ["stoiximan2024", "Kpapado1985!"] {
            assert_ne!(strength(password), Strength::Weak, "{password}");
            assert_eq!(strength_near(password, &["stoiximan", "kpapado"]), Strength::Weak, "{password}");
        }
    }
}
