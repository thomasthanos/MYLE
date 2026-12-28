// Offering to save. A login the user typed and sent is kept in the browser's memory (never on disk), under a random nonce, until a page of that site offers to save it. The page gets only the nonce and the names back, never the password, and "save" works only with the nonce of an offer it was shown.

/** A sent login waits this long for the next page, and then for a click. */
const WAIT_FOR_PAGE = 60_000;
const WAIT_FOR_CLICK = 3 * 60_000;
/* An offer shows on one page: again only on a page right after it (a sign-in that redirects once more), never on a reload or a later page. */
const SHOWN_GRACE = 5_000;
/** The user name of a two-step sign-in waits this long for its password. */
const STEP_KEPT = 10 * 60_000;

const pendingKey = (tabId) => `pending:${tabId}`;
const stepKey = (tabId) => `step:${tabId}`;
/* Sent logins still being checked with the app, by tab: a fast next page waits for them before it asks for an offer. */
const checking = new Map();
/** Saves waiting on an unlock; dismissing or replacing an offer cancels them. */
const saveWaits = new Map();

const inSession = async (key) => (await ext.storage.session.get(key))?.[key];

/** Until when `found` may still be used. */
const lastsUntil = (found) => (found.shownAt ? found.shownAt + WAIT_FOR_CLICK : found.at + WAIT_FOR_PAGE);

async function readPending(tabId) {
  const found = await inSession(pendingKey(tabId));
  if (!found) return null;
  if (Date.now() >= lastsUntil(found)) {
    await forgetPending(tabId);
    return null;
  }
  return found;
}

/* Kept, with an alarm for when it goes: the password does not stay in the browser's memory because no page asked for it again. */
async function keepPending(tabId, pending) {
  await ext.storage.session.set({ [pendingKey(tabId)]: pending });
  ext.alarms?.create(pendingKey(tabId), { when: lastsUntil(pending) + 500 });
}

async function forgetPending(tabId) {
  await ext.storage.session.remove(pendingKey(tabId));
  void ext.alarms?.clear(pendingKey(tabId));
}

ext.alarms?.onAlarm.addListener(({ name }) => {
  if (!name.startsWith("pending:")) return;
  // A tab's sent login, or its typed card (forms.js).
  const tabId = name.slice("pending:".length);
  // Shown meanwhile, it lasts longer than first set: then a later alarm is there for it.
  void readPending(tabId).then((found) => found && ext.alarms.create(name, { when: lastsUntil(found) + 500 }), () => {});
});

/** The first step of a two-step sign-in: its user name, for the password's step of the same site in this tab. */
async function keepStep(message, sender) {
  if (!text(message.username, 256) || !message.username.trim()) return refused;
  await ext.storage.session.set({ [stepKey(sender.tab.id)]: { site: siteOf(hostOf(sender.url)), username: message.username.trim(), at: Date.now() } });
  return { ok: true };
}

async function stepName(sender) {
  const found = await inSession(stepKey(sender.tab.id)).catch(() => null);
  return found && found.site === siteOf(hostOf(sender.url)) && Date.now() - found.at < STEP_KEPT ? found.username : "";
}

/** MYLE is there but cannot check now: the login is offered all the same, and saved once the vault is open. */
const CLOSED = ["notRunning", "hostExited"];

async function submitted(message, sender) {
  if (!text(message.username, 256) || !text(message.password, 512) || !message.password) return refused;
  const tabId = sender.tab.id;
  // What was sent before from this tab is over: a password typed wrong is not offered once the right one went through.
  saveWaits.delete(tabId);
  await forgetPending(tabId);
  const username = message.username || await stepName(sender);
  const login = { url: sender.url, username, password: message.password };
  const known = await ask({ type: "known", ...login });
  const closed = !known?.ok && CLOSED.includes(known?.error);
  const locked = closed || (!known?.ok && known?.error === "locked");
  if (known?.ok ? known.known || known.never === true : !locked) return { ok: true };
  if (locked && (await isNever(sender.url) || await accountSaved(sender.url, username))) return { ok: true };
  const logins = Array.isArray(known?.logins) ? known.logins : [];
  // Which one it is: the one with this user name; from a form that asks for none, the site's only one, or the one filled in this tab a moment ago.
  const filled = !username && logins.length && !known.into ? (await inSession(signedInKey(tabId)))?.id : null;
  const into = known?.into ?? logins.find((item) => item.id === filled)?.id ?? null;
  await keepPending(tabId, {
    ...login, logins, into, locked, closed,
    // An older MYLE says only that there is one to update.
    update: known?.update === true || into !== null,
    at: Date.now(),
    nonce: crypto.randomUUID(),
  });
  return { ok: true };
}

