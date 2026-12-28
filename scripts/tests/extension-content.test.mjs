// Pieces of the extension's page script that need no page: `node --test scripts/tests/`.
import assert from "node:assert/strict";
import test from "node:test";
import vm from "node:vm";
import { content as source, pick, textOf } from "./extension-files.mjs";
test("an RP mismatch leaves related-origin validation to the browser without asking MYLE to sign", async () => {
  const answers = [];
  const calls = [];
  let asked = "request";
  const scope = vm.createContext({
    question: () => asked, claim: (id) => (asked = id), siteName: "example.com", debug() {},
    send: async (message) => { calls.push(message); return { ok: false, error: "rpMismatch" }; },
    answerPage: (id, answer) => answers.push({ id, ...answer }),
    refuse: (id, error) => answers.push({ id, result: "error", error }),
  });
  const passkeysHere = vm.runInContext(`(${textOf("passkeysHere")})`, scope);
  assert.equal(await passkeysHere("request", { rpId: "related.example", allow: [] }, () => assert.fail("must not retry")), null);
  assert.deepEqual(answers, [{ id: "request", result: "native" }]);
  assert.equal(calls.length, 1);
  assert.equal(calls[0].type, "passkeyList");
  assert.equal(calls[0].rpId, "related.example");
  assert.equal(asked, null);
});
/** `passkeysHere` with MYLE locked, on a page the user did (or did not) just act on: what it sends and whether it waits for the unlock by itself. */
async function lockedPasskeysHere(activated) {
  const calls = [];
  let waited = 0;
  const scope = vm.createContext({
    question: () => "request", claim() {}, siteName: "example.com", debug() {},
    navigator: { userActivation: { isActive: activated } },
    send: async (message) => { calls.push(message); return { ok: false, error: "locked", known: true }; },
    ask: () => ({ textContent: "" }),
    anotherDevice: () => [], answerPage() {}, refuse() {},
    carryOnWhenUnlocked: () => { waited += 1; },
  });
  const passkeysHere = vm.runInContext(`(${textOf("passkeysHere")})`, scope);
  await passkeysHere("request", { rpId: "example.com", allow: [] }, () => {});
  return { calls, waited };
}
test("a page the user did not just act on cannot raise MYLE or start an unlock by itself", async () => {
  const { calls, waited } = await lockedPasskeysHere(false);
  assert.equal(calls[0].wake, false);
  assert.ok(!calls.some((call) => call.type === "open"), "MYLE is not brought forward");
  assert.equal(waited, 0, "the sign-in waits for the user's click on the prompt");
});
test("after the user's own click, MYLE is brought forward and the sign-in waits for the unlock", async () => {
  const { calls, waited } = await lockedPasskeysHere(true);
  assert.equal(calls[0].wake, true);
  assert.ok(calls.some((call) => call.type === "open"));
  assert.equal(waited, 1);
});
function unlockWait(context) {
  const scope = vm.createContext({
    drawn: {}, question: () => "request", drawing: () => scope.drawn, UNLOCK_WAIT: 180, WAIT_ENDINGS: {}, problems: {}, debug() {}, ...context,
  });
  const wait = vm.runInContext(`(${textOf("carryOnWhenUnlocked")})`, scope);
  wait.scope = scope;
  return wait;
}
for (const [label, reply] of [
  ["refused", { ok: false, error: "badRequest" }],
  ["disconnected", { ok: false, error: "noHost" }],
  ["missing", undefined],
  ["missing state", { ok: true }],
]) {
  test(`a ${label} unlock reply stops polling and explains the connection failure`, async () => {
    let calls = 0;
    const wait = unlockWait({
      send: async () => {
        if (++calls > 1) throw new Error("the failed reply was polled again");
        return reply;
      },
    });
    const shown = { textContent: "" };
    await wait("request", shown, () => assert.fail("a failed check must not sign in"));
    assert.match(shown.textContent, /extension|connection/i);
    assert.equal(calls, 1);
  });
}
test("a valid unlocked reply resumes the waiting sign-in once", async () => {
  const wait = unlockWait({ send: async () => ({ ok: true, state: "unlocked", unlocked: true }) });
  const shown = { textContent: "" };
  let retries = 0;
  await wait("request", shown, () => retries++);
  assert.equal(retries, 1);
  assert.match(shown.textContent, /Signing you in/);
});
test("a 2FA key written on a setup page is told from other text", () => {
  const keyIn = pick("keyIn");
  // As sites write them: groups of four, either case, or one block.
  assert.equal(keyIn("JBSW Y3DP EHPK 3PXP JBSW Y3DP EHPK 3PXP"), "JBSW Y3DP EHPK 3PXP JBSW Y3DP EHPK 3PXP");
  assert.equal(keyIn("  hxdm vjec jjws rb3h wizr 4ifu gftm xboz "), "hxdm vjec jjws rb3h wizr 4ifu gftm xboz");
  assert.equal(keyIn("HXDMVJECJJWSRB3HWIZR4IFUGFTMXBOZ"), "HXDMVJECJJWSRB3HWIZR4IFUGFTMXBOZ");
  // The QR code's link, wherever it is written.
  assert.equal(
    keyIn('Or open otpauth://totp/Site:me?secret=HXDMVJECJJWSRB3HWIZR4IFUGFTMXBOZ&issuer=Site in your app'),
    "otpauth://totp/Site:me?secret=HXDMVJECJJWSRB3HWIZR4IFUGFTMXBOZ&issuer=Site",
  );
  // Not keys: words, mixed case, 0/1/8/9, too short.
  assert.equal(keyIn("AUTHENTICATIONREQUIRED"), null);
  assert.equal(keyIn("Scan this QR code with your app"), null);
  assert.equal(keyIn("HxDmVjEcJjWsRb3HwIzR4IfU"), null);
  assert.equal(keyIn("ORDER-1234-5678-9012-3456"), null);
  assert.equal(keyIn("JBSW Y3DP"), null);
});
test("a prompt drawn again ends the earlier wait, so the sign-in is carried on once", async () => {
  let release;
  const wait = unlockWait({
    send: () => new Promise((resolve) => { release = resolve; }),
  });
  const shown = { textContent: "" };
  let retries = 0;
  const waiting = wait("request", shown, () => retries++);
  // "Try again" draws the prompt again while the first wait is with MYLE.
  wait.scope.drawn = {};
  release({ ok: true, state: "unlocked", unlocked: true });
  await waiting;
  assert.equal(retries, 0, "only the wait of the prompt on screen carries the sign-in on");
});
test("a copy left behind by an extension update answers instead of throwing", async () => {
  const removed = [];
  const send = pick("send", {
    ext: { runtime: { sendMessage() { throw new Error("Extension context invalidated."); } } },
    lost: () => ({ ok: false, error: "noHost" }),
    orphaned: () => removed.push(true),
    Promise,
  });
  assert.equal((await send({ type: "logins" })).error, "reloaded");
  assert.equal(removed.length, 1, "a fresh copy may take the page over");
});
test("a rejected message is a missing host while the extension lives, and reloaded once it is gone", async () => {
  const start = source.indexOf("  const lost = ");
  const line = source.slice(start, source.indexOf("\n", start));
  const alive = vm.runInNewContext(`${line}; lost`, { ext: { runtime: { id: "x" } } });
  const gone = vm.runInNewContext(`${line}; lost`, { ext: { runtime: {} } });
  assert.equal(alive().error, "noHost");
  assert.equal(gone().error, "reloaded");
});
test("the 2FA key prompt closes only itself", () => {
  const settleKey = pick("settleKey", {
    question: () => "passkey-request",
    closeQuestion: () => assert.fail("a passkey prompt that replaced the key prompt must stay"),
    setTimeout: (run) => run(),
  });
  settleKey({ textContent: "" }, "Saved.", "totp-1");
});

