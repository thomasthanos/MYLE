// MYLE Passwords: the go-between for the page and the app. Pages (content/) and the popup ask here; this asks the app through the native messaging host (background/native.js). The page's address always comes from the browser (the sender's url, its tab's url, or the sender of a frame's census answer), never from what a page writes in a message. Permissions are kept to nativeMessaging, activeTab, storage, alarms and contextMenus: the frames of a tab are learned from our own scripts answering a census, and a passkey request ends with the port it came on, so webNavigation is not needed. Our script in a page may ask only about its own frame: its logins, a fill, a new password, and saving what the user typed and sent there. A sign-in form embedded from another site is filled only from the toolbar popup, where the user sees whose it is. Only the popup looks across a tab's frames. The parts share one scope: Chromium's service worker loads them here, Firefox lists them before this script in its manifest.
if (typeof importScripts === "function") {
  importScripts("psl.js", "background/sites.js", "background/native.js", "background/offers.js", "background/passkeys.js", "background/vault.js", "background/forms.js", "background/menus.js");
}

const OWN_PAGES = ext.runtime.getURL("");

/** Something is under way that loading the extension again would cut off. */
const busy = () => passkeyOperations.size > 0 || saveWaits.size > 0 || unlockWaits.size > 0;

// --- Who is asking ------------------------------------------------------------

/** One of this extension's own pages: the toolbar popup. */
const fromPopup = (sender) => typeof sender.url === "string" && sender.url.startsWith(OWN_PAGES);

/** Our script in a frame of a page we fill, in the tab the user is looking at. */
const fromPage = (sender) =>
  !fromPopup(sender) &&
  Number.isInteger(sender.tab?.id) &&
  sender.tab.active !== false &&
  Number.isInteger(sender.frameId) &&
  allowedUrl(sender.url) &&
  (!sender.documentLifecycle || sender.documentLifecycle === "active");

/* Our script in a page withdrawing what it asked for (a passkey request, an unlock wait): it may already be leaving, or in a tab the user moved away from, so only who it is counts. It can only stop work of its own tab, frame and document. */
const fromOwnScript = (sender) =>
  !fromPopup(sender) &&
  Number.isInteger(sender.tab?.id) &&
  Number.isInteger(sender.frameId) &&
  allowedUrl(sender.url);

/* For a frame inside a page of another site: that page's host, else "". The top page's address is the tab's, which the browser reports along with the message; when it does not (Firefox without access to that page), the frame is treated as one from another site, and the popup can still fill it. */
function embeddedIn(sender) {
  if (sender.frameId === 0) return "";
  const top = typeof sender.tab?.url === "string" ? sender.tab.url : "";
  return sameSite(sender.url, top) ? "" : hostOf(top) || "another site";
}

// --- The popup: every sign-in frame of the tab ----------------------------------------- The frames of a tab are found by a census: our script in every frame is asked at once, and each answers with a message of its own, so the browser tells us which frame, document and address each answer came from. What a frame says about itself is only whether it has sign-in fields; a hostile frame can hide itself or say it has fields, never claim another's address.

/* How long the census waits for answers still on their way once every frame has had the question. */
const CENSUS_GRACE = 150;
/** Censuses being taken, by their random round: whose tab, and who answered. */
const censuses = new Map();

/* The tab's frames that may be filled, by frame number: each with its address, its document, and what our script there saw. The page itself (frame 0) is listed even where our script is not running (a tab opened before the extension was installed or updated), as `reachable: false`. */
async function framesFor(tabId) {
  if (!Number.isInteger(tabId)) return null;
  const tab = await ext.tabs.get(tabId);
  if (!tab?.active) return null;
  const round = crypto.randomUUID();
  const frames = new Map();
  censuses.set(round, { tabId, frames });
  try {
    try {
      // Every frame's script hears this; none answers it directly (that would end it at the first answer), each sends a "present" message instead.
      await ext.tabs.sendMessage(tabId, { type: "census", round });
    } catch {
      // No script answered in this tab, or the channel closed unanswered.
    }
    await new Promise((resolve) => setTimeout(resolve, CENSUS_GRACE));
  } finally {
    censuses.delete(round);
  }
  if (!frames.has(0) && allowedUrl(tab.url)) {
    frames.set(0, { frameId: 0, url: tab.url, documentId: undefined, reachable: false, fields: false, password: false, focused: false, insecure: false, card: [], identity: [] });
  }
  return [...frames.values()].sort((a, b) => a.frameId - b.frameId);
}

