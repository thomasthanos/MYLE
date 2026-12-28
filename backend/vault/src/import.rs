//! Moving passwords in and out: the CSV files browsers and other password
//! managers export (Chrome, Edge, Firefox, Bitwarden, 1Password, LastPass,
//! Apple Passwords, KeePassXC, Dashlane, Proton Pass, NordPass), Bitwarden's
//! JSON export, and the app's own encrypted backup (`.myle-vault`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zeroize::Zeroizing;

use super::crypto::{self, KdfParams};
use super::kinds::{self, Field};
use super::passkeys::{self, Passkey};
use super::totp::Totp;
use super::vault::{Entry, HISTORY, OldPassword};

const BACKUP_FORMAT: &str = "myle-vault-backup";
const BACKUP_AAD: &str = "myle-backup";

/// What an export holds, and what of it the vault has no place for, said as
/// the user reads it ("3 SSH keys").
#[derive(Debug, Default)]
pub struct Parsed {
    pub entries: Vec<Entry>,
    pub left_out: Vec<String>,
}

/// What is left out, counted by kind.
#[derive(Default)]
struct LeftOut(Vec<(&'static str, &'static str, usize)>);

impl LeftOut {
    fn add(&mut self, one: &'static str, many: &'static str) {
        match self.0.iter_mut().find(|(kind, _, _)| *kind == one) {
            Some((_, _, count)) => *count += 1,
            None => self.0.push((one, many, 1)),
        }
    }

    fn shown(self) -> Vec<String> {
        self.0.into_iter().map(|(one, many, count)| format!("{count} {}", if count == 1 { one } else { many })).collect()
    }

    /// The key as the vault keeps it, if MYLE can make its codes.
    fn totp(&mut self, text: &str, title: &str, username: &str) -> String {
        if text.trim().is_empty() {
            return String::new();
        }
        let Ok(mut key) = Totp::parse(text) else {
            self.add("2FA key MYLE cannot make codes with", "2FA keys MYLE cannot make codes with");
            return String::new();
        };
        key.name_if_unnamed(title, username);
        key.to_link().to_string()
    }
}

/// Reads an export from another password manager or a browser. The format
/// is recognised from the content, not the file name.
pub fn parse(text: &str) -> Result<Parsed, String> {
    let text = text.trim_start_matches('\u{feff}');
    if text.trim_start().starts_with('{') {
        let json: Value = serde_json::from_str(text)
            .map_err(|_| "That JSON file could not be read.".to_string())?;
        if json.get("encrypted").and_then(Value::as_bool) == Some(true) {
            return Err(
                "That Bitwarden export is encrypted. Export it again as unencrypted JSON or CSV."
                    .into(),
            );
        }
        return bitwarden_json(&json);
    }
    csv_entries(text)
}

