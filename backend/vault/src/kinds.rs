//! What the vault keeps besides logins (cards, notes, identities, Wi-Fi
//! networks, software licences), and the fields an entry holds: the ones its
//! kind comes with, and any the user adds.
//!
//! A field that comes with a kind has a fixed id (`card.number`) and no name
//! of its own: each app calls it what its language does. One the user adds
//! has a random id and the name they gave it. Everything that handles fields
//! (the editor, the merge, the imports, the browser) handles both alike.

use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

pub const LOGIN: &str = "login";
pub const CARD: &str = "card";
pub const NOTE: &str = "note";
pub const IDENTITY: &str = "identity";
/// An SSH key (`ssh`).
pub const SSH: &str = "sshKey";

/// The most fields one entry holds.
const FIELDS_MOST: usize = 100;

/// The fields that come with a kind and are secret whatever a file, the page
/// or another copy of MYLE says: their values leave the vault only when asked
/// for one by one. `kinds.ts` hides the same ones (settings test
/// `password-kinds.test.mjs`).
const SECRET: &[&str] = &[
    "card.number",
    "card.cvv",
    "card.pin",
    "identity.idNumber",
    "identity.passport",
    "identity.drivingLicense",
    "identity.taxNumber",
    "identity.socialNumber",
    "wifi.password",
    "license.key",
    "sshKey.private",
];

#[derive(Clone, Debug, Default, Deserialize, Serialize, Zeroize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Field {
    pub id: String,
    /// What the user calls it; empty for one that comes with the kind.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub value: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

impl Field {
    /// One of a kind's own (`card.number`).
    pub fn own(id: &str, value: impl Into<String>) -> Self {
        Self { id: id.into(), name: String::new(), value: clean(id, value.into()), hidden: SECRET.contains(&id) }
    }

    /// One the user (or an import) named.
    pub fn named(name: &str, value: impl Into<String>, hidden: bool) -> Self {
        Self { id: uuid::Uuid::new_v4().to_string(), name: name.trim().into(), value: value.into(), hidden }
    }

    pub fn secret(&self) -> bool {
        self.hidden || SECRET.contains(&self.id.as_str())
    }

    /// The same field in another copy of the entry. An import makes new ids
    /// each time, so the user's own fields go by their names as well.
    pub fn same_as(&self, other: &Self) -> bool {
        self.id == other.id
            || !self.name.is_empty() && self.name.to_lowercase() == other.name.to_lowercase() && !comes_with_a_kind(&self.id) && !comes_with_a_kind(&other.id)
    }
}

/// A field as the page lists it. A secret one has no value here, which is not
/// an empty one: sent back as it is (`FieldInput`), it keeps what is saved.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FieldInfo {
    pub id: String,
    pub name: String,
    pub value: Option<String>,
    pub hidden: bool,
}

impl From<&Field> for FieldInfo {
    fn from(field: &Field) -> Self {
        let hidden = field.secret();
        Self {
            id: field.id.clone(),
            name: field.name.clone(),
            value: (!hidden).then(|| field.value.clone()),
            hidden,
        }
    }
}

/// A new or changed field from the page.
#[derive(Clone, Debug, Default, Deserialize, Zeroize)]
#[serde(rename_all = "camelCase", default)]
pub struct FieldInput {
    /// Empty for a new one of the user's own.
    pub id: String,
    pub name: String,
    /// `None` keeps the saved value: the page never had a secret one.
    pub value: Option<String>,
    pub hidden: bool,
}

/// What a card's number says about it without being it.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CardInfo {
    /// `visa`, `mastercard`…; empty when the number does not say.
    pub brand: &'static str,
    /// Empty when the number is too short to have only its end shown.
    pub last4: String,
}

fn comes_with_a_kind(id: &str) -> bool {
    id.contains('.')
}

/// `kind` as an entry keeps it: nothing for a login, as before there were
/// others.
pub fn kept(kind: &str) -> String {
    match kind.trim() {
        LOGIN => String::new(),
        kind => kind.to_string(),
    }
}

