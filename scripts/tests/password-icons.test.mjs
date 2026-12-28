import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import vm from "node:vm";
import { compileModule } from "svelte/compiler";
import { ModuleKind, ScriptTarget, transpileModule } from "typescript";
// Compile the actual page state, replacing native calls with fictional logins.
const source = readFileSync(new URL("../../frontend/app/pages/password-manager/state.svelte.ts", import.meta.url), "utf8")
  .replace(/^import[\s\S]*?;\r?\n/gm, "").replace(/^export /gm, "");
const transpile = (text, module = ModuleKind.ESNext) => transpileModule(text, {
  compilerOptions: { target: ScriptTarget.ESNext, module },
}).outputText;
const executable = transpile(compileModule(transpile(source) + "\nglobalThis.vault = passwords;", {
  filename: "password-icons.svelte.js", generate: "client",
}).js.code, ModuleKind.CommonJS);
const kinds = await import(new URL("../../frontend/app/pages/password-manager/kinds.ts", import.meta.url));
const settle = () => new Promise((resolve) => setImmediate(resolve));
const retryAfter = 5 * 60_000;
function harness(icons) {
  let now = 1_000_000, nextTimer = 0, calls = 0, answer = () => true;
  const asked = [], said = [];
  const timers = new Map();
  const api = {
    list: async () => [{ id: "fixture", title: "Example", urls: ["https://www.example.com/login"] }],
    icons: async (skip) => { calls++; return icons(skip); },
    leaks: async () => null, lock: async () => {}, setWebsiteIcons: async () => {}, draft: async () => null, touch: async () => {}, sync: async () => ({ state: "nothing" }),
  };
  const context = vm.createContext({
    ...kinds, NOT_CONFIRMED: "not confirmed", onConfirmFirst() {}, message: (error) => (error instanceof Error ? error.message : String(error)),
    require: createRequire(import.meta.url), exports: {}, URL,
    Date: class extends Date { static now() { return now; } },
    readJson: (_key, fallback) => fallback, readFlag: () => false,
    DEVICE: "PC", MOBILE: false, ANDROID: false, QUICK_UNLOCK: "Windows Hello", api, confirm: async (question) => { asked.push(question); return answer(); },
    toast: { error() {}, success: (content, action) => said.push({ content, action }), info: (content) => said.push({ content }) },
    setTimeout: (fn, delay) => { const id = ++nextTimer; timers.set(id, { fn, at: now + delay }); return id; },
    clearTimeout: (id) => timers.delete(id),
  });
  vm.runInContext(executable, context);
  const state = context.vault;
  state.status = "unlocked";
  return { state, api, timers, asked, said, answering: (value) => { answer = () => value; }, get calls() { return calls; }, async advance(ms) {
    now += ms;
    for (const [id, timer] of [...timers]) if (timer.at <= now) { timers.delete(id); timer.fn(); }
    await settle();
  } };
}
test("a missing icon is retried while the vault stays open", async () => {
  const h = harness(() => h.calls === 1 ? {} : { "example.com": "data:image/png;base64,fixture" });
  await h.state.refresh(); await settle();
  assert.equal(h.calls, 1);
  await h.advance(retryAfter);
  assert.equal(h.calls, 2);
  assert.equal(h.state.iconFor(["https://example.com/"]), "data:image/png;base64,fixture");
  assert.equal(h.timers.size, 0, "found icons do not keep polling");
});
test("a failed native call does not suppress the next refresh", async () => {
  const h = harness(() => { if (h.calls === 1) throw new Error("temporary failure"); return { "example.com": "icon" }; });
  await h.state.refresh(); await settle();
  assert.equal(h.calls, 1);
  await h.state.refresh(); await settle();
  assert.equal(h.calls, 2);
  assert.equal(h.state.iconFor(["example.com"]), "icon");
  assert.equal(h.timers.size, 0);
});
test("locking cancels retries and ignores a response from the previous unlock", async () => {
  let resolve;
  const response = new Promise((yes) => { resolve = yes; });
  const h = harness(() => response);
  await h.state.refresh(); await settle();
  await h.state.lock();
  h.state.status = "unlocked";
  resolve({ "example.com": "stale icon" }); await settle();
  assert.equal(h.state.iconFor(["example.com"]), null);
  assert.equal(h.timers.size, 0);
});
test("turning website icons off cancels all pending retries", async () => {
  const h = harness(() => ({}));
  await h.state.refresh(); await settle();
  assert.equal(h.timers.size, 1);
  await h.state.setWebsiteIcons(false);
  await h.advance(retryAfter);
  assert.equal(h.calls, 1);
  assert.equal(h.timers.size, 0);
});
test("clearing local data forgets decrypted UI state and ignores a late list", async () => {
  const h = harness(() => ({}));
  h.state.revealed = { fixture: "fictional password" };
  h.state.query = "private search"; h.state.filter = "favorites";
  h.state.hello = { available: true, enabled: true };
  h.state.icons = { "example.com": "fixture" };
  h.state.panel = { kind: "view", id: "fixture" };
  let resolve;
  h.api.list = () => new Promise((yes) => { resolve = yes; });
  const reading = h.state.refresh();
  h.state.resetLocal();
  resolve([{ id: "late", urls: ["https://example.com/"] }]);
  await reading;
  assert.equal(h.state.status, "new");
  assert.equal(h.state.entries.length, 0);
  assert.equal(Object.keys(h.state.revealed).length, 0);
  assert.equal(Object.keys(h.state.icons).length, 0);
  assert.equal(h.state.query, "");
  assert.equal(h.state.filter, "all");
  assert.equal(h.state.hello.enabled, false);
  assert.equal(h.state.panel.kind, "none");
  assert.equal(h.timers.size, 0);
});
test("a sync started before local reset cannot restore the previous account state", async () => {
  const h = harness(() => ({}));
  let resolve;
  h.api.sync = () => new Promise((yes) => { resolve = yes; });
  const syncing = h.state.syncNow();
  h.state.resetLocal();
  resolve({ state: "adopted", pending: 0 });
  await syncing;
  assert.equal(h.state.status, "new");
  assert.equal(h.state.sync.kind, "signedOut");
});