/* A frame answering a census: who it is comes from the browser (the sender), only its flags from the message. */
function present(message, sender) {
  const census = text(message.round, 64) ? censuses.get(message.round) : null;
  if (!census || census.tabId !== sender.tab.id || census.frames.has(sender.frameId)) return { ok: true };
  census.frames.set(sender.frameId, {
    frameId: sender.frameId,
    url: sender.url,
    documentId: typeof sender.documentId === "string" ? sender.documentId : undefined,
    reachable: true,
    fields: message.fields === true,
    password: message.password === true,
    focused: message.focused === true,
    insecure: message.insecure === true,
    card: wantsOf(message.card),
    identity: wantsOf(message.identity),
  });
  return { ok: true };
}

/* Where to send something for one frame: its very document when the browser names documents, else the frame number. */
const targetOf = (frame) => (frame.documentId ? { documentId: frame.documentId } : { frameId: frame.frameId });

async function loginsForTab(tabId) {
  let frames;
  try {
    frames = await framesFor(tabId);
  } catch {
    return { ok: false, error: "pageChanged" };
  }
  if (!frames?.length) return { ok: false, error: "insecure" };
  const topUrl = frames.find((frame) => frame.frameId === 0)?.url ?? "";

  const items = [];
  let like = null;
  const seen = new Map();
  // The main page is useful even before its sign-in form appears. For embedded frames, list only those where our content script sees a login field.
  for (const frame of frames) {
    if (frame.frameId !== 0 && !frame.fields) continue;
    const answer = await ask({ type: "logins", url: frame.url });
    if (!answer?.ok) return answer;
    if (frame.frameId === 0) like = text(answer.like, 253) ? answer.like : null;
    const frameSite = hostOf(frame.url);
    const embedded = frame.frameId !== 0 && !sameSite(frame.url, topUrl);
    const rank = Number(frame.fields) + Number(frame.password) + Number(frame.focused) * 2;
    for (const login of answer.logins ?? []) {
      // One row per login of this site, wherever its sign-in form is (the page, or a frame of the same site such as login.example.com); a frame from another site keeps rows of its own, marked as such.
      const key = embedded ? `${new URL(frame.url).origin}:${login.id}` : `site:${login.id}`;
      const item = { ...login, frameId: frame.frameId, frameSite, embedded };
      const previous = seen.get(key);
      if (previous) {
        // Prefer the frame whose sign-in field is focused, then a password field over a lone email field.
        if (rank > previous.rank) {
          items[previous.index] = item;
          previous.rank = rank;
        }
      } else {
        seen.set(key, { index: items.length, rank });
        items.push(item);
      }
    }
  }
  // With the cards or addresses the page has a form for, and the site this one could be taken for.
  const forms = [];
  for (const form of formsOf(frames, topUrl)) {
    const answer = await formItems(topUrl, form.kind);
    if (answer?.ok && answer.items?.length) forms.push({ ...form, items: answer.items });
  }
  return { ok: true, logins: items, site: hostOf(topUrl), forms, like };
}

/** The frame a row of the popup is for, as it stands now. */
async function frameOf(tabId, frameId) {
  if (!Number.isInteger(frameId)) return null;
  try {
    return (await framesFor(tabId))?.find((item) => item.frameId === frameId) ?? null;
  } catch {
    return null;
  }
}

/** A guarded login: MYLE asks first that it is the user, and is given the time. */
const patiently = (guarded) => (guarded === true ? { patient: true } : {});