fn bitwarden_json(json: &Value) -> Result<Parsed, String> {
    let items = json
        .get("items")
        .and_then(Value::as_array)
        .ok_or("That JSON file is not a Bitwarden export.")?;
    let empty = Vec::new();
    let list = |value: &'_ Value, key: &str| value.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
    let folders: Vec<(String, String)> = json
        .get("folders")
        .and_then(Value::as_array)
        .unwrap_or(&empty)
        .iter()
        .filter_map(|f| Some((text_of(f, "id")?, text_of(f, "name")?)))
        .collect();
    let mut left = LeftOut::default();
    let mut entries = Vec::new();
    for item in items {
        let mut fields = Vec::new();
        let kind = match item.get("type").and_then(Value::as_u64) {
            Some(1) => kinds::LOGIN,
            Some(2) => kinds::NOTE,
            Some(3) => {
                bitwarden_card(item.get("card").unwrap_or(&Value::Null), &mut fields);
                kinds::CARD
            }
            Some(4) => {
                bitwarden_identity(item.get("identity").unwrap_or(&Value::Null), &mut fields);
                kinds::IDENTITY
            }
            Some(5) => {
                let key = item.get("sshKey").and_then(|key| text_of(key, "privateKey")).map(Zeroizing::new);
                let Some(own) = key.and_then(|key| super::ssh::fields_of(&key, "").ok()) else {
                    left.add("SSH key MYLE cannot use", "SSH keys MYLE cannot use");
                    continue;
                };
                fields.extend(own);
                kinds::SSH
            }
            _ => {
                left.add("other item", "other items");
                continue;
            }
        };
        let login = item.get("login").cloned().unwrap_or(Value::Null);
        let title = text_of(item, "name").unwrap_or_default();
        let username = text_of(&login, "username").unwrap_or_default();
        let folder = text_of(item, "folderId")
            .and_then(|id| folders.iter().find(|(f, _)| *f == id).map(|(_, name)| name.clone()))
            .unwrap_or_default();
        // Type 1 is hidden. One that only points at another field of the login has no value of its own.
        fields.extend(list(item, "fields").iter().filter_map(|field| {
            let hidden = field.get("type").and_then(Value::as_u64) == Some(1);
            Some(Field::named(&text_of(field, "name").unwrap_or_else(|| "Field".into()), text_of(field, "value")?, hidden))
        }));
        let mut history: Vec<OldPassword> = list(item, "passwordHistory")
            .iter()
            .filter_map(|old| Some(OldPassword { password: text_of(old, "password")?, changed_at: time_of(old, "lastUsedDate") }))
            .collect();
        history.sort_by_key(|old| std::cmp::Reverse(old.changed_at));
        history.truncate(HISTORY);
        let mut keys = Vec::new();
        for credential in list(&login, "fido2Credentials") {
            match bitwarden_passkey(&credential) {
                Some(key) => keys.push(key),
                None => left.add("passkey MYLE cannot use", "passkeys MYLE cannot use"),
            }
        }
        entries.push(Entry {
            kind: kinds::kept(kind),
            // Bitwarden's "master password re-prompt"; a card always asks here, as one made in MYLE does.
            guarded: kind == kinds::CARD || item.get("reprompt").and_then(Value::as_u64) == Some(1),
            fields,
            totp: left.totp(&text_of(&login, "totp").unwrap_or_default(), &title, &username),
            title,
            username,
            password: text_of(&login, "password").unwrap_or_default(),
            urls: list(&login, "uris").iter().filter_map(|u| text_of(u, "uri")).collect(),
            notes: text_of(item, "notes").unwrap_or_default(),
            favorite: item
                .get("favorite")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            folder,
            history,
            passkeys: keys,
            created_at: time_of(item, "creationDate"),
            ..Entry::default()
        });
    }
    Ok(finish(entries, left))
}

fn bitwarden_card(card: &Value, fields: &mut Vec<Field>) {
    let expiry = match (text_of(card, "expMonth"), text_of(card, "expYear")) {
        (Some(month), Some(year)) => Some(format!("{month:0>2}/{}", if year.len() == 2 { format!("20{year}") } else { year })),
        (None, year) => year,
        (month, None) => month,
    };
    let own = [("card.holder", text_of(card, "cardholderName")), ("card.number", text_of(card, "number")), ("card.expiry", expiry), ("card.cvv", text_of(card, "code"))];
    fields.extend(own.into_iter().filter_map(|(id, value)| Some(Field::own(id, value?))));
}

fn bitwarden_identity(who: &Value, fields: &mut Vec<Field>) {
    let joined = |keys: &[&str], between: &str| {
        let parts: Vec<String> = keys.iter().filter_map(|key| text_of(who, key)).collect();
        (!parts.is_empty()).then(|| parts.join(between))
    };
    for (id, value) in [
        ("identity.firstName", joined(&["firstName", "middleName"], " ")),
        ("identity.lastName", text_of(who, "lastName")),
        ("identity.email", text_of(who, "email")),
        ("identity.phone", text_of(who, "phone")),
        ("identity.company", text_of(who, "company")),
        ("identity.street", joined(&["address1", "address2", "address3"], ", ")),
        ("identity.city", text_of(who, "city")),
        ("identity.region", text_of(who, "state")),
        ("identity.postcode", text_of(who, "postalCode")),
        ("identity.country", text_of(who, "country")),
        ("identity.socialNumber", text_of(who, "ssn")),
        ("identity.passport", text_of(who, "passportNumber")),
        ("identity.drivingLicense", text_of(who, "licenseNumber")),
    ] {
        fields.extend(value.map(|value| Field::own(id, value)));
    }
    for (name, key) in [("Title", "title"), ("User name", "username")] {
        fields.extend(text_of(who, key).map(|value| Field::named(name, value, false)));
    }
}

/// A passkey as Bitwarden writes it, if it is of the kind MYLE uses. One that
/// counted its uses there would look like a copy to its site here.
fn bitwarden_passkey(value: &Value) -> Option<Passkey> {
    let bytes = |text: String| passkeys::unb64(&text).map(|bytes| passkeys::b64(&bytes));
    let counted = text_of(value, "counter").is_some_and(|count| count != "0");
    let id = text_of(value, "credentialId")?;
    let passkey = Passkey {
        credential_id: match id.strip_prefix("b64.") {
            Some(id) => bytes(id.to_string())?,
            None => passkeys::b64(uuid::Uuid::parse_str(&id).ok()?.as_bytes()),
        },
        rp_id: text_of(value, "rpId")?,
        rp_name: text_of(value, "rpName").unwrap_or_default(),
        user_handle: text_of(value, "userHandle").and_then(bytes).unwrap_or_default(),
        user_name: text_of(value, "userName").unwrap_or_default(),
        user_display_name: text_of(value, "userDisplayName").unwrap_or_default(),
        key: text_of(value, "keyValue").and_then(bytes)?,
        created_at: time_of(value, "creationDate"),
    };
    (!counted && passkey.usable()).then_some(passkey)
}

