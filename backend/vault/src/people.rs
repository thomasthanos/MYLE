//! Other people: the keys a person is known by, handing a key over to one,
//! and how two people come to know each other's keys through an account that
//! neither trusts.
//!
//! A person has two P-256 key pairs, made the first time they share: one that
//! others lock keys to (HPKE, RFC 9180), and one they sign with (ECDSA). The
//! private halves lie in their own vault, sealed and synced like the rest of
//! it. The account never says whose key is whose: keys go from one person to
//! the other inside an invitation, sealed with a secret that only its code
//! holds.
//!
//! Whoever reads the code on its way could still use it first. So both screens
//! show the same six words, made from both people's keys and from something
//! new each side adds, and nothing is handed over until the user has said they
//! are the same. What is new on the invited side is seen only once the other
//! side's keys are fixed: without it, two made-up keys that give both screens
//! the same words could be looked for beforehand, in about 2^39 tries instead
//! of 2^77.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use hkdf::Hkdf;
use hpke::aead::ChaCha20Poly1305;
use hpke::kdf::HkdfSha256;
use hpke::kem::DhP256HkdfSha256;
use hpke::{Deserializable, Kem, OpModeR, OpModeS, Serializable};
use p256::ecdsa::signature::{Signer, Verifier};
use p256::ecdsa::{Signature, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, Sha512};
use zeroize::Zeroizing;

use crate::crypto::{self, Key};
use crate::generator;

type LockKey = <DhP256HkdfSha256 as Kem>::PrivateKey;
type OpenKey = <DhP256HkdfSha256 as Kem>::PublicKey;
type Handed = <DhP256HkdfSha256 as Kem>::EncappedKey;

const HANDED: &str = "h1";
/// The first letters of an invitation's code.
const CODE: &str = "MYLE";
/// The code's own characters: 128 bits, and one that tells a typo.
const SYMBOLS: usize = 27;
const WORDS: usize = 6;
/// The longest name kept of anyone.
const NAME: usize = 60;

/// Several texts as one that no other several could give.
pub(crate) fn framed(parts: &[&str]) -> String {
    serde_json::to_string(parts).expect("texts always serialize")
}

fn random<const N: usize>() -> [u8; N] {
    use chacha20poly1305::aead::{OsRng, rand_core::RngCore};
    let mut bytes = [0u8; N];
    OsRng.fill_bytes(&mut bytes);
    bytes
}

/// What others know a person by.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Card {
    /// The account's id.
    pub id: String,
    pub name: String,
    /// What keys are locked to for them.
    lock: String,
    /// What their signatures are checked with.
    sign: String,
}

impl Card {
    fn lock_key(&self) -> Result<OpenKey, String> {
        let bytes = B64.decode(&self.lock).map_err(|_| "A person's key is damaged.".to_string())?;
        OpenKey::from_bytes(&bytes).map_err(|_| "A person's key is damaged.".into())
    }

    /// Both keys are what they should be: points on the curve.
    pub(crate) fn check(&self) -> Result<(), String> {
        self.lock_key()?;
        self.sign_key()?;
        if uuid::Uuid::parse_str(&self.id).is_err() { Err("A person's card is damaged.".into()) } else { Ok(()) }
    }

    fn sign_key(&self) -> Result<VerifyingKey, String> {
        let bytes = B64.decode(&self.sign).map_err(|_| "A person's key is damaged.".to_string())?;
        VerifyingKey::from_sec1_bytes(&bytes).map_err(|_| "A person's key is damaged.".into())
    }

    /// The same keys, whatever the person is called by now.
    pub(crate) fn same_keys(&self, other: &Self) -> bool {
        self.id == other.id && self.lock == other.lock && self.sign == other.sign
    }

    /// Locks `plain` so that only this person opens it. `about` says what it is
    /// for: it opens for nothing else.
    pub(crate) fn hand(&self, about: &str, plain: &[u8]) -> Result<String, String> {
        let (handed, sealed) = hpke::single_shot_seal::<ChaCha20Poly1305, HkdfSha256, DhP256HkdfSha256>(&OpModeS::Base, &self.lock_key()?, b"myle-hand|v1", plain, about.as_bytes())
            .map_err(|_| "Encryption failed.".to_string())?;
        Ok(format!("{HANDED}.{}.{}", B64.encode(handed.to_bytes()), B64.encode(sealed)))
    }

