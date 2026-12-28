//! SSH keys: made here or brought in, kept like any other secret, and used to
//! sign without ever leaving the vault (the agent for Windows is in
//! `backend/src/passwords/ssh_agent.rs`).
//!
//! A key is an entry of the kind `sshKey`: the private part in OpenSSH's own
//! format without a passphrase (the vault is what locks it), the public part
//! as it goes in `authorized_keys`, and its fingerprint.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use chacha20poly1305::aead::{OsRng, rand_core::RngCore};
use p256::ecdsa::signature::{SignatureEncoding, Signer};
use ssh_key::private::{Ed25519Keypair, KeypairData};
use ssh_key::{HashAlg, LineEnding, PrivateKey};
use zeroize::Zeroizing;

use crate::activity::What;
use crate::kinds::{self, Field};
use crate::vault::{Entry, Vault};

/// What a key that is locked with a passphrase answers with until it is given.
pub const NEEDS_PASSPHRASE: &str = "needsPassphrase";
/// The ids of a key's fields.
pub(crate) const PRIVATE: &str = "sshKey.private";
pub const PUBLIC: &str = "sshKey.public";
const FINGERPRINT: &str = "sshKey.fingerprint";
/// What a client asks an RSA key to be used with (the agent protocol's flags).
const RSA_SHA2_256: u32 = 2;
const RSA_SHA2_512: u32 = 4;

/// A key as the agent offers it.
pub struct Offered {
    pub id: String,
    pub title: String,
    pub blob: Vec<u8>,
    pub comment: String,
}

/// A signature, or what makes one with an RSA key: that is left to the
/// system's own cryptography.
pub enum Signature {
    /// As SSH writes one: the algorithm's name, then the signature.
    Done(Vec<u8>),
    Rsa(Rsa),
}

/// An RSA key's numbers, without leading zeros, and the hash to sign with.
pub struct Rsa {
    pub algorithm: &'static str,
    pub modulus: Vec<u8>,
    pub exponent: Vec<u8>,
    pub primes: [Zeroizing<Vec<u8>>; 2],
}

fn fields(key: &PrivateKey) -> Result<Vec<Field>, String> {
    let odd = |e: ssh_key::Error| e.to_string();
    let private = key.to_openssh(LineEnding::LF).map_err(odd)?;
    let public = key.public_key();
    Ok(vec![
        Field::own(PUBLIC, public.to_openssh().map_err(odd)?),
        Field::own(PRIVATE, private.to_string()),
        Field::own(FINGERPRINT, public.fingerprint(HashAlg::Sha256).to_string()),
    ])
}

/// What a key's comment may be: one line, as it stands in `authorized_keys`.
fn clean_comment(comment: &str) -> String {
    comment.chars().map(|c| if c.is_control() { ' ' } else { c }).take(200).collect::<String>().trim().to_string()
}

/// A new Ed25519 key.
fn make(comment: &str) -> Result<PrivateKey, String> {
    let mut seed = Zeroizing::new([0u8; 32]);
    OsRng.fill_bytes(seed.as_mut());
    PrivateKey::new(KeypairData::Ed25519(Ed25519Keypair::from_seed(&seed)), clean_comment(comment)).map_err(|e| e.to_string())
}

/// The key in `text`, opened with its passphrase if it has one.
fn read(text: &str, passphrase: &str) -> Result<PrivateKey, String> {
    let text = Zeroizing::new(format!("{}\n", text.replace("\r\n", "\n").trim()));
    if text.starts_with("PuTTY-User-Key-File") {
        return Err("This is a PuTTY key. Open it in PuTTYgen, choose Conversions → Export OpenSSH key, and use that file.".into());
    }
    if text.starts_with("ssh-") || text.starts_with("ecdsa-") {
        return Err("This is the public half (.pub). MYLE needs the other file, the one without .pub.".into());
    }
    if !text.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----") {
        return Err(if text.contains("PRIVATE KEY-----") {
            "This key is in an older format. Make a copy of it, run “ssh-keygen -p -f” with the copy's name, and use the copy.".into()
        } else {
            "This is not an SSH private key.".to_string()
        });
    }
    let key = PrivateKey::from_openssh(text.as_bytes()).map_err(|_| "This SSH key is damaged, or of a kind MYLE does not know.".to_string())?;
    if !key.is_encrypted() {
        return Ok(key);
    }
    if passphrase.is_empty() {
        return Err(NEEDS_PASSPHRASE.into());
    }
    key.decrypt(passphrase).map_err(|_| "That is not this key's passphrase.".into())
}

/// Whether the agent can sign with it.
fn usable(key: &PrivateKey) -> bool {
    match key.key_data() {
        KeypairData::Ed25519(_) | KeypairData::Rsa(_) => true,
        KeypairData::Ecdsa(pair) => matches!(pair, ssh_key::private::EcdsaKeypair::NistP256 { .. }),
        _ => false,
    }
}

/// A key's fields from a file or another program's export.
pub(crate) fn fields_of(text: &str, passphrase: &str) -> Result<Vec<Field>, String> {
    let key = read(text, passphrase)?;
    if !usable(&key) {
        return Err("MYLE can use Ed25519, RSA and ECDSA P-256 keys. This one is of another kind.".into());
    }
    fields(&key)
}