function qrLoading({ reply = { ok: true, link: "otpauth://totp/Fixture?secret=FIXTURE" } } = {}) {
  class Picture extends EventTarget {
    complete = false;
    id = "qr";
    parentElement = { textContent: "Scan this authenticator QR code", parentElement: null };
    listeners = new Map();
    getBoundingClientRect() { return { width: 100, height: 100 }; }
    getAttribute() { return ""; }
    addEventListener(kind, listener, options) {
      super.addEventListener(kind, listener, options);
      this.listeners.set(kind, (this.listeners.get(kind) ?? 0) + 1);
    }
    removeEventListener(kind, listener, options) {
      super.removeEventListener(kind, listener, options);
      this.listeners.set(kind, (this.listeners.get(kind) ?? 0) - 1);
    }
  }
  const picture = new Picture(), timers = new Map(), events = new Map(), offered = [];
  let nextTimer = 0, decodes = 0;
  const window = {};
  window.top = window;
  const drawing = { fillRect() {}, drawImage() {}, getImageData: () => ({ data: new Uint8ClampedArray(40000) }) };
  const context = vm.createContext({
    window, Event, HTMLImageElement: Picture, SVGSVGElement: class {},
    document: { documentElement: {}, createElement: () => ({ getContext: () => drawing }) },
    visible: () => true, getComputedStyle: () => ({ borderTopLeftRadius: "0" }), queryAll: () => [picture],
    Uint8Array, btoa, send: async () => { decodes++; return reply; },
    MutationObserver: class { observe() {} disconnect() {} },
    setTimeout: (run) => { timers.set(++nextTimer, run); return nextTimer; }, clearTimeout: (id) => timers.delete(id),
    addEventListener: (kind, listener) => events.set(kind, listener),
    question: () => null, cardOpen: () => false, offerKey: async (key) => offered.push(key),
    location: { href: "https://example.com/security" }, offeredKeys: new Set(), keyTimer: 0, Node: { TEXT_NODE: 3, ELEMENT_NODE: 1 }, my: {}, watchForCode() {},
  });
  const start = source.indexOf("  /** Pictures read already");
  const end = source.indexOf("  /* A 2FA setup is a QR code", start);
  const watcher = source.indexOf("  let scanning = false;");
  vm.runInContext("const SCAN_WORDS = /scan/i;\n" + source.slice(start, end) + "\nasync function findSetupKey() { return linkInQr(); }\n" + source.slice(watcher, source.indexOf("  Object.assign(my", watcher)) + "\nglobalThis.rescan = scanForKey;", context);
  return {
    picture, timers, events, offered, rescan: context.rescan, decodes: () => decodes,
    async tick() {
      const [id, run] = timers.entries().next().value;
      timers.delete(id);
      await run();
    },
  };
}