    /// Whether this person signed `text`.
    pub(crate) fn signed(&self, text: &str, signature: &str) -> bool {
        let Ok(bytes) = B64.decode(signature) else { return false };
        let (Ok(key), Ok(signature)) = (self.sign_key(), Signature::from_slice(&bytes)) else { return false };
        key.verify(text.as_bytes(), &signature).is_ok()
    }

    fn texts(&self) -> [&str; 4] {
        [&self.id, &self.name, &self.lock, &self.sign]
    }
}

/// A person's own two keys.
#[derive(Clone)]
pub struct Person {
    lock: Zeroizing<Vec<u8>>,
    /// Wipes itself when dropped.
    sign: SigningKey,
}

#[derive(Deserialize, Serialize)]
struct Kept {
    lock: Zeroizing<String>,
    sign: Zeroizing<String>,
}

impl Person {
    pub(crate) fn new() -> Result<Self, String> {
        let (lock, _) = DhP256HkdfSha256::gen_keypair();
        // One in 2^32 draws is no key of the curve: drawn again.
        let sign = (0..8).find_map(|_| SigningKey::from_slice(Zeroizing::new(random::<32>()).as_slice()).ok()).ok_or("A key could not be made.")?;
        Ok(Self { lock: Zeroizing::new(lock.to_bytes().to_vec()), sign })
    }

    /// For the vault, which keeps it sealed.
    pub(crate) fn to_text(&self) -> Result<Zeroizing<String>, String> {
        let kept = Kept { lock: Zeroizing::new(B64.encode(&*self.lock)), sign: Zeroizing::new(B64.encode(Zeroizing::new(self.sign.to_bytes()))) };
        serde_json::to_string(&kept).map(Zeroizing::new).map_err(|e| e.to_string())
    }

    pub(crate) fn from_text(text: &str) -> Result<Self, String> {
        let damaged = || "Your sharing keys are damaged.".to_string();
        let kept: Kept = serde_json::from_str(text).map_err(|_| damaged())?;
        let lock = Zeroizing::new(B64.decode(&*kept.lock).map_err(|_| damaged())?);
        let sign = Zeroizing::new(B64.decode(&*kept.sign).map_err(|_| damaged())?);
        LockKey::from_bytes(&lock).map_err(|_| damaged())?;
        Ok(Self { lock, sign: SigningKey::from_slice(&sign).map_err(|_| damaged())? })
    }

    /// What others are to know this person by.
    pub(crate) fn card(&self, id: &str, name: &str) -> Result<Card, String> {
        let lock = LockKey::from_bytes(&self.lock).map_err(|_| "Your sharing keys are damaged.".to_string())?;
        Ok(Card {
            id: id.into(),
            name: clean_name(name),
            lock: B64.encode(DhP256HkdfSha256::sk_to_pk(&lock).to_bytes()),
            sign: B64.encode(self.sign.verifying_key().to_sec1_point(false).as_bytes()),
        })
    }

    /// Opens what was locked to this person, for just that (`Card::hand`).
    pub(crate) fn take(&self, about: &str, handed: &str) -> Result<Zeroizing<Vec<u8>>, String> {
        let wrong = || "This was not made for you, or it was changed.".to_string();
        let mut parts = handed.splitn(3, '.');
        let (Some(HANDED), Some(key), Some(sealed)) = (parts.next(), parts.next(), parts.next()) else { return Err(wrong()) };
        let (key, sealed) = (B64.decode(key).map_err(|_| wrong())?, B64.decode(sealed).map_err(|_| wrong())?);
        let (lock, key) = (LockKey::from_bytes(&self.lock).map_err(|_| wrong())?, Handed::from_bytes(&key).map_err(|_| wrong())?);
        hpke::single_shot_open::<ChaCha20Poly1305, HkdfSha256, DhP256HkdfSha256>(&OpModeR::Base, &lock, &key, b"myle-hand|v1", &sealed, about.as_bytes())
            .map(Zeroizing::new)
            .map_err(|_| wrong())
    }