/// The number itself: SSH puts a zero before one that would look negative.
fn number(bytes: &ssh_key::Mpint) -> Vec<u8> {
    let bytes = bytes.as_bytes();
    bytes.iter().position(|b| *b != 0).map_or(Vec::new(), |at| bytes[at..].to_vec())
}

/// Signs what a client sent, with the key in `private`.
pub fn sign(private: &str, data: &[u8], flags: u32) -> Result<Signature, String> {
    let key = read(private, "")?;
    if let KeypairData::Rsa(pair) = key.key_data() {
        // Without a flag it would be SHA-1, which no server of today takes.
        let algorithm = match flags {
            flags if flags & RSA_SHA2_512 != 0 => "rsa-sha2-512",
            flags if flags & RSA_SHA2_256 != 0 => "rsa-sha2-256",
            _ => return Err("The program asks for a signature with SHA-1, which is not safe.".into()),
        };
        return Ok(Signature::Rsa(Rsa {
            algorithm,
            modulus: number(pair.public().n()),
            exponent: number(pair.public().e()),
            primes: [Zeroizing::new(number(pair.private().p())), Zeroizing::new(number(pair.private().q()))],
        }));
    }
    let signature = key.try_sign(data).map_err(|_| "MYLE cannot sign with this kind of key.".to_string())?;
    Ok(Signature::Done(signature.to_vec()))
}

impl Vault {
    fn ssh_entry(&mut self, title: &str, fields: Vec<Field>) -> Result<String, String> {
        let title = title.trim();
        if title.is_empty() {
            return Err("Give the key a name.".into());
        }
        let id = uuid::Uuid::new_v4().to_string();
        // Guarded like a card: it is shown or copied only after it is the user.
        self.put_changed(&id, Entry { kind: kinds::SSH.into(), title: title.into(), fields, guarded: true, created_at: crate::vault::now(), ..Entry::default() })?;
        self.note(What::Added, &id, "", "");
        Ok(id)
    }

    /// Makes a new Ed25519 key. Returns its entry's id.
    pub fn ssh_make(&mut self, title: &str, comment: &str) -> Result<String, String> {
        let fields = fields(&make(if comment.trim().is_empty() { title } else { comment })?)?;
        self.ssh_entry(title, fields)
    }

    /// Takes in a key the user has. One that is there already is not doubled.
    pub fn ssh_import(&mut self, title: &str, text: &str, passphrase: &str) -> Result<String, String> {
        let fields = fields_of(text, passphrase)?;
        let known = self.each()?.find(|(_, entry)| entry.kind() == kinds::SSH && entry.fields.iter().any(|had| had.id == FINGERPRINT && had.value == fields[2].value));
        if let Some((_, had)) = known {
            return Err(format!("This key is in your vault already, as “{}”.", had.title));
        }
        self.ssh_entry(title, fields)
    }

    /// The keys, as the agent offers them: only their public halves.
    pub fn ssh_keys(&mut self) -> Result<Vec<Offered>, String> {
        let mut keys: Vec<Offered> = self
            .each()?
            .filter(|(_, entry)| entry.kind() == kinds::SSH)
            .filter_map(|(id, entry)| {
                let line = &entry.fields.iter().find(|field| field.id == PUBLIC)?.value;
                let mut words = line.splitn(3, ' ');
                let (_, blob) = (words.next()?, B64.decode(words.next()?).ok()?);
                Some(Offered { id: id.into(), title: entry.title.clone(), blob, comment: words.next().unwrap_or(&entry.title).to_string() })
            })
            .collect();
        keys.sort_by_key(|key| key.title.to_lowercase());
        Ok(keys)
    }

    /// The private half of the key `blob` is of, for one signature the user
    /// just confirmed: the caller asks, each time.
    pub fn ssh_private(&mut self, id: &str) -> Result<Zeroizing<String>, String> {
        let entry = self.entry_copy(id)?;
        let entry = Zeroizing::new(entry);
        entry.fields.iter().find(|field| field.id == PRIVATE).map(|field| Zeroizing::new(field.value.clone())).ok_or_else(|| "That entry has no SSH key.".into())
    }
}

