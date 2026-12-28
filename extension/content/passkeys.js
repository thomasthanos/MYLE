// Passkeys: the site's navigator.credentials calls come from ../passkeys.js, in the page's own world. The user decides here, on MYLE's own card; the app answers for the address the browser reports, never one the page names.
(() => {
  const my = Object.getOwnPropertyDescriptor(globalThis, "__myle")?.value;
  if (!my || my.passkeys) return;
  const {
    ext, send, lost, orphaned, debug, siteName, getAttr, autocompleteOf, deepAll, shadowRoots, visible, usable, setValue, problems,
    item, glyphAvatar, genuine, ask, claim, closeQuestion, question, drawing, anchor, hidePanel, showNote,
  } = my;

  const FROM_PAGE = "myle-passkeys/page";
  const TO_PAGE = "myle-passkeys/extension";
  const heard = new Set();
  /** A sign-in form's standing request for a passkey picked from the menu. */
  let waitingPasskey = null;

  /** A request from passkeys.js, not one of MYLE's own questions (2FA keys). */
  const isPasskeyRequest = (id) => typeof id === "string" && !id.startsWith("totp-");

  const answerPage = (id, answer) => window.postMessage({ source: TO_PAGE, id, ...answer }, location.origin);

  const passkeyErrors = {
    notVerified: ["NotAllowedError", "Windows Hello did not confirm it is you."],
    excluded: ["InvalidStateError", "This account already has a passkey in MYLE."],
    rpMismatch: ["SecurityError", "This page may not use that site's passkeys."],
    notFound: ["NotAllowedError", "That passkey is no longer in your vault."],
    locked: ["NotAllowedError", "Your vault locked meanwhile. Unlock it in MYLE and try again."],
  };

  function refuse(id, error) {
    const [name, message] = passkeyErrors[error] ?? ["NotAllowedError", "The operation either timed out or was not allowed."];
    answerPage(id, { result: "error", name, message });
  }

  /** A question left the card, answered or not: MYLE stops working on it. */
  my.questionClosed = (id) => {
    if (isPasskeyRequest(id)) void send({ type: "passkeyCancel", requestId: id });
    if (!["guard", "form", "copy"].includes(id)) void send({ type: "stopWaiting" });
  };
  /** The page took MYLE's card away: a refusal, rather than a request left waiting with no card. */
  my.questionInterrupted = (id) => isPasskeyRequest(id) && refuse(id, "cancelled");

  /* Signs in or makes a passkey on a port of its own: the browser closes the port when this page goes away, which cancels the request in MYLE. */
  function passkeyCall(message) {
    return new Promise((resolve) => {
      let port;
      try {
        port = ext.runtime.connect({ name: "myle-passkey" });
      } catch {
        orphaned();
        return resolve({ ok: false, error: "reloaded" });
      }
      let answered = false;
      port.onMessage.addListener((answer) => {
        answered = true;
        resolve(answer);
        try {
          port.disconnect();
        } catch {
          // Closed already.
        }
      });
      port.onDisconnect.addListener(() => {
        void ext.runtime.lastError;
        if (!answered) resolve(lost());
      });
      try {
        port.postMessage(message);
      } catch {
        resolve({ ok: false, error: "reloaded" });
      }
    });
  }

  const anotherDevice = (id) => ["Another device", false, () => {
    closeQuestion();
    answerPage(id, { result: "native" });
  }];
  const cancel = (id) => ["Cancel", false, () => {
    closeQuestion();
    refuse(id, "cancelled");
  }];

  /** Says what went wrong for a moment; the page hears it at once. */
  function failed(id, text, error) {
    refuse(id, error);
    text.textContent = passkeyErrors[error]?.[1] ?? problems[error] ?? "MYLE could not do that just now.";
    setTimeout(() => question() === id && closeQuestion(), 2600);
  }

  // --- Waiting for MYLE -----------------------------------------------------------

  /** How long a sign-in waits for MYLE to start and be unlocked. */
  const UNLOCK_WAIT = 180;
  /** What to say when the wait ends without the vault opening. */
  const WAIT_ENDINGS = {
    noState: "This MYLE is older than the extension. Update MYLE, then try again.",
    disabled: "Browser filling is off in MYLE: turn it on in Password Manager → Vault settings → Browser filling.",
    noVault: "MYLE has no vault on this PC yet. Make one, then try again.",
  };

  /* Waits for the vault to be unlocked while question `id` is up, then carries on with `retry`: the user only has to unlock MYLE. Asks in rounds, so the card says how far MYLE is; the page's request stays open all the while. */
  async function carryOnWhenUnlocked(id, text, retry) {
    const started = Date.now();
    const token = drawing();
    const mine = () => question() === id && drawing() === token;
    let opened = false;
    while (mine()) {
      const left = UNLOCK_WAIT - Math.round((Date.now() - started) / 1000);
      if (left <= 0) break;
      const waited = await send({ type: "waitUnlocked", seconds: Math.min(left, 6) });
      if (!mine()) return;
      debug("waiting for MYLE", { state: waited?.state ?? waited?.error ?? "noHost", unlocked: waited?.unlocked === true, reply: waited?.detail ?? "" });
      if (!waited?.ok || typeof waited.state !== "string" || !waited.state) {
        text.textContent = problems[waited?.error] ?? "The MYLE extension could not check your vault. Reload the extension and this page, then try again.";
        return;
      }
      if (waited?.unlocked) {
        text.textContent = "MYLE is unlocked. Signing you in…";
        return retry();
      }
      const state = waited.state;
      // MYLE answered, but not the way this extension knows, or with nothing to unlock: saying "still locked" would send the user after an open vault.
      if (WAIT_ENDINGS[state]) {
        debug("MYLE answered without a vault to unlock", state, waited?.detail ?? "");
        text.textContent = WAIT_ENDINGS[state];
        return;
      }
      if (state === "notRunning" && !opened && Date.now() - started > 8000) {
        opened = true; // still not up: the first try may have been lost
        void send({ type: "open" });
      }
      const seconds = Math.max(0, UNLOCK_WAIT - Math.round((Date.now() - started) / 1000));
      text.textContent = state === "notRunning" || state === "noHost"
        ? `Starting MYLE… The sign-in waits for it (${seconds}s).`
        : `Unlock your vault in MYLE (Windows Hello or your master password). The sign-in carries on by itself (${seconds}s).`;
      if (state === "noHost" || state === "disabled") break;
    }
    if (!mine()) return;
    text.textContent = "MYLE did not open in time. Open and unlock it, then press Try again.";
  }

  /* Whether MYLE takes part for this site; else the browser's own passkeys. With MYLE closed or locked the user is asked to open it, and the request goes on by itself after: the vault may hold this site's passkey, and not asking at all is what makes it look like MYLE has none. */
  async function passkeysHere(id, options, retry) {
    // Only a page the user just acted on (a click, a key) may start MYLE or bring it forward and ask for Windows Hello. A request made without one (on load, in the background) waits for the user's own click on the card, so no page can raise MYLE, or sign in through it, by itself.
    const activated = globalThis.navigator?.userActivation?.isActive === true;
    const listed = await send({ type: "passkeyList", rpId: options.rpId, allow: options.allow ?? [], wake: activated });
    debug("MYLE's list", listed?.ok ?
      { rpId: listed.rpId, found: listed.passkeys?.length ?? 0, notAskedFor: listed.unlisted ?? 0, mylesIds: listed.unlistedIds ?? [] } :
      { error: listed?.error ?? "none", known: listed?.known ?? false, detail: listed?.detail ?? "" });
    if (question() !== id) return null;
    if (listed?.ok && Array.isArray(listed.passkeys)) return listed;
    const site = options.rpId || siteName;
    const closed = listed?.error === "notRunning";
    const locked = listed?.error === "locked";
    if (locked || closed) {
      // Asked before MYLE knows this site: "there may be one" is enough. It is the answer, not the question, that has to be accurate: MYLE leaves the sign-in to the browser when it turns out to have nothing.
      const title = listed?.known
        ? `Your passkey for ${site} is in MYLE`
        : closed
          ? "Open MYLE to use your passkey"
          : "Your MYLE vault is locked";
      const line = closed
        ? "MYLE is not running. Open it and unlock your vault: the sign-in carries on by itself."
        : listed?.known
          ? "Unlock your vault in MYLE: the sign-in carries on by itself once it is open."
          : "A passkey saved in MYLE is used from here. Unlock your vault: this carries on by itself once it is open.";
      let waiting = false;
      const text = ask(id, title, line, [
        anotherDevice(id),
        ["Try again", false, () => retry()],
        [closed ? "Open MYLE" : "Unlock in MYLE", true, (button, shown) => {
          button.disabled = true;
          shown.textContent = closed ? "Opening MYLE… Unlock your vault there." : "Unlock your vault in the MYLE window.";
          void send({ type: "open" });
          if (!waiting) {
            waiting = true;
            void carryOnWhenUnlocked(id, shown, retry);
          }
        }],
      ]);
      // MYLE has this site's passkey (or is merely locked): it is started and brought forward at once, asks to be unlocked (Windows Hello when it is on), and the sign-in carries on by itself.
      if (activated && (!closed || listed?.known)) {
        void send({ type: "open" });
        waiting = true;
        void carryOnWhenUnlocked(id, text, retry);
      }
    } else {
      claim(null);
      debug(`leaving it to the browser: ${listed?.error ?? "no answer"}`);
      // MYLE keeps its strict RP scope. The browser may also validate related origins, so a scope MYLE cannot serve is left to its original API.
      answerPage(id, { result: "native" });
    }
    return null;
  }

  // --- Passkey naming -------------------------------------------------------

  // A site's display name is separate from WebAuthn's random credential id. After a creation the user chose in MYLE, fill an explicit new naming field if the site offers one. Never submit it or guess an existing key.
  const PASSKEY_NAMING_FOR = 120_000;
  let passkeyNaming = null;

  function capturePasskeyNaming() {
    try {
      return new Set(deepAll("input"));
    } catch {
      return null;
    }
  }

  function stopPasskeyNaming() {
    const pending = passkeyNaming;
    passkeyNaming = null;
    if (!pending) return;
    pending.observer?.disconnect();
    clearTimeout(pending.expiry);
    clearTimeout(pending.checkTimer);
    for (const root of pending.roots) root.removeEventListener("input", pending.onInput, true);
  }

  function passkeyNamingTitle(dialog) {
    const labelled = (getAttr(dialog, "aria-labelledby") ?? "").split(/\s+/)
      .map((id) => document.getElementById(id)?.textContent ?? "").join(" ");
    const text = labelled || getAttr(dialog, "aria-label") ||
      dialog.querySelector('[role="heading"], h1, h2, h3')?.textContent || "";
    return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
  }

  function passkeyNameField(dialog, pending) {
    if (!visible(dialog)) return null;
    const title = passkeyNamingTitle(dialog);
    if (!/(?:pass\s*key|security\s*key|κλειδι.{0,30}(?:προσβα|ασφαλ))/u.test(title) ||
        !/\b(?:name|rename|nickname|label)\b|ονομα/u.test(title)) return null;
    // A rename editor might belong to an older key. Only an explicit credential-id match makes that editor eligible for this creation.
    const identifiers = [dialog, ...dialog.querySelectorAll("[data-credential-id]")]
      .map((element) => getAttr(element, "data-credential-id")).filter(Boolean);
    if (identifiers.some((id) => id !== pending.credentialId)) return null;
    // A newly mounted editor can still belong to an old credential. Without an exact ID, accept only a prompt explicitly naming a newly created key.
    const explicitlyNew = /\bnew(?:ly created)?\s+pass\s*key\b|\bpass\s*key\s+(?:you\s+)?just created\b|(?:^|\s)νεο(?:υ)?\s+κλειδι/u.test(title);
    if (!identifiers.includes(pending.credentialId) &&
        (!explicitlyNew || /\brename\b|μετονομα/u.test(title))) return null;
    const fields = [...dialog.querySelectorAll("input")].filter((field) =>
      usable(field) && ["text", ""].includes(field.type) && !pending.before.has(field) && !pending.edited.has(field) &&
      !/username|user.?name|email|password|search/i.test(`${field.name} ${field.id} ${autocompleteOf(field)}`),
    );
    return fields.length === 1 ? fields[0] : null;
  }

  function scanPasskeyNaming() {
    const pending = passkeyNaming;
    if (!pending) return;
    try {
      observePasskeyNaming(pending);
      const fields = deepAll('dialog, [role="dialog"]').map((dialog) => passkeyNameField(dialog, pending)).filter(Boolean);
      if (fields.length !== 1) return;
      // Disconnect before typing: the page's input handlers can redraw it.
      stopPasskeyNaming();
      setValue(fields[0], "MYLE");
    } catch {
      // Naming is best effort; it must never interrupt credential creation.
      stopPasskeyNaming();
    }
  }

  function observePasskeyNaming(pending) {
    for (const root of [document, ...shadowRoots()]) {
      if (pending.roots.has(root)) continue;
      pending.roots.add(root);
      // Root-local listeners see edits inside closed shadow roots as well.
      root.addEventListener("input", pending.onInput, true);
      pending.observer.observe(root === document ? document.documentElement : root, {
        childList: true, subtree: true, characterData: true, attributes: true,
        attributeFilter: ["role", "aria-label", "aria-labelledby", "aria-hidden", "hidden", "class", "style", "data-credential-id"],
      });
    }
  }

  function startPasskeyNaming(credentialId, before) {
    stopPasskeyNaming();
    if (typeof credentialId !== "string" || !credentialId || !(before instanceof Set)) return;
    try {
      const pending = { credentialId, before, edited: new WeakSet(), roots: new Set(), observer: null, expiry: 0, checkTimer: 0, onInput: null };
      passkeyNaming = pending;
      pending.onInput = (event) => {
        const field = event.composedPath?.()[0] ?? event.target;
        if (event.isTrusted && field instanceof HTMLInputElement) pending.edited.add(field);
      };
      pending.observer = new MutationObserver(() => {
        if (passkeyNaming !== pending || pending.checkTimer) return;
        pending.checkTimer = setTimeout(() => {
          pending.checkTimer = 0;
          if (passkeyNaming === pending) scanPasskeyNaming();
        }, 200);
      });
      observePasskeyNaming(pending);
      pending.expiry = setTimeout(() => passkeyNaming === pending && stopPasskeyNaming(), PASSKEY_NAMING_FOR);
      scanPasskeyNaming();
    } catch {
      stopPasskeyNaming();
    }
  }

  addEventListener("pagehide", stopPasskeyNaming);

  const busyLine = "If Windows Hello asks, confirm it is you.";

  async function offerNewPasskey(id, options) {
    stopPasskeyNaming();
    const listed = await passkeysHere(id, options, () => offerNewPasskey(id, options));
    if (!listed) return;
    const who = options.userName || options.userDisplayName || "your account";
    ask(id, `Save a passkey for ${listed.rpId}?`,
      `For ${who}, in your MYLE vault: it signs you in on every PC where you use MYLE.`, [
        cancel(id),
        anotherDevice(id),
        ["Save in MYLE", true, async (button, text) => {
          button.disabled = true;
          text.textContent = `Saving… ${busyLine}`;
          const beforeNaming = capturePasskeyNaming();
          const answer = await passkeyCall({
            type: "passkeyCreate",
            requestId: id,
            rpId: options.rpId,
            rpName: options.rpName,
            userId: options.userId,
            userName: options.userName,
            userDisplayName: options.userDisplayName,
            challenge: options.challenge,
            algorithms: options.algorithms,
            exclude: options.exclude,
            userVerification: options.userVerification,
          });
          // The same request is already with MYLE: its own answer comes.
          if (question() !== id || answer?.inProgress) return;
          if (answer?.ok && answer.credential) {
            closeQuestion();
            answerPage(id, { result: "credential", credential: answer.credential });
            startPasskeyNaming(answer.credential.id, beforeNaming);
          } else if (answer?.error === "notSupported") {
            // The site takes no key MYLE makes: the browser's own then.
            closeQuestion();
            answerPage(id, { result: "native" });
          } else {
            failed(id, text, answer?.error);
          }
        }],
      ]);
  }

  // --- Signing in ------------------------------------------------------------------

  const usePasskey = (options, credentialId, requestId) => passkeyCall({
    type: "passkeyGet",
    requestId,
    rpId: options.rpId,
    challenge: options.challenge,
    credentialId,
    userVerification: options.userVerification,
  });

  /* `afterUnlock`: the user just opened MYLE for this sign-in; with one passkey for it, that is the choice, and it is used at once. */
  async function offerSignIn(id, options, afterUnlock = false) {
    const listed = await passkeysHere(id, options, () => offerSignIn(id, options, true));
    if (!listed) return;
    if (!listed.passkeys.length) {
      if (listed.unlisted > 0) return notAskedFor(id, listed);
      claim(null);
      debug("MYLE has no passkey for this site: leaving it to the browser");
      return answerPage(id, { result: "native" });
    }
    const keys = document.createElement("div");
    keys.className = "choices";
    const text = ask(id, `Sign in to ${listed.rpId}`, "With a passkey saved in MYLE:", [cancel(id), anotherDevice(id)], [keys]);
    const signIn = async (key, words) => {
      for (const other of keys.querySelectorAll("button")) other.disabled = true;
      text.textContent = `${words} ${busyLine}`;
      const answer = await usePasskey(options, key.credentialId, id);
      if (question() !== id || answer?.inProgress) return;
      if (answer?.ok && answer.credential) {
        closeQuestion();
        answerPage(id, { result: "credential", credential: answer.credential });
      } else {
        failed(id, text, answer?.error);
      }
    };
    for (const key of listed.passkeys) {
      const button = item(key.userName || key.userDisplayName || "Passkey", key.title || listed.rpId, glyphAvatar("key"));
      button.addEventListener("click", (event) => {
        if (question() === id && !button.disabled && genuine(event, button)) void signIn(key, "Signing in…");
      });
      keys.append(button);
    }
    if (afterUnlock && listed.passkeys.length === 1) {
      debug("one passkey, MYLE just unlocked for it: signing in");
      const [only] = listed.passkeys;
      await signIn(only, `Signing in as ${only.userName || only.userDisplayName || "your account"}…`);
    }
  }

  /* MYLE has a passkey for the site, but the site asked only for others (its sign-in lists the passkeys it knows for the account): said, rather than stepping aside without a word. */
  function notAskedFor(id, listed) {
    const many = listed.unlisted > 1;
    ask(id, `${listed.rpId} did not ask for MYLE's passkey`,
      `MYLE has ${many ? `${listed.unlisted} passkeys` : "a passkey"} for ${listed.rpId}, but this sign-in asks for ` +
      `${many ? "others" : "another one"}. The site may not have ${many ? "them" : "it"} on file (if saving ${many ? "them" : "it"} there ` +
      "did not finish), or this is another account. Use another device now, then add a passkey again in the site's security settings.", [
        cancel(id),
        anotherDevice(id),
      ]);
  }

  /* For the menu on a sign-in field: the passkeys a waiting sign-in form (mediation: "conditional") can use. */
  async function passkeyChoices() {
    const none = { items: [], locked: false };
    const waiting = waitingPasskey;
    if (!waiting) return none;
    const listed = await send({ type: "passkeyList", rpId: waiting.options.rpId, allow: waiting.options.allow ?? [] });
    if (waitingPasskey !== waiting) return none;
    // MYLE has a passkey here but is locked or closed: the menu's own "Unlock MYLE" says so, and shows it once the vault opens.
    if (!listed?.ok) return { items: [], locked: listed?.known === true };
    if (!Array.isArray(listed.passkeys)) return none;
    const items = listed.passkeys.map((key) => {
      const button = item(key.userName || key.userDisplayName || "Passkey", `Passkey · ${listed.rpId}`, glyphAvatar("key"));
      button.addEventListener("click", async (event) => {
        if (!genuine(event, button)) return;
        const field = anchor();
        hidePanel();
        if (waitingPasskey !== waiting) return showNote(field, "The sign-in form changed. Click the field again.");
        const answer = await usePasskey(waiting.options, key.credentialId, waiting.id);
        if (answer?.ok && answer.credential && waitingPasskey === waiting) {
          waitingPasskey = null;
          answerPage(waiting.id, { result: "credential", credential: answer.credential });
        } else {
          showNote(field, passkeyErrors[answer?.error]?.[1] ?? problems[answer?.error] ?? "MYLE could not sign in with that passkey.");
        }
      });
      return button;
    });
    return { items, locked: false };
  }

  // --- The page's requests -------------------------------------------------------------

  addEventListener("message", (event) => {
    if (event.source !== window || event.data?.source !== FROM_PAGE || event.data.kind !== "trace") return;
    const { event: what, data } = event.data;
    if (typeof what === "string" && what.length < 40) debug(`page: ${what}`, data && typeof data === "object" ? data : "");
  });

  if (window === window.top) {
    addEventListener("message", (event) => {
      if (event.source !== window || event.data?.source !== FROM_PAGE || event.data.kind === "trace") return;
      const { id, kind, options } = event.data;
      if (typeof id !== "string" || id.length > 80) return;
      // A question asked before this script started comes again when it says hello; one that was heard anyway is answered once.
      if (kind !== "abort") {
        if (heard.has(id)) return;
        heard.add(id);
        if (heard.size > 200) heard.delete(heard.values().next().value);
        // Heard: passkeys.js stops waiting for this copy to answer at all.
        window.postMessage({ source: TO_PAGE, kind: "ack", id }, location.origin);
      }
      if (kind === "abort") {
        void send({ type: "passkeyCancel", requestId: id });
        if (waitingPasskey?.id === id) waitingPasskey = null;
        if (question() === id) closeQuestion();
        return;
      }
      debug(`asked: ${kind}`, { rpId: options?.rpId ?? "(page host)", allow: options?.allow ?? [] });
      if (!options || typeof options !== "object") return answerPage(id, { result: "native" });
      if (kind === "conditional") {
        waitingPasskey = { id, options };
        return;
      }
      // A newer request takes the place of the one on screen.
      const before = question();
      if (before) {
        void send({ type: "passkeyCancel", requestId: before });
        if (isPasskeyRequest(before)) refuse(before, "cancelled");
      }
      claim(id);
      if (kind === "create") void offerNewPasskey(id, options);
      else if (kind === "get") void offerSignIn(id, options);
      else {
        claim(null);
        answerPage(id, { result: "native" });
      }
    });
    // Listening now: the page-world part asks again what it asked before. It also learns that this copy says when it heard a question.
    window.postMessage({ source: TO_PAGE, kind: "hello", acks: true }, location.origin);
  }

  addEventListener("pagehide", (event) => {
    // Kept in the back/forward cache, the page's waiting sign-in form (a conditional request) is still there when the user comes back.
    const kept = event?.persisted === true;
    const requests = new Set([question(), kept ? null : waitingPasskey?.id].filter(Boolean));
    claim(null);
    if (!kept) waitingPasskey = null;
    for (const requestId of requests) void send({ type: "passkeyCancel", requestId });
    if (requests.size) void send({ type: "stopWaiting" });
    my.hideCard();
  });

  Object.assign(my, { passkeys: true, passkeyChoices });
})();