test("a list reply received after locking never restores decrypted entries", async () => {
  const h = harness(() => ({}));
  let reply;
  h.api.list = () => new Promise(resolve => { reply = resolve; });
  const reading = h.state.refresh();
  await h.state.lock();
  reply([{ id: "old", urls: [] }]);
  await reading;
  assert.equal(h.state.status, "locked");
  assert.equal(h.state.entries.length, 0);
});

test("a reveal from the previous unlock cannot display its password after reopening", async () => {
  const h = harness(() => ({}));
  let reply;
  h.api.reveal = () => new Promise(resolve => { reply = resolve; });
  const revealing = h.state.toggleReveal("fixture");
  await h.state.lock();
  h.state.status = "unlocked";
  reply("fictional previous password");
  await revealing;
  assert.equal(Object.keys(h.state.revealed).length, 0);
  assert.equal(h.timers.size, 0);
});

test("an older list reply cannot overwrite a later refresh", async () => {
  const h = harness(() => ({}));
  let reply;
  h.api.list = () => new Promise(resolve => { reply = resolve; });
  const older = h.state.refresh();
  h.api.list = async () => [{ id: "current", urls: [] }];
  await h.state.refresh();
  reply([{ id: "old", urls: [] }]);
  await older;
  assert.equal(h.state.entries[0].id, "current");
});

test("a save received after locking leaves the panel closed and does not reload entries", async () => {
  const h = harness(() => ({}));
  let reply;
  h.api.save = () => new Promise(resolve => { reply = resolve; });
  h.api.list = async () => { throw new Error("must not reload the locked vault"); };
  const saving = h.state.save({ id: "fixture" });
  await h.state.lock();
  reply("fixture");
  await saving;
  assert.equal(h.state.panel.kind, "none");
  assert.equal(h.timers.size, 0);
});

function deferredLoad(h) {
  const registrations = []; const calls = { locked: 0, synced: 0, icon: 0, changed: 0, locking: 0, leaks: 0, removed: 0, news: 0, emergency: 0, status: 0 };
  h.api.onLocked = () => { calls.locked++; return new Promise(resolve => { registrations.push(resolve); }); };
  for (const [method, key] of [["onSynced", "synced"], ["onIcon", "icon"], ["onChanged", "changed"], ["onLocking", "locking"], ["onLeaksFound", "leaks"], ["onRemoved", "removed"], ["onNews", "news"], ["onEmergency", "emergency"]]) {
    h.api[method] = async () => { calls[key]++; return () => {}; };
  }
  h.api.emergencyRequests = async () => [];
  h.api.helloStatus = async () => ({ available: false, enabled: false });
  h.api.status = async () => { calls.status++; return { status: "locked", autoLockMinutes: 5, damaged: 0, websiteIcons: true }; };
  h.api.sync = async () => ({ state: "nothing" });
  return { calls, register: () => registrations.forEach(resolve => resolve(() => {})) };
}