fn text_of(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|s| !s.is_empty())
}

/// `2024-03-05T10:20:30.123Z` in seconds since 1970; 0 when it is not one.
fn time_of(value: &Value, key: &str) -> u64 {
    let read = |text: &str| -> Option<u64> {
        let part = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
        let (year, month, day) = (part(0..4)?, part(5..7)?, part(8..10)?);
        // Days since 1970, counting years from March so leap days come last.
        let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
        let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + day - 719_469;
        let seconds = days * 86_400 + part(11..13)? * 3600 + part(14..16)? * 60 + part(17..19)?;
        u64::try_from(seconds).ok()
    };
    text_of(value, key).and_then(|text| read(&text)).unwrap_or(0)
}

/// The columns that hold a field, by their headers in the exporters'
/// spellings: the first name found first.
fn columns(headers: &[String], names: &[&str]) -> Vec<usize> {
    names.iter().filter_map(|name| headers.iter().position(|h| h.eq_ignore_ascii_case(name))).collect()
}

fn csv_entries(text: &str) -> Result<Parsed, String> {
    let mut rows = parse_csv(text).into_iter();
    let headers: Vec<String> = rows
        .next()
        .ok_or("The file is empty.")?
        .into_iter()
        .map(|h| h.trim().to_string())
        .collect();
    let of = |names: &[&str]| columns(&headers, names);
    let password = of(&["password", "login_password", "pwd"]);
    if password.is_empty() {
        return Err("No password column was found. Is this a password export?".into());
    }
    let title = of(&["name", "title", "account"]);
    let username = of(&["username", "login_username", "user name", "login name", "login", "email"]);
    let url = of(&["url", "login_uri", "website", "web site"]);
    let notes = of(&["note", "notes", "extra", "comments"]);
    let folder = of(&["folder", "grouping", "group", "category", "vault"]);
    let favorite = of(&["favorite", "fav"]);
    let totp = of(&["login_totp", "totp", "otpauth", "otpurl", "otpsecret"]);
    let kind = of(&["type"]);
    let fields = of(&["fields"]);
    let reprompt = of(&["reprompt"]);
    let tags = of(&["tags"]);

    // The first of its columns with something in it.
    let cell = |row: &[String], columns: &[usize]| {
        columns.iter().filter_map(|i| row.get(*i)).map(|v| v.trim().to_string()).find(|v| !v.is_empty()).unwrap_or_default()
    };
    let mut left = LeftOut::default();
    let mut entries = Vec::new();
    for row in rows {
        if row.iter().all(|v| v.trim().is_empty()) {
            continue;
        }
        let address = cell(&row, &url);
        // LastPass writes its notes as logins of a made-up address.
        let note = address == "http://sn" || matches!(cell(&row, &kind).to_lowercase().as_str(), "note" | "securenote");
        let address = if note { String::new() } else { address };
        // Bitwarden puts every address of a login in one cell.
        let urls: Vec<String> = match address.split(',').map(str::trim).collect::<Vec<_>>() {
            parts if parts.len() > 1 && parts.iter().all(|part| part.contains("://")) => {
                parts.into_iter().map(str::to_string).collect()
            }
            _ if address.is_empty() => Vec::new(),
            _ => vec![address],
        };
        let mut title = cell(&row, &title);
        if title.is_empty() {
            // Firefox has no name column: use the site's host.
            title = urls.first().and_then(|url| host_of(url)).unwrap_or_default();
        }
        let username = cell(&row, &username);
        let folder = cell(&row, &folder);
        entries.push(Entry {
            kind: kinds::kept(if note { kinds::NOTE } else { kinds::LOGIN }),
            guarded: cell(&row, &reprompt) == "1",
            fields: csv_fields(&cell(&row, &fields)),
            tags: cell(&row, &tags).split([',', ';']).map(str::trim).filter(|tag| !tag.is_empty()).map(str::to_string).collect(),
            totp: left.totp(&cell(&row, &totp), &title, &username),
            title,
            username,
            password: cell(&row, &password),
            urls,
            notes: cell(&row, &notes),
            // KeePassXC's folders all start in "Root".
            folder: folder.strip_prefix("Root").map_or(folder.as_str(), |rest| rest.trim_start_matches('/')).to_string(),
            favorite: matches!(
                cell(&row, &favorite).to_lowercase().as_str(),
                "1" | "true" | "yes"
            ),
            ..Entry::default()
        });
    }
    Ok(finish(entries, left))
}

