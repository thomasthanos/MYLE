// Addresses: which host, which site, and which of them logins are for. Shared by the other parts of the background, which run in one scope.
const ext = globalThis.browser ?? globalThis.chrome;

function hostOf(value) {
  try {
    // Every leading "www.", as the app strips them.
    return new URL(value).hostname.replace(/^(www\.)+/, "");
  } catch {
    return "";
  }
}

/* The part of a host that one owner controls, by the Public Suffix List, as the app reckons it (`login.example.com` → `example.com`, `a.github.io` stays `a.github.io`, since each github.io name has its own owner). */
function siteOf(host) {
  const labels = host.toLowerCase().replace(/\.$/, "").split(".");
  if (labels.length < 2 || /^[\d.]+$/.test(host) || host.startsWith("[")) return host;
  const rules = globalThis.MYLE_PUBLIC_SUFFIXES;
  // The longest rule that fits wins; with none, the last label is the suffix.
  let suffix = 1;
  for (let i = 0; i < labels.length; i++) {
    const name = labels.slice(i).join(".");
    if (rules.has(`!${name}`)) {
      suffix = labels.length - i - 1;
      break;
    }
    if (rules.has(name) || (i + 1 < labels.length && rules.has(`*.${labels.slice(i + 1).join(".")}`))) {
      suffix = labels.length - i;
      break;
    }
  }
  return labels.length > suffix ? labels.slice(-suffix - 1).join(".") : host;
}

/** The same site: the same host, or hosts of one owner (login.example.com, example.com). */
function sameSite(a, b) {
  const ha = hostOf(a);
  const hb = hostOf(b);
  return !!ha && !!hb && (ha === hb || siteOf(ha) === siteOf(hb));
}

function allowedUrl(value) {
  try {
    const url = new URL(value);
    return url.protocol === "https:" ||
      (url.protocol === "http:" && ["localhost", "127.0.0.1"].includes(url.hostname));
  } catch {
    return false;
  }
}

const text = (value, max) => typeof value === "string" && value.length <= max;
const refused = { ok: false, error: "badRequest" };

// --- Remembered without names ------------------------------------------------------- What a locked or closed MYLE cannot say: the sites it has passkeys for, the sites it never asks about, and which accounts are saved. Kept as salted hashes, never the names.

const SALT = "passkeySalt";
/* The salt, read or made once: two first lookups at the same time must not make two salts (the list would then hold hashes no lookup matches). */
let saltOnce = null;

function salt() {
  saltOnce ??= (async () => {
    let value = (await ext.storage.local.get(SALT))[SALT];
    if (typeof value !== "string") {
      value = Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, "0")).join("");
      await ext.storage.local.set({ [SALT]: value });
    }
    return value;
  })().catch((error) => {
    saltOnce = null;
    throw error;
  });
  return saltOnce;
}

async function fingerprint(name) {
  const bytes = new TextEncoder().encode(`${await salt()}|${name.toLowerCase().replace(/\.$/, "")}`);
  const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  return Array.from(hash.slice(0, 16), (b) => b.toString(16).padStart(2, "0")).join("");
}

/* Changes to what is remembered run one after another, so none is lost to another read at the same time. */
let memoryQueue = Promise.resolve();
function changeMemory(change) {
  const run = memoryQueue.then(change, change);
  memoryQueue = run.catch(() => {});
  return run;
}

async function remembered(key) {
  const found = (await ext.storage.local.get(key))[key];
  return Array.isArray(found) ? found : [];
}

/** Adds `name` to the list under `key`, or takes it out. */
function remember(key, name, has) {
  return changeMemory(async () => {
    const mark = await fingerprint(name);
    const list = await remembered(key);
    const listed = list.includes(mark);
    if (has && !listed) await ext.storage.local.set({ [key]: [...list, mark].slice(-500) });
    if (!has && listed) await ext.storage.local.set({ [key]: list.filter((item) => item !== mark) });
  });
}

const PASSKEY_SITES = "passkeySites";
const NEVER_SITES = "neverSites";
const ACCOUNTS = "savedAccounts";

/** The accounts saved for the page's site, as MYLE just listed them. */
function rememberAccounts(url, logins) {
  const site = siteOf(hostOf(url));
  if (!site || !Array.isArray(logins)) return Promise.resolve();
  return changeMemory(async () => {
    const mark = await fingerprint(site);
    const names = await Promise.all(logins.slice(0, 40).filter((login) => login.username).map((login) => fingerprint(`${site}|${login.username}`)));
    const found = (await ext.storage.local.get(ACCOUNTS))[ACCOUNTS];
    const all = Array.isArray(found) ? found.filter((item) => item?.site !== mark) : [];
    if (names.length || all.length !== (found?.length ?? 0)) {
      await ext.storage.local.set({ [ACCOUNTS]: names.length ? [...all, { site: mark, names }].slice(-500) : all });
    }
  }).catch(() => {});
}

/** Whether `username` was saved for the page's site when MYLE last said. */
async function accountSaved(url, username) {
  const site = siteOf(hostOf(url));
  const found = (await ext.storage.local.get(ACCOUNTS))[ACCOUNTS];
  if (!username || !Array.isArray(found) || !found.length) return false;
  const [mark, name] = await Promise.all([fingerprint(site), fingerprint(`${site}|${username}`)]);
  return found.some((item) => item?.site === mark && item.names?.includes(name));
}