test("overlapping page loads share native listener registration and vault reads", async () => {
  const h = harness(() => ({})); const setup = deferredLoad(h);
  const first = h.state.load(); const second = h.state.load();
  setup.register(); await Promise.all([first, second]);
  assert.deepEqual(setup.calls, { locked: 1, synced: 1, icon: 1, changed: 1, locking: 1, leaks: 1, removed: 1, news: 1, emergency: 1, status: 1 });
});

test("a page opened after local reset rechecks its account once an earlier load finishes", async () => {
  const h = harness(() => ({})); const setup = deferredLoad(h);
  const first = h.state.load();
  h.state.resetLocal();
  const reopened = h.state.load();
  setup.register(); await Promise.all([first, reopened]);
  assert.equal(h.state.checkedAccount, true);
  assert.equal(h.state.status, "locked");
  assert.equal(setup.calls.locked, 1);
  assert.equal(setup.calls.status, 1);
});

test("locking invalidates an unfinished unlock's busy state", async () => {
  const h = harness(() => ({})); h.state.status = "locked";
  let reply;
  h.api.unlock = () => new Promise(resolve => { reply = resolve; });
  const opening = h.state.unlock("fictional");
  await h.state.lock();
  const stillBusy = h.state.busy;
  reply(); await opening;
  assert.equal(stillBusy, false, "the invalidated unlock must not keep the new lock screen disabled");
});

test("an invalidated unlock's completion cannot clear a newer unlock's busy state", async () => {
  const h = harness(() => ({})); h.state.status = "locked";
  let oldReply, rejectCurrent;
  h.api.unlock = () => new Promise(resolve => { oldReply = resolve; });
  const previous = h.state.unlock("old fictional");
  await h.state.lock();
  h.api.unlock = () => new Promise((_resolve, reject) => { rejectCurrent = reject; });
  const current = h.state.unlock("current fictional");
  oldReply(); await previous;
  const stillBusy = h.state.busy;
  rejectCurrent(new Error("fixture unlock declined")); await current;
  assert.equal(stillBusy, true, "the current unlock still owns the busy indicator");
  assert.equal(h.state.busy, false);
});

const written = (id, more = {}) => ({ id, title: "Example", username: "me", password: "just generated", urls: [], apps: [], notes: "", folder: "", favorite: false, totp: "", totpRemoved: false, ...more });
const login = (id, more = {}) => ({ id, kind: "login", fields: [], tags: [], card: null, guarded: false, settled: [], files: [], vault: null, changedBy: null, leftOut: false, title: id, username: "", urls: [], apps: [], passkeys: [], notes: "", folder: "", favorite: false, hasPassword: true, hasTotp: false, strength: "strong", reused: false, passwordSince: 1, updatedAt: 1, ...more });

test("a login being written is kept a moment after the last key, and asked about before something takes its place", async () => {
  const h = harness(() => ({}));
  const kept = [];
  h.api.draftKeep = async (draft) => { kept.push(draft && JSON.parse(draft)); };
  h.state.panel = { kind: "edit", id: null };
  h.state.keepDraft(written(null, { password: "ha" }));
  h.state.keepDraft(written(null));
  assert.equal(kept.length, 0);
  await h.advance(1000);
  assert.deepEqual(kept.map((draft) => draft.password), ["just generated"], "once, with the last of it");
  h.answering(false);
  assert.equal(await h.state.show({ kind: "view", id: "other" }), false);
  assert.equal(h.state.panel.kind, "edit");
  assert.equal(h.state.draftOf(null).password, "just generated");
  h.answering(true);
  assert.equal(await h.state.show({ kind: "view", id: "other" }), true);
  assert.equal(h.state.panel.id, "other");
  assert.equal(kept.at(-1), null, "thrown away in the app too");
  assert.equal(h.asked.length, 2);
  await h.state.show({ kind: "none" });
  assert.equal(h.asked.length, 2, "nothing unsaved, nothing to ask");
});