/// A card's number is kept as its digits, however it was typed or copied. A
/// secret stays exactly as given: a space may belong to it.
fn clean(id: &str, value: String) -> String {
    let value = Zeroizing::new(value);
    if id == "card.number" && value.chars().all(|c| c.is_ascii_digit() || c.is_whitespace() || c == '-') {
        return value.chars().filter(char::is_ascii_digit).collect();
    }
    if SECRET.contains(&id) { value.to_string() } else { value.trim().to_string() }
}

/// The fields as the page sent them, over those the entry `had`.
pub fn saved(had: &[Field], input: &[FieldInput]) -> Result<Vec<Field>, String> {
    let mut fields: Vec<Field> = Vec::with_capacity(input.len());
    for new in input {
        let before = had.iter().find(|field| !new.id.is_empty() && field.id == new.id);
        let own = comes_with_a_kind(&new.id);
        let value = match (&new.value, before) {
            (Some(value), _) => clean(&new.id, value.clone()),
            (None, Some(field)) => field.value.clone(),
            (None, None) => String::new(),
        };
        let field = Field {
            id: if new.id.is_empty() { uuid::Uuid::new_v4().to_string() } else { new.id.clone() },
            name: if own { String::new() } else { new.name.trim().to_string() },
            value,
            hidden: new.hidden || SECRET.contains(&new.id.as_str()),
        };
        let nothing = field.value.is_empty() && (own || field.name.is_empty());
        if nothing || fields.iter().any(|kept| kept.id == field.id) {
            continue;
        }
        fields.push(field);
    }
    if fields.len() > FIELDS_MOST {
        return Err(format!("One entry holds up to {FIELDS_MOST} fields."));
    }
    Ok(fields)
}

/// Whose card a number is, from how it starts.
fn brand(digits: &str) -> &'static str {
    let start = |length: usize| digits.get(..length).and_then(|part| part.parse::<u32>().ok()).unwrap_or(0);
    match (start(2), start(3), start(4)) {
        (40..=49, _, _) => "visa",
        (51..=55, _, _) | (_, _, 2221..=2720) => "mastercard",
        (34 | 37, _, _) => "amex",
        (_, 300..=305, _) | (36 | 38 | 39, _, _) => "diners",
        (_, _, 3528..=3589) => "jcb",
        (65, _, _) | (_, 644..=649, _) | (_, _, 6011) => "discover",
        (62, _, _) => "unionpay",
        (50 | 56..=69, _, _) => "maestro",
        _ => "",
    }
}

pub fn card_info(fields: &[Field]) -> Option<CardInfo> {
    let number = &fields.iter().find(|field| field.id == "card.number")?.value;
    let digits = Zeroizing::new(number.chars().filter(char::is_ascii_digit).collect::<String>());
    let last4 = if digits.len() >= 12 { digits[digits.len() - 4..].to_string() } else { String::new() };
    Some(CardInfo { brand: brand(&digits), last4 })
}