    pub(crate) fn sign(&self, text: &str) -> String {
        let signature: Signature = self.sign.sign(text.as_bytes());
        B64.encode(signature.to_bytes())
    }
}

/// A name as it is shown: one line, not too long, and nothing in it that turns
/// the text around it.
pub(crate) fn clean_name(name: &str) -> String {
    let shown = |c: &char| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}');
    let name: String = name.chars().filter(shown).take(NAME).collect();
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() { "Someone".into() } else { name }
}

/// What an invitation is to.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Purpose {
    /// `space` (a shared vault) or `emergency`.
    pub kind: String,
    /// The shared vault's id, or the emergency contact's.
    pub id: String,
    /// The shared vault's name.
    pub name: String,
    /// What the invited person may do there.
    pub role: String,
    /// How many days they wait, for an emergency.
    pub days: u32,
}

/// What the one who invites says, sealed for whoever has the code.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Offer {
    pub purpose: Purpose,
    pub from: Card,
    fresh: String,
}

/// What the invited person answers.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Answer {
    pub card: Card,
    fresh: String,
}

/// An invitation's secret: all that its code holds. Its place in the account
/// and the keys of both messages come from it, one way.
pub(crate) struct Secret(Zeroizing<[u8; 16]>);

impl Secret {
    pub fn new() -> Self {
        Self(Zeroizing::new(random()))
    }

    fn derived<const N: usize>(&self, what: &str) -> Zeroizing<[u8; N]> {
        let mut out = Zeroizing::new([0u8; N]);
        Hkdf::<Sha256>::new(Some(b"myle-invite|v1"), self.0.as_slice()).expand(what.as_bytes(), out.as_mut()).expect("a short output");
        out
    }

    /// Where the account keeps the invitation.
    pub fn id(&self) -> String {
        uuid::Builder::from_random_bytes(*self.derived::<16>("id")).into_uuid().to_string()
    }

    fn key(&self, what: &str) -> Key {
        Key::from_slice(self.derived::<32>(what).as_slice()).expect("32 bytes")
    }

    /// `MYLE-XXXXXXXXX-XXXXXXXXX-XXXXXXXXX`.
    pub fn code(&self) -> Zeroizing<String> {
        let mut symbols = crypto::to_symbols(self.0.as_slice());
        symbols.push(check_symbol(&symbols));
        let groups: Vec<&str> = (0..3).map(|at| &symbols[at * 9..(at + 1) * 9]).collect();
        Zeroizing::new(format!("{CODE}-{}", groups.join("-")))
    }

    pub fn from_code(code: &str) -> Result<Self, String> {
        const WRONG: &str = "That is not an invitation code. Copy all of it, from MYLE- to its end.";
        let plain: Zeroizing<String> = Zeroizing::new(code.chars().filter(|c| !c.is_whitespace() && *c != '-').map(|c| c.to_ascii_uppercase()).collect());
        let symbols: Zeroizing<String> = Zeroizing::new(plain.strip_prefix(CODE).ok_or(WRONG)?.chars().map(crypto::meant_symbol).collect());
        if symbols.len() != SYMBOLS || !symbols.is_ascii() {
            return Err(WRONG.into());
        }
        let (body, check) = symbols.split_at(SYMBOLS - 1);
        if !check.starts_with(check_symbol(body)) {
            return Err("There is a typo in that code. Copy and paste it instead of typing it.".into());
        }
        let bytes = Zeroizing::new(crypto::from_symbols(body).ok_or(WRONG)?);
        Ok(Self(Zeroizing::new(bytes.get(..16).and_then(|bytes| bytes.try_into().ok()).ok_or(WRONG)?)))
    }

    pub fn seal_offer(&self, purpose: Purpose, from: Card) -> Result<(Offer, String), String> {
        let purpose = Purpose { name: clean_name(&purpose.name), ..purpose };
        let offer = Offer { purpose, from, fresh: B64.encode(random::<32>()) };
        let plain = serde_json::to_vec(&offer).map_err(|e| e.to_string())?;
        let sealed = crypto::seal(&self.key("offer"), &framed(&["myle-invite-offer|v1", &self.id()]), &plain)?;
        Ok((offer, sealed))
    }