test("a login being written when the vault locks is there again when it opens", async () => {
  const h = harness(() => ({}));
  let kept = null;
  h.api.draftKeep = async (draft) => { kept = draft; };
  h.api.draft = async () => kept;
  h.api.unlock = async () => {};
  h.api.list = async () => [login("fixture")];
  await h.state.refresh();
  h.state.panel = { kind: "edit", id: "fixture" };
  h.state.keepDraft(written("fixture"));
  await h.advance(1000);
  await h.state.lock();
  assert.equal(h.state.panel.kind, "none");
  assert.equal(h.state.draftOf("fixture"), null, "nothing of it stays in the page while locked");
  await h.state.unlock("master");
  assert.equal(h.state.panel.kind, "edit");
  assert.equal(h.state.panel.id, "fixture");
  assert.equal(h.state.draftOf("fixture").password, "just generated");
  // Deleted on another device meanwhile: it becomes a new login.
  await h.state.lock();
  h.api.list = async () => [];
  await h.state.unlock("master");
  assert.equal(h.state.panel.id, null);
  assert.equal(h.state.draftOf(null).title, "Example");
});

test("deleting can be undone from its message", async () => {
  const h = harness(() => ({}));
  let vault = [login("a"), login("b"), login("c")], gone = [];
  h.api.list = async () => vault;
  h.api.removeMany = async (ids) => { gone = vault.filter((e) => ids.includes(e.id)); vault = vault.filter((e) => !ids.includes(e.id)); return gone.length; };
  h.api.deletedRestore = async (ids) => { vault = [...vault, ...gone.filter((e) => ids.includes(e.id))]; return ids.length; };
  await h.state.refresh();
  h.state.panel = { kind: "view", id: "a" };
  h.state.toggleSelected("a");
  h.state.toggleSelected("b");
  await h.state.remove(h.state.selected);
  assert.deepEqual([...h.state.entries].map((e) => e.id), ["c"]);
  assert.equal(h.state.panel.kind, "none");
  assert.equal(h.state.selecting, false);
  assert.equal(h.said.at(-1).content.title, "Deleted 2 logins");
  assert.equal(h.said.at(-1).action.label, "Undo");
  h.said.at(-1).action.run();
  await settle();
  assert.equal(h.state.entries.length, 3);
});

test("a leaked password stops being one when it is changed", async () => {
  const h = harness(() => ({}));
  let since = 10;
  h.api.list = async () => [login("a", { passwordSince: since }), login("b", { strength: "weak", urls: ["http://shop.example/login"] })];
  h.api.onLeaksProgress = async () => () => {};
  h.api.checkLeaks = async () => ({ checkedAt: 1000, found: { a: { count: 4, since } } });
  await h.state.refresh();
  assert.equal(h.state.findings.leaked.length, 0, "not asked, not said");
  await h.state.checkLeaks();
  assert.equal(h.state.leakOf(h.state.entry("a")), 4);
  assert.equal(h.state.findings.urgent, 2);
  assert.deepEqual([...h.state.findings.insecure].map((e) => e.id), ["b"]);
  since = 20;
  await h.state.refresh();
  assert.equal(h.state.findings.leaked.length, 0);
  await h.state.lock();
  assert.equal(h.state.leaksCheckedAt, null, "forgotten with the vault");
});

test("only the user's own hand keeps the vault open, and not on every move", async () => {
  const h = harness(() => ({}));
  let touched = 0;
  h.api.touch = async () => { touched++; };
  h.state.lockingAt = 5;
  h.state.used({ isTrusted: false });
  assert.equal(touched, 0);
  h.state.used({ isTrusted: true });
  h.state.used({ isTrusted: true });
  assert.equal(touched, 1);
  assert.equal(h.state.lockingAt, null);
  await h.advance(6000);
  h.state.used({ isTrusted: true });
  assert.equal(touched, 2);
});

const card = (id, more = {}) => login(id, {
  kind: "card", hasPassword: false, strength: "none", card: { brand: "visa", last4: "1111" },
  fields: [{ id: "card.holder", name: "", value: "Ana", hidden: false }, { id: "card.number", name: "", value: null, hidden: true }], ...more,
});

test("the list is narrowed by kind and by tag, and found by what may be seen of a card", async () => {
  const h = harness(() => ({}));
  h.api.list = async () => [login("Mail", { tags: ["Work"] }), card("Bank", { tags: ["work", "Money"] }), card("Gift")];
  await h.state.refresh();
  const titles = () => Array.from(h.state.visible, (entry) => entry.title);
  assert.deepEqual(Array.from(h.state.tags), ["Money", "work"], "one tag, whatever its letters");
  assert.deepEqual([h.state.things, h.state.countOf(h.state.entries), h.state.countOf([card("x"), card("y")])], ["items", "3 items", "2 cards"]);
  h.state.kind = "card";
  assert.deepEqual(titles(), ["Bank", "Gift"]);
  h.state.tag = "Work";
  assert.deepEqual(titles(), ["Bank"]);
  h.state.clearSearch();
  assert.equal(titles().length, 3);
  for (const [words, found] of [["visa 1111", 2], ["ana", 2], ["money", 1], ["card", 2]]) {
    h.state.query = words;
    assert.equal(titles().length, found, words);
  }
  h.state.kind = "card"; h.state.tag = "Work";
  await h.state.lock();
  assert.deepEqual([h.state.kind, h.state.tag], [null, null]);
});

