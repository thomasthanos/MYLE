// Cards and addresses for a page's forms, and offering to keep a card the user typed. A payment form is often a frame of another site (a payment company's), sometimes one tiny frame for each field: such a frame has no room for a menu, so the page around it shows MYLE's card instead, and it names the site that gets the card. Values go only to the frame that has a field for them, at the user's click.

const FORM_KINDS = ["card", "identity"];
/** What a form may ask for (content/forms.js); never a PIN or a document's number. */
const FORM_FIELDS = new Set([
  "card.holder", "card.number", "card.expiry", "card.cvv", "identity.firstName", "identity.lastName", "identity.email", "identity.phone",
  "identity.birthday", "identity.company", "identity.street", "identity.city", "identity.postcode", "identity.region", "identity.country",
]);
const wantsOf = (value) => (Array.isArray(value) ? [...new Set(value)].filter((field) => FORM_FIELDS.has(field)) : []);

/** The forms the frames of a tab have, one for each kind and site: `{ kind, site, embedded }`. */
function formsOf(frames, topUrl) {
  const forms = new Map();
  for (const frame of frames) {
    if (frame.insecure) continue;
    const site = siteOf(hostOf(frame.url));
    const embedded = frame.frameId !== 0 && !sameSite(frame.url, topUrl);
    for (const kind of FORM_KINDS) {
      if (frame[kind].length) forms.set(`${kind}|${site}`, { kind, site, embedded });
    }
  }
  // The page's own form first: the frames of another site come after it.
  return [...forms.values()].sort((a, b) => a.embedded - b.embedded);
}

/** The cards or addresses the vault has. */
async function formItems(url, kind) {
  return FORM_KINDS.includes(kind) ? orOld(await ask({ type: "formItems", url, kind })) : refused;
}

/** One's values, for the fields this frame has. */
async function formFill(url, { id, wants, guarded }) {
  const fields = wantsOf(wants);
  if (!text(id, 100) || !fields.length) return refused;
  return orOld(await ask({ type: "formFill", url, id, wants: fields, ...patiently(guarded) }));
}

/** Fills every frame of `site` in the tab that has fields of this kind. */
async function fillForms(tabId, { kind, site, id, guarded }) {
  if (!FORM_KINDS.includes(kind) || !text(site, 253) || !text(id, 100)) return refused;
  const frames = (await framesFor(tabId).catch(() => null))?.filter((frame) =>
    frame[kind].length && !frame.insecure && siteOf(hostOf(frame.url)) === site) ?? [];
  if (!frames.length) return { ok: false, error: "noForm" };
  let filled = 0;
  let missing = false;
  for (const frame of frames) {
    const values = await formFill(frame.url, { id, wants: frame[kind], guarded });
    // One of the parts asks for something this card does not have (its code): the others are filled all the same.
    if (!values?.ok) {
      if (values?.error !== "empty") return filled ? { ok: true, filled, missing: true } : values;
      missing = true;
      continue;
    }
    try {
      const reply = await ext.tabs.sendMessage(tabId, { type: "applyForm", origin: new URL(frame.url).origin, kind, values: values.values }, targetOf(frame));
      filled += reply?.filled ?? 0;
      missing ||= reply?.missing === true;
    } catch {
      return { ok: false, error: "pageChanged" };
    }
  }
  return filled ? { ok: true, filled, missing } : { ok: false, error: missing ? "empty" : "noForm" };
}

// --- A form in a frame too small for a menu --------------------------------------------- Its page is told who asks. Which site that is stays here, so what the page's script answers with is only the card.

const formAskKey = (tabId) => `formAsk:${tabId}`;

async function formWanted(message, sender) {
  if (!FORM_KINDS.includes(message.kind)) return refused;
  const site = siteOf(hostOf(sender.url));
  await ext.storage.session.set({ [formAskKey(sender.tab.id)]: { kind: message.kind, site, at: Date.now() } });
  const shown = await ext.tabs.sendMessage(sender.tab.id, { type: "formAsk", kind: message.kind, site, forced: message.forced === true }, { frameId: 0 }).catch(() => null);
  return { ok: true, shown: shown?.shown === true };
}

async function formAnswer(message, sender) {
  const asked = await inSession(formAskKey(sender.tab.id));
  if (!asked || Date.now() - asked.at > WAIT_FOR_CLICK) return { ok: false, error: "pageChanged" };
  return fillForms(sender.tab.id, { ...asked, id: message.id, guarded: message.guarded });
}

// --- Keeping a card ------------------------------------------------------------------------ A card typed and sent, if the vault does not have it: kept in the browser's memory like a sent login (offers.js), until the page offers to save it.

const cardOf = (tabId) => `card-${tabId}`;

async function cardSent(message, sender) {
  const { number, expiry, holder, code } = message;
  if (!text(number, 24) || !/^\d{12,19}$/.test(number) || !text(expiry, 7) || !text(holder, 200) || !text(code, 4)) return refused;
  const tabId = sender.tab.id;
  const known = await ask({ type: "cardKnown", number });
  if (!known?.ok || known.known) return { ok: true };
  await keepPending(cardOf(tabId), {
    number, expiry, holder, code, at: Date.now(), nonce: crypto.randomUUID(),
    // Offered on this site only: not on the bank's page that may come next.
    site: siteOf(hostOf(sender.tab.url ?? (sender.frameId === 0 ? sender.url : ""))),
  });
  await ext.storage.local.set({ recent: Date.now() + SIGN_IN_FRESH });
  // The page may stay where it is (a shop that is one web app).
  void ext.tabs.sendMessage(tabId, { type: "cardOffer" }, { frameId: 0 }).catch(() => {});
  return { ok: true };
}

async function pendingCard(sender) {
  const found = await readPending(cardOf(sender.tab.id));
  if (!found || (found.site && found.site !== siteOf(hostOf(sender.url)))) return null;
  if (found.shownAt && Date.now() - found.shownAt > SHOWN_GRACE) return null;
  if (!found.shownAt) {
    found.shownAt = Date.now();
    await keepPending(cardOf(sender.tab.id), found);
  }
  return { nonce: found.nonce, last4: found.number.slice(-4), first: found.number.slice(0, 4), expiry: found.expiry, code: !!found.code, wait: Math.max(0, lastsUntil(found) - Date.now()) };
}

/** `save` or not; the security code only when the user ticked it. */
async function answerCard(message, sender) {
  const found = await readPending(cardOf(sender.tab.id));
  if (!found?.shownAt || found.nonce !== message.nonce) return { ok: false, error: "expired" };
  if (message.type === "cardDismiss") {
    await forgetPending(cardOf(sender.tab.id));
    return { ok: true };
  }
  const answer = await ask({
    type: "saveCard", title: text(message.title, 200) ? message.title : "", holder: found.holder, number: found.number, expiry: found.expiry,
    code: message.code === true ? found.code : "",
  });
  if (answer?.ok) await forgetPending(cardOf(sender.tab.id));
  return orOld(answer);
}

// --- The right website? ---------------------------------------------------------------------- content/guard.js: whether this website is one the vault knows, and whether the password just typed there belongs to another.

/** Watched: a website the vault has no login for, while it is open. An older MYLE says no `like`, and nothing is watched. */
async function guardState(sender) {
  const answer = await ask({ type: "logins", url: sender.url });
  return { ok: answer?.ok === true, watch: answer?.ok === true && "like" in answer && !answer.logins?.length };
}

async function elsewhere(message, sender) {
  if (!text(message.password, 512) || !message.password) return refused;
  return ask({ type: "elsewhere", url: sender.url, password: message.password });
}