    pub fn open_offer(&self, sealed: &str) -> Result<Offer, String> {
        let plain = crypto::open(&self.key("offer"), &framed(&["myle-invite-offer|v1", &self.id()]), sealed).map_err(|_| "This invitation was changed on its way.".to_string())?;
        let mut offer: Offer = serde_json::from_slice(&plain).map_err(|_| "This invitation is from a newer MYLE. Update yours.".to_string())?;
        offer.from.check()?;
        (offer.from.name, offer.purpose.name) = (clean_name(&offer.from.name), clean_name(&offer.purpose.name));
        Ok(offer)
    }

    /// Bound to the very offer it answers.
    fn answer_about(&self, offer: &Offer) -> Result<String, String> {
        let offer = serde_json::to_vec(offer).map_err(|e| e.to_string())?;
        Ok(framed(&["myle-invite-answer|v1", &self.id(), &B64.encode(Sha256::digest(&offer))]))
    }

    pub fn seal_answer(&self, offer: &Offer, card: Card) -> Result<(Answer, String), String> {
        let answer = Answer { card, fresh: B64.encode(random::<32>()) };
        let plain = serde_json::to_vec(&answer).map_err(|e| e.to_string())?;
        let sealed = crypto::seal(&self.key("answer"), &self.answer_about(offer)?, &plain)?;
        Ok((answer, sealed))
    }

    /// `by`: whose account the answer came from. Their card has to say the same.
    pub fn open_answer(&self, offer: &Offer, by: &str, sealed: &str) -> Result<Answer, String> {
        let wrong = || "The answer to this invitation was changed on its way.".to_string();
        let plain = crypto::open(&self.key("answer"), &self.answer_about(offer)?, sealed).map_err(|_| wrong())?;
        let mut answer: Answer = serde_json::from_slice(&plain).map_err(|_| wrong())?;
        answer.card.check()?;
        if answer.card.id != by || answer.card.id == offer.from.id {
            return Err(wrong());
        }
        answer.card.name = clean_name(&answer.card.name);
        Ok(answer)
    }

    /// The six words both screens show.
    pub fn words(&self, offer: &Offer, answer: &Answer) -> String {
        let (id, days) = (self.id(), offer.purpose.days.to_string());
        let purpose = &offer.purpose;
        let mut parts = vec!["myle-words|v1", &id, &purpose.kind, &purpose.id, &purpose.name, &purpose.role, &days];
        parts.extend(offer.from.texts());
        parts.push(&offer.fresh);
        parts.extend(answer.card.texts());
        parts.push(&answer.fresh);
        let digest = Sha512::digest(framed(&parts).as_bytes());
        // 64 bits for each word: which one is as good as even.
        let numbers = digest.as_chunks::<8>().0.iter().take(WORDS).map(|bytes| u64::from_be_bytes(*bytes));
        numbers.map(generator::word).collect::<Vec<_>>().join(" ")
    }

    pub fn to_text(&self) -> Zeroizing<String> {
        Zeroizing::new(B64.encode(self.0.as_slice()))
    }

    pub fn from_text(text: &str) -> Result<Self, String> {
        let bytes = Zeroizing::new(B64.decode(text).map_err(|_| "An invitation is damaged.".to_string())?);
        Ok(Self(Zeroizing::new(bytes.as_slice().try_into().map_err(|_| "An invitation is damaged.".to_string())?)))
    }
}