/// Bitwarden's custom fields in its CSV, `name: value` on a line each. The
/// file does not say which were hidden there, so all of them are here. A line
/// that names nothing goes on with the value above it.
fn csv_fields(text: &str) -> Vec<Field> {
    let mut fields: Vec<Field> = Vec::new();
    // The last one may have no value, and the cell came trimmed.
    let text = Zeroizing::new(if text.ends_with(':') { format!("{text} ") } else { text.to_string() });
    for line in text.lines() {
        if let Some((name, value)) = line.split_once(": ") {
            fields.push(Field::named(name, value, true));
        } else if let Some(field) = fields.last_mut() {
            field.value.push('\n');
            field.value.push_str(line);
        }
    }
    fields.retain(|field| !field.value.trim().is_empty());
    fields
}

/// Leaves out rows with nothing to sign in with (or nothing at all, for what
/// is not a login), and names the nameless.
fn finish(entries: Vec<Entry>, mut left: LeftOut) -> Parsed {
    let mut kept = Vec::with_capacity(entries.len());
    for mut entry in entries {
        if entry.is_login() {
            if entry.password.is_empty() && entry.username.is_empty() && entry.totp.is_empty() && entry.passkeys.is_empty() {
                left.add("row without a login", "rows without a login");
                continue;
            }
        } else if entry.fields.is_empty() && entry.notes.trim().is_empty() {
            left.add("empty item", "empty items");
            continue;
        }
        if entry.title.trim().is_empty() {
            entry.title = entry
                .urls
                .first()
                .and_then(|u| host_of(u))
                .unwrap_or_else(|| {
                    match entry.kind() {
                        kinds::CARD => "Imported card",
                        kinds::NOTE => "Imported note",
                        kinds::IDENTITY => "Imported identity",
                        _ => "Imported login",
                    }
                    .into()
                });
        }
        kept.push(entry);
    }
    Parsed { entries: kept, left_out: left.shown() }
}

pub fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let host = host.split(':').next()?.trim_start_matches("www.");
    (!host.is_empty()).then(|| host.to_lowercase())
}

/// RFC 4180: quoted fields with doubled quotes and line breaks inside. A file
/// saved again by Excel has semicolons or tabs between them, by the
/// computer's language.
fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let first = text.lines().next().unwrap_or_default();
    let between = [',', ';', '\t'].into_iter().rev().max_by_key(|c| first.matches(*c).count()).unwrap_or(',');
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            (true, '"') => quoted = false,
            (true, c) => field.push(c),
            (false, '"') => quoted = true,
            (false, c) if c == between => row.push(std::mem::take(&mut field)),
            (false, '\r') => {}
            (false, '\n') => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            (false, c) => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Backup {
    format: String,
    version: u32,
    kdf: KdfParams,
    data: String,
    /// The files on the entries, by id: encrypted already, each with the key
    /// its entry keeps (`files.rs`). An older MYLE passes them by.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    files: BTreeMap<String, String>,
}

/// The app's own backup: every entry, sealed under a password of its own.
pub fn backup(entries: &[Entry], files: &BTreeMap<String, String>, password: &str, kdf: KdfParams) -> Result<Vec<u8>, String> {
    let key = crypto::derive(password, &kdf)?;
    let plain = Zeroizing::new(serde_json::to_vec(entries).map_err(|e| e.to_string())?);
    let backup = Backup {
        format: BACKUP_FORMAT.into(),
        version: 1,
        kdf,
        data: crypto::seal(&key, BACKUP_AAD, &plain)?,
        files: files.clone(),
    };
    serde_json::to_vec_pretty(&backup).map_err(|e| e.to_string())
}

pub fn is_backup(text: &str) -> bool {
    serde_json::from_str::<Backup>(text).is_ok_and(|b| b.format == BACKUP_FORMAT)
}