/// What a phone's camera reads to join the network (the `WIFI:` text Android
/// and iOS both know).
pub fn wifi_text(fields: &[Field]) -> Result<Zeroizing<String>, String> {
    let of = |id: &str| {
        let value = fields.iter().find(|field| field.id == id).map_or("", |field| field.value.as_str());
        let mut safe = Zeroizing::new(String::with_capacity(value.len()));
        for c in value.chars() {
            if matches!(c, '\\' | ';' | ',' | ':' | '"') {
                safe.push('\\');
            }
            safe.push(c);
        }
        safe
    };
    let (name, password) = (of("wifi.name"), of("wifi.password"));
    if name.is_empty() {
        return Err("Give the network's name first.".into());
    }
    let security = match (of("wifi.security").as_str(), password.is_empty()) {
        (_, true) | ("nopass", _) => return Ok(Zeroizing::new(format!("WIFI:T:nopass;S:{};;", *name))),
        ("WEP", _) => "WEP",
        _ => "WPA",
    };
    Ok(Zeroizing::new(format!("WIFI:T:{security};S:{};P:{};;", *name, *password)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wifi_network_is_written_the_way_phones_read_it() {
        let network = |name: &str, password: &str, security: &str| {
            wifi_text(&[Field::own("wifi.name", name), Field::own("wifi.password", password), Field::own("wifi.security", security)]).map(|text| text.to_string())
        };
        assert_eq!(network("Home", "pass word", "").unwrap(), "WIFI:T:WPA;S:Home;P:pass word;;");
        assert_eq!(network("A;B", "a:b\\c\"", "WEP").unwrap(), "WIFI:T:WEP;S:A\\;B;P:a\\:b\\\\c\\\";;");
        assert_eq!(network("Cafe", "", "WPA").unwrap(), "WIFI:T:nopass;S:Cafe;;");
        assert!(network("", "x", "WPA").is_err());
    }

    fn sent(id: &str, name: &str, value: Option<&str>, hidden: bool) -> FieldInput {
        FieldInput { id: id.into(), name: name.into(), value: value.map(str::to_string), hidden }
    }

    #[test]
    fn a_secret_field_stays_secret_whatever_it_says() {
        let field = Field { hidden: false, ..Field::own("card.cvv", "123") };
        assert_eq!(FieldInfo::from(&field), FieldInfo { id: "card.cvv".into(), name: String::new(), value: None, hidden: true });
        let kept = saved(&[], &[sent("card.cvv", "", Some("123"), false)]).unwrap();
        assert!(kept[0].hidden);
        assert_eq!(FieldInfo::from(&Field::own("card.holder", "Ana")).value.as_deref(), Some("Ana"));
    }

    #[test]
    fn a_field_sent_without_its_value_keeps_the_saved_one() {
        let had = [Field::own("card.number", "4111 1111-1111 1111"), Field { id: "a1".into(), name: "PIN".into(), value: " 12 ".into(), hidden: true }];
        assert_eq!(had[0].value, "4111111111111111");
        let kept = saved(&had, &[sent("card.number", "", None, true), sent("a1", "Door", None, true), sent("card.cvv", "", None, true)]).unwrap();
        assert_eq!(kept.len(), 2, "one that never had a value is not kept");
        assert_eq!((kept[0].value.as_str(), kept[1].name.as_str(), kept[1].value.as_str()), ("4111111111111111", "Door", " 12 "));
    }

    #[test]
    fn empty_and_repeated_fields_go_and_new_ones_get_an_id() {
        let kept = saved(&[], &[
            sent("card.holder", "", Some("  "), false),
            sent("", "", Some(""), false),
            sent("", "Room", Some(" 7 "), false),
            sent("", "Later", Some(""), false),
            sent("x", "One", Some("1"), false),
            sent("x", "Two", Some("2"), false),
        ]).unwrap();
        let names: Vec<_> = kept.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Room", "Later", "One"]);
        assert!(!kept[0].id.is_empty() && kept[0].id != kept[1].id);
        assert!(saved(&[], &vec![sent("", "Many", Some("1"), false); FIELDS_MOST + 1]).is_err());
    }

    #[test]
    fn a_card_is_told_by_its_start_and_its_last_digits_only() {
        let of = |number: &str| card_info(&[Field::own("card.number", number)]).unwrap();
        for (number, brand) in [
            ("4111 1111 1111 1111", "visa"), ("5555555555554444", "mastercard"), ("2223003122003222", "mastercard"),
            ("378282246310005", "amex"), ("6011111111111117", "discover"), ("30569309025904", "diners"),
            ("3530111333300000", "jcb"), ("6200000000000005", "unionpay"), ("6759649826438453", "maestro"), ("9999999999999999", ""),
        ] {
            assert_eq!(of(number).brand, brand, "{number}");
            assert_eq!(of(number).last4, number.replace(' ', "")[number.replace(' ', "").len() - 4..]);
        }
        assert_eq!(of("4111").last4, "", "nothing is left hidden of a number this short");
        assert!(card_info(&[]).is_none());
    }
}
