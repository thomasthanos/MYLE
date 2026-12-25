// 2FA: the codes menu that opens by itself on the step after a sign-in, and the key a site shows when 2FA is turned on, kept with the site's login.
(() => {
  const my = Object.getOwnPropertyDescriptor(globalThis, "__myle")?.value;
  if (!my || my.codes) return;
  const {
    settled, somethingWaits, send, siteName, getAttr, queryAll, deepActive, visible, isCodeField, showCodesFor, accountsOnPage,
    menuOpen, anchor, ask, closeQuestion, question, cardOpen, genuine, item, avatarFor, problems,
  } = my;

  // --- 2FA right after signing in --------------------------------------------- A password was sent or filled on this site in this tab a moment ago: for a minute, the first 2FA code field that gets the focus opens the codes menu by itself, once. Filling still takes the user's click.

  const CODE_WATCH_MS = 60_000;
  let codeWatch = null;
  /** The codes menu opened by itself on this page already (once is enough). */
  let codeOffered = false;

  async function watchForCode() {
    if (codeWatch || codeOffered) return;
    codeWatch = {};
    const recent = await send({ type: "recentSignIn" });
    if (recent?.recent !== true) {
      codeWatch = null;
      return;
    }
    let offered = false;
    let pending = 0;
    const stop = () => {
      observer.disconnect();
      clearTimeout(pending);
      clearTimeout(timer);
      document.removeEventListener("focusin", onFocus, true);
      codeWatch = null;
    };
    const offerFor = (field) => {
      if (offered || !(field instanceof HTMLInputElement) || !isCodeField(field)) return;
      offered = true;
      codeOffered = true;
      stop();
      // Already showing its codes, or the user is in the page's menu: no.
      if (anchor() !== field || !menuOpen()) void showCodesFor(field);
    };
    const onFocus = (event) => {
      if (event.isTrusted) offerFor(event.composedPath().find((el) => el instanceof HTMLInputElement));
    };
    // The page changing (the 2FA step drawn): the focused field looked at, at most a few times a second.
    const observer = new MutationObserver(() => {
      if (!pending) pending = setTimeout(() => {
        pending = 0;
        offerFor(deepActive());
      }, 400);
    });
    const timer = setTimeout(stop, CODE_WATCH_MS);
    document.addEventListener("focusin", onFocus, true);
    if (document.documentElement) observer.observe(document.documentElement, { childList: true, subtree: true });
    offerFor(deepActive());
  }

  // The extension is asked only when a sign-in was just made in this browser.
  void settled.then(() => somethingWaits() && watchForCode());

  // --- 2FA keys on a setup page ----------------------------------------------- A site turning on 2FA shows its key: a QR code, and mostly the key as text too ("Can't scan it?"). MYLE offers to keep the key with the site's login, so it fills the codes from then on. A QR code alone is read from the toolbar popup.

  // Whole words only: "2fa" inside a hex or base64 blob, or a "one-time purchase", is no 2FA setup.
  const SETUP_WORDS = /authenticator|two.?factor|two.?step|\b2fa\b|\bmfa\b|setup key|secret key|can.?t scan|scan (?:the|this) (?:qr|code)|enter (?:this|the) (?:key|code)|one.?time (?:code|password|passcode|pin)|\btotp\b|σάρωσ|εφαρμογή ελέγχου ταυτότητας|επαλήθευση (?:δύο|σε δύο)|zwei.?faktor|deux facteurs|dos (?:factores|pasos)|due fattori/i;
  /** Words that go with a QR code to scan, in the key's own part of the page. */
  const SCAN_WORDS = /scan|authenticator|setup key|secret key|can.?t scan|manual|2fa|two.?factor|totp|σάρωσ|σκανάρ|κλειδί|escane|scann/i;
  const offeredKeys = new Set();
  let keyTimer = 0;
  let keyOffers = 0;

  /** A 2FA key in `text`: an otpauth:// link, or the key written out. */
  function keyIn(text) {
    const link = text.match(/otpauth:\/\/totp\/[^\s"'<>]+/i)?.[0];
    if (link) return link;
    const plain = text.trim();
    if (plain.length < 16 || plain.length > 160) return null;
    const bare = plain.replace(/[\s-]/g, "").replace(/=+$/, "");
    if (bare.length < 16 || bare.length > 128 || !/^[A-Z2-7]+$/i.test(bare)) return null;
    // Letters alone and short: more likely a word or an id than a key; and keys are written in one case.
    if (!/[2-7]/.test(bare) && bare.length < 26) return null;
    if (bare !== bare.toUpperCase() && bare !== bare.toLowerCase()) return null;
    return plain;
  }

  /** Pictures read already, and whether each was a QR code. */
  const readPictures = new WeakMap();
  const loadingPictures = new Map();

  /** A not-yet-loaded QR candidate gets one later look, without caching a failure. */
  function waitForPicture(el) {
    if (loadingPictures.has(el)) return;
    const ready = (event) => {
      el.removeEventListener("load", ready);
      el.removeEventListener("error", ready);
      loadingPictures.delete(el);
      if (event.type === "error") readPictures.set(el, false);
      else scanForKey();
    };
    loadingPictures.set(el, ready);
    el.addEventListener("load", ready, { once: true });
    el.addEventListener("error", ready, { once: true });
  }

  /* A picture shaped like a QR code: square, 90–600 px, not rounded (an avatar) and not named as something else; one read and found not to be a QR code is not. */
  function qrShaped(el) {
    if (readPictures.get(el) === false) return false;
    const r = el.getBoundingClientRect();
    if (r.width < 90 || r.width > 600 || Math.abs(r.width - r.height) > r.width * 0.12 || !visible(el)) return false;
    const names = `${el.getAttribute?.("alt") ?? ""} ${el.getAttribute?.("class") ?? ""} ${el.id}`.slice(0, 300);
    if (/avatar|logo|profile|icon|photo|banner/i.test(names)) return false;
    return (parseFloat(getComputedStyle(el).borderTopLeftRadius) || 0) < r.width * 0.15;
  }

  /* The grey levels of a picture on the page, when the page lets them be read (not an image from another site), at most 480 px wide. */
  async function greyOf(el) {
    const r = el.getBoundingClientRect();
    const scale = Math.min(1, 480 / Math.max(r.width, r.height));
    const width = Math.max(1, Math.round(r.width * scale));
    const height = Math.max(1, Math.round(r.height * scale));
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    ctx.fillStyle = "#fff";
    ctx.fillRect(0, 0, width, height);
    try {
      if (el instanceof SVGSVGElement) {
        const source = new XMLSerializer().serializeToString(el);
        const image = new Image();
        image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(source)}`;
        await image.decode();
        ctx.drawImage(image, 0, 0, width, height);
      } else {
        if (el instanceof HTMLImageElement && !el.complete) return null;
        ctx.drawImage(el, 0, 0, width, height);
      }
      const rgba = ctx.getImageData(0, 0, width, height).data;
      const grey = new Uint8Array(width * height);
      for (let i = 0; i < grey.length; i++) {
        grey[i] = (rgba[i * 4] * 299 + rgba[i * 4 + 1] * 587 + rgba[i * 4 + 2] * 114) / 1000;
      }
      let text = "";
      for (let i = 0; i < grey.length; i += 0x8000) text += String.fromCharCode(...grey.subarray(i, i + 0x8000));
      return { width, height, pixels: btoa(text) };
    } catch {
      // A picture from another site: it cannot be read.
      return null;
    }
  }

  /** Words about scanning near a picture (in its own part of the page). */
  function scanWordsNear(el) {
    let scope = el.parentElement;
    for (let depth = 0; scope && depth < 4; depth++, scope = scope.parentElement) {
      if (scope === document.body || scope === document.documentElement) break;
      if (SCAN_WORDS.test((scope.textContent ?? "").slice(0, 4000))) return true;
    }
    return false;
  }

  /* A QR code on the page that holds a 2FA link: read by MYLE. Only a QR-shaped picture with words about scanning near it is read at all, and each picture once. */
  async function linkInQr() {
    for (const el of queryAll(document, "img, canvas, svg").slice(0, 60)) {
      if (readPictures.has(el) || !qrShaped(el)) continue;
      if (!scanWordsNear(el)) {
        readPictures.set(el, false);
        continue;
      }
      if (el instanceof HTMLImageElement && !el.complete) {
        waitForPicture(el);
        continue;
      }
      const grey = await greyOf(el);
      if (!grey) {
        // From another site, or not loaded: not tried again and again.
        readPictures.set(el, false);
        continue;
      }
      const answer = await send({ type: "qrPixels", ...grey });
      const link = answer?.ok && typeof answer.link === "string" ? answer.link : null;
      readPictures.set(el, !!link);
      if (link) return link;
    }
    return null;
  }

  /* A 2FA setup is a QR code with its key written right beside it, and words about scanning it; a key alone in a page about 2FA is not. */
  function besideQr(el) {
    let scope = el.parentElement;
    for (let depth = 0; scope && depth < 3; depth++, scope = scope.parentElement) {
      if (scope === document.body || scope === document.documentElement || /^(MAIN|ARTICLE)$/.test(scope.tagName)) break;
      const pictures = queryAll(scope, "img, canvas, svg");
      if (pictures.length > 12) return false;
      if (pictures.some(qrShaped)) return SCAN_WORDS.test((scope.textContent ?? "").slice(0, 4000));
    }
    return false;
  }

  /** The page's own text, as a reader sees it: not its scripts or styles. */
  function pageText(limit = 200_000) {
    if (!document.body) return "";
    const skip = new Set(["SCRIPT", "STYLE", "NOSCRIPT", "TEMPLATE", "TEXTAREA"]);
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT, {
      acceptNode: (node) => (skip.has(node.parentElement?.tagName) ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT),
    });
    let text = "";
    for (let node = walker.nextNode(); node && text.length < limit; node = walker.nextNode()) text += ` ${node.data}`;
    return text;
  }

  async function findSetupKey() {
    aboutCodes = SETUP_WORDS.test(pageText());
    if (!aboutCodes) return null;
    // The QR code itself, where the page lets it be read.
    const fromQr = await linkInQr();
    if (fromQr) return fromQr;
    // A QR code's own link, given as a link: nothing else needed.
    for (const link of queryAll(document, 'a[href^="otpauth:" i]')) {
      const key = keyIn(getAttr(link, "href") ?? "");
      if (key) return key;
    }
    for (const input of queryAll(document, "input, textarea")) {
      if ((input.readOnly || input.disabled) && visible(input)) {
        const key = keyIn(input.value);
        if (key && besideQr(input)) return key;
      }
    }
    // Written out, maybe a span per group of four.
    const candidates = queryAll(document, "code, kbd, samp, pre, strong, b, span, p, div, td, li, dd");
    for (const el of candidates.slice(0, 4000)) {
      if (el.childElementCount > 16) continue;
      const text = el.textContent ?? "";
      if (text.length < 16 || text.length > 160) continue;
      const key = keyIn(text);
      if (key && visible(el) && (key.startsWith("otpauth:") || besideQr(el))) return key;
    }
    return null;
  }

  /** "Not now": this key is not offered again on this site. */
  const notNow = (secret) => () => {
    closeQuestion();
    void send({ type: "keyDismiss", secret });
  };

  /* Says how it went, then closes, unless another question (a passkey sign-in) has taken its place meanwhile. */
  function settleKey(text, words, id) {
    text.textContent = words;
    setTimeout(() => question() === id && closeQuestion(), 3200);
  }

  async function offerKey(secret) {
    const id = `totp-${++keyOffers}`;
    // Turned down before, or kept already: not asked again.
    const worth = await send({ type: "keyWorth", secret });
    if (worth?.offer === false) return;
    const answer = await send({ type: "logins" });
    if (question()) return;
    if (!answer?.ok) {
      if (answer?.error === "locked") {
        ask(id, "Keep this 2FA key in MYLE?", "Your vault is locked. Unlock it in MYLE, then press Try again.", [
          ["Not now", false, notNow(secret)],
          ["Open MYLE", false, () => send({ type: "open" })],
          ["Try again", true, () => {
            closeQuestion();
            void offerKey(secret);
          }],
        ]);
      }
      return;
    }
    const logins = answer.logins ?? [];
    const named = accountsOnPage(logins, null);
    const exact = logins.filter((login) => login.exact);
    const choices = named.length ? named : exact.length ? exact : logins;
    const save = async (login, text) => {
      text.textContent = "Saving…";
      const saved = await send({ type: "saveTotp", id: login?.id ?? null, secret });
      if (question() !== id) return;
      if (saved?.ok) {
        settleKey(text, "Saved. When the site asks for a code, click its field: MYLE fills it.", id);
      } else {
        settleKey(text, problems[saved?.error] ?? "MYLE could not keep that key. Add it to the login in MYLE instead.", id);
      }
    };
    const why = "MYLE keeps it in your vault and fills this site's 2FA codes for you.";
    if (choices.length === 1) {
      const [login] = choices;
      ask(id, "Use MYLE for the 2FA codes?",
        `${why} It goes with ${login.title || siteName} (${login.username || "no user name"})` +
          (login.totp ? ", in place of the key it has now." : "."), [
          ["Not now", false, notNow(secret)],
          ["Save", true, (button, text) => {
            button.disabled = true;
            return save(login, text);
          }],
        ]);
    } else if (choices.length > 1) {
      const list = document.createElement("div");
      list.className = "choices";
      const text = ask(id, "Use MYLE for the 2FA codes?", `${why} Which login is it for?`, [["Not now", false, notNow(secret)]], [list]);
      for (const login of choices) {
        const title = login.title || login.site || "Login";
        const button = item(title, login.username || "No user name", avatarFor(login, title), login.totp ? "has a key" : "");
        button.addEventListener("click", (event) => {
          if (question() !== id || button.disabled || !genuine(event, button)) return;
          for (const other of list.querySelectorAll("button")) other.disabled = true;
          void save(login, text);
        });
        list.append(button);
      }
    } else {
      ask(id, "Use MYLE for the 2FA codes?", `${why} No login for ${siteName} is in MYLE yet: the key is kept as a new one.`, [
        ["Not now", false, notNow(secret)],
        ["Save", true, (button, text) => {
          button.disabled = true;
          return save(null, text);
        }],
      ]);
    }
  }

  let scanning = false;
  /* The page is read whole only when what it just added has to do with 2FA (or, on a page that is about it, brings a new picture), and less and less often while nothing is found: a page that never stops changing costs nothing. */
  const KEY_SCAN_EVERY = 2000;
  const KEY_SCAN_SLOWEST = 60_000;
  let keyWatcher = null;
  let keyWatching = true;
  /** The page spoke of 2FA when it was last read. */
  let aboutCodes = false;
  let scanEvery = KEY_SCAN_EVERY;
  let lastScan = 0;

  function stopKeyWatch() {
    keyWatching = false;
    keyWatcher?.disconnect();
    clearTimeout(keyTimer);
    keyTimer = 0;
    for (const [el, ready] of loadingPictures) {
      el.removeEventListener("load", ready);
      el.removeEventListener("error", ready);
    }
    loadingPictures.clear();
  }

  function scanForKey() {
    if (!keyWatching || keyTimer) return;
    const wait = Math.max(KEY_SCAN_EVERY, lastScan + scanEvery - Date.now());
    keyTimer = setTimeout(async () => {
      keyTimer = 0;
      if (scanning || question() || cardOpen()) return;
      scanning = true;
      lastScan = Date.now();
      try {
        const key = await findSetupKey();
        const fresh = keyWatching && key && !offeredKeys.has(key);
        scanEvery = fresh ? KEY_SCAN_EVERY : Math.min(scanEvery * 2, KEY_SCAN_SLOWEST);
        if (!fresh) return;
        offeredKeys.add(key);
        void offerKey(key);
      } catch {
        // The page changed while it was read: the next change looks again.
      } finally {
        scanning = false;
      }
    }, wait);
  }

  /** Whether what the page just added is worth reading it again for a key. */
  function worthReading(changes) {
    let budget = 40;
    for (const { addedNodes } of changes) {
      for (const node of addedNodes) {
        if (budget-- <= 0) return aboutCodes;
        if (node.nodeType === Node.TEXT_NODE ? SETUP_WORDS.test(node.data.slice(0, 2000)) :
          node.nodeType === Node.ELEMENT_NODE && (SETUP_WORDS.test((node.textContent ?? "").slice(0, 20_000)) ||
            (aboutCodes && (/^(?:IMG|CANVAS|svg)$/i.test(node.tagName) || node.querySelector("img, canvas, svg"))))) return true;
      }
    }
    return false;
  }

  if (window === window.top && document.documentElement) {
    let address = location.href;
    keyWatcher = new MutationObserver((changes) => {
      if (keyTimer) return;
      if (location.href !== address) {
        // Another view of a web app: looked at afresh.
        address = location.href;
        scanEvery = KEY_SCAN_EVERY;
        aboutCodes = false;
        scanForKey();
      } else if (worthReading(changes)) scanForKey();
    });
    keyWatcher.observe(document.documentElement, { childList: true, subtree: true });
    addEventListener("pagehide", stopKeyWatch, { once: true });
    scanForKey();
  }

  Object.assign(my, { codes: true, watchForCode });
})();
