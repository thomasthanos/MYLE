// The extension's idea of one site (background.js), run in a stand-in for the browser: `node --test scripts/tests/`.
import assert from "node:assert/strict";
import test from "node:test";
import vm from "node:vm";
import { content, loadBackground, textOf } from "./extension-files.mjs";
/* The background's own long waits (its line to MYLE stays open for a minute) do not keep the tests from ending. */
const waits = (run, ms, ...args) => {
  const timer = setTimeout(run, ms, ...args);
  if (ms >= 5000) timer.unref();
  return timer;
};
/* The browser's way to MYLE: `reply` answers each message, whether it comes on a line that stays open (connectNative) or on its own (sendNativeMessage). `asked` gets every message, `lines` every line opened. */
function nativeHost(asked, reply, lines = []) {
  const answer = (message) => {
    asked.push(JSON.stringify(message));
    return typeof reply === "function" ? reply(message) : reply;
  };
  return {
    sendNativeMessage: async (_host, message) => answer(message),
    connectNative() {
      const line = { heard: [], gone: [], open: true };
      lines.push(line);
      return {
        onMessage: { addListener: (fn) => line.heard.push(fn) },
        onDisconnect: { addListener: (fn) => line.gone.push(fn) },
        postMessage(message) {
          void (async () => answer(message))().then(
            (value) => line.open && line.heard.forEach((fn) => fn(value)),
            (error) => line.open && line.gone.forEach((fn) => fn({ error })),
          );
        },
        disconnect: () => (line.open = false),
      };
    },
  };
}
async function background() {
  const listener = { addListener() {} };
  const context = vm.createContext({
    chrome: {
      runtime: { getURL: () => "chrome-extension://test/", onMessage: listener, id: "test" },
      tabs: { onRemoved: listener },
    },
    crypto: globalThis.crypto,
    URL,
    setTimeout: waits,
    clearTimeout,
  });
  context.globalThis = context;
  loadBackground(context);
  return context;
}
test("hosts of one owner are one site", async () => {
  const { sameSite } = await background();
  assert.equal(sameSite("https://login.example.com/a", "https://example.com/b"), true);
  assert.equal(sameSite("https://accounts.example.com/", "https://www.example.com/"), true);
  assert.equal(sameSite("https://a.b.example.co.uk/", "https://example.co.uk/"), true);
  assert.equal(sameSite("http://localhost:3000/", "http://localhost:5173/"), true);
});
test("names on a shared suffix are not one site", async () => {
  const { sameSite } = await background();
  assert.equal(sameSite("https://attacker.github.io/", "https://github.io/"), false);
  assert.equal(sameSite("https://attacker.github.io/", "https://victim.github.io/"), false);
  assert.equal(sameSite("https://evil.blogspot.com/", "https://blogspot.com/"), false);
  assert.equal(sameSite("https://example.co.uk/", "https://co.uk/"), false);
  assert.equal(sameSite("https://a.example.com/", "https://example.org/"), false);
  assert.equal(sameSite("https://127.0.0.1/", "https://0.0.1/"), false);
});
test("wildcard and exception rules are followed", async () => {
  const { siteOf } = await background();
  assert.equal(siteOf("foo.bar.ck"), "foo.bar.ck");
  assert.equal(siteOf("a.www.ck"), "www.ck");
  assert.equal(siteOf("shop.city.kawasaki.jp"), "city.kawasaki.jp");
  assert.equal(siteOf("xn--80ak6aa92e.xn--p1ai"), "xn--80ak6aa92e.xn--p1ai");
});
test("why the browser could not reach MYLE is told apart", async () => {
  const { hostProblem } = await background();
  // Chromium's messages, then Firefox's.
  assert.equal(hostProblem("Specified native messaging host not found."), "hostMissing");
  assert.equal(hostProblem("Access to the specified native messaging host is forbidden."), "hostForbidden");
  assert.equal(hostProblem("Native host has exited."), "hostExited");
  assert.equal(hostProblem("Error when communicating with the native messaging host."), "hostExited");
  assert.equal(hostProblem("No such native application com.thomasthanos.myle"), "hostMissing");
  assert.equal(hostProblem("An unexpected error occurred"), "hostExited");
  assert.equal(hostProblem("Something new"), "noHost");
});
/* background.js with a tab of two frames, recording what reaches MYLE. Our script in each frame answers the popup's census with a message of its own, as content.js does; `frames` says what each one sees. */
async function backgroundWithTab(reply = { ok: true }, scheduling = {}, frames = defaultFrames(), storage = emptyStorage(), alarms = undefined) {
  const asked = [];
  const lines = [];
  const applied = [];
  const ports = [];
  const badges = new Map();
  const listener = { addListener() {} };
  const tab = { id: 7, active: true, url: "https://example.com/login" };
  let context;
  context = vm.createContext({
    chrome: {
      runtime: {
        getURL: () => "chrome-extension://test/",
        onMessage: listener,
        onConnect: { addListener: (connect) => ports.push(connect) },
        id: "test",
        ...nativeHost(asked, reply, lines),
      },
      storage,
      alarms,
      action: { setBadgeText: async ({ tabId, text }) => void badges.set(tabId, text), setBadgeBackgroundColor() {} },
      tabs: {
        onRemoved: listener,
        get: async () => tab,
        create: async ({ url }) => ({ id: 7, url }),
        sendMessage: async (tabId, message, options) => {
          if (message.type === "census") {
            for (const frame of frames) {
              await context.handle({ type: "present", round: message.round, ...frame.sees }, {
                id: "test", url: frame.url, frameId: frame.frameId, documentId: frame.documentId,
                documentLifecycle: "active", tab: { ...tab, id: tabId },
              });
            }
            return undefined;
          }
          if (message.type === "apply" || message.type === "applyForm") {
            applied.push({ message, options });
            return message.type === "apply" ? { applied: true } : { filled: Object.keys(message.values).length, missing: false };
          }
          if (["formAsk", "cardOffer"].includes(message.type)) {
            applied.push({ message, options });
            return { shown: true };
          }
          throw new Error("no receiver");
        },
      },
    },
    crypto: globalThis.crypto,
    URL,
    TextEncoder,
    setTimeout: waits,
    clearTimeout,
    ...scheduling,
  });
  context.globalThis = context;
  loadBackground(context);
  /** A passkey port from `sender`, as content.js opens one. */
  const connect = (sender) => {
    const port = {
      name: "myle-passkey", sender, posted: [], closed: false,
      messageListeners: [], disconnectListeners: new Set(),
      onMessage: { addListener: (fn) => port.messageListeners.push(fn) },
      onDisconnect: { addListener: (fn) => port.disconnectListeners.add(fn), removeListener: (fn) => port.disconnectListeners.delete(fn) },
      postMessage: (answer) => port.posted.push(answer),
      disconnect: () => { port.closed = true; },
      send: (message) => port.messageListeners.forEach((fn) => fn(message)),
      // The page went away: the browser closes the port.
      gone: () => [...port.disconnectListeners].forEach((fn) => fn()),
    };
    ports.forEach((onConnect) => onConnect(port));
    return port;
  };
  return { context, asked, applied, connect, tab, lines, badges };
}
/** The browser's storage: what is kept on disk, and what only until it closes. */
function emptyStorage(local = {}, session = {}) {
  const area = (kept) => ({
    kept,
    get: async (keys) => (keys === null ? { ...kept } : Object.fromEntries([keys].flat().filter((key) => key in kept).map((key) => [key, structuredClone(kept[key])]))),
    set: async (values) => void Object.assign(kept, structuredClone(values)),
    remove: async (keys) => [keys].flat().forEach((key) => delete kept[key]),
  });
  return { local: area(local), session: area(session) };
}
function defaultFrames() {
  return [
    { frameId: 0, url: "https://example.com/login", documentId: "top-doc", sees: { fields: true, password: true } },
    { frameId: 3, url: "https://auth.other.com/frame", documentId: "frame-doc", sees: { fields: true, password: true } },
  ];
}
const popup = { url: "chrome-extension://test/popup.html", id: "test" };
test("the popup's Copy asks MYLE with the frame's own address, and gets no text back", async () => {
  const { context, asked } = await backgroundWithTab();
  const answer = await context.handle({ type: "copyTab", tabId: 7, frameId: 3, id: "abc", field: "password" }, popup);
  assert.equal(JSON.stringify(answer), JSON.stringify({ ok: true }));
  assert.deepEqual(asked, [JSON.stringify({ type: "copy", id: "abc", url: "https://auth.other.com/frame", field: "password", extVersion: "" })]);
});
test("Copy refuses other fields, a frame that is gone, and pages asking for it", async () => {
  const { context, asked } = await backgroundWithTab();
  const bad = await context.handle({ type: "copyTab", tabId: 7, frameId: 0, id: "abc", field: "notes" }, popup);
  assert.equal(bad.error, "badRequest");
  const gone = await context.handle({ type: "copyTab", tabId: 7, frameId: 9, id: "abc", field: "username" }, popup);
  assert.equal(gone.error, "pageChanged");
  const page = { url: "https://example.com/login", id: "test", tab: { id: 7, active: true }, frameId: 0 };
  const fromPage = await context.handle({ type: "copyTab", tabId: 7, frameId: 0, id: "abc", field: "password" }, page);
  assert.equal(fromPage.ok, false);
  assert.deepEqual(asked, []);
});
test("an older MYLE that does not know Copy is told apart", async () => {
  const { context } = await backgroundWithTab({ ok: false, error: "badRequest" });
  const answer = await context.handle({ type: "copyTab", tabId: 7, frameId: 0, id: "abc", field: "totp" }, popup);
  assert.equal(answer.error, "oldApp");
});
// A page's prompt waits on this one; a copy of MYLE the extension cannot read must not leave it polling for two minutes and then blaming the vault.
const page = { url: "https://accounts.google.com/signin", id: "test", tab: { id: 7, active: true }, frameId: 0 };
test("a status reply with no vault state ends the wait at once, not in two minutes", async () => {
  // What MYLE answered in the field: a status, but no "state" it understands.
  const { context, asked } = await backgroundWithTab({ ok: true, enabled: true, vault: "unlocked" });
  const answer = await Promise.race([
    context.handle({ type: "waitUnlocked", seconds: 30 }, page),
    new Promise((resolve) => setTimeout(() => resolve({ timedOut: true }), 2500)),
  ]);
  assert.equal(answer.timedOut, undefined, "it gave up instead of polling");
  assert.equal(answer.unlocked, false);
  assert.equal(answer.state, "noState");
  assert.equal(asked.length, 1, "one status is enough to know");
});
test("an open vault carries the page on", async () => {
  const { context } = await backgroundWithTab({ ok: true, enabled: true, state: "unlocked" });
  const answer = await context.handle({ type: "waitUnlocked", seconds: 30 }, page);
  assert.equal(answer.unlocked, true);
  assert.equal(answer.state, "unlocked");
});
test("browser filling off in MYLE is said, not waited out", async () => {
  const { context } = await backgroundWithTab({ ok: false, error: "disabled" });
  const answer = await Promise.race([
    context.handle({ type: "waitUnlocked", seconds: 30 }, page),
    new Promise((resolve) => setTimeout(() => resolve({ timedOut: true }), 2500)),
  ]);
  assert.equal(answer.timedOut, undefined);
  assert.equal(answer.state, "disabled");
  assert.equal(answer.unlocked, false);
});
// These answers must terminate without polling. A fixed clock avoids losing the 1 ms window before the first status request on a busy test runner.
const terminalStatusScheduling = {
  Date: class extends Date { static now() { return 1_000; } },
  setTimeout(callback, milliseconds, ...args) {
    assert.notEqual(milliseconds, 1000, "a terminal status must never poll again");
    return waits(callback, milliseconds, ...args);
  },
};
for (const state of ["locked", "unlocked"]) {
  test(`native status with browser filling off and ${state} vault ends the wait`, async () => {
    const { context, asked } = await backgroundWithTab({ ok: true, enabled: false, state }, terminalStatusScheduling);
    const answer = await context.untilUnlocked(() => false, 1);
    assert.equal(answer.unlocked, false);
    assert.equal(answer.state, "disabled");
    assert.equal(asked.length, 1);
  });
}
for (const enabled of [true, false]) {
  test(`the native new vault state with filling ${enabled ? "on" : "off"} is reported as noVault without polling`, async () => {
    const { context, asked } = await backgroundWithTab({ ok: true, enabled, state: "new" }, terminalStatusScheduling);
    const answer = await context.untilUnlocked(() => false, 1);
    assert.equal(answer.state, "noVault");
    assert.equal(asked.length, 1);
  });
}
test("withdrawing an unlock wait while its status is in flight prevents resuming", async () => {
  let release;
  const { context } = await backgroundWithTab(() => new Promise((resolve) => { release = resolve; }));
  const waiting = context.handle({ type: "waitUnlocked", seconds: 2 }, page);
  await context.handle({ type: "stopWaiting" }, page);
  release({ ok: true, enabled: true, state: "unlocked" });
  assert.equal((await waiting).unlocked, false);
});
async function pendingOffer(reply) {
  const pending = {
    "pending:7": { nonce: "offer", url: page.url, username: "me", password: "secret", at: Date.now(), shownAt: Date.now() },
  };
  const { context, asked } = await backgroundWithTab(reply, {}, defaultFrames(), emptyStorage({}, pending));
  return { context, asked, pending };
}
test("dismissing a locked Save prevents the deferred save after unlock", async () => {
  let releaseStatus;
  let statusStarted;
  const started = new Promise((resolve) => { statusStarted = resolve; });
  let saves = 0;
  const { context } = await pendingOffer((message) => {
    if (message.type === "save") return ++saves === 1 ? { ok: false, error: "locked" } : { ok: true };
    if (message.type === "status") {
      statusStarted();
      return new Promise((resolve) => { releaseStatus = resolve; });
    }
    if (message.type === "known") return { ok: true, known: false };
    return { ok: true };
  });
  const saving = context.handle({ type: "save", nonce: "offer" }, page);
  await started;
  assert.equal((await context.handle({ type: "dismiss", nonce: "offer" }, page)).ok, true);
  releaseStatus({ ok: true, enabled: true, state: "unlocked" });
  assert.equal((await saving).error, "expired");
  assert.equal(saves, 1, "only the initial locked attempt reached MYLE");
});
test("dismissing while the unlocked Save checks the existing login prevents its retry", async () => {
  let releaseKnown;
  let knownStarted;
  const started = new Promise((resolve) => { knownStarted = resolve; });
  let saves = 0;
  const { context } = await pendingOffer((message) => {
    if (message.type === "save") return ++saves === 1 ? { ok: false, error: "locked" } : { ok: true };
    if (message.type === "status") return { ok: true, enabled: true, state: "unlocked" };
    if (message.type === "known") {
      knownStarted();
      return new Promise((resolve) => { releaseKnown = resolve; });
    }
    return { ok: true };
  });
  const saving = context.handle({ type: "save", nonce: "offer" }, page);
  await started;
  await context.handle({ type: "dismiss", nonce: "offer" }, page);
  releaseKnown({ ok: true, known: false });
  assert.equal((await saving).error, "expired");
  assert.equal(saves, 1);
});
test("a locked Save still completes once when its offer is retained", async () => {
  let saves = 0;
  const { context, pending } = await pendingOffer((message) => {
    if (message.type === "save") return ++saves === 1 ? { ok: false, error: "locked" } : { ok: true, updated: true };
    if (message.type === "status") return { ok: true, enabled: true, state: "unlocked" };
    if (message.type === "known") return { ok: true, known: false };
    return { ok: true };
  });
  const answer = await context.handle({ type: "save", nonce: "offer" }, page);
  assert.equal(answer.ok, true);
  assert.equal(answer.updated, true);
  assert.equal(saves, 2);
  assert.equal(pending["pending:7"], undefined);
});
test("native replies release their deadline timer, including transport failures", async () => {
  for (const reply of [() => ({ ok: true }), () => { throw new Error("host exited"); }]) {
    const pending = new Set();
    const { context } = await backgroundWithTab(reply, {
      setTimeout(callback, milliseconds) { const token = { callback, milliseconds }; pending.add(token); return token; },
      clearTimeout(token) { pending.delete(token); },
    });
    await context.ask({ type: "save" });
    // What is left, if anything, is the line's own minute of quiet.
    assert.deepEqual([...pending].filter(({ milliseconds }) => milliseconds !== 60_000), []);
  }
});
test("a native call that never answers still times out and releases its deadline", async () => {
  let fire;
  const pending = new Set();
  const { context } = await backgroundWithTab(() => new Promise(() => {}), {
    setTimeout(callback, milliseconds) {
      assert.equal(milliseconds, 30_000);
      const token = {};
      pending.add(token);
      fire = callback;
      return token;
    },
    clearTimeout(token) { pending.delete(token); },
  });
  const answer = context.ask({ type: "status" });
  fire();
  assert.equal((await answer).error, "noHost");
  assert.equal(pending.size, 0);
});
test("passkey cancellation targets only the requesting tab's native operation", async () => {
  const releases = [];
  const { context, asked } = await backgroundWithTab((message) => {
    if (message.type === "passkeyGet") return new Promise((resolve) => { releases.push(resolve); });
    return { ok: true };
  });
  const request = { type: "passkeyGet", requestId: "request", challenge: "Y2g", credentialId: "a" };
  const first = context.handle(request, page);
  const otherPage = { ...page, tab: { id: 8, active: true } };
  const other = context.handle(request, otherPage);
  await context.handle({ type: "passkeyCancel", requestId: "request" }, page);
  const messages = asked.map((item) => JSON.parse(item));
  assert.equal(messages[0].operationId?.length, 36);
  assert.notEqual(messages[0].operationId, messages[1].operationId);
  assert.equal(messages[2].type, "passkeyCancel");
  assert.equal(messages[2].operationId, messages[0].operationId);
  assert.equal(messages[2].url, page.url);
  for (const release of releases) release({ ok: false, error: "cancelled" });
  await Promise.all([first, other]);
});
test("passkey verification gets a long deadline and its timeout sends native cancellation", async () => {
  let fire;
  const { context, asked } = await backgroundWithTab((message) =>
    message.type === "passkeyGet" ? new Promise(() => {}) : { ok: true }, {
    setTimeout(callback, milliseconds) {
      if (milliseconds === 150_000) fire = callback;
      return { callback };
    },
    clearTimeout() {},
  });
  const waiting = context.handle({ type: "passkeyGet", requestId: "request", challenge: "Y2g", credentialId: "a" }, page);
  assert.equal(typeof fire, "function", "verification is allowed longer than ordinary lookups");
  fire();
  assert.equal((await waiting).error, "noHost");
  const messages = asked.map((item) => JSON.parse(item));
  assert.equal(messages[1].type, "passkeyCancel");
  assert.equal(messages[1].operationId, messages[0].operationId);
});
test("a replacement document cannot cancel the previous document's passkey operation", async () => {
  let release;
  const { context, asked } = await backgroundWithTab((message) =>
    message.type === "passkeyGet" ? new Promise((resolve) => { release = resolve; }) : { ok: true });
  const original = { ...page, documentId: "original" };
  const replaced = { ...page, documentId: "replacement" };
  const waiting = context.handle({ type: "passkeyGet", requestId: "request", challenge: "Y2g", credentialId: "a" }, original);
  await context.handle({ type: "passkeyCancel", requestId: "request" }, replaced);
  assert.equal(asked.length, 1, "only the requesting document owns its operation");
  await context.handle({ type: "passkeyCancel", requestId: "request" }, original);
  assert.equal(JSON.parse(asked[1]).type, "passkeyCancel");
  release({ ok: false, error: "cancelled" });
  await waiting;
});
test("closing a passkey question propagates cancellation for its request", () => {
  const sent = [];
  const start = content.indexOf("  my.questionClosed = (id) => {");
  const closed = vm.runInNewContext(`const my = {}; ${content.slice(start, content.indexOf("\n  };\n", start) + 5)} my.questionClosed`, {
    isPasskeyRequest: (id) => !id.startsWith("totp-"), send: (message) => sent.push(message),
  });
  closed("totp-1");
  assert.equal(sent.some((message) => message.type === "passkeyCancel"), false, "a 2FA key's question is not a passkey's");
  closed("request");
  assert.equal(sent.some((message) => message.type === "passkeyCancel" && message.requestId === "request"), true);
});
test("a save offer a passkey question covered comes back when the question closes", () => {
  let shown = 0;
  const closed = [];
  const context = vm.createContext({
    question: "request", hideCard() {}, setAside: () => shown++,
    my: { questionClosed: (id) => closed.push(id), cardFree: () => assert.fail("not asked again") },
  });
  vm.runInContext(`(${textOf("closeQuestion")})()`, context);
  assert.deepEqual([shown, closed], [1, ["request"]]);
  assert.equal(context.setAside, null);
});
test("a page abort of a conditional request also cancels native verification", async () => {
  const start = content.indexOf('    addEventListener("message", (event) => {');
  const end = content.indexOf("\n    });", start) + 8;
  const sent = [];
  let listener;
  const window = {};
  vm.runInNewContext(content.slice(start, end), {
    window, FROM_PAGE: "myle-passkeys/page", heard: new Set(),
    waitingPasskey: { id: "request" }, question: () => null,
    addEventListener: (_kind, handler) => { listener = handler; },
    send: (message) => sent.push(message), closeQuestion() {},
  });
  listener({ source: window, data: { source: "myle-passkeys/page", id: "request", kind: "abort" } });
  assert.equal(sent[0].type, "passkeyCancel");
  assert.equal(sent[0].requestId, "request");
});
test("a question from the page is acknowledged, so the page knows MYLE heard it", async () => {
  const start = content.indexOf('    addEventListener("message", (event) => {');
  const end = content.indexOf("\n    });", start) + 8;
  const posted = [];
  let listener;
  const window = { postMessage: (data) => posted.push(data) };
  vm.runInNewContext(content.slice(start, end), {
    window, location: { origin: "https://example.com" }, FROM_PAGE: "myle-passkeys/page", TO_PAGE: "myle-passkeys/extension",
    heard: new Set(), waitingPasskey: null, question: () => null, debug() {},
    addEventListener: (_kind, handler) => { listener = handler; },
    send() {}, closeQuestion() {}, answerPage() {},
  });
  listener({ source: window, data: { source: "myle-passkeys/page", id: "q1", kind: "conditional", options: {} } });
  assert.equal(JSON.stringify(posted), JSON.stringify([{ source: "myle-passkeys/extension", kind: "ack", id: "q1" }]));
});
async function pagehide() {
  const start = content.indexOf('  addEventListener("pagehide", (event) => {');
  assert.ok(start >= 0);
  const end = content.indexOf("\n  });", start) + 7;
  const sent = [];
  let leaving;
  const context = vm.createContext({
    asked: "prompt", question: () => context.asked, claim: (id) => (context.asked = id), waitingPasskey: { id: "conditional" },
    my: { hideCard() {} }, send: (message) => sent.push(message),
    addEventListener: (_kind, handler) => { leaving = handler; },
  });
  vm.runInContext(content.slice(start, end), context);
  return { context, sent, leaving: (event) => leaving(event) };
}
test("the actual pagehide handler cancels prompted and conditional passkey requests", async () => {
  const { context, sent, leaving } = await pagehide();
  leaving({ persisted: false });
  assert.deepEqual(sent.filter((message) => message.type === "passkeyCancel").map((message) => message.requestId).sort(), ["conditional", "prompt"]);
  assert.equal(context.asked, null);
  assert.equal(context.waitingPasskey, null);
});
test("a page kept in the back/forward cache keeps its waiting sign-in form", async () => {
  const { context, sent, leaving } = await pagehide();
  leaving({ persisted: true });
  assert.deepEqual(sent.filter((message) => message.type === "passkeyCancel").map((message) => message.requestId), ["prompt"]);
  assert.equal(context.waitingPasskey.id, "conditional");
});
// --- The frames of a tab, without webNavigation -------------------------------------
test("the census takes each frame's address from the browser, never from what it says", async () => {
  const frames = [
    ...defaultFrames(),
    // A frame claiming another site's address in its answer.
    { frameId: 5, url: "https://ads.example.net/", documentId: "ad", sees: { fields: true, url: "https://bank.com/" } },
  ];
  const { context, asked } = await backgroundWithTab({ ok: true, logins: [] }, {}, frames);
  const answer = await context.handle({ type: "tabLogins", tabId: 7 }, popup);
  assert.equal(answer.ok, true);
  const urls = asked.map((message) => JSON.parse(message).url);
  assert.deepEqual(urls, ["https://example.com/login", "https://auth.other.com/frame", "https://ads.example.net/"]);
});
test("a census answer for another tab or an old round is ignored", async () => {
  const { context } = await backgroundWithTab();
  // No census is being taken: nothing to add to.
  const stray = await context.handle({ type: "present", round: "made-up", fields: true },
    { id: "test", url: "https://example.com/", frameId: 0, tab: { id: 7, active: true } });
  assert.equal(stray.ok, true);
});
test("Fill goes to the very document the vault was asked about", async () => {
  const { context, asked, applied } = await backgroundWithTab({ ok: true, username: "me", password: "pw" });
  const answer = await context.handle({ type: "fillTab", tabId: 7, frameId: 3, id: "abc" }, popup);
  assert.equal(answer.applied, true);
  assert.equal(JSON.parse(asked[0]).url, "https://auth.other.com/frame");
  assert.equal(JSON.stringify(applied[0].options), JSON.stringify({ documentId: "frame-doc" }));
  assert.equal(applied[0].message.origin, "https://auth.other.com");
});
test("without document ids (older Firefox) Fill checks the frame again and sends to its number", async () => {
  const frames = defaultFrames().map(({ documentId, ...frame }) => frame);
  const { context, applied } = await backgroundWithTab({ ok: true, username: "me", password: "pw" }, {}, frames);
  const answer = await context.handle({ type: "fillTab", tabId: 7, frameId: 0, id: "abc" }, popup);
  assert.equal(answer.applied, true);
  assert.equal(JSON.stringify(applied[0].options), JSON.stringify({ frameId: 0 }));
});
test("a page whose script is not running (opened before an update) says reload, and asks MYLE nothing", async () => {
  const { context, asked } = await backgroundWithTab({ ok: true }, {}, []);
  const answer = await context.handle({ type: "fillTab", tabId: 7, frameId: 0, id: "abc" }, popup);
  assert.equal(answer.error, "noContent");
  assert.deepEqual(asked, []);
});
test("one login in the page and in a sign-in frame of the same site is one row, for the better frame", async () => {
  const frames = [
    { frameId: 0, url: "https://example.com/", documentId: "top", sees: { fields: true } },
    { frameId: 4, url: "https://login.example.com/frame", documentId: "login", sees: { fields: true, password: true, focused: true } },
  ];
  const { context } = await backgroundWithTab({ ok: true, logins: [{ id: "a", title: "Example" }] }, {}, frames);
  const answer = await context.handle({ type: "tabLogins", tabId: 7 }, popup);
  assert.equal(answer.logins.length, 1);
  assert.equal(answer.logins[0].frameId, 4);
  assert.equal(answer.logins[0].embedded, false);
});
test("a frame of another site inside the page is told apart by the tab's own address", async () => {
  const { context, asked } = await backgroundWithTab({ ok: true, logins: [] });
  const sender = (tabUrl) => ({ id: "test", url: "https://auth.other.com/frame", frameId: 3, tab: { id: 7, active: true, url: tabUrl } });
  const embedded = await context.handle({ type: "logins" }, sender("https://example.com/login"));
  assert.equal(embedded.error, "embedded");
  assert.equal(embedded.top, "example.com");
  const unknown = await context.handle({ type: "logins" }, sender(undefined));
  assert.equal(unknown.error, "embedded", "no address for the page: treated as another site");
  const sameSite = await context.handle({ type: "logins" }, sender("https://www.other.com/"));
  assert.equal(sameSite.ok, true);
  assert.equal(asked.filter((message) => JSON.parse(message).type === "logins").length, 1);
});
// --- Passkeys on a port --------------------------------------------------------------
const passkeyGet = { type: "passkeyGet", requestId: "request", challenge: "Y2g", credentialId: "a" };
test("a passkey request on a port is answered there, then the port closes", async () => {
  const { connect } = await backgroundWithTab((message) =>
    message.type === "passkeyGet" ? { ok: true, credential: { id: "x" } } : { ok: true });
  const port = connect({ ...page, documentId: "doc" });
  port.send(passkeyGet);
  await new Promise((resolve) => setTimeout(resolve, 10));
  assert.equal(port.posted[0].credential.id, "x");
  assert.equal(port.closed, true);
});
test("the page leaving (its port closed) cancels its passkey operation in MYLE", async () => {
  let release;
  const { connect, asked } = await backgroundWithTab((message) =>
    message.type === "passkeyGet" ? new Promise((resolve) => { release = resolve; }) : { ok: true });
  const port = connect({ ...page, documentId: "doc" });
  port.send(passkeyGet);
  await new Promise((resolve) => setTimeout(resolve, 10));
  port.gone();
  const messages = asked.map((message) => JSON.parse(message));
  assert.equal(messages[1].type, "passkeyCancel");
  assert.equal(messages[1].operationId, messages[0].operationId);
  assert.equal(messages[1].url, page.url);
  release({ ok: false, error: "cancelled" });
});
test("a port closed after its answer cancels nothing", async () => {
  const { connect, asked } = await backgroundWithTab((message) =>
    message.type === "passkeyGet" ? { ok: false, error: "notVerified" } : { ok: true });
  const port = connect({ ...page, documentId: "doc" });
  port.send(passkeyGet);
  await new Promise((resolve) => setTimeout(resolve, 10));
  port.gone();
  assert.equal(asked.length, 1);
});
test("a passkey port from the popup, or from another extension, is refused", async () => {
  const { connect, asked } = await backgroundWithTab();
  const fromPopup = connect(popup);
  const fromOther = connect({ ...page, id: "other" });
  assert.equal(fromPopup.closed, true);
  assert.equal(fromOther.closed, true);
  assert.equal(asked.length, 0);
});
test("a cancel from a tab the user moved away from still reaches MYLE", async () => {
  let release;
  const { context, asked } = await backgroundWithTab((message) =>
    message.type === "passkeyCreate" ? new Promise((resolve) => { release = resolve; }) : { ok: true });
  const create = { type: "passkeyCreate", requestId: "request", challenge: "Y2g", userId: "dQ" };
  const waiting = context.handle(create, page);
  const away = { ...page, tab: { id: 7, active: false }, documentLifecycle: "pending_deletion" };
  await context.handle({ type: "passkeyCancel", requestId: "request" }, away);
  const messages = asked.map((message) => JSON.parse(message));
  assert.equal(messages[1]?.type, "passkeyCancel");
  assert.equal(messages[1].operationId, messages[0].operationId);
  release({ ok: false, error: "cancelled" });
  await waiting;
});
test("the same request asked twice while MYLE works on it is not a failure", async () => {
  let release;
  const { context } = await backgroundWithTab((message) =>
    message.type === "passkeyGet" ? new Promise((resolve) => { release = resolve; }) : { ok: true });
  const first = context.handle(passkeyGet, page);
  const second = await context.handle(passkeyGet, page);
  assert.equal(second.inProgress, true);
  release({ ok: false, error: "cancelled" });
  await first;
});
test("operations left by a worker that stopped are cancelled when it starts again", async () => {
  const stored = { "passkeyOp:left": { id: "left", url: "https://accounts.google.com/signin" }, other: 1 };
  const storage = {
    session: {
      get: async () => ({ ...stored }),
      set: async (values) => Object.assign(stored, values),
      remove: async (key) => { delete stored[key]; },
    },
  };
  const { asked } = await backgroundWithTab({ ok: true }, {}, defaultFrames(), storage);
  await new Promise((resolve) => setTimeout(resolve, 10));
  assert.deepEqual(asked.map((message) => JSON.parse(message)), [
    { type: "passkeyCancel", url: "https://accounts.google.com/signin", operationId: "left", extVersion: "" },
  ]);
  assert.equal(stored["passkeyOp:left"], undefined);
  assert.equal(stored.other, 1);
});
// --- Limits, retries, salt --------------------------------------------------------------
test("only the page itself scans pictures for a 2FA code, a few times a minute", async () => {
  const { context, asked } = await backgroundWithTab({ ok: false, error: "noQr" });
  const pixels = { type: "qrPixels", width: 1, height: 1, pixels: "AA" };
  const frame = { ...page, url: "https://ads.example.net/", frameId: 2 };
  assert.equal((await context.handle(pixels, frame)).error, "badRequest");
  for (let i = 0; i < 10; i++) await context.handle(pixels, page);
  assert.equal((await context.handle(pixels, page)).error, "busy");
  assert.equal(asked.length, 10);
});
test("a read is asked once more when MYLE is starting; a save never is", async () => {
  let calls = 0;
  const { context } = await backgroundWithTab((message) => {
    calls++;
    if (message.type === "save") return { ok: false, error: "notRunning" };
    return calls === 1 ? { ok: false, error: "notRunning" } : { ok: true, state: "unlocked", enabled: true };
  });
  const status = await context.ask({ type: "status" });
  assert.equal(status.ok, true);
  assert.equal(calls, 2);
  calls = 0;
  const save = await context.ask({ type: "save" });
  assert.equal(save.error, "notRunning");
  assert.equal(calls, 1);
});
test("passkey sites made at the same time share one salt", async () => {
  const local = {};
  let saltWrites = 0;
  const storage = {
    local: {
      get: async (key) => { await new Promise((resolve) => setTimeout(resolve, 1)); return { [key]: local[key] }; },
      set: async (values) => { if ("passkeySalt" in values) saltWrites++; Object.assign(local, values); },
    },
  };
  const { context } = await backgroundWithTab({ ok: true }, {}, defaultFrames(), storage);
  const [a, b] = await Promise.all([context.fingerprint("example.com"), context.fingerprint("example.com")]);
  assert.equal(a, b);
  assert.equal(saltWrites, 1);
});
test("asking to open MYLE twice within two seconds says nothing new happened", async () => {
  const { context, asked } = await backgroundWithTab();
  assert.equal((await context.handle({ type: "open" }, popup)).throttled, undefined);
  assert.equal((await context.handle({ type: "open" }, popup)).throttled, true);
  assert.equal(asked.length, 1);
});
// --- One program for the quick requests ----------------------------------------------------
test("requests in a row share one MYLE.exe, which goes after a quiet minute", async () => {
  const timers = new Map();
  let next = 1;
  const { context, asked, lines } = await backgroundWithTab({ ok: true, enabled: true, state: "unlocked" }, {
    setTimeout(callback, milliseconds) { timers.set(next, { callback, milliseconds }); return next++; },
    clearTimeout(id) { timers.delete(id); },
  });
  const answers = await Promise.all([context.ask({ type: "status" }), context.ask({ type: "logins", url: page.url })]);
  await context.ask({ type: "known" });
  assert.ok(answers.every((answer) => answer.ok));
  assert.equal(asked.length, 3);
  assert.equal(lines.length, 1);
  const quiet = [...timers.values()].filter(({ milliseconds }) => milliseconds === 60_000);
  assert.equal(quiet.length, 1);
  quiet[0].callback();
  assert.equal(lines[0].open, false);
  await context.ask({ type: "status" });
  assert.equal(lines.length, 2, "the next request starts another");
});
test("an answer goes to the request it is for, also when an earlier one was slow", async () => {
  const { context } = await backgroundWithTab(async (message) => ({ ok: true, for: message.type }));
  const answers = await Promise.all(["status", "logins", "totp", "fill"].map((type) => context.ask({ type })));
  assert.deepEqual(answers.map((answer) => answer.for), ["status", "logins", "totp", "fill"]);
});
test("opening MYLE and passkeys, which wait for the user, never hold the line up", async () => {
  const { context, lines } = await backgroundWithTab((message) => (message.type === "open" ? new Promise(() => {}) : { ok: true }));
  void context.openApp();
  assert.equal((await context.ask({ type: "status" })).ok, true);
  assert.equal(lines.length, 1);
});
// --- Offering to save -------------------------------------------------------------------------
const sent = (extra = {}) => ({ type: "submitted", username: "ana@example.com", password: "new one", ...extra });
const vaultSays = (known) => (message) => (message.type === "known" ? known : { ok: true, enabled: true, state: "unlocked", logins: [], sites: [] });
test("a two-step sign-in is offered with the user name of its first step", async () => {
  const { context, asked } = await backgroundWithTab(vaultSays({ ok: true, known: false, logins: [] }));
  await context.handle({ type: "step", username: "ana@gmail.com" }, page);
  await context.handle(sent({ username: "" }), page);
  assert.equal(JSON.parse(asked.find((message) => JSON.parse(message).type === "known")).username, "ana@gmail.com");
  assert.equal((await context.handle({ type: "pending" }, page)).username, "ana@gmail.com");
  // Neither another tab nor another website hears of it.
  const other = { ...page, tab: { id: 8, active: true } };
  await context.handle(sent({ username: "" }), other);
  assert.equal((await context.handle({ type: "pending" }, other)).username, "");
});
test("with MYLE closed a new login is still offered, and saving opens MYLE first", async () => {
  let open = false;
  const { context, asked } = await backgroundWithTab((message) => {
    if (message.type === "open") return ((open = true), { ok: true });
    if (!open) return { ok: false, error: "notRunning" };
    if (message.type === "status") return { ok: true, enabled: true, state: "unlocked" };
    if (message.type === "known") return { ok: true, known: false, into: null };
    return { ok: true, updated: false };
  });
  await context.handle(sent(), page);
  const pending = await context.handle({ type: "pending" }, page);
  assert.deepEqual([pending.locked, pending.closed], [true, true]);
  const answer = await context.handle({ type: "save", nonce: pending.nonce, username: "ana@example.com" }, page);
  assert.equal(answer.ok, true);
  const saves = asked.map((message) => JSON.parse(message)).filter((message) => message.type === "save");
  assert.equal(saves.length, 2);
  assert.equal(saves[1].password, "new one");
});
test("with MYLE closed an account it is known to have is not offered again", async () => {
  let open = true;
  const { context } = await backgroundWithTab((message) => {
    if (!open) return { ok: false, error: "notRunning" };
    return message.type === "logins" ? { ok: true, logins: [{ id: "a", username: "ana@example.com" }] } : { ok: true, sites: [] };
  });
  await context.handle({ type: "logins" }, page);
  await new Promise((resolve) => setTimeout(resolve, 20));
  open = false;
  await context.handle(sent(), page);
  assert.equal(await context.handle({ type: "pending" }, page), null);
  await context.handle(sent({ username: "ben@example.com" }), page);
  assert.equal((await context.handle({ type: "pending" }, page)).username, "ben@example.com");
  const kept = JSON.stringify(context.chrome.storage.local.kept);
  assert.ok(!/ana|google/.test(kept), "remembered without names");
});
test("a changed password goes into the login the user picks, on a website with several", async () => {
  const logins = [{ id: "a", title: "Ana" }, { id: "b", title: "Ben" }];
  const { context, asked } = await backgroundWithTab(vaultSays({ ok: true, known: false, into: null, logins }));
  // The one filled in this tab a moment ago is the likeliest.
  await context.handle({ type: "fill", id: "b" }, page);
  await context.handle(sent({ username: "" }), page);
  const pending = await context.handle({ type: "pending" }, page);
  assert.deepEqual(pending.logins.map((login) => login.id), ["a", "b"]);
  assert.equal(pending.into, "b");
  assert.equal(JSON.stringify(pending).includes("new one"), false, "the page never gets the password back");
  await context.handle({ type: "save", nonce: pending.nonce, id: "a", username: "" }, page);
  const save = asked.map((message) => JSON.parse(message)).find((message) => message.type === "save");
  assert.deepEqual([save.id, save.password, save.fresh], ["a", "new one", false]);
});
test("a password typed wrong is not offered once the right one went through", async () => {
  const { context } = await backgroundWithTab((message) =>
    message.type === "known" ? { ok: true, known: message.password === "right", logins: [] } : { ok: true, sites: [] });
  await context.handle(sent({ password: "wrogn" }), page);
  await context.handle(sent({ password: "right" }), page);
  assert.equal(await context.handle({ type: "pending" }, page), null);
});
test("the sent password leaves the browser's memory on time, with no page asking for it", async () => {
  const alarms = new Map();
  let ring;
  const storage = emptyStorage();
  const { context } = await backgroundWithTab(vaultSays({ ok: true, known: false, logins: [] }), {}, defaultFrames(), storage, {
    create: (name, { when }) => alarms.set(name, when), clear: async (name) => alarms.delete(name), onAlarm: { addListener: (fn) => (ring = fn) },
  });
  await context.handle(sent(), page);
  assert.ok(storage.session.kept["pending:7"]);
  const when = alarms.get("pending:7");
  assert.ok(when > Date.now() + 55_000 && when < Date.now() + 65_000, "a minute without a page");
  storage.session.kept["pending:7"].at -= 61_000;
  ring({ name: "pending:7" });
  await new Promise((resolve) => setTimeout(resolve, 10));
  assert.equal(storage.session.kept["pending:7"], undefined);
});
test("“Never here” goes to the vault, and holds while MYLE is closed", async () => {
  let open = true;
  const { context, asked } = await backgroundWithTab((message) => {
    if (!open) return { ok: false, error: "notRunning" };
    return message.type === "known" ? { ok: true, known: false, logins: [] } : { ok: true };
  });
  await context.handle(sent(), page);
  const { nonce } = await context.handle({ type: "pending" }, page);
  await context.handle({ type: "never", nonce }, page);
  assert.equal(asked.map((message) => JSON.parse(message)).find((message) => message.type === "never").url, page.url);
  assert.equal(await context.handle({ type: "pending" }, page), null);
  open = false;
  await context.handle(sent(), { ...page, url: "https://myaccount.google.com/" });
  assert.equal(await context.handle({ type: "pending" }, { ...page, url: "https://myaccount.google.com/" }), null, "all of the site");
});
test("a copy loaded from MYLE's folder loads itself again once for each newer version there", async () => {
  let reloads = 0;
  const storage = emptyStorage();
  const { context } = await backgroundWithTab({ ok: true }, {}, defaultFrames(), storage);
  Object.assign(context.chrome.runtime, { reload: () => reloads++ });
  vm.runInContext('about.extVersion = "12.0.0"', context);
  context.chrome.management = { getSelf: async () => ({ installType: "development" }) };
  await context.learn({ ok: true, theme: "navy", extension: "12.0.0" });
  assert.equal(reloads, 0);
  assert.equal(storage.local.kept.theme, "navy", "its own pages follow MYLE's theme");
  await context.learn({ ok: true, extension: "12.1.0" });
  await context.learn({ ok: true, extension: "12.1.0" });
  assert.equal(reloads, 1);
  context.chrome.management = { getSelf: async () => ({ installType: "normal" }) };
  await context.learn({ ok: true, extension: "13.0.0" });
  assert.equal(reloads, 1, "the store's copy updates itself");
});
// --- 2FA right after signing in --------------------------------------------------------
test("a password filled or sent makes the site's next page watch for its 2FA field, for five minutes", async () => {
  const stored = {};
  const storage = {
    session: {
      get: async (key) => ({ [key]: stored[key] }),
      set: async (values) => Object.assign(stored, values),
      remove: async () => {},
    },
  };
  const { context } = await backgroundWithTab({ ok: true, username: "ana", password: "pw" }, {}, defaultFrames(), storage);
  const recent = async (sender) => (await context.handle({ type: "recentSignIn" }, sender)).recent;
  assert.equal(await recent(page), false, "nothing sent yet");
  await context.handle({ type: "fill", id: "a" }, page);
  assert.equal(await recent(page), true);
  // Another host of the same site (the 2FA step on another google.com host).
  assert.equal(await recent({ ...page, url: "https://myaccount.google.com/2fa" }), true);
  assert.equal(await recent({ ...page, url: "https://example.net/2fa" }), false, "another site is not told");
  assert.equal(await recent({ ...page, tab: { ...page.tab, id: 8 } }), false, "nor another tab");
  stored["signedIn:7"].at -= 6 * 60_000;
  assert.equal(await recent(page), false, "after five minutes, no longer");
});
test("without session storage, a fill still works and nothing is watched for", async () => {
  const { context } = await backgroundWithTab({ ok: true, username: "ana", password: "pw" });
  assert.equal((await context.handle({ type: "recentSignIn" }, page)).recent, false);
  const filled = await context.handle({ type: "fillTab", tabId: 7, frameId: 0, id: "a" }, popup);
  assert.equal(filled.ok, true);
});
// --- The whole vault, from the popup alone; cards and addresses; the number; the right website.
const said = (asked) => asked.map((message) => JSON.parse(message));
const shop = { url: "https://shop.example/pay", id: "test", tab: { id: 7, active: true, url: "https://shop.example/pay" }, frameId: 0 };
test("the vault is searched, copied from, changed and opened from the popup, and never from a page", async () => {
  const { context, asked } = await backgroundWithTab((message) => (message.type === "search" ?
    { ok: true, items: [{ id: "a", url: "https://login.example.com/" }, { id: "b", url: "https://other.example/" }, { id: "c", url: null }] } : { ok: true, id: "a" }));
  const requests = [
    { type: "search", query: "x", url: "https://example.com/" }, { type: "item", id: "a" }, { type: "copyItem", id: "a", field: "password" }, { type: "openItem", id: "a" },
    { type: "saveItem", id: null, title: "T", username: "u", password: "p", urls: [] }, { type: "openSite", id: "a", url: "https://example.com/" },
  ];
  for (const request of requests) assert.equal((await context.handle(request, page)).ok, false, request.type);
  assert.deepEqual(asked, [], "nothing of a page's asking reached MYLE");
  const found = await context.handle(requests[0], popup);
  assert.deepEqual(found.items.map((item) => item.here), [true, false, false], "which of them are for the site in front");
  for (const request of requests.slice(1)) assert.equal((await context.handle(request, popup)).ok, true, request.type);
  assert.deepEqual(said(asked).map((message) => message.type), ["search", "item", "copyItem", "openItem", "saveItem"]);
  assert.equal((await context.handle({ type: "openSite", id: "a", url: "javascript:alert(1)" }, popup)).error, "badRequest");
});
test("a guarded login is given the time to be confirmed, on a program of its own", async () => {
  const { context, asked, lines } = await backgroundWithTab();
  await context.handle({ type: "fill", id: "a", guarded: true }, page);
  assert.equal(lines.length, 0, "what comes after it does not wait behind it");
  await context.handle({ type: "fill", id: "b" }, page);
  assert.equal(lines.length, 1);
  assert.deepEqual(said(asked).map((message) => message.patient), [true, undefined]);
});
test("a MYLE that does not know a request is an old one, in the popup and in a page", async () => {
  const { context } = await backgroundWithTab({ ok: false, error: "unknownType" });
  assert.equal((await context.handle({ type: "search", query: "" }, popup)).error, "oldApp");
  assert.equal((await context.handle({ type: "formItems", kind: "card" }, shop)).error, "oldApp");
  assert.deepEqual({ ...(await context.handle({ type: "guard" }, shop)) }, { ok: false, watch: false });
});
test("a site opened from the popup fills its login there once, and nowhere else", async () => {
  const { context } = await backgroundWithTab();
  await context.handle({ type: "openSite", id: "a", url: "https://shop.example/" }, popup);
  const launched = async (sender, taken = false) => (await context.handle({ type: "launched", taken }, sender)).id;
  assert.equal(await launched(page), null, "another site in that tab");
  assert.equal(await launched({ ...shop, frameId: 2 }), undefined, "nor a frame");
  assert.equal(await launched(shop), "a");
  assert.equal(await launched(shop, true), "a", "taken once its form is there");
  assert.equal(await launched(shop), null);
});
/** A checkout whose card fields are frames of a payment company, with a field each, and an ad that asks for a card too. */
const payFrames = () => [
  { frameId: 0, url: "https://shop.example/pay", documentId: "top", sees: {} },
  { frameId: 1, url: "https://js.payments.example/n", documentId: "n", sees: { card: ["card.number"] } },
  { frameId: 2, url: "https://js.payments.example/c", documentId: "c", sees: { card: ["card.cvv", "card.pin", "notes"] } },
  { frameId: 3, url: "https://ads.example/x", documentId: "ad", sees: { card: ["card.number", "card.cvv"] } },
];
const cards = (message) => (message.type === "formFill" ? { ok: true, values: Object.fromEntries(message.wants.map((want) => [want, `v-${want}`])) } : { ok: true, items: [{ id: "a" }], logins: [] });
test("a card goes only to the frames of the site it was picked for, each with its own field", async () => {
  const { context, asked, applied, tab } = await backgroundWithTab(cards, {}, payFrames());
  tab.url = "https://shop.example/pay";
  const { forms } = await context.handle({ type: "tabLogins", tabId: 7 }, popup);
  assert.deepEqual([...forms.map((form) => `${form.kind} ${form.site} ${form.embedded}`)], ["card payments.example true", "card ads.example true"]);
  const filled = await context.handle({ type: "fillForm", tabId: 7, kind: "card", site: "payments.example", id: "a" }, popup);
  assert.equal(filled.filled, 2);
  assert.deepEqual(applied.map(({ message, options }) => [options.documentId, Object.keys(message.values).join(), message.origin]),
    [["n", "card.number", "https://js.payments.example"], ["c", "card.cvv", "https://js.payments.example"]]);
  assert.deepEqual(said(asked).filter((message) => message.type === "formFill").map((message) => [message.url, message.wants.join()]),
    [["https://js.payments.example/n", "card.number"], ["https://js.payments.example/c", "card.cvv"]], "a PIN is never asked for");
});
test("a frame with no room asks through its page, which cannot choose who gets the card", async () => {
  const { context, applied, tab } = await backgroundWithTab(cards, {}, payFrames());
  tab.url = "https://shop.example/pay";
  assert.equal((await context.handle({ type: "formAnswer", id: "a" }, shop)).error, "pageChanged", "nothing was asked");
  assert.equal((await context.handle({ type: "formWanted", kind: "card" }, shop)).error, "badRequest", "the page itself has its own menu");
  await context.handle({ type: "formWanted", kind: "card" }, { ...shop, url: "https://js.payments.example/n", frameId: 1 });
  assert.deepEqual([applied[0].message.type, applied[0].message.site, applied[0].options.frameId], ["formAsk", "payments.example", 0]);
  const answer = await context.handle({ type: "formAnswer", id: "a", site: "ads.example" }, shop);
  assert.equal(answer.filled, 2);
  assert.ok(applied.slice(1).every(({ message }) => message.origin === "https://js.payments.example"));
});
test("a card that was typed is offered on its site alone, by its last digits, and kept without its code unless asked", async () => {
  const storage = emptyStorage();
  const { context, asked } = await backgroundWithTab((message) => (message.type === "cardKnown" ? { ok: true, known: message.number.endsWith("1111") } : { ok: true }), {}, defaultFrames(), storage);
  const sent = { type: "cardSent", number: "4242424242424242", expiry: "07/2030", holder: "Ana", code: "321" };
  await context.handle({ ...sent, number: "4111111111111111" }, shop);
  assert.equal(await context.handle({ type: "pendingCard" }, shop), null, "one the vault has");
  await context.handle(sent, shop);
  assert.equal(await context.handle({ type: "pendingCard" }, { ...shop, url: "https://bank.example/3ds" }), null);
  const offered = await context.handle({ type: "pendingCard" }, shop);
  assert.deepEqual([offered.last4, offered.code], ["4242", true]);
  assert.ok(!JSON.stringify(offered).includes("42424242") && !JSON.stringify(offered).includes("321"));
  assert.equal((await context.handle({ type: "cardSave", nonce: "guess" }, shop)).error, "expired");
  assert.equal((await context.handle({ type: "cardSave", nonce: offered.nonce, title: "Mine" }, shop)).ok, true);
  const { type, code, title, number } = said(asked).at(-1);
  assert.deepEqual([type, code, title, number], ["saveCard", "", "Mine", "4242424242424242"]);
  assert.ok(!JSON.stringify(storage).includes("424242"), "nothing of it stays in the browser");
});
test("the number on the button comes from one answer for all sites, and goes when the vault locks", async () => {
  let open = true;
  const { context, asked, badges } = await backgroundWithTab((message) => (!open ? { ok: false, error: "locked" } :
    message.type === "siteCounts" ? { ok: true, sites: { "shop.example": 2 } } : { ok: true, logins: [] }));
  await context.handle({ type: "here" }, shop);
  await context.handle({ type: "here" }, { ...page, tab: { id: 8, active: false } });
  await context.handle({ type: "here" }, { ...shop, url: "https://www.shop.example/other", tab: { id: 9, active: true } });
  assert.deepEqual([...badges], [[7, "2"], [8, ""], [9, "2"]]);
  assert.equal(asked.length, 1);
  open = false;
  await context.handle({ type: "logins" }, shop);
  await new Promise((resolve) => setTimeout(resolve, 20));
  assert.deepEqual([...badges.values()], ["", "", ""]);
});
test("a password is looked at only where the vault has no login, and MYLE judges it by the browser's address", async () => {
  let logins = [{ id: "a", username: "ana" }];
  const { context, asked } = await backgroundWithTab((message) => (message.type === "logins" ? { ok: true, logins, like: null } : { ok: true, of: [], like: null }));
  assert.equal((await context.handle({ type: "guard" }, shop)).watch, false);
  logins = [];
  assert.equal((await context.handle({ type: "guard" }, shop)).watch, true);
  await context.handle({ type: "elsewhere", password: "pw", url: "https://real.example/" }, shop);
  assert.deepEqual([said(asked).at(-1).url, said(asked).at(-1).password], ["https://shop.example/pay", "pw"]);
  for (let at = 0; at < 40; at++) await context.handle({ type: "elsewhere", password: `pw${at}` }, shop);
  assert.ok(said(asked).filter((message) => message.type === "elsewhere").length <= 30, "a page that asks in a loop is stopped here");
});
test("a new address is made for the browser's own idea of the page, and never for a form from another site", async () => {
  const { context, asked, lines } = await backgroundWithTab((message) => (message.type === "alias" ? { ok: true, alias: "a@b.example" } : { ok: true, username: "olivecanyon47" }));
  const inside = { ...shop, url: "https://ads.example/form", frameId: 4 };
  for (const type of ["alias", "username"]) assert.equal((await context.handle({ type }, inside)).ok, false, type);
  assert.deepEqual(asked, []);
  assert.equal((await context.handle({ type: "alias", url: "https://elsewhere.example/" }, shop)).alias, "a@b.example");
  assert.equal(said(asked)[0].url, "https://shop.example/pay");
  assert.equal(lines.length, 0, "a service that takes its time holds nothing else up");
  assert.equal((await context.handle({ type: "username" }, shop)).username, "olivecanyon47");
});

test("the browser's own suggestions are turned off, except where somebody else decides", async () => {
  const { quietBrowser } = await background();
  const setting = (value, levelOfControl) => ({ value, get: async function () { return { value: this.value, levelOfControl }; }, set: async function ({ value: to }) { this.value = to; } });
  const run = vm.runInNewContext(`(ext, BROWSERS_OWN) => (${quietBrowser})()`);
  const names = ["autofillAddressEnabled", "autofillCreditCardEnabled", "passwordSavingEnabled"];
  const mine = "controllable_by_this_extension";
  const services = { [names[0]]: setting(true, mine), [names[1]]: setting(true, "controlled_by_other_extensions"), [names[2]]: { get: async () => { throw new Error("not in this browser"); } } };
  await run({ privacy: { services } }, names);
  assert.deepEqual([services[names[0]].value, services[names[1]].value], [false, true]);
  await run({}, names); // Firefox, which was not asked for it.
});