test("a card's number is shown and copied on its own, and hides again", async () => {
  const h = harness(() => ({}));
  const asked = [];
  h.api.list = async () => [card("bank")];
  h.api.reveal = async (id, field) => { asked.push([id, field]); return "4111111111111111"; };
  h.api.copy = async (id, field) => { asked.push([id, field]); };
  await h.state.refresh(); await settle();
  h.timers.clear();
  await h.state.toggleReveal("bank", "card.number");
  assert.deepEqual(Object.keys(h.state.revealed), ["bank:card.number"]);
  await h.advance(30_000);
  assert.equal(Object.keys(h.state.revealed).length, 0, "after half a minute");
  await h.state.copy("bank", "card.number");
  assert.deepEqual(asked, [["bank", "card.number"], ["bank", "card.number"]]);
  assert.equal(h.said.at(-1).content, "Card number copied. The clipboard clears in 30 seconds.");
  await h.state.toggleReveal("bank", "card.number");
  h.api.save = async () => "bank";
  await h.state.save({ id: "bank" });
  assert.equal(Object.keys(h.state.revealed).length, 0, "nothing old stays on screen once it is saved");
});

test("a login written before there was anything else is still picked up", async () => {
  const h = harness(() => ({}));
  h.state.status = "locked";
  h.api.unlock = async () => {}; h.api.status = async () => ({ status: "unlocked", autoLockMinutes: 5, damaged: 0, websiteIcons: true });
  h.api.draft = async () => JSON.stringify(written(null));
  await h.state.unlock("fictional"); await settle();
  const draft = h.state.draftOf(null);
  assert.equal(draft.password, "just generated");
  assert.deepEqual([draft.kind, draft.fields.length, draft.tags.length], ["login", 0, 0]);
});

test("a guarded entry is asked about once, in a dialog only where Windows Hello cannot ask", async () => {
  const h = harness(() => ({}));
  h.api.list = async () => [card("bank", { guarded: true })];
  await h.state.refresh();
  h.api.confirm = async () => true;
  assert.equal(await h.state.confirmIt("bank"), true);
  assert.equal(h.state.confirming, null, "Windows Hello asked by itself");
  h.api.confirm = async () => false;
  const first = h.state.confirmIt("bank"); await settle();
  assert.equal(h.state.confirming.title, "bank");
  const second = h.state.confirmIt("bank"); await settle();
  assert.equal(await first, false, "a newer question takes the place of an older one");
  h.state.confirming.answer(true);
  assert.equal(await second, true);
  assert.equal(h.state.confirming, null);
  const third = h.state.confirmIt("bank"); await settle();
  await h.state.lock();
  assert.equal(await third, false, "a lock answers for the user");
  assert.equal(h.state.confirming, null);
});

test("what a check for leaks found is there again when the vault opens", async () => {
  const h = harness(() => ({}));
  h.state.status = "locked";
  h.api.unlock = async () => {};
  h.api.list = async () => [login("mail"), login("changed", { passwordSince: 9 })];
  h.api.leaks = async () => ({ checkedAt: 1000, found: { mail: { count: 5, since: 1 }, changed: { count: 7, since: 1 } } });
  await h.state.unlock("fictional"); await settle();
  assert.deepEqual(Array.from(h.state.findings.leaked, (e) => e.id), ["mail"], "one changed since is no leak");
  assert.equal(h.state.leaksCheckedAt, 1000);
  await h.state.lock();
  assert.equal(h.state.leaksCheckedAt, null);
});

test("a device taken off the vault forgets everything and says why", async () => {
  const h = harness(() => ({})); const setup = deferredLoad(h);
  let removed;
  h.api.onRemoved = async (handler) => { removed = handler; return () => {}; };
  const loading = h.state.load(); setup.register(); await loading;
  h.state.status = "unlocked"; h.state.entries = [login("mail")]; h.state.revealed = { mail: "x" };
  removed();
  assert.equal(h.state.status, "new");
  assert.equal(h.state.entries.length, 0);
  assert.equal(Object.keys(h.state.revealed).length, 0);
  assert.deepEqual([h.state.removed, h.state.checkedAccount], [true, true], "the page offers a new start instead of waiting");
});