async function fillTab(tabId, frameId, id, guarded) {
  if (!Number.isInteger(frameId) || !text(id, 100)) return refused;
  const frame = await frameOf(tabId, frameId);
  if (!frame) return { ok: false, error: "pageChanged" };
  // No script of ours in that frame: opened before the extension was installed or updated. Only a reload helps.
  if (!frame.reachable) return { ok: false, error: "noContent" };
  if (!frame.fields) return { ok: false, error: "noFields" };
  // Refused before the vault is asked for the password.
  if (frame.insecure) return { ok: false, error: "insecureForm" };

  // Authorize the real frame URL with the vault immediately before sending to that exact document. The content script checks its origin once more.
  const credentials = await ask({ type: "fill", id, url: frame.url, ...patiently(guarded) });
  if (!credentials?.ok) return credentials;
  try {
    if (!frame.documentId) {
      // Without document ids (older Firefox), the frame must still show the page the vault was asked about.
      const current = await frameOf(tabId, frameId);
      if (!current || current.url !== frame.url) return { ok: false, error: "pageChanged" };
    }
    const reply = await ext.tabs.sendMessage(tabId, {
      type: "apply",
      origin: new URL(frame.url).origin,
      username: credentials.username,
      password: credentials.password,
    }, targetOf(frame));
    if (reply?.applied !== true) return { ok: false, error: reply?.error ?? "noFields" };
    signedIn(tabId, frame.url, id);
    return { ok: true, applied: true };
  } catch {
    return { ok: false, error: "noContent" };
  }
}

/* Has the app copy a login's user name, password or 2FA code for a frame of the tab (the popup's Copy buttons). The app checks the login is saved for that frame's site, puts the text on the clipboard itself (marked secret, cleared after 30 seconds) and answers only whether it did: the text never comes through the browser. */
async function copyTab(tabId, frameId, id, field, guarded) {
  if (!Number.isInteger(frameId) || !text(id, 100) || !["username", "password", "totp"].includes(field)) return refused;
  const frame = await frameOf(tabId, frameId);
  if (!frame) return { ok: false, error: "pageChanged" };
  return orOld(await ask({ type: "copy", id, url: frame.url, field, ...patiently(guarded) }));
}

/** A login's 2FA code, for the popup's own list of them. */
async function codeTab(tabId, frameId, id) {
  if (!Number.isInteger(frameId) || !text(id, 100)) return refused;
  const frame = await frameOf(tabId, frameId);
  return frame ? ask({ type: "totp", id, url: frame.url }) : { ok: false, error: "pageChanged" };
}

// --- Waiting for the vault -------------------------------------------------------------

/* A page waiting for the vault to open, by tab: one wait each, and a new one (or the page saying it is done) ends the one before. */
const unlockWaits = new Map();

/* `seconds` (at most 30): the page asks again in rounds, saying on its card how far MYLE is (starting, locked), until its own time is up. */
async function waitForUnlock(sender, seconds) {
  const tabId = sender.tab.id;
  const token = {};
  unlockWaits.set(tabId, token);
  const limit = Number.isFinite(seconds) ? Math.min(Math.max(seconds, 2), 30) * 1000 : 120_000;
  const { unlocked, state, detail } = await untilUnlocked(() => unlockWaits.get(tabId) !== token, limit);
  if (unlockWaits.get(tabId) === token) unlockWaits.delete(tabId);
  if (unlocked) void syncMemory();
  return { ok: true, unlocked, state, detail };
}

/** The toolbar popup: the 2FA QR code shown in the tab, read by MYLE. */
async function scanTab(tabId) {
  if (!Number.isInteger(tabId)) return refused;
  let tab;
  try {
    tab = await ext.tabs.get(tabId);
  } catch {
    return { ok: false, error: "pageChanged" };
  }
  if (!tab?.active || !allowedUrl(tab.url)) return { ok: false, error: "insecure" };
  let image;
  try {
    image = await ext.tabs.captureVisibleTab(tab.windowId, { format: "png" });
    // MYLE takes at most 8 MB in one message, and a busy page on a large, high-DPI screen can make a bigger PNG: a JPEG is still read well.
    if (image.length > LARGEST_PICTURE) image = await ext.tabs.captureVisibleTab(tab.windowId, { format: "jpeg", quality: 92 });
  } catch {
    return { ok: false, error: "noCapture" };
  }
  if (image.length > LARGEST_PICTURE) return { ok: false, error: "noQr" };
  return ask({ type: "totpFromImage", image });
}