/// The entries of a backup, and the files that came with them.
pub fn restore(text: &str, password: &str) -> Result<(Vec<Entry>, BTreeMap<String, String>), String> {
    let backup: Backup = serde_json::from_str(text)
        .map_err(|_| "That is not a MYLE backup.".to_string())?;
    let key = crypto::derive(password, &backup.kdf)?;
    let plain = crypto::open(&key, BACKUP_AAD, &backup.data)
        .map_err(|_| "Wrong backup password, or the file was changed.".to_string())?;
    let entries = serde_json::from_slice(&plain).map_err(|_| "The backup is damaged.".to_string())?;
    Ok((entries, backup.files))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries_of(text: &str) -> Vec<Entry> {
        parse(text).unwrap().entries
    }

    const KEY: &str = "HXDMVJECJJWSRB3HWIZR4IFUGFTMXBOZ";

    #[test]
    fn every_exporters_2fa_column_is_read() {
        for (header, row) in [
            ("folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp", format!(",,login,Mail,,,0,https://mail.example,me,pw,{KEY}")),
            ("Title,Url,Username,Password,OTPAuth,Favorite,Archived,Tags,Notes", format!("Mail,https://mail.example,me,pw,otpauth://totp/Mail:me?secret={KEY},false,false,,")),
            ("url,username,password,totp,extra,name,grouping,fav", format!("https://mail.example,me,pw,{KEY},,Mail,Work,0")),
            ("Title,URL,Username,Password,Notes,OTPAuth", format!("Mail,https://mail.example,me,pw,,otpauth://totp/Mail:me?secret={KEY}&issuer=Mail")),
            ("\"Group\",\"Title\",\"Username\",\"Password\",\"URL\",\"Notes\",\"TOTP\",\"Icon\"", format!("\"Root/Work\",\"Mail\",\"me\",\"pw\",\"https://mail.example\",\"\",\"otpauth://totp/x?secret={KEY}\",\"0\"")),
            ("username,username2,username3,title,password,note,url,category,otpUrl", format!("me,,,Mail,pw,,https://mail.example,Work,otpauth://totp/x?secret={KEY}")),
            ("type,name,url,email,username,password,note,totp,createTime,modifyTime,vault", format!("login,Mail,https://mail.example,me,,pw,,otpauth://totp/x?secret={KEY},1,2,Personal")),
        ] {
            let parsed = parse(&format!("{header}\n{row}\n")).unwrap();
            let entry = &parsed.entries[0];
            assert_eq!((entry.title.as_str(), entry.username.as_str(), entry.password.as_str()), ("Mail", "me", "pw"), "{header}");
            assert_eq!(Totp::parse(&entry.totp).unwrap().code_at(59), Totp::parse(KEY).unwrap().code_at(59), "{header}");
            assert_eq!(entry.urls, ["https://mail.example"], "{header}");
            assert!(!entry.folder.starts_with("Root"));
            assert!(parsed.left_out.is_empty(), "{:?}", parsed.left_out);
        }
    }

    #[test]
    fn what_is_left_out_is_said() {
        let lastpass = "url,username,password,totp,extra,name,grouping,fav\n\
                        http://sn,,,,secret note,My note,,0\n\
                        https://steam.example,me,pw,steam://ABCDEF,,Steam,,0\n\
                        https://empty.example,,,,,Nothing,,0\n";
        let parsed = parse(lastpass).unwrap();
        assert_eq!(parsed.entries.len(), 2);
        let note = &parsed.entries[0];
        assert_eq!((note.kind(), note.title.as_str(), note.notes.as_str()), ("note", "My note", "secret note"));
        assert!(note.urls.is_empty(), "its made-up address stays behind");
        assert_eq!(parsed.left_out, ["1 2FA key MYLE cannot make codes with", "1 row without a login"]);
    }

    #[test]
    fn a_csv_saved_again_by_excel_and_a_cell_with_two_addresses_are_read() {
        let excel = "name;url;username;password;note\r\nMail;https://mail.example;me;p;\"a;b, c\"\r\n";
        let entry = &entries_of(excel)[0];
        assert_eq!((entry.username.as_str(), entry.password.as_str(), entry.notes.as_str()), ("me", "p", "a;b, c"));
        let two = "name,login_uri,login_username,login_password\nMail,\"https://a.example,https://b.example\",me,pw\n";
        assert_eq!(entries_of(two)[0].urls, ["https://a.example", "https://b.example"]);
    }

    #[test]
    fn bitwarden_json_brings_2fa_old_passwords_passkeys_and_fields() {
        let user = passkeys::User { handle: "aGFuZGxl".into(), name: "me".into(), display_name: "Me".into() };
        let (made, _) = passkeys::create("mail.example", "Mail", &user, "Y2hhbGxlbmdlLWNoYWxsZW5nZS0zMi1ieXRlcy0wMA", "https://mail.example", true, 1).unwrap();
        let credential = |id: &str, counter: &str, key: &str| {
            serde_json::json!({ "credentialId": id, "keyType": "public-key", "keyAlgorithm": "ECDSA", "keyCurve": "P-256", "keyValue": key,
                "rpId": "mail.example", "userHandle": "aGFuZGxl", "userName": "me", "counter": counter, "rpName": "Mail",
                "userDisplayName": "Me", "discoverable": "true", "creationDate": "2024-03-05T10:20:30.123Z" })
        };
        let ssh = super::super::ssh::tests_key();
        let text = serde_json::json!({ "encrypted": false, "folders": [], "items": [
            { "type": 1, "name": "Mail", "notes": "note", "creationDate": "1970-01-02T00:00:01Z",
              "fields": [{ "name": "PIN", "value": "1234", "type": 1 }, { "name": "Room", "value": "7", "type": 0 }],
              "passwordHistory": [{ "lastUsedDate": "2020-01-01T00:00:00Z", "password": "older" }, { "lastUsedDate": "2024-02-29T00:00:00.000Z", "password": "newer" }],
              "login": { "username": "me", "password": "pw", "totp": KEY, "uris": [{ "uri": "https://mail.example" }],
                "fido2Credentials": [credential("b64.Y3JlZA", "0", &made.key), credential("3f2504e0-4f89-11d3-9a0c-0305e82c3301", "0", &made.key),
                  credential("b64.YQ", "7", &made.key), credential("b64.Yg", "0", "AAAA")] } },
            { "type": 5, "name": "Key" },
            { "type": 5, "name": "Server", "sshKey": { "privateKey": ssh.as_str(), "publicKey": "not looked at" } },
        ] }).to_string();
        let parsed = parse(&text).unwrap();
        assert_eq!(parsed.left_out, ["2 passkeys MYLE cannot use", "1 SSH key MYLE cannot use"]);
        let key = &parsed.entries[1];
        assert_eq!((key.kind(), key.title.as_str()), ("sshKey", "Server"));
        assert!(key.fields.iter().any(|field| field.id == "sshKey.public" && field.value.starts_with("ssh-ed25519 ")), "made from the private half");
        let entry = &parsed.entries[0];
        assert!(!entry.totp.is_empty() && entry.is_login());
        assert_eq!(entry.notes, "note");
        let fields: Vec<_> = entry.fields.iter().map(|f| (f.name.as_str(), f.value.as_str(), f.hidden)).collect();
        assert_eq!(fields, [("PIN", "1234", true), ("Room", "7", false)]);
        assert_eq!(entry.created_at, 86_401);
        let old: Vec<_> = entry.history.iter().map(|h| (h.password.as_str(), h.changed_at)).collect();
        assert_eq!(old, [("newer", 1_709_164_800), ("older", 1_577_836_800)]);
        assert_eq!(entry.passkeys.len(), 2);
        assert_eq!(entry.passkeys[0].credential_id, "Y3JlZA");
        assert_eq!(passkeys::unb64(&entry.passkeys[1].credential_id).unwrap()[..4], [0x3f, 0x25, 0x04, 0xe0]);
        assert!(passkeys::sign_in(&entry.passkeys[0], "Y2hhbGxlbmdlLWNoYWxsZW5nZS0zMi1ieXRlcy0wMA", "https://mail.example", true).is_ok());
    }

    #[test]
    fn bitwarden_cards_notes_and_identities_come_in_whole() {
        let text = serde_json::json!({ "encrypted": false, "folders": [{ "id": "f", "name": "Home" }], "items": [
            { "type": 2, "name": "Wifi box", "notes": "under the stairs", "folderId": "f", "reprompt": 1, "secureNote": { "type": 0 } },
            { "type": 3, "name": "Bank", "notes": null, "favorite": true, "card": { "cardholderName": "Ana P", "brand": "Visa",
                "number": "4111 1111 1111 1111", "expMonth": "3", "expYear": "2029", "code": "123" },
              "fields": [{ "name": "PIN", "value": "9999", "type": 1 }, { "name": "Linked", "value": null, "type": 3, "linkedId": 100 }] },
            { "type": 4, "name": "Me", "identity": { "title": "Ms", "firstName": "Ana", "middleName": "M", "lastName": "P", "address1": "Odos 1",
                "address2": "2nd floor", "city": "Athens", "postalCode": "11111", "country": "GR", "email": "ana@example.com", "phone": "210", "passportNumber": "AB1" } },
            { "type": 3, "name": "Nothing in it", "card": {} },
        ] }).to_string();
        let parsed = parse(&text).unwrap();
        assert_eq!(parsed.left_out, ["1 empty item"]);
        let [note, card, me] = &parsed.entries[..] else { panic!("{:?}", parsed.entries.len()) };
        assert_eq!((note.kind(), note.notes.as_str(), note.folder.as_str()), ("note", "under the stairs", "Home"));
        let value = |entry: &Entry, id: &str| entry.fields.iter().find(|f| f.id == id).map(|f| f.value.clone()).unwrap_or_default();
        assert_eq!((card.kind(), card.favorite, card.guarded, note.guarded), ("card", true, true, true));
        assert_eq!(value(card, "card.holder"), "Ana P");
        assert_eq!(value(card, "card.number"), "4111111111111111");
        assert_eq!(value(card, "card.expiry"), "03/2029");
        assert_eq!(value(card, "card.cvv"), "123");
        assert_eq!(card.fields.last().map(|f| (f.name.as_str(), f.secret())), Some(("PIN", true)), "a linked field has nothing to bring");
        assert_eq!(me.kind(), "identity");
        assert_eq!(value(me, "identity.firstName"), "Ana M");
        assert_eq!(value(me, "identity.street"), "Odos 1, 2nd floor");
        assert_eq!(value(me, "identity.passport"), "AB1");
        assert!(me.fields.iter().any(|f| f.name == "Title" && f.value == "Ms"));
    }

    #[test]
    fn a_csvs_custom_fields_and_tags_come_along() {
        let bitwarden = "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n\
                         ,,login,Mail,,\"PIN: 1234\nRoom: 7: left\nup the stairs\nEmpty: \",0,https://mail.example,me,pw,\n\
                         ,,note,Box,under the stairs,,0,,,,\n";
        let entries = entries_of(bitwarden);
        let fields: Vec<_> = entries[0].fields.iter().map(|f| (f.name.as_str(), f.value.as_str(), f.hidden)).collect();
        assert_eq!(fields, [("PIN", "1234", true), ("Room", "7: left\nup the stairs", true)]);
        assert_eq!((entries[1].kind(), entries[1].notes.as_str()), ("note", "under the stairs"));
        let one_password = "Title,Url,Username,Password,OTPAuth,Favorite,Archived,Tags,Notes\nMail,https://mail.example,me,pw,,false,false,work;mail,\n";
        assert_eq!(entries_of(one_password)[0].tags, ["work", "mail"]);
    }

    #[test]
    fn chrome_and_edge_csv() {
        let text = "name,url,username,password,note\r\n\
                    GitHub,https://github.com/login,me,\"p,ass\"\"word\",\"line one\nline two\"\r\n";
        let entries = entries_of(text);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title, "GitHub");
        assert_eq!(entries[0].password, "p,ass\"word");
        assert_eq!(entries[0].notes, "line one\nline two");
        assert_eq!(entries[0].urls, vec!["https://github.com/login"]);
    }

    #[test]
    fn firefox_csv_takes_its_title_from_the_site() {
        let text = "\"url\",\"username\",\"password\",\"httpRealm\",\"formActionOrigin\",\"guid\"\n\
                    \"https://www.reddit.com\",\"me\",\"secret\",,\"https://www.reddit.com\",\"{1}\"\n";
        let entries = entries_of(text);
        assert_eq!(entries[0].title, "reddit.com");
        assert_eq!(entries[0].username, "me");
    }

    #[test]
    fn bitwarden_and_1password_csv() {
        let bitwarden = "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n\
                         Games,1,login,Steam,,,,https://store.steampowered.com,me,pw,\n";
        let entry = &entries_of(bitwarden)[0];
        assert_eq!(
            (entry.title.as_str(), entry.folder.as_str(), entry.favorite),
            ("Steam", "Games", true)
        );
        let one_password =
            "Title,Website,Username,Password,Notes\nDiscord,https://discord.com,me,pw,hi\n";
        assert_eq!(
            entries_of(one_password)[0].urls,
            vec!["https://discord.com"]
        );
    }

    #[test]
    fn bitwarden_json_keeps_logins_and_their_folders() {
        let text = r#"{"encrypted":false,"folders":[{"id":"f1","name":"Work"}],
            "items":[{"type":1,"name":"Mail","folderId":"f1","favorite":true,
                      "login":{"username":"me","password":"pw","uris":[{"uri":"https://mail.example"}]}},
                     {"type":9,"name":"Unheard of"}]}"#;
        let entries = entries_of(text);
        assert_eq!(entries.len(), 1);
        assert_eq!(
            (entries[0].folder.as_str(), entries[0].favorite),
            ("Work", true)
        );
        assert!(parse(r#"{"encrypted":true,"data":"x"}"#).is_err());
    }

    #[test]
    fn a_backup_opens_only_with_its_password() {
        let entries = vec![Entry {
            title: "A".into(),
            password: "pw".into(),
            ..Entry::default()
        }];
        let bytes = backup(&entries, &BTreeMap::new(), "backup pass", KdfParams::cheap_for_tests()).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(is_backup(&text) && !text.contains("\"pw\""));
        assert_eq!(restore(&text, "backup pass").unwrap().0[0].title, "A");
        assert!(restore(&text, "wrong").is_err());
    }

    #[test]
    fn hosts_are_read_from_any_address() {
        assert_eq!(
            host_of("https://user@www.Example.com:8443/a?b").as_deref(),
            Some("example.com")
        );
        assert_eq!(host_of("example.org/login").as_deref(), Some("example.org"));
        assert_eq!(host_of(""), None);
    }
}

