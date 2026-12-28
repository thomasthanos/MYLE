// The whole vault, for the toolbar popup alone (`forPopup`): a search over it, one entry, copying, a login made or changed; and opening a login's website with that login filled in. Names come here, never a secret: what is copied goes to the clipboard from MYLE itself.

/** A MYLE older than this extension does not know a request: said so in one word. */
const orOld = (answer) => (answer?.ok === false && ["badRequest", "unknownType"].includes(answer.error) ? { ok: false, error: "oldApp" } : answer);

/** Items of the vault, each saying whether it is for the site of the tab in front (`here`). */
async function searchVault(message) {
  if (!text(message.query, 200)) return refused;
  const answer = await ask({ type: "search", query: message.query });
  if (!answer?.ok || !Array.isArray(answer.items)) return orOld(answer);
  for (const item of answer.items) item.here = !!item.url && allowedUrl(message.url) && sameSite(item.url, message.url);
  return answer;
}

async function copyItem({ id, field, guarded }) {
  if (!text(id, 100) || !text(field, 100)) return refused;
  return orOld(await ask({ type: "copyItem", id, field, ...patiently(guarded) }));
}

async function saveItem({ id, title, username, password, urls }) {
  if (!(id === null || text(id, 100)) || !text(title, 200) || !text(username, 256) || !(password === null || text(password, 512)) ||
    !Array.isArray(urls) || urls.length > 40 || !urls.every((url) => text(url, 2048))) return refused;
  const answer = orOld(await ask({ type: "saveItem", id, title, username, password, urls }));
  if (answer?.ok) forgetCounts();
  return answer;
}

// --- Open and fill ------------------------------------------------------------------- "Open" in the popup opens the login's website and, on its first page with a sign-in form, fills that login: the click in the popup is the click. Only on the login's own site, in the tab opened for it, once.

const LAUNCH_FRESH = 60_000;
const launchKey = (tabId) => `launch:${tabId}`;

async function openSite({ id, url, guarded }) {
  if (!text(id, 100) || !text(url, 2048) || !/^https?:\/\//i.test(url)) return refused;
  // First, so the page knows from its start that something waits for it.
  await ext.storage.local.set({ recent: Date.now() + SIGN_IN_FRESH });
  const tab = await ext.tabs.create({ url });
  if (Number.isInteger(tab?.id)) {
    await ext.storage.session.set({ [launchKey(tab.id)]: { id, site: siteOf(hostOf(url)), guarded: guarded === true, at: Date.now() } });
  }
  return { ok: true };
}

/** The login a page was opened for; `taken`: its form is there, so it is given out no more. */
async function launched(message, sender) {
  const found = await inSession(launchKey(sender.tab.id)).catch(() => null);
  if (!found || found.site !== siteOf(hostOf(sender.url)) || Date.now() - found.at > LAUNCH_FRESH) return { ok: true, id: null };
  if (message.taken === true) await ext.storage.session.remove(launchKey(sender.tab.id));
  return { ok: true, id: found.id, guarded: found.guarded };
}