/** The largest screenshot sent to MYLE, below its 8 MiB message limit. */
const LARGEST_PICTURE = 7_000_000;

// --- Lookups a page may make on its own --------------------------------------------- MYLE's limits are shared by every tab and browser, so a page that keeps asking (a picture scanned again and again, a sign-in calling for passkeys in a loop) is answered "busy" here, without reaching MYLE.

const PAGE_LOOKUPS = { qrPixels: 10, passkeyList: 30, elsewhere: 30, cardSent: 10 };
/** Recent lookups, by tab: kind -> times (ms) within the last minute. */
const lookups = new Map();

function overLimit(tabId, kind) {
  const now = Date.now();
  const tab = lookups.get(tabId) ?? new Map();
  const recent = (tab.get(kind) ?? []).filter((at) => now - at < 60_000);
  if (recent.length >= PAGE_LOOKUPS[kind]) return true;
  recent.push(now);
  tab.set(kind, recent);
  lookups.set(tabId, tab);
  return false;
}

// --- 2FA keys a page shows ----------------------------------------------------------------

/** A 2FA key's short fingerprint, for remembering "Not now" without the key. */
async function keyPrint(secret) {
  const bare = secret.replace(/[\s-]/g, "").toUpperCase();
  const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(bare)));
  return Array.from(hash.slice(0, 12), (b) => b.toString(16).padStart(2, "0")).join("");
}

const DISMISSED_KEYS = "dismissedKeys";

/* Whether to offer a 2FA key a page shows: not when turned down for this site this session, nor when a login of the site has it already. */
async function keyWorth(message, sender) {
  if (!text(message.secret, 2048) || !message.secret) return refused;
  const site = siteOf(hostOf(sender.url));
  const dismissed = (await inSession(DISMISSED_KEYS)) ?? [];
  if (dismissed.includes(`${site}|${await keyPrint(message.secret)}`)) return { ok: true, offer: false };
  const known = await ask({ type: "totpKnown", url: sender.url, secret: message.secret });
  return { ok: true, offer: !(known?.ok && known.known) };
}

async function keyDismiss(message, sender) {
  if (!text(message.secret, 2048)) return refused;
  const entry = `${siteOf(hostOf(sender.url))}|${await keyPrint(message.secret)}`;
  const dismissed = (await inSession(DISMISSED_KEYS)) ?? [];
  if (!dismissed.includes(entry)) await ext.storage.session.set({ [DISMISSED_KEYS]: [...dismissed, entry].slice(-200) });
  return { ok: true };
}

/** Keeps a 2FA key for the tab's site: with login `id`, or as a new one. */
async function saveTotpFor(url, id, secret) {
  if (!(id === null || text(id, 100)) || !text(secret, 2048) || !secret) return refused;
  return ask({ type: "saveTotp", url, id, secret });
}

// --- Requests ---------------------------------------------------------------------