/// Whose import a CSV is laid out for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CsvLayout {
    /// Apple's Passwords app (Settings › Apps › Passwords, or Passwords › Import).
    Apple,
    /// Chrome, Edge and what reads their files, which is nearly everything.
    Browser,
}

/// Every login as a CSV, one web address each: any others go into the notes,
/// and so do its own fields. Those files have no place for anything else (a
/// card, a note): the page says so.
/// Plain text: the caller must say so and have the file deleted after the
/// import.
pub fn csv(entries: &[Entry], layout: CsvLayout) -> String {
    fn row(fields: [&str; 6]) -> String {
        let quoted: Vec<String> = fields.iter().map(|text| format!("\"{}\"", text.replace('"', "\"\""))).collect();
        quoted.join(",") + "\n"
    }
    let mut out = String::from(match layout {
        CsvLayout::Apple => "Title,URL,Username,Password,Notes,OTPAuth\n",
        CsvLayout::Browser => "name,url,username,password,note,totp\n",
    });
    for entry in entries.iter().filter(|entry| entry.is_login()) {
        let url = entry.urls.first().map(String::as_str).unwrap_or("");
        let mut notes = Zeroizing::new(entry.notes.clone());
        let mut line = |name: &str, value: &str| {
            if !notes.is_empty() {
                notes.push('\n');
            }
            for part in [name, ": ", value] {
                notes.push_str(part);
            }
        };
        if entry.urls.len() > 1 {
            line("Other sites", &entry.urls[1..].join(", "));
        }
        for field in &entry.fields {
            line(if field.name.is_empty() { &field.id } else { &field.name }, &field.value);
        }
        out.push_str(&Zeroizing::new(row([&entry.title, url, &entry.username, &entry.password, &notes, &entry.totp])));
    }
    out
}