async function offer(sender) {
  await checking.get(sender.tab.id)?.catch(() => {});
  const found = await readPending(sender.tab.id);
  // An identity provider can redirect through another site before returning to the sign-in site: the offer waits for a page of that site.
  if (!found || !sameSite(found.url, sender.url)) return null;
  // Seen on a page that stayed (not a redirect), or long ago: said once.
  if (found.settled || (found.shownAt && Date.now() - found.shownAt > SHOWN_GRACE)) return null;
  if (!found.shownAt) {
    found.shownAt = Date.now();
    await keepPending(sender.tab.id, found);
  }
  return {
    nonce: found.nonce,
    username: found.username,
    logins: found.logins ?? [],
    into: found.into ?? null,
    update: found.update === true,
    locked: found.locked === true,
    closed: found.closed === true,
    site: hostOf(found.url),
    wait: Math.max(0, lastsUntil(found) - Date.now()),
  };
}

/** The page showing the offer stayed: it is not shown on another page. */
async function offerSettled(message, sender) {
  const found = await readPending(sender.tab.id);
  if (found?.nonce === message.nonce && !found.settled) {
    found.settled = true;
    await ext.storage.session.set({ [pendingKey(sender.tab.id)]: found });
  }
  return { ok: true };
}

/* The answer to an offer: `save`, `dismiss` or `never`. What the user changed on the card (the name, the user name, which login it goes into) comes with it; the address and the password are the ones that were sent. */
async function answerOffer(message, sender) {
  if (!text(message.nonce, 64)) return refused;
  const tabId = sender.tab.id;
  const found = await readPending(tabId);
  if (!found?.shownAt || found.nonce !== message.nonce || !sameSite(found.url, sender.url)) {
    return { ok: false, error: "expired" };
  }
  if (message.type !== "save") {
    saveWaits.delete(tabId);
    await forgetPending(tabId);
    if (message.type === "never") await neverAsk(found.url);
    return { ok: true };
  }
  const token = {};
  saveWaits.set(tabId, token);
  const stopped = () => saveWaits.get(tabId) !== token;
  const login = {
    url: found.url,
    username: text(message.username, 256) ? message.username : found.username,
    password: found.password,
    id: text(message.id, 100) && message.id ? message.id : null,
    title: text(message.title, 200) ? message.title : "",
    // A new login was chosen, with the site's own ones to choose from.
    fresh: !message.id && !found.locked,
  };
  let answer;
  try {
    answer = await ask({ type: "save", ...login });
    if (stopped()) return { ok: false, error: "expired" };
    if (answer?.error === "locked" || CLOSED.includes(answer?.error)) {
      // MYLE comes forward; the login is saved once the vault is open, only while the user still wants this offer saved.
      void openApp();
      if (!(await whenUnlocked(stopped))) return { ok: false, error: stopped() ? "expired" : "locked" };
      const known = await ask({ type: "known", url: login.url, username: login.username, password: login.password });
      if (stopped()) return { ok: false, error: "expired" };
      // Offered before MYLE could say which logins there are: it goes where it would have been put then.
      if (!login.id && found.locked && text(known?.into, 100)) login.id = known.into;
      answer = known?.ok && known.known ? { ok: true, already: true } : await ask({ type: "save", ...login });
    }
    if (stopped()) return { ok: false, error: "expired" };
    // Still not saved: the offer stays, to try again.
    if (!answer?.ok) return answer;
  } finally {
    if (!stopped()) saveWaits.delete(tabId);
  }
  await forgetPending(tabId);
  void forgetCounts();
  return { ok: true, already: answer.already === true, updated: answer.updated === true };
}

// --- "Never here" ----------------------------------------------------------------------- The sites whose logins MYLE never offers to save. The list is in the vault, sealed and synced like a login; here only its fingerprints, for when MYLE cannot say.

/** Sites told while MYLE could not take them, until it can (in the browser's memory). */
const NEVER_WAITING = "neverWaiting";

