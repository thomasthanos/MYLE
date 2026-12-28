// MYLE Passwords, on the page. These files run in order in every page and frame, beside the page's own scripts and out of their sight, and share one object (`__myle`): core (this one: messages, settings, finding things in the page), fields (which fields are which, and filling them), layer (the menu and the cards as they are drawn, and which clicks count), menu, save, passkeys, codes, forms (cards and addresses) and guard (is it the right website?). Nothing is filled without a click.
// The page's own scripts share the document, so all of it assumes they may be hostile: only the user's real input counts (event.isTrusted), never events a script makes up; the menu is drawn in a closed shadow root in the browser's top layer, styled so the page cannot hide or restyle it, and a click on it counts only once it has been on screen, still and untouched, for half a second, and (where the browser can tell) while nothing is drawn over it; nothing is filled into hidden fields or into a form that sends over plain http, and only a password the user typed (or picked in the menu) is offered for saving.
(() => {
  const ext = globalThis.browser ?? globalThis.chrome;
  if (Object.hasOwn(globalThis, "__myle") || !(document.documentElement instanceof HTMLHtmlElement)) return;
  // Two copies installed (the store's, and one loaded from a folder): the first one in a page serves it, so nothing shows twice. A copy left behind by an update of this same extension (its value is our id) has lost its extension, so this one takes the page over.
  const COPY = "data-myle-passwords";
  const owned = ext.runtime.id;
  const owner = document.documentElement.getAttribute(COPY);
  if (owner !== null && owner !== owned) return;
  document.documentElement.setAttribute(COPY, owned);

  // --- Messages ---------------------------------------------------------------

  /* After the extension is updated or reloaded, this copy in a page that was already open has no extension any more: the browser refuses it at once ("Extension context invalidated"). Every request then answers "reloaded" (passkey calls go back to the browser's own instead of waiting forever), and a fresh copy may take the page over. */
  function orphaned() {
    try {
      if (document.documentElement.getAttribute(COPY) === owned) document.documentElement.removeAttribute(COPY);
    } catch {
      // The page is going away.
    }
  }
  const lost = () => ({ ok: false, error: ext.runtime?.id ? "noHost" : "reloaded" });

  function send(message) {
    try {
      return ext.runtime.sendMessage(message).catch(lost);
    } catch {
      orphaned();
      return Promise.resolve({ ok: false, error: "reloaded" });
    }
  }

  // --- Settings ----------------------------------------------------------------

  /* From the toolbar popup, kept by the browser: read here without waking the extension. `recent`: until when something waits for a page of this browser (a login to save, a 2FA step after a sign-in); past it, a page asks the extension nothing on its own but the number on its button (`count`). */
  const settings = { debug: false, mark: true, offers: true, theme: "dark", recent: 0, count: true, guard: true };

  function take(values) {
    for (const [name, value] of Object.entries(values)) {
      if (name in settings && typeof value === typeof settings[name]) settings[name] = value;
    }
  }

  const settled = (async () => {
    try {
      take(await ext.storage.local.get(Object.keys(settings)));
    } catch {
      // As they are by default.
    }
  })();
  ext.storage.onChanged?.addListener((changes, area) => {
    if (area === "local") take(Object.fromEntries(Object.entries(changes).map(([name, { newValue }]) => [name, newValue])));
  });

  // The number on the toolbar button: said once by the page itself, also when it comes back from the browser's own cache.
  if (window === window.top) {
    const here = () => void settled.then(() => settings.count && send({ type: "here" }));
    here();
    addEventListener("pageshow", (event) => event.persisted && here());
  }

  /** Something of this browser waits for a page: a login just sent, a sign-in just made. */
  const somethingWaits = () => settings.recent > Date.now();

  // --- Debug log --------------------------------------------------------------- Off unless "Debug log" is on in the toolbar popup. Then every passkey step shows in this page's console (F12 → Console), as "[MYLE passkeys]": never a challenge, a key or a password.

  const debug = (...parts) => settings.debug && console.info("%c[MYLE passkeys]", "color:#848ede;font-weight:600", ...parts);
  void settled.then(() => {
    if (!settings.debug) return;
    debug(`extension ${ext.runtime.getManifest?.().version ?? "?"} on ${location.origin}${window === window.top ? "" : " (a frame)"}`);
    // The page-world part answers with how things stand there.
    window.postMessage({ source: "myle-passkeys/extension", kind: "ping" }, location.origin === "null" ? "*" : location.origin);
  });

  // --- Finding things ------------------------------------------------------------

  const siteName = location.hostname.replace(/^www\./, "");

  // A page can shadow a form's methods and properties with fields named after them (<input name="action">), so these come from the prototypes.
  const getAttr = (el, name) => (name === "autocomplete" && el === quiet.field ? quiet.was : Element.prototype.getAttribute.call(el, name));
  /* The field the browser is asked to keep its own suggestions away from (layer.js), and what the page itself says there: that is what everything here goes by. */
  const quiet = { field: null, was: null, said: "" };
  const autocompleteOf = (field) => (field === quiet.field ? quiet.said : field.autocomplete);
  const queryAll = (scope, selector) => [
    ...(scope instanceof Document ? Document.prototype : scope instanceof DocumentFragment ?
      DocumentFragment.prototype : Element.prototype).querySelectorAll.call(scope, selector),
  ];

  // Sign-in forms built of web components keep their fields in shadow roots, out of reach of a plain query. These look inside them too, a few levels down and over a bounded number of elements, once per task.
  const SHADOW_DEPTH = 6;
  const SHADOW_BUDGET = 15_000;
  let knownRoots = null;

  /* An element's shadow root: open ones, and closed ones where the browser shows them to extensions. */
  function openRoot(el) {
    try {
      return el.openOrClosedShadowRoot ?? ext.dom?.openOrClosedShadowRoot?.(el) ?? el.shadowRoot ?? null;
    } catch {
      return el.shadowRoot ?? null;
    }
  }

  function shadowRoots() {
    if (knownRoots) return knownRoots;
    const roots = [];
    let budget = SHADOW_BUDGET;
    const walk = (scope, depth) => {
      const walker = document.createTreeWalker(scope, NodeFilter.SHOW_ELEMENT);
      for (let el = walker.nextNode(); el && budget > 0; el = walker.nextNode()) {
        budget--;
        if (el === my.host) continue;
        const shadow = openRoot(el);
        if (shadow && depth < SHADOW_DEPTH) {
          roots.push(shadow);
          walk(shadow, depth + 1);
        }
      }
    };
    if (document.documentElement) walk(document.documentElement, 1);
    knownRoots = roots;
    queueMicrotask(() => (knownRoots = null));
    return roots;
  }

  /** Every element matching `selector`, in the page and in its web components. */
  function deepAll(selector) {
    const found = queryAll(document, selector);
    for (const root of shadowRoots()) found.push(...queryAll(root, selector));
    return found;
  }

  /** The element that has the focus, inside web components too. */
  function deepActive() {
    let el = document.activeElement;
    for (let depth = 0; el && depth < SHADOW_DEPTH; depth++) {
      const inner = el === my.host ? null : openRoot(el)?.activeElement;
      if (!inner) break;
      el = inner;
    }
    return el;
  }

  /** `el.closest(selector)`, looking past the web components it sits in. */
  function closestDeep(el, selector) {
    for (let node = el, depth = 0; node && depth <= SHADOW_DEPTH; depth++) {
      const found = node.closest?.(selector);
      if (found) return found;
      node = node.getRootNode?.().host ?? null;
    }
    return null;
  }

  /** Lowercase and without accents, to look for words in: "Όνομα Χρήστη" → "ονομα χρηστη". */
  const plain = (text) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

  const my = {
    ext, settings, settled, somethingWaits, send, lost, orphaned, debug, siteName, plain,
    getAttr, quiet, autocompleteOf, queryAll, shadowRoots, deepAll, deepActive, closestDeep,
    /** The menu's own element, once there is one (layer.js). */
    host: null,
  };
  Object.defineProperty(globalThis, "__myle", { value: my });
})();