/** What the popup may ask. */
async function forPopup(message) {
  switch (message.type) {
    case "status": {
      const status = await ask({ type: "status" });
      if (status?.ok && status.state === "unlocked") void syncMemory();
      void renumber(status?.ok === true && status.state === "unlocked");
      void learn(status);
      return status;
    }
    case "open":
      return openApp();
    case "tabLogins":
      return loginsForTab(message.tabId);
    case "fillTab":
      return fillTab(message.tabId, message.frameId, message.id, message.guarded);
    case "copyTab":
      return copyTab(message.tabId, message.frameId, message.id, message.field, message.guarded);
    case "fillForm":
      return fillForms(message.tabId, message);
    case "search":
      return searchVault(message);
    case "item":
      return text(message.id, 100) ? orOld(await ask({ type: "item", id: message.id })) : refused;
    case "copyItem":
      return copyItem(message);
    case "saveItem":
      return saveItem(message);
    case "openItem":
      return text(message.id, 100) ? orOld(await ask({ type: "openItem", id: message.id })) : refused;
    case "openSite":
      return openSite(message);
    case "codeTab":
      return codeTab(message.tabId, message.frameId, message.id);
    case "generate":
      // As the generator's own settings say; `keep`: from now on, those of every new password.
      return ask({ type: "generate", options: message.options ?? null, keep: message.keep === true });
    case "copyMade":
      return text(message.text, 256) && message.text ? ask({ type: "copyMade", text: message.text }) : refused;
    case "neverList":
      return neverList();
    case "neverRemove":
      return neverRemove(message.site);
    case "scanTab":
      return scanTab(message.tabId);
    case "saveTotpTab": {
      const top = await frameOf(message.tabId, 0);
      return top ? saveTotpFor(top.url, message.id ?? null, message.secret) : { ok: false, error: "pageChanged" };
    }
    default:
      return refused;
  }
}