/// One more character, that is another one for nearly every typo.
fn check_symbol(symbols: &str) -> char {
    let first = Sha256::digest(framed(&["myle-invite-check|v1", symbols]).as_bytes())[0];
    crypto::to_symbols(&[first]).chars().next().expect("one byte gives two")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len()).step_by(2).map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap()).collect()
    }
    const ANA: &str = "11111111-1111-4111-8111-111111111111";
    const BEN: &str = "22222222-2222-4222-8222-222222222222";
    fn person(id: &str, name: &str) -> (Person, Card) {
        let person = Person::new().unwrap();
        let card = person.card(id, name).unwrap();
        (person, card)
    }
    fn purpose() -> Purpose {
        Purpose { kind: "space".into(), id: "s".into(), name: "Family".into(), role: "edit".into(), days: 0 }
    }

    /// The published values for DHKEM(P-256), HKDF-SHA256 and ChaCha20-Poly1305 in base mode (RFC 9180, A.5; `test-vectors.json` of the draft's repository).
    #[test]
    fn what_the_standard_gives_as_an_example_opens() {
        let lock = LockKey::from_bytes(&hex("a4d1c55836aa30f9b3fbb6ac98d338c877c2867dd3a77396d13f68d3ab150d3b")).unwrap();
        let public = "04a697bffde9405c992883c5c439d6cc358170b51af72812333b015621dc0f40bad9bb726f68a5c013806a790ec716ab8669f84f6b694596c2987cf35baba2a006";
        assert_eq!(DhP256HkdfSha256::sk_to_pk(&lock).to_bytes().to_vec(), hex(public));
        let handed = Handed::from_bytes(&hex("04c07836a0206e04e31d8ae99bfd549380b072a1b1b82e563c935c095827824fc1559eac6fb9e3c70cd3193968994e7fe9781aa103f5b50e934b5b2f387e381291")).unwrap();
        let (info, about) = (hex("4f6465206f6e2061204772656369616e2055726e"), hex("436f756e742d30"));
        let sealed = hex("6469c41c5c81d3aa85432531ecf6460ec945bde1eb428cb2fedf7a29f5a685b4ccb0d057f03ea2952a27bb458b");
        let opened = hpke::single_shot_open::<ChaCha20Poly1305, HkdfSha256, DhP256HkdfSha256>(&OpModeR::Base, &lock, &handed, &info, &sealed, &about).unwrap();
        assert_eq!(opened, b"Beauty is truth, truth beauty");
    }

    #[test]
    fn a_key_is_handed_to_one_person_for_one_thing() {
        let ((ana, card), (ben, _)) = (person(ANA, "Ana"), person(BEN, "Ben"));
        let handed = card.hand("the vault", b"a key").unwrap();
        assert_eq!(ana.take("the vault", &handed).unwrap().as_slice(), b"a key");
        assert!(ben.take("the vault", &handed).is_err(), "somebody else");
        assert!(ana.take("another vault", &handed).is_err(), "for something else");
        assert_ne!(card.hand("the vault", b"a key").unwrap(), handed, "never twice the same");
        for at in [3, 40, handed.len() - 3] {
            let mut changed = handed.clone().into_bytes();
            changed[at] = if changed[at] == b'A' { b'B' } else { b'A' };
            assert!(ana.take("the vault", &String::from_utf8(changed).unwrap()).is_err(), "{at}");
        }
        // Kept in the vault and read again, it is the same person.
        let again = Person::from_text(&ana.to_text().unwrap()).unwrap();
        assert_eq!(again.card(ANA, "Ana").unwrap(), card);
        assert_eq!(again.take("the vault", &handed).unwrap().as_slice(), b"a key");
    }

    #[test]
    fn a_signature_is_one_persons_over_one_text() {
        let ((ana, card), (ben, other)) = (person(ANA, "Ana"), person(BEN, "Ben"));
        let signature = ana.sign("text");
        assert!(card.signed("text", &signature));
        assert!(!card.signed("texts", &signature) && !other.signed("text", &signature) && !card.signed("text", &ben.sign("text")));
        assert!(!card.signed("text", "") && !card.signed("text", "AAAA"));
        assert_ne!(framed(&["a", "bc"]), framed(&["ab", "c"]), "texts never run into each other");
    }

    #[test]
    fn both_sides_of_an_invitation_know_the_same_keys_and_words() {
        let ((_, ana), (_, ben)) = (person(ANA, "Ana"), person(BEN, "Ben"));
        let secret = Secret::new();
        let (offer, sealed) = secret.seal_offer(purpose(), ana.clone()).unwrap();
        // The other side, from the code alone.
        let code = secret.code();
        assert!(code.starts_with("MYLE-") && code.len() == 34, "{}", *code);
        let theirs = Secret::from_code(&format!(" {} ", code.to_lowercase())).unwrap();
        assert_eq!(theirs.id(), secret.id());
        let seen = theirs.open_offer(&sealed).unwrap();
        assert_eq!((&seen, &seen.from), (&offer, &ana));
        let (answer, sent) = theirs.seal_answer(&seen, ben.clone()).unwrap();
        let got = secret.open_answer(&offer, BEN, &sent).unwrap();
        assert_eq!(got.card, ben);
        let words = secret.words(&offer, &got);
        assert_eq!((words.split(' ').count(), &words), (6, &theirs.words(&seen, &answer)));
        // Kept by the one who invites until it is answered.
        let kept = Secret::from_text(&secret.to_text()).unwrap();
        assert_eq!(*kept.code(), *code);
    }

    #[test]
    fn the_account_cannot_put_other_keys_in_an_invitation() {
        let ((_, ana), (_, ben), (_, eve)) = (person(ANA, "Ana"), person(BEN, "Ben"), person(BEN, "Ben"));
        let (secret, evil) = (Secret::new(), Secret::new());
        let (offer, sealed) = secret.seal_offer(purpose(), ana.clone()).unwrap();
        // Without the code nothing opens, and nothing it makes opens for those who have it.
        assert!(evil.open_offer(&sealed).is_err());
        let (_, forged) = evil.seal_offer(purpose(), eve.clone()).unwrap();
        assert!(secret.open_offer(&forged).is_err());
        let (_, forged) = evil.seal_answer(&offer, eve.clone()).unwrap();
        assert!(secret.open_answer(&offer, BEN, &forged).is_err());
        // Someone who has read the code can answer first, or stand in between: the words differ.
        let (real, sent) = secret.seal_answer(&offer, ben.clone()).unwrap();
        let (fake, first) = secret.seal_answer(&offer, eve.clone()).unwrap();
        let seen = secret.open_answer(&offer, BEN, &first).unwrap();
        assert_ne!(secret.words(&offer, &seen), secret.words(&offer, &real));
        let (between, _) = secret.seal_offer(purpose(), eve).unwrap();
        assert_ne!(secret.words(&between, &real), secret.words(&offer, &fake));
        assert!(secret.open_answer(&between, BEN, &sent).is_err(), "an answer is to one offer");
        // The same person answering again gives other words: they cannot be looked for beforehand.
        let (again, _) = secret.seal_answer(&offer, ben).unwrap();
        assert_ne!(secret.words(&offer, &again), secret.words(&offer, &real));
        // An answer from another account than its card says, or from oneself.
        assert!(secret.open_answer(&offer, ANA, &sent).is_err());
        let (_, own) = secret.seal_answer(&offer, ana).unwrap();
        assert!(secret.open_answer(&offer, ANA, &own).is_err());
    }

    #[test]
    fn a_code_with_a_typo_is_told_and_names_are_plain() {
        let code = Secret::new().code().to_string();
        let mut wrong = 0;
        for at in 5..code.len() {
            let mut typo = code.clone().into_bytes();
            if typo[at] == b'-' {
                continue;
            }
            typo[at] = if typo[at] == b'7' { b'8' } else { b'7' };
            wrong += usize::from(Secret::from_code(&String::from_utf8(typo).unwrap()).is_err());
        }
        assert!(wrong >= 20, "{wrong} of 27");
        for bad in ["", "MYLE-", &code[5..], &code[..30], &format!("{code}A"), "MYLE-ééééééééé-ééééééééé-ééééééééé"] {
            assert!(Secret::from_code(bad).is_err(), "{bad}");
        }
        assert_eq!(clean_name(" Ana\n\u{202e}  Maria\u{200b} "), "Ana Maria");
        assert_eq!((clean_name("\u{feff}").as_str(), clean_name(&"x".repeat(200)).len()), ("Someone", 60));
        assert!(Card { id: ANA.into(), name: "x".into(), lock: B64.encode([4u8; 65]), sign: B64.encode([4u8; 65]) }.check().is_err(), "no point of the curve");
    }
}
