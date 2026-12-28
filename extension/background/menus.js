// The toolbar button's number (how many logins the site has) and the menu of a right click. The number comes from one answer for the whole vault, kept in the browser's memory for a minute: a page being opened asks MYLE nothing more. With the vault locked, or MYLE closed, there is no number.

const COUNTS_LAST = 60_000;
/** With MYLE closed it is looked for less often: each look starts a program. */
const COUNTS_AWAY = 5 * 60_000;
const COUNTS_KEY = "siteCounts";
/** The tabs a number was asked for, by their site. */
const numbered = new Map();
let counting = null;

/* What MYLE last said, `{ sites, until }`: `sites` null while it cannot say. In the session's memory, so a worker started again for a page does not start a program for it. */
const keptCounts = () => inSession(COUNTS_KEY).catch(() => null);
const keepCounts = (sites, last) => ext.storage.session.set({ [COUNTS_KEY]: { sites, until: Date.now() + last } }).catch(() => {});
/** The logins changed: asked for again with the next page. */
const forgetCounts = () => ext.storage.session.remove(COUNTS_KEY).catch(() => {});

async function siteCounts() {
  const kept = await keptCounts();
  if (kept && Date.now() < kept.until) return kept.sites;
  counting ??= (async () => {
    const answer = await ask({ type: "siteCounts" });
    const sites = answer?.ok && answer.sites && typeof answer.sites === "object" ? answer.sites : null;
    await keepCounts(sites, sites || answer?.error === "locked" ? COUNTS_LAST : COUNTS_AWAY);
    // Locked meanwhile: the numbers of the other tabs go too.
    if (kept?.sites && !sites) for (const [tabId, site] of numbered) draw(tabId, site, null);
    return sites;
  })().finally(() => (counting = null));
  return counting;
}

function draw(tabId, site, sites) {
  const count = sites && Object.hasOwn(sites, site) ? sites[site] : 0;
  void Promise.resolve(ext.action?.setBadgeText({ tabId, text: count ? String(Math.min(count, 99)) : "" })).catch(() => {});
}

/** A page of a tab is there: its number. */
async function numberFor(sender) {
  const site = siteOf(hostOf(sender.url));
  numbered.set(sender.tab.id, site);
  const sites = await siteCounts();
  if (numbered.get(sender.tab.id) === site) draw(sender.tab.id, site, sites);
  return { ok: true };
}

/** The vault was seen locked or gone, or open again: the numbers follow. */
async function renumber(open) {
  const kept = await keptCounts();
  if (!kept || open === (kept.sites !== null)) return;
  if (open) await forgetCounts();
  else await keepCounts(null, COUNTS_LAST);
  const sites = open ? await siteCounts() : null;
  for (const [tabId, site] of numbered) draw(tabId, site, sites);
}

try {
  void ext.action.setBadgeBackgroundColor({ color: "#4a4a52" });
  void ext.action.setBadgeTextColor?.({ color: "#ffffff" });
} catch {
  // An older browser: its own colours.
}
ext.storage?.onChanged?.addListener((changes, area) => {
  // Turned off in the popup's settings.
  if (area !== "local" || changes.count?.newValue !== false) return;
  for (const tabId of numbered.keys()) void Promise.resolve(ext.action.setBadgeText({ tabId, text: "" })).catch(() => {});
  numbered.clear();
});

// --- The browser's own suggestions ------------------------------------------------------------

/* Its saved info, addresses and cards, and its own offer to keep a password, come up over MYLE's menu and card, where no extension can draw. So they are off in this browser while the extension is in it; turned off or removed, the browser goes by its own settings again. What another extension or an administrator decided stands. Only Chrome's manifest asks for the permission: Firefox has nothing of the kind to turn off but its offer to save. */
const BROWSERS_OWN = ["autofillAddressEnabled", "autofillCreditCardEnabled", "passwordSavingEnabled"];

async function quietBrowser() {
  for (const name of BROWSERS_OWN) {
    try {
      const setting = ext.privacy?.services?.[name];
      const { value, levelOfControl } = (await setting?.get({})) ?? {};
      if (value === true && levelOfControl === "controllable_by_this_extension") await setting.set({ value: false });
    } catch {
      // A browser without this one: it stays as it is.
    }
  }
}
void quietBrowser();

// --- The right click ------------------------------------------------------------------------- What it does happens in the page (content/menu.js), where the field is and where a word can be said.

const MENU = [
  ["fill", "Fill a login…", ["editable"]],
  ["strong", "New strong password", ["editable"]],
  ["username", "Copy the user name", ["page", "frame", "editable"]],
  ["password", "Copy the password", ["page", "frame", "editable"]],
  ["totp", "Copy the 2FA code", ["page", "frame", "editable"]],
];
const MENU_PAGES = ["https://*/*", "http://localhost/*", "http://127.0.0.1/*"];

async function makeMenu() {
  await ext.contextMenus.removeAll();
  for (const [id, title, contexts] of MENU) ext.contextMenus.create({ id, title, contexts, documentUrlPatterns: MENU_PAGES }, () => void ext.runtime.lastError);
}
ext.runtime.onInstalled?.addListener(() => void makeMenu());
ext.runtime.onStartup?.addListener(() => void makeMenu());
ext.contextMenus?.onClicked.addListener((info, tab) => {
  if (!Number.isInteger(tab?.id) || !MENU.some(([id]) => id === info.menuItemId)) return;
  // In the field's own frame; copying is the page's.
  const frameId = info.editable && ["fill", "strong"].includes(info.menuItemId) ? info.frameId ?? 0 : 0;
  void ext.tabs.sendMessage(tab.id, { type: "chosen", what: info.menuItemId }, { frameId }).catch(() => {});
});

/** Copying a login's field from the page's own menu of a right click: for the page's site, put on the clipboard by MYLE. */
async function copyHere(message, sender) {
  if (!text(message.id, 100) || !["username", "password", "totp"].includes(message.field)) return refused;
  return orOld(await ask({ type: "copy", id: message.id, url: sender.url, field: message.field, ...patiently(message.guarded) }));
}