test("an incomplete QR image is decoded once it loads, with one deferred rescan", async () => {
  const h = qrLoading();
  await h.tick();
  h.rescan();
  await h.tick();
  assert.equal(h.decodes(), 0);
  assert.equal(h.picture.listeners.get("load"), 1, "repeated scans share one load listener");
  h.picture.complete = true;
  h.picture.dispatchEvent(new Event("load"));
  assert.equal(h.timers.size, 1);
  await h.tick();
  assert.deepEqual(h.offered, ["otpauth://totp/Fixture?secret=FIXTURE"]);
  assert.equal(h.decodes(), 1);
  assert.equal(h.picture.listeners.get("load"), 0);
  assert.equal(h.picture.listeners.get("error"), 0);
});

test("leaving a QR setup page removes deferred image listeners and scans", async () => {
  const h = qrLoading();
  await h.tick();
  h.events.get("pagehide")?.();
  h.picture.complete = true;
  h.picture.dispatchEvent(new Event("load"));
  assert.equal(h.timers.size, 0);
  assert.equal(h.picture.listeners.get("load") ?? 0, 0);
  assert.equal(h.picture.listeners.get("error") ?? 0, 0);
  assert.equal(h.decodes(), 0);
});

test("a fully loaded picture rejected by the QR decoder is not decoded repeatedly", async () => {
  const h = qrLoading({ reply: { ok: false, error: "noQr" } });
  h.picture.complete = true;
  await h.tick();
  h.rescan();
  await h.tick();
  assert.equal(h.decodes(), 1);
  assert.deepEqual(h.offered, []);
});