const isNever = async (url) => {
  const list = await remembered(NEVER_SITES).catch(() => []);
  return list.length > 0 && list.includes(await fingerprint(siteOf(hostOf(url))));
};

async function neverAsk(url) {
  const site = siteOf(hostOf(url));
  if (!site) return;
  await remember(NEVER_SITES, site, true);
  const kept = await ask({ type: "never", url });
  if (kept?.ok || kept?.error === "unknownType") return;
  const waiting = (await inSession(NEVER_WAITING)) ?? [];
  await ext.storage.session.set({ [NEVER_WAITING]: [...new Set([...waiting, url])].slice(-50) });
}

/** The list as MYLE has it, for the popup; and the fingerprints brought up to date with it. */
async function neverList() {
  const answer = await ask({ type: "neverList" });
  if (answer?.ok && Array.isArray(answer.sites)) {
    const marks = [];
    for (const site of answer.sites.slice(0, 500)) if (text(site, 253) && site) marks.push(await fingerprint(site));
    await changeMemory(() => ext.storage.local.set({ [NEVER_SITES]: marks }));
  }
  return answer;
}

async function neverRemove(site) {
  if (!text(site, 253) || !site) return refused;
  const answer = await ask({ type: "neverRemove", site });
  if (answer?.ok) await remember(NEVER_SITES, site, false);
  return answer;
}

let memorySynced = 0;

/* Learns what a locked or closed MYLE cannot say (at most every five minutes, while the vault is open): the sites it has passkeys for, so it is offered on them even before one was used here, and the sites it never asks about. */
async function syncMemory() {
  if (Date.now() - memorySynced < 5 * 60_000) return;
  memorySynced = Date.now();
  const waiting = await inSession(NEVER_WAITING).catch(() => null);
  if (Array.isArray(waiting) && waiting.length) {
    for (const url of waiting) await ask({ type: "never", url });
    await ext.storage.session.remove(NEVER_WAITING);
  }
  const answer = await ask({ type: "passkeySites" });
  // An older MYLE does not know the request: what was learned stays.
  if (answer?.ok && Array.isArray(answer.sites)) {
    const marks = [];
    for (const site of answer.sites.slice(0, 500)) if (text(site, 253) && site) marks.push(await fingerprint(site));
    await changeMemory(() => ext.storage.local.set({ [PASSKEY_SITES]: marks }));
  }
  await neverList();
}

// --- Right after signing in ----------------------------------------------------------------- A password sent or filled in a tab: for a few minutes, the site's next page (or the same page, changed) watches for its 2FA code field, and opens the codes menu by itself when it gets the focus. Kept in the session's storage, so a restarted service worker still knows.

const SIGN_IN_FRESH = 5 * 60_000;
const signedInKey = (tabId) => `signedIn:${tabId}`;

/** `id`: the login that was filled in, when MYLE filled it. */
function signedIn(tabId, url, id = null) {
  const site = siteOf(hostOf(url));
  if (!Number.isInteger(tabId) || !site) return;
  try {
    void ext.storage.session.set({ [signedInKey(tabId)]: { site, at: Date.now(), id } }).catch(() => {});
    // Pages ask us whether something waits for them only while this says something may.
    void ext.storage.local.set({ recent: Date.now() + SIGN_IN_FRESH }).catch(() => {});
  } catch {
    // No session storage (an older browser): nothing is watched for.
  }
}

/* Whether a password was sent or filled for the sender's site, in its tab, in the last few minutes. */
async function recentSignIn(sender) {
  let found;
  try {
    found = await inSession(signedInKey(sender.tab.id));
  } catch {
    return { ok: true, recent: false };
  }
  const age = Date.now() - (found?.at ?? 0);
  const recent = !!found && found.site === siteOf(hostOf(sender.url)) && age >= 0 && age < SIGN_IN_FRESH;
  return { ok: true, recent };
}

/** Everything kept for a tab goes with it. */
function forgetTab(tabId) {
  saveWaits.delete(tabId);
  void ext.storage.session.remove([pendingKey(tabId), pendingKey(cardOf(tabId)), stepKey(tabId), signedInKey(tabId), launchKey(tabId), formAskKey(tabId)]);
  void ext.alarms?.clear(pendingKey(tabId));
  void ext.alarms?.clear(pendingKey(cardOf(tabId)));
}