async function handle(message, sender) {
  if (typeof message?.type !== "string") return refused;
  if (fromPopup(sender)) return forPopup(message);
  // Withdrawals only stop the sender's own work, so they are taken from a page that is leaving or from a tab the user has moved away from as well.
  if (message.type === "passkeyCancel" || message.type === "stopWaiting") {
    if (!fromOwnScript(sender)) return refused;
    if (message.type === "passkeyCancel") return cancelPasskey(message, sender);
    unlockWaits.delete(sender.tab.id);
    return { ok: true };
  }
  // Waiting for the vault only reads MYLE's state; it goes on while the user is in another tab (unlocking MYLE, say), as long as the page is still there.
  if (message.type === "waitUnlocked" && fromOwnScript(sender) &&
    (!sender.documentLifecycle || sender.documentLifecycle === "active")) {
    return sender.frameId === 0 || !embeddedIn(sender) ? waitForUnlock(sender, message.seconds) : refused;
  }
  // The page is there, perhaps in a tab opened behind: the number on the toolbar button.
  if (message.type === "here" && fromOwnScript(sender) && sender.frameId === 0) return numberFor(sender);
  if (!fromPage(sender)) return refused;
  switch (message.type) {
    case "present":
      // A frame answering the popup's census of the tab.
      return present(message, sender);
    case "open":
      return openApp();
    case "logins":
    case "fill":
    case "totp":
    case "generate": {
      const top = embeddedIn(sender);
      if (top) return { ok: false, error: "embedded", site: hostOf(sender.url), top };
      if (message.type === "logins") {
        const answer = await ask({ type: "logins", url: sender.url });
        if (answer?.ok) {
          void syncMemory();
          void learn(answer);
          void rememberAccounts(sender.url, answer.logins);
        }
        if (answer?.ok || answer?.error === "locked") void renumber(answer.ok === true);
        return answer;
      }
      if (message.type === "generate") return ask({ type: "generate" });
      if (!text(message.id, 100)) return refused;
      const answer = await ask({ type: message.type, id: message.id, url: sender.url, ...patiently(message.guarded) });
      if (message.type === "fill" && answer?.ok) signedIn(sender.tab.id, sender.url, message.id);
      return answer;
    }
    case "recentSignIn":
      return recentSignIn(sender);
    case "step":
      return embeddedIn(sender) ? { ok: true } : keepStep(message, sender);
    case "submitted": {
      // A form sent to the app: ask whether the login is new, and if so offer to save it on the next page (the form usually navigates).
      if (embeddedIn(sender)) return { ok: true };
      const tabId = sender.tab.id;
      const filled = (await inSession(signedInKey(tabId)).catch(() => null))?.id ?? null;
      signedIn(tabId, sender.url, filled);
      const work = submitted(message, sender);
      checking.set(tabId, work);
      void work.catch(() => {}).finally(() => checking.get(tabId) === work && checking.delete(tabId));
      return work;
    }
    case "pending":
      return sender.frameId === 0 ? offer(sender) : null;
    case "offerSettled":
      return sender.frameId === 0 && text(message.nonce, 64) ? offerSettled(message, sender) : refused;
    case "save":
    case "dismiss":
    case "never":
      return sender.frameId === 0 ? answerOffer(message, sender) : refused;
    case "qrPixels":
      // A picture of the page, read as grey levels, for its 2FA QR code. Only the page itself scans (not a frame inside it, such as an ad).
      if (sender.frameId !== 0 || !Number.isInteger(message.width) || !Number.isInteger(message.height) ||
        !text(message.pixels, 2_000_000)) {
        return refused;
      }
      if (overLimit(sender.tab.id, "qrPixels")) return { ok: false, error: "busy" };
      return ask({ type: "totpFromPixels", width: message.width, height: message.height, pixels: message.pixels });
    case "passkeyList":
    case "passkeyGet":
    case "passkeyCreate":
      // Sign-ins and new passkeys come on a port of their own (background/passkeys.js); as messages they still work, without the port's end cancelling them.
      return passkey(message, sender);
    case "saveTotp":
      // A key the page shows, kept at the user's click on MYLE's card.
      return embeddedIn(sender) ? refused : saveTotpFor(sender.url, message.id ?? null, message.secret);
    case "keyWorth":
      return sender.frameId === 0 ? keyWorth(message, sender) : refused;
    case "keyDismiss":
      return sender.frameId === 0 ? keyDismiss(message, sender) : refused;
    case "username":
      return embeddedIn(sender) ? refused : orOld(await ask({ type: "username" }));
    case "alias":
      // A new address at the user's alias service, for this website: made once for each click.
      return embeddedIn(sender) ? refused : orOld(await ask({ type: "alias", url: sender.url }));
    case "copyHere":
      return sender.frameId === 0 ? copyHere(message, sender) : refused;
    case "launched":
      return sender.frameId === 0 ? launched(message, sender) : refused;
    case "formItems": {
      // A card's form in a frame of another site gets its menu too, and it says whose the form is.
      const answer = await formItems(sender.url, message.kind);
      return { ...answer, site: hostOf(sender.url), top: embeddedIn(sender) };
    }
    case "formFill":
      return formFill(sender.url, message);
    case "formWanted":
      return sender.frameId === 0 ? refused : formWanted(message, sender);
    case "formAnswer":
      return sender.frameId === 0 ? formAnswer(message, sender) : refused;
    case "cardSent":
      return overLimit(sender.tab.id, "cardSent") ? { ok: false, error: "busy" } : cardSent(message, sender);
    case "pendingCard":
      return sender.frameId === 0 ? pendingCard(sender) : null;
    case "cardSave":
    case "cardDismiss":
      return sender.frameId === 0 && text(message.nonce, 64) ? answerCard(message, sender) : refused;
    case "guard":
      return guardState(sender);
    case "elsewhere":
      return overLimit(sender.tab.id, "elsewhere") ? { ok: false, error: "busy" } : elsewhere(message, sender);
    case "trust":
      return ask({ type: "trust", url: sender.url });
    default:
      return { ok: false, error: "unknown" };
  }
}

ext.runtime.onMessage.addListener((message, sender, sendResponse) => {
  // Only this extension's own pages and scripts.
  if (sender.id !== ext.runtime.id) return false;
  handle(message, sender).then(sendResponse, () => sendResponse({ ok: false, error: "failed" }));
  return true;
});

// The keys (Ctrl+Shift+L unless the user chose others): the menu of the page's sign-in field. MYLE holds the same keys for Windows programs, and hands them on when a browser with this extension is in front.
ext.commands?.onCommand?.addListener((command, tab) => {
  if (command === "open-menu" && Number.isInteger(tab?.id)) void ext.tabs.sendMessage(tab.id, { type: "openMenu" }).catch(() => {});
});

ext.tabs.onRemoved.addListener((tabId) => {
  unlockWaits.delete(tabId);
  lookups.delete(tabId);
  numbered.delete(tabId);
  leavePasskeys(tabId);
  forgetTab(tabId);
});
