// Opening what was sent from MYLE, with the ciphers every browser has. Each step is the other half of `backend/vault/src/share.rs`: the two change together (`scripts/tests/share-page.test.mjs`).

/** The account that keeps what was sent; the key is the one every visitor may have (backend/vault/src/account.rs). */
export const ACCOUNT = "https://oofcywdbmhmqpowmwykz.supabase.co";
export const VISITOR = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJpc3MiOiJzdXBhYmFzZSIsInJlZiI6Im9vZmN5d2RibWhtcXBvd213eWt6Iiwicm9sZSI6ImFub24iLCJpYXQiOjE3ODMwMDU5NTIsImV4cCI6MjA5ODU4MTk1Mn0.lu8JE-CfgcfPc3TaeDBFFu1nuwbihwtEgCr9wK0P9ps";
export const PASSWORD_ROUNDS = 600_000;

const utf8 = (text) => new TextEncoder().encode(text);
const fromBase64 = (text) => Uint8Array.from(atob(text.replace(/-/g, "+").replace(/_/g, "/")), (char) => char.charCodeAt(0));
const hex = (bytes) => Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");

/** `#<id>.<key>`, with `.p` after it when a password is asked for; null for anything else. */
export function readLink(hash) {
  const found = /^#([0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12})\.([\w-]{43})(\.p)?$/.exec(hash);
  return found && { id: found[1], key: fromBase64(found[2]), password: !!found[3] };
}

/** What opens it (`key`), and what the account wants to see first (`token`). */
export async function derive({ id, key }, password, rounds = PASSWORD_ROUNDS) {
  let from = key;
  if (password) {
    const typed = await crypto.subtle.importKey("raw", utf8(password), "PBKDF2", false, ["deriveBits"]);
    const stretched = new Uint8Array(await crypto.subtle.deriveBits({ name: "PBKDF2", hash: "SHA-256", salt: utf8(`myle-share|${id}`), iterations: rounds }, typed, 256));
    from = new Uint8Array([...key, ...stretched]);
  }
  const hkdf = await crypto.subtle.importKey("raw", from, "HKDF", false, ["deriveBits", "deriveKey"]);
  const made = (info) => ({ name: "HKDF", hash: "SHA-256", salt: utf8(id), info: utf8(info) });
  const [own, token] = await Promise.all([
    crypto.subtle.deriveKey(made("myle-share-key"), hkdf, { name: "AES-GCM", length: 256 }, false, ["decrypt"]),
    crypto.subtle.deriveBits(made("myle-share-token"), hkdf, 256),
  ]);
  return { key: own, token: hex(new Uint8Array(token)) };
}

/** What was sent: `{ title, parts: [{ name, value, hidden }], text }`. */
export async function decrypt(id, key, sealed) {
  const bytes = fromBase64(sealed);
  const plain = await crypto.subtle.decrypt({ name: "AES-GCM", iv: bytes.slice(0, 12), additionalData: utf8(`myle-share|1|${id}`) }, key, bytes.slice(12));
  const content = JSON.parse(new TextDecoder().decode(plain));
  const text = (value) => (typeof value === "string" ? value : "");
  return {
    title: text(content.title), text: text(content.text),
    parts: (Array.isArray(content.parts) ? content.parts : []).map((part) => ({ name: text(part?.name), value: text(part?.value), hidden: part?.hidden === true })),
  };
}

/** Asks the account for it: that counts as opening it once. */
export async function fetchSealed(id, token) {
  const response = await fetch(`${ACCOUNT}/rest/v1/rpc/share_open`, {
    method: "POST", referrerPolicy: "no-referrer", cache: "no-store",
    headers: { "Content-Type": "application/json", apikey: VISITOR, Authorization: `Bearer ${VISITOR}` },
    body: JSON.stringify({ p_id: id, p_token: token }),
  });
  if (!response.ok) throw new Error(`the account answered ${response.status}`);
  return response.json();
}