/** The part that keeps the browser's own suggestions away from the field the menu is at, with the page's fields as plain objects. */
function quietly() {
  const line = (name) => source.match(new RegExp(`^  const ${name} = .*;$`, "m"))[0];
  class Element { getAttribute(name) { return this.attrs[name] ?? null; } }
  class Field extends Element {
    constructor(attrs = {}) { super(); this.attrs = attrs; }
    get autocomplete() { return this.attrs.autocomplete ?? ""; }
    setAttribute(name, value) { this.attrs[name] = value; }
    removeAttribute(name) { delete this.attrs[name]; }
  }
  const at = { field: null };
  const world = vm.createContext({ Element, deepActive: () => at.field });
  const names = ["hush", "moveTo", "giveBack", "nothingHere", "hidePanel"];
  const parts = vm.runInContext(`(() => { let anchor = null, spot = "", panel = null, badge = null; ${line("getAttr")} ${line("quiet")} ${line("autocompleteOf")} ${line("passed")}
    const my = { quiet, getAttr }; ${names.map((name) => textOf(name)).join("\n")}
    return { getAttr, autocompleteOf, moveTo, giveBack, nothingHere, hidePanel, drawn: (field) => { passed.delete(field); moveTo(field); } }; })()`, world);
  return { Field, at, ...parts };
}
test("where MYLE's menu is the browser keeps its own suggestions away, and then the field is as it was", () => {
  const { Field, getAttr, autocompleteOf, moveTo, hidePanel } = quietly();
  const [user, bare, off] = [new Field({ autocomplete: "username webauthn" }), new Field(), new Field({ autocomplete: "off" })];
  moveTo(user);
  assert.equal(user.attrs.autocomplete, "off", "at once: the browser looks when the click is over");
  assert.deepEqual([getAttr(user, "autocomplete"), autocompleteOf(user)], ["username webauthn", "username webauthn"], "MYLE still goes by what the page says");
  moveTo(user);
  assert.equal(getAttr(user, "autocomplete"), "username webauthn", "asked twice, it is not taken for the page's own word");
  moveTo(bare);
  assert.deepEqual([user.attrs.autocomplete, bare.attrs.autocomplete, getAttr(bare, "autocomplete")], ["username webauthn", "off", null]);
  hidePanel();
  assert.ok(!("autocomplete" in bare.attrs), "no attribute is left where there was none");
  moveTo(off);
  hidePanel();
  assert.equal(off.attrs.autocomplete, "off");
});
test("the field stays quiet while the user is in it, also with the menu closed, until they leave", () => {
  const { Field, at, moveTo, hidePanel, giveBack } = quietly();
  const field = new Field({ autocomplete: "username" });
  at.field = field;
  moveTo(field);
  hidePanel();
  assert.equal(field.attrs.autocomplete, "off", "typing closes the menu: they must not come up then");
  giveBack();
  assert.equal(field.attrs.autocomplete, "off", "another window is in front, no more");
  at.field = null;
  moveTo(field);
  giveBack();
  assert.equal(field.attrs.autocomplete, "off", "the keyboard is in the menu");
  hidePanel();
  assert.equal(field.attrs.autocomplete, "username");
});
test("what the page writes in the meantime stands", () => {
  const { Field, moveTo, hidePanel } = quietly();
  const field = new Field({ autocomplete: "username" });
  moveTo(field);
  field.attrs.autocomplete = "email";
  hidePanel();
  assert.equal(field.attrs.autocomplete, "email");
});
test("where MYLE has nothing to show, the browser's suggestions stay from the next click, until it has something", () => {
  const { Field, moveTo, nothingHere, hidePanel, drawn } = quietly();
  const field = new Field({ autocomplete: "email" });
  moveTo(field);
  nothingHere();
  assert.equal(field.attrs.autocomplete, "email");
  moveTo(field);
  assert.equal(field.attrs.autocomplete, "email", "they are not in the way of anything");
  drawn(field);
  assert.equal(field.attrs.autocomplete, "off");
  hidePanel();
  moveTo(field);
  assert.equal(field.attrs.autocomplete, "off");
});