#[cfg(test)]
mod csv_tests {
    use super::*;

    const KEY: &str = "HXDMVJECJJWSRB3HWIZR4IFUGFTMXBOZ";

    #[test]
    fn a_csv_has_the_logins_with_their_fields_and_nothing_else() {
        let entries = [
            Entry { title: "Mail".into(), password: "pw".into(), notes: "mine".into(), fields: vec![Field::named("PIN", "1234", true)], ..Entry::default() },
            Entry { kind: "card".into(), title: "Bank".into(), fields: vec![Field::own("card.number", "4111111111111111")], ..Entry::default() },
        ];
        let csv = csv(&entries, CsvLayout::Browser);
        assert!(csv.contains("\"mine\nPIN: 1234\""), "{csv}");
        assert!(!csv.contains("Bank") && !csv.contains("4111"), "{csv}");
    }

    #[test]
    fn a_csv_quotes_and_keeps_extra_sites() {
        let entry = Entry {
            title: "Git\"Hub".into(),
            username: "me".into(),
            password: "a,b".into(),
            urls: vec!["https://github.com".into(), "https://gist.github.com".into()],
            totp: "otpauth://totp/x?secret=ABC".into(),
            ..Default::default()
        };
        let mut secret = entry.clone();
        secret.totp = KEY.into();
        let browser = csv(&[secret], CsvLayout::Browser);
        let back = &parse(&browser).unwrap().entries[0];
        assert_eq!((back.title.as_str(), back.password.as_str(), back.urls.len()), ("Git\"Hub", "a,b", 1), "what it writes, it reads");
        assert!(!back.totp.is_empty());
        let csv = csv(&[entry], CsvLayout::Apple);
        assert!(csv.starts_with("Title,URL,Username,Password,Notes,OTPAuth\n"));
        assert!(csv.contains("\"Git\"\"Hub\",\"https://github.com\",\"me\",\"a,b\",\"Other sites: https://gist.github.com\",\"otpauth://totp/x?secret=ABC\""));
    }
}