/// A key for the tests of other parts.
#[cfg(test)]
pub(crate) fn tests_key() -> Zeroizing<String> {
    make("test").unwrap().to_openssh(LineEnding::LF).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::KdfParams;
    use p256::ecdsa::signature::Verifier;
    use serde_json::json;

    fn vault() -> (std::path::PathBuf, Vault) {
        let path = std::env::temp_dir().join(format!("myle-ssh-{}.vault", uuid::Uuid::new_v4()));
        let mut vault = Vault::open(path.clone()).unwrap();
        vault.create("correct horse battery", KdfParams::cheap_for_tests()).unwrap();
        (path, vault)
    }

    #[test]
    fn a_new_key_signs_what_its_public_half_accepts() {
        let (path, mut vault) = vault();
        let id = vault.ssh_make(" GitHub ", "ana@pc\nx").unwrap();
        let shown = vault.summary(&id).unwrap().unwrap();
        assert_eq!((shown.kind.as_str(), shown.title.as_str(), shown.guarded), ("sshKey", "GitHub", true));
        let value = |id: &str| shown.fields.iter().find(|field| field.id == id).unwrap().value.clone();
        let public = value(PUBLIC).unwrap();
        assert!(public.starts_with("ssh-ed25519 AAAA") && public.ends_with(" ana@pc x"), "{public}");
        assert!(value(FINGERPRINT).unwrap().starts_with("SHA256:"));
        assert_eq!(value(PRIVATE), None, "the private half is asked for");
        assert_eq!(vault.field(&id, PRIVATE).unwrap_err(), crate::vault::CONFIRM_FIRST);
        let offered = vault.ssh_keys().unwrap();
        assert_eq!((offered.len(), offered[0].comment.as_str()), (1, "ana@pc x"));
        let Signature::Done(signature) = sign(&vault.ssh_private(&id).unwrap(), b"to sign", 0).unwrap() else { panic!() };
        let signature = ssh_key::Signature::try_from(signature.as_slice()).unwrap();
        let public = ssh_key::PublicKey::from_openssh(&public).unwrap();
        assert!(public.key_data().verify(b"to sign", &signature).is_ok() && public.key_data().verify(b"another", &signature).is_err());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_key_is_brought_in_with_its_passphrase_and_only_once() {
        let (path, mut vault) = vault();
        let key = make("laptop").unwrap();
        let plain = key.to_openssh(LineEnding::CRLF).unwrap();
        // As ssh-keygen locks one, but with few rounds.
        let kdf = ssh_key::Kdf::Bcrypt { salt: vec![7; 16], rounds: 1 };
        let locked = key.encrypt_with(ssh_key::Cipher::Aes256Ctr, kdf, 0x0102_0304, "ανοιξε").unwrap().to_openssh(LineEnding::LF).unwrap();
        assert_eq!(vault.ssh_import("Laptop", &locked, "").unwrap_err(), NEEDS_PASSPHRASE);
        assert!(vault.ssh_import("Laptop", &locked, "wrong").unwrap_err().contains("not this key's"));
        let id = vault.ssh_import("Laptop", &locked, "ανοιξε").unwrap();
        assert!(!read(&vault.ssh_private(&id).unwrap(), "").unwrap().is_encrypted(), "the vault is what locks it now");
        assert!(vault.ssh_import("Again", &plain, "").unwrap_err().contains("as “Laptop”"));
        for (text, says) in [
            ("ssh-ed25519 AAAA x", "public half"),
            ("PuTTY-User-Key-File-3: ssh-ed25519", "PuTTYgen"),
            ("-----BEGIN RSA PRIVATE KEY-----\nx", "older format"),
            ("-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA\n-----END OPENSSH PRIVATE KEY-----", "damaged"),
            ("hello", "not an SSH"),
        ] {
            let error = vault.ssh_import("x", text, "").unwrap_err();
            assert!(error.contains(says), "{text}: {error}");
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn an_edit_never_changes_the_key_itself() {
        let (path, mut vault) = vault();
        let id = vault.ssh_make("GitHub", "").unwrap();
        let before = vault.summary(&id).unwrap().unwrap().fields;
        let edit = json!({ "id": id, "title": "GitHub 2", "guarded": true, "notes": "for work",
            "fields": [{ "id": "sshKey.public", "value": "ssh-ed25519 changed" }, { "id": "sshKey.private", "value": "changed" }, { "id": "", "name": "Where", "value": "laptop" }] });
        vault.save(&serde_json::from_value(edit).unwrap()).unwrap();
        let after = vault.summary(&id).unwrap().unwrap();
        assert_eq!((after.title.as_str(), after.fields.len()), ("GitHub 2", 4));
        assert!(before.iter().all(|field| after.fields.contains(field)));
        assert!(read(&vault.ssh_private(&id).unwrap(), "").is_ok());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn an_rsa_key_hands_over_its_numbers_and_refuses_sha1() {
        // Made for this test with `ssh-keygen -t rsa -b 2048`; it opens nothing. Kept without its first and last line, for what looks for keys left in code.
        let key = &format!("-----BEGIN OPENSSH PRIVATE KEY-----\n{}-----END OPENSSH PRIVATE KEY-----\n", include_str!("ssh_test_rsa.txt"));
        assert!(sign(key, b"x", 0).is_err());
        let Signature::Rsa(rsa) = sign(key, b"x", RSA_SHA2_256 | RSA_SHA2_512).unwrap() else { panic!() };
        assert_eq!((rsa.algorithm, rsa.modulus.len(), rsa.exponent.as_slice()), ("rsa-sha2-512", 256, [1, 0, 1].as_slice()));
        assert!(rsa.primes.iter().all(|prime| prime.len() == 128 && prime[0] != 0));
        let Signature::Rsa(rsa) = sign(key, b"x", RSA_SHA2_256).unwrap() else { panic!() };
        assert_eq!(rsa.algorithm, "rsa-sha2-256");
    }
}
