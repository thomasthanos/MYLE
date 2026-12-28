import assert from "node:assert/strict";
import test from "node:test";
import vm from "node:vm";
import { popupFiles, read } from "./extension-files.mjs";
// The popup's real scripts, run against a small DOM of its own: elements, text, attributes, classes, events (with bubbling) and focus, nothing more.
const html = read("popup.html");
const css = read("popup.css");
class Node {
  constructor(tag, document) {
    this.tagName = tag.toUpperCase();
    this.ownerDocument = document;
    this.childNodes = [];
    this.parent = null;
    this.attributes = new Map();
    this.listeners = new Map();
    this.classes = new Set();
    this.dataset = {};
    this.style = { props: {}, setProperty(key, value) { this.props[key] = value; } };
    this.hidden = false;
    this.value = "";
    this.checked = false;
    const node = this;
    this.classList = {
      add: (...names) => names.forEach((name) => node.classes.add(name)),
      remove: (...names) => names.forEach((name) => node.classes.delete(name)),
      contains: (name) => node.classes.has(name),
      toggle: (name, force = !node.classes.has(name)) => (force ? node.classes.add(name) : node.classes.delete(name), force),
    };
  }
  get isConnected() {
    let top = this;
    while (top.parent) top = top.parent;
    return this.ownerDocument.top.has(top);
  }
  replaceWith(...nodes) {
    const at = this.parent.childNodes.indexOf(this);
    const { parent } = this;
    const rest = parent.childNodes.slice(at + 1);
    parent.childNodes = parent.childNodes.slice(0, at);
    this.parent = null;
    parent.append(...nodes);
    parent.childNodes.push(...rest);
  }
  get className() { return [...this.classes].join(" "); }
  set className(value) { this.classes = new Set(String(value).split(/\s+/).filter(Boolean)); }
  get children() { return this.childNodes.filter((child) => typeof child !== "string"); }
  get textContent() { return this.childNodes.map((child) => (typeof child === "string" ? child : child.textContent)).join(""); }
  set textContent(value) { this.replaceChildren(String(value)); }
  append(...nodes) {
    for (const node of nodes) {
      if (node === null || node === undefined) continue;
      if (typeof node === "string") this.childNodes.push(node);
      else {
        node.remove();
        node.parent = this;
        this.childNodes.push(node);
      }
    }
  }
  prepend(...nodes) {
    const rest = this.childNodes;
    this.childNodes = [];
    this.append(...nodes);
    this.childNodes.push(...rest);
  }
  replaceChildren(...nodes) {
    for (const child of this.children) child.parent = null;
    this.childNodes = [];
    this.append(...nodes);
  }
  remove() {
    if (!this.parent) return;
    this.parent.childNodes = this.parent.childNodes.filter((child) => child !== this);
    this.parent = null;
  }
  setAttribute(key, value) { this.attributes.set(key, String(value)); }
  getAttribute(key) { return this.attributes.has(key) ? this.attributes.get(key) : null; }
  removeAttribute(key) { this.attributes.delete(key); }
  addEventListener(type, listener) {
    if (!this.listeners.has(type)) this.listeners.set(type, []);
    this.listeners.get(type).push(listener);
  }
  dispatch(type, init = {}) {
    const event = { type, target: this, defaultPrevented: false, preventDefault() { this.defaultPrevented = true; }, ...init };
    for (let node = this; node; node = node.parent) {
      for (const listener of node.listeners.get(type) ?? []) listener(event);
    }
    for (const listener of this.ownerDocument.listeners.get(type) ?? []) listener(event);
    return event;
  }
  click() { return this.dispatch("click"); }
  focus() { this.ownerDocument.activeElement = this; }
  contains(node) {
    for (let at = node; at; at = at.parent) if (at === this) return true;
    return false;
  }
  descendants() {
    return this.children.flatMap((child) => [child, ...child.descendants()]);
  }
  querySelector(selector) {
    return this.descendants().find((node) => node.tagName === selector.toUpperCase()) ?? null;
  }
  /** Test helper: the buttons inside, by their text or label. */
  buttons() {
    return this.descendants().filter((node) => node.tagName === "BUTTON");
  }
}
function fakeDocument() {
  const document = {
    activeElement: null,
    top: new Set(),
    listeners: new Map(),
    ids: new Map(),
    createElement: (tag) => new Node(tag, document),
    createElementNS: (_ns, tag) => new Node(tag, document),
    getElementById: (id) => document.ids.get(id) ?? null,
    addEventListener(type, listener) {
      if (!document.listeners.has(type)) document.listeners.set(type, []);
      document.listeners.get(type).push(listener);
    },
  };
  const element = (id, tag, hidden = false) => {
    const node = new Node(tag, document);
    node.hidden = hidden;
    document.ids.set(id, node);
    document.top.add(node);
    return node;
  };
  document.documentElement = new Node("html", document);
  element("content", "main");
  element("site", "span");
  const chip = element("chip", "button", true);
  chip.append(element("chip-text", "span"));
  const searchRow = element("search-row", "div", true);
  searchRow.append(element("search", "input"), element("search-shortcut", "kbd"), element("clear-search", "button", true));
  element("live", "p");
  element("toast", "p", true);
  element("open", "button");
  element("gear", "button");
  for (const tab of ["logins", "vault", "generator", "codes"]) element(`tab-${tab}`, "button");
  element("version", "span");
  element("app-version", "span", true);
  return document;
}
function deferred() {
  let resolve;
  const promise = new Promise((done) => (resolve = done));
  return { promise, resolve };
}
const settle = async () => {
  for (let i = 0; i < 6; i++) await new Promise((done) => setImmediate(done));
};
/** Opens the popup on `url`; `answer(message)` answers what it sends. */
function popup(url, answer = () => ({ ok: true, enabled: true, state: "unlocked" }), kept = {}) {
  const document = fakeDocument();
  const sent = [];
  const timers = new Map();
  let nextTimer = 1;
  let activeTab = { id: 7, url };
  const window = { closed: false, close() { this.closed = true; } };
  const chrome = {
    runtime: {
      sendMessage: (message) => {
        sent.push(message);
        return Promise.resolve(answer(message));
      },
      getManifest: () => ({ version: "1.7.0" }),
    },
    tabs: { query: async () => [activeTab] },
    storage: { local: { get: async () => ({ ...kept }), set: async (values) => void Object.assign(kept, values) } },
    commands: { getAll: async () => [{ name: "open-menu", shortcut: "Ctrl+Shift+L" }] },
  };
  const context = vm.createContext({
    chrome,
    document,
    window,
    URL,
    console,
    setTimeout: (run, ms) => {
      const id = nextTimer++;
      timers.set(id, { run, ms });
      return id;
    },
    clearTimeout: (id) => timers.delete(id),
    setInterval: () => 0,
    clearInterval() {},
  });
  for (const file of popupFiles) vm.runInContext(read(file), context, { filename: file });
  const id = (name) => document.getElementById(name);
  const text = () => id("content").textContent;
  const runTimers = () => {
    for (const [key, timer] of [...timers]) {
      timers.delete(key);
      timer.run();
    }
  };
  /** A button of what the popup shows, by its text or its label. */
  const press = (words) => id("content").buttons().find((node) => words.test(`${node.textContent} ${node.getAttribute("aria-label") ?? ""}`)).click();
  return { context, document, window, sent, timers, id, text, runTimers, press, kept, setTab: (next) => (activeTab = next) };
}
const login = (extra = {}) => ({
  id: "a", title: "Example", username: "ana@example.com", site: "example.com", exact: true,
  totp: false, frameId: 0, frameSite: "example.com", embedded: false, ...extra,
});
test("MYLE's errors are told in words that say what to do", () => {
  const { context } = popup("chrome://newtab/");
  assert.match(context.errorView("hostMissing").text, /Browser filling is turned off/);
  assert.deepEqual([...context.errorView("hostMissing").actions.map(([label]) => label)], ["Open MYLE", "Try again"]);
  assert.match(context.errorView("hostForbidden").text, /Update MYLE to the latest version/);
  assert.equal(context.errorView("reloaded").title, "Reload the page");
  assert.equal(context.errorView("vaultError").text, "MYLE could not read your vault just now. Try again in a moment.");
  assert.match(context.reasonFor("noContent"), /reload it/);
});
test("the chip says whether MYLE is connected and the vault unlocked", () => {
  const { context } = popup("chrome://newtab/");
  const chip = (answer, old) => {
    const { tone, text, action } = context.chipFor(answer, old);
    return [tone, text, action];
  };
  assert.deepEqual(chip({ ok: true, enabled: true, state: "unlocked" }), ["ok", "Unlocked", null]);
  assert.deepEqual(chip({ ok: true, enabled: true, state: "locked" }), ["warn", "Locked", "open"]);
  assert.deepEqual(chip({ ok: true, enabled: true, state: "new" }), ["warn", "No vault", "open"]);
  assert.deepEqual(chip({ ok: true, enabled: false, state: "unlocked" }), ["warn", "Filling off", "open"]);
  assert.deepEqual(chip({ ok: false, error: "notRunning" }), ["idle", "Not running", "open"]);
  assert.deepEqual(chip({ ok: false, error: "hostMissing" }), ["bad", "Not connected", "open"]);
  assert.deepEqual(chip({ ok: true, enabled: true, state: "unlocked" }, true), ["warn", "Update MYLE", "open"]);
});
test("a browser page shows the chip and asks MYLE for nothing else", async () => {
  const opened = popup("chrome://newtab/");
  await settle();
  assert.deepEqual(opened.sent.map((message) => message.type), ["status"]);
  assert.match(opened.text(), /Not a web page/);
  assert.equal(opened.id("site").textContent, "Not a web page");
  assert.equal(opened.id("chip").hidden, false);
  assert.equal(opened.id("chip-text").textContent, "Unlocked");
});
test("a plain http page is not a secure page and its logins are not asked for", async () => {
  const opened = popup("http://example.com/login");
  await settle();
  assert.deepEqual(opened.sent.map((message) => message.type), ["status"]);
  assert.match(opened.text(), /Not a secure page/);
});
test("the status and the logins are asked for side by side", async () => {
  const opened = popup("https://example.com/login", (message) =>
    message.type === "tabLogins" ? { ok: true, logins: [login(), login({ id: "b", title: "Work" }), login({ id: "c" }), login({ id: "d" })] } :
      { ok: true, enabled: true, state: "unlocked", appVersion: "9.18.0", theme: "navy" });
  await settle();
  assert.deepEqual(opened.sent.map((message) => message.type).sort(), ["status", "tabLogins"]);
  assert.equal(opened.id("search-row").hidden, false, "four logins get a search box");
  assert.equal(opened.id("search").placeholder, "Search 4 logins");
  assert.equal(opened.id("app-version").textContent, "MYLE 9.18.0");
  assert.ok(opened.document.documentElement.classList.contains("navy"), "drawn in MYLE's own theme");
  assert.equal(opened.id("live").textContent, "4 logins for example.com");
  // Typing narrows the list, and says how many are left.
  opened.id("search").value = "work";
  opened.id("search").dispatch("input");
  assert.equal(opened.id("live").textContent, "1 of 4 logins shown");
});
test("search separates embedded sign-ins and requires an explicit fill when the destination is ambiguous", async () => {
  const opened = popup("https://example.com/login", (message) => {
    if (message.type === "tabLogins") return { ok: true, logins: [
      login({ id: "provider", title: "Provider", username: "provider@id.example.net", frameId: 9, frameSite: "id.example.net", embedded: true }),
      login(),
    ] };
    if (message.type === "fillTab") return { ok: true, applied: true };
    return { ok: true, state: "unlocked" };
  });
  await settle();
  assert.deepEqual(opened.id("content").children.map((group) => group.querySelector("h2").textContent),
    ["Logins for example.com", "Sign-in frame · id.example.net"]);
  const search = opened.id("search");
  search.dispatch("keydown", { key: "Enter" });
  assert.equal(opened.document.activeElement.getAttribute("aria-label"), "Fill Example");
  assert.equal(opened.sent.filter((message) => message.type === "fillTab").length, 0);
  search.value = "provider";
  search.dispatch("input");
  assert.equal(opened.id("content").children[0].hidden, true);
  search.dispatch("keydown", { key: "Enter" });
  assert.equal(opened.document.activeElement.getAttribute("aria-label"), "Fill Provider on id.example.net");
  assert.equal(opened.sent.filter((message) => message.type === "fillTab").length, 0);
  opened.id("clear-search").click();
  assert.equal(opened.id("content").children[0].hidden, false);
  assert.equal(opened.document.activeElement, search);
  search.value = "no-match";
  search.dispatch("input");
  assert.equal(opened.id("live").textContent, "0 of 2 logins shown");
  search.value = "ana@";
  search.dispatch("input");
  search.dispatch("keydown", { key: "Enter" });
  await settle();
  assert.deepEqual(opened.sent.filter((message) => message.type === "fillTab").map(({ id, frameId }) => [id, frameId]), [["a", 0]]);
});
test("reading the tab again: an earlier fill cannot close the popup any more", async () => {
  const fill = deferred();
  const opened = popup("https://example.com/login", (message) => {
    if (message.type === "tabLogins") return { ok: true, logins: [login({ title: message.tabId === 7 ? "Old tab" : "New tab" })] };
    if (message.type === "fillTab") return fill.promise;
    return { ok: true, state: "unlocked" };
  });
  await settle();
  opened.document.activeElement.click();
  opened.setTab({ id: 8, url: "https://next.example.com/login" });
  void opened.context.refresh();
  await settle();
  fill.resolve({ ok: true, applied: true });
  await settle();
  assert.match(opened.text(), /New tab/);
  assert.equal(opened.id("site").textContent, "next.example.com");
  assert.equal(opened.window.closed, false);
  assert.deepEqual(opened.sent.filter((message) => message.type === "tabLogins").map(({ tabId }) => tabId), [7, 8]);
});
test("a late list never covers a scanned 2FA key", async () => {
  const first = deferred();
  let lists = 0;
  const opened = popup("https://example.com/login", (message) => {
    if (message.type === "tabLogins") return ++lists === 1 ? first.promise : { ok: true, logins: [login()] };
    if (message.type === "scanTab") return { ok: true, link: "otpauth://totp/Example:ana?secret=JBSWY3DPEHPK3PXP", info: { issuer: "Example", account: "ana" } };
    return { ok: true, enabled: true, state: "unlocked" };
  });
  await settle();
  void opened.context.scanQr();
  await settle();
  assert.match(opened.text(), /Found a 2FA key for Example · ana/);
  // The first list answers only now: it is dropped.
  first.resolve({ ok: true, logins: [login(), login({ id: "b" }), login({ id: "c" }), login({ id: "d" })] });
  await settle();
  assert.match(opened.text(), /Found a 2FA key for Example · ana/);
  assert.equal(opened.id("search-row").hidden, true);
  assert.doesNotThrow(() => opened.id("search").dispatch("input"));
  assert.doesNotThrow(() => opened.id("search").dispatch("keydown", { key: "Enter" }));
  assert.ok(!opened.text().includes("JBSWY3DPEHPK3PXP"), "the key is never in the page");
});
test("a copy that fails right after one that worked shows no check mark", async () => {
  let copies = 0;
  const opened = popup("https://example.com/login", (message) => {
    if (message.type === "tabLogins") return { ok: true, logins: [login()] };
    if (message.type === "copyTab") return ++copies === 1 ? { ok: true } : { ok: false, error: "locked" };
    return { ok: true, enabled: true, state: "unlocked" };
  });
  await settle();
  const copy = opened.id("content").buttons().find((node) => node.getAttribute("aria-label")?.startsWith("Copy the password"));
  copy.click();
  await settle();
  assert.ok(copy.classList.contains("done"));
  assert.equal(opened.id("toast").textContent, "Password copied · clears in 30 s");
  copy.click();
  await settle();
  assert.ok(!copy.classList.contains("done"), "the failure clears the earlier check at once");
  assert.equal(copy.getAttribute("aria-busy"), null);
  assert.match(opened.id("toast").textContent, /Your vault locked meanwhile/);
  assert.equal(opened.id("chip-text").textContent, "Locked", "the chip learns the vault locked");
  opened.runTimers();
  assert.ok(!copy.classList.contains("done"));
});
test("a login without a password offers no Copy password", async () => {
  const opened = popup("https://example.com/login", (message) =>
    message.type === "tabLogins" ? { ok: true, logins: [login({ hasPassword: false, totp: true })] } : { ok: true, enabled: true, state: "unlocked" });
  await settle();
  const labels = opened.id("content").buttons().map((node) => node.getAttribute("aria-label"));
  assert.deepEqual(labels, ["Copy the user name: Example", "Copy the 2FA code: Example", "Fill the user name of Example"]);
});
test("each Fill names its login, and the list is not one live region", async () => {
  const opened = popup("https://example.com/login", (message) =>
    message.type === "tabLogins" ? { ok: true, logins: [login()] } : { ok: true, enabled: true, state: "unlocked" });
  await settle();
  const fill = opened.id("content").buttons().find((node) => node.textContent === "Fill");
  assert.equal(fill.getAttribute("aria-label"), "Fill Example");
  assert.equal(opened.document.activeElement, fill, "one login: its Fill has the focus");
  assert.doesNotMatch(html, /id="content"[^>]*aria-live/);
  assert.match(html, /id="live" role="status"/);
});
test("replacing a login's 2FA key takes a second, explicit click", async () => {
  const opened = popup("https://example.com/login", (message) => {
    if (message.type === "tabLogins") return { ok: true, logins: [login({ totp: true })] };
    if (message.type === "scanTab") return { ok: true, link: "otpauth://totp/x?secret=ABC", info: {} };
    if (message.type === "saveTotpTab") return { ok: true, replaced: true };
    return { ok: true, enabled: true, state: "unlocked" };
  });
  await settle();
  opened.id("tab-codes").click();
  await settle();
  opened.press(/Read the QR code/);
  await settle();
  const buttons = opened.id("content").buttons();
  assert.equal(buttons[0].textContent, "Save as a new login", "a new login comes first");
  const replace = buttons.find((node) => node.textContent === "Replace key…");
  replace.click();
  await settle();
  assert.ok(!opened.sent.some((message) => message.type === "saveTotpTab"), "the first click saves nothing");
  assert.equal(replace.textContent, "Replace the key");
  assert.ok(replace.classList.contains("danger"));
  replace.click();
  await settle();
  const saved = opened.sent.find((message) => message.type === "saveTotpTab");
  assert.deepEqual({ id: saved.id, secret: saved.secret }, { id: "a", secret: "otpauth://totp/x?secret=ABC" });
  assert.match(opened.text(), /Key replaced/);
});
test("Open MYLE closes the popup only when MYLE answered", async () => {
  let reply = { ok: false, error: "hostMissing" };
  const opened = popup("chrome://newtab/", (message) => (message.type === "open" ? reply : { ok: false, error: "notRunning" }));
  await settle();
  opened.id("open").click();
  await settle();
  assert.equal(opened.window.closed, false);
  assert.match(opened.id("toast").textContent, /Browser filling is turned off/);
  reply = { ok: true };
  opened.id("open").click();
  await settle();
  assert.equal(opened.window.closed, true);
});
test("the codes tab shows this site's codes, and asks for the next one when it is due", async () => {
  const opened = popup("https://example.com/login", (message) => {
    if (message.type === "tabLogins") return { ok: true, logins: [login({ totp: true }), login({ id: "b", title: "No key" })] };
    if (message.type === "codeTab") return { ok: true, code: "531022", remaining: 12, period: 30 };
    return { ok: true, enabled: true, state: "unlocked" };
  });
  await settle();
  opened.id("tab-codes").click();
  await settle();
  assert.match(opened.text(), /531 022/);
  assert.ok(!opened.text().includes("No key"), "only logins with a key");
  assert.equal(opened.id("tab-codes").getAttribute("aria-selected"), "true");
  assert.deepEqual(opened.sent.filter((message) => message.type === "codeTab").map(({ id, frameId }) => [id, frameId]), [["a", 0]]);
});
test("the generator starts from MYLE's own settings, and copying keeps the ones on screen", async () => {
  const opened = popup("https://example.com/", (message) => {
    if (message.type === "tabLogins") return { ok: true, logins: [] };
    if (message.type === "generate") return { ok: true, password: "x7!Kd", strength: "strong" };
    if (message.type === "copyMade") return { ok: true };
    return { ok: true, enabled: true, state: "unlocked", clipboardSeconds: 120, generator: { kind: "password", length: 33, lower: true, upper: true, digits: true, symbols: false } };
  });
  await settle();
  opened.id("tab-generator").click();
  await settle();
  const made = opened.sent.filter((message) => message.type === "generate");
  assert.deepEqual([made[0].options.length, made[0].options.symbols, made[0].keep], [33, false, undefined]);
  assert.match(opened.text(), /x7!Kd/);
  opened.press(/^!@#/);
  await settle();
  opened.press(/^Copy/);
  await settle();
  assert.equal(opened.sent.find((message) => message.type === "copyMade").text, "x7!Kd");
  assert.equal(opened.id("toast").textContent, "Copied · clears in 2 min");
  const kept = opened.sent.filter((message) => message.type === "generate").at(-1);
  assert.deepEqual([kept.keep, kept.options.symbols], [true, true]);
});
test("the settings hold the extension's switches and the websites it never asks about", async () => {
  const opened = popup("https://example.com/", (message) => {
    if (message.type === "neverList") return { ok: true, sites: ["shop.example", "news.example"] };
    if (message.type === "neverRemove") return { ok: true };
    return message.type === "tabLogins" ? { ok: true, logins: [] } : { ok: true, enabled: true, state: "unlocked" };
  }, { mark: false });
  await settle();
  opened.id("gear").click();
  await settle();
  const switches = opened.id("content").descendants().filter((node) => node.tagName === "INPUT");
  assert.deepEqual(switches.map((node) => node.checked), [true, false, true, true, false], "offers on, the mark off as kept, the number and the look-alikes on, no debug log");
  switches[0].checked = false;
  switches[0].dispatch("change");
  assert.equal(opened.kept.offers, false);
  assert.match(opened.text(), /Ctrl.*Shift.*L/);
  opened.press(/Ask on shop\.example again/);
  await settle();
  assert.deepEqual(opened.sent.filter((message) => message.type === "neverRemove").map((message) => message.site), ["shop.example"]);
  assert.ok(!opened.text().includes("shop.example"));
  // The gear again goes back to the tab that was open.
  opened.id("gear").click();
  await settle();
  assert.match(opened.text(), /No saved login/);
});
test("the letters of the main buttons reach WCAG AA in both themes", () => {
  const luminance = (r, g, b) => {
    const linear = (value) => {
      const c = value / 255;
      return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
    };
    return 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
  };
  const contrast = (a, b) => {
    const [light, dark] = [luminance(...a), luminance(...b)].sort((x, y) => y - x);
    return (light + 0.05) / (dark + 0.05);
  };
  const colours = (block) => (name) => {
    const found = block.match(new RegExp(`${name}: #([0-9a-f]{6});`));
    assert.ok(found, `${name} is a plain colour`);
    return found[1].match(/../g).map((part) => parseInt(part, 16));
  };
  const dark = css.slice(css.indexOf(":root {"), css.indexOf(":root.navy {"));
  const navy = css.slice(css.indexOf(":root.navy {"), css.indexOf("* { box-sizing"));
  for (const [theme, colour] of [["dark", colours(dark)], ["navy", colours(navy)]]) {
    for (const name of ["--main", "--main-hover"]) {
      const reached = contrast(colour(name), colour("--main-ink"));
      assert.ok(reached >= 4.5, `${theme} ${name}: ${reached.toFixed(2)}:1`);
    }
    for (const ink of ["--text-1", "--text-2", "--text-3", "--danger", "--warn", "--ok"]) {
      const reached = contrast(colour(ink), colour("--panel-top"));
      assert.ok(reached >= 4.5, `${theme} ${ink} on a panel: ${reached.toFixed(2)}:1`);
    }
  }
  for (const name of ["--stop", "--stop-hover"]) assert.ok(contrast(colours(dark)(name), [255, 255, 255]) >= 4.5, name);
});
const vault = [
  { id: "a", kind: "login", title: "Mail", username: "ana", site: "mail.example", url: "https://mail.example/", here: false, hasPassword: true, totp: true, guarded: false, main: null },
  { id: "b", kind: "login", title: "Example", username: "ben", site: "example.com", url: "https://example.com/", here: true, hasPassword: true, totp: false, guarded: true, main: null },
  { id: "c", kind: "card", title: "Bank", username: "", sub: "•••• 1111", site: "", url: null, hasPassword: false, totp: false, guarded: true, main: "card.number" },
];
/** The popup on its Vault tab, with MYLE's answers to the rest by `more`. */
async function onVault(more = () => undefined) {
  const opened = popup("https://example.com/login", (message) => more(message) ?? {
    status: { ok: true, enabled: true, state: "unlocked" }, tabLogins: { ok: true, logins: [] }, search: { ok: true, items: structuredClone(vault), total: 70 },
    item: { ok: true, item: { ...vault[2], fields: [{ id: "card.number", name: "", value: null }, { id: "card.expiry", name: "", value: "03/2031" }, { id: "x1", name: "Branch", value: "Athens" }], urls: [], hasNotes: true } },
  }[message.type] ?? { ok: true });
  await settle();
  opened.id("tab-vault").click();
  await settle();
  return opened;
}
test("the Vault tab lists everything by name, opens a login's site or fills it in where it is, and copies by MYLE", async () => {
  const opened = await onVault();
  assert.deepEqual({ ...opened.sent.find((message) => message.type === "search") }, { type: "search", query: "", url: "https://example.com/login" });
  assert.match(opened.text(), /70 items.*Mail.*ana.*Example.*ben · asks first.*Bank.*Card · •••• 1111 · asks first.*The first 3 are here/);
  opened.press(/Copy the card number: Bank/);
  await settle();
  assert.deepEqual({ ...opened.sent.at(-1) }, { type: "copyItem", id: "c", field: "card.number", guarded: true });
  opened.press(/^Open Open the website of Mail/);
  await settle();
  assert.deepEqual({ ...opened.sent.at(-1) }, { type: "openSite", id: "a", url: "https://mail.example/", guarded: false });
  assert.equal(opened.window.closed, true);
  const here = await onVault((message) => (message.type === "fillTab" ? { ok: false, error: "notVerified" } : undefined));
  here.press(/^Fill Fill Example/);
  await settle();
  assert.deepEqual({ ...here.sent.at(-1) }, { type: "fillTab", tabId: 7, frameId: 0, id: "b", guarded: true });
  assert.match(here.text(), /did not hear that it is you/);
  assert.equal(here.window.closed, false);
});
test("a search waits for the typing to pause, and a late answer never covers a newer one", async () => {
  const late = deferred();
  const opened = await onVault((message) => (message.type === "search" && message.query === "ma" ? late.promise : message.type === "search" && message.query === "mail" ? { ok: true, items: [vault[0]], total: 1 } : undefined));
  const type = (text) => {
    opened.id("search").value = text;
    opened.id("search").dispatch("input");
  };
  type("m");
  type("ma");
  opened.runTimers();
  type("mail");
  opened.runTimers();
  await settle();
  late.resolve({ ok: true, items: structuredClone(vault), total: 3 });
  await settle();
  assert.deepEqual(opened.sent.filter((message) => message.type === "search").map((message) => message.query), ["", "ma", "mail"]);
  assert.match(opened.text(), /1 found/);
  assert.ok(!opened.text().includes("Bank"));
});
test("an item shows its secrets as dots, and a login is added and changed without its saved password coming here", async () => {
  const opened = await onVault();
  opened.id("content").descendants().filter((node) => node.classes.has("fills")).at(-1).click();
  await settle();
  assert.match(opened.text(), /Card number••••••••.*Expires03\/2031.*BranchAthens.*Notes••••••••/);
  assert.ok(!opened.id("content").buttons().some((node) => node.textContent === "Edit"), "a card is changed in MYLE");
  const login = { ...vault[1], fields: [], urls: ["https://example.com/", "https://other.example/"], hasNotes: false };
  const other = await onVault((message) => (message.type === "item" ? { ok: true, item: login } : message.type === "saveItem" ? { ok: true, id: "b" } : undefined));
  other.id("content").descendants().filter((node) => node.classes.has("fills"))[1].click();
  await settle();
  other.press(/^Edit/);
  await settle();
  const input = (name) => other.id("content").descendants().find((node) => node.tagName === "INPUT" && node.getAttribute("aria-label") === name);
  assert.equal(input("Password").value, "");
  input("User name").value = "ben2";
  other.press(/^Save/);
  await settle();
  assert.deepEqual(structuredClone({ ...other.sent.find((message) => message.type === "saveItem") }),
    { type: "saveItem", id: "b", title: "Example", username: "ben2", password: null, urls: ["https://example.com/", "https://other.example/"] });
});
test("the Logins tab offers the cards for a payment form, and says whose it is; an old MYLE is said in the vault", async () => {
  const forms = [{ kind: "card", site: "payments.example", embedded: true, items: [{ ...vault[2], expired: true }] }];
  const opened = popup("https://shop.example/pay", (message) => (message.type === "tabLogins" ? { ok: true, logins: [], forms } : message.type === "fillForm" ? { ok: true, filled: 3 } : { ok: true, enabled: true, state: "unlocked" }));
  await settle();
  assert.match(opened.text(), /Card form of payments\.example, in this page.*Bank.*•••• 1111 · expired · asks first/);
  opened.press(/^Fill Fill Bank/);
  await settle();
  assert.deepEqual({ ...opened.sent.at(-1) }, { type: "fillForm", tabId: 7, kind: "card", site: "payments.example", id: "c", guarded: true });
  assert.equal(opened.window.closed, true);
  const old = await onVault((message) => (message.type === "search" ? { ok: false, error: "oldApp" } : undefined));
  assert.match(old.text(), /Update MYLE/);
});
