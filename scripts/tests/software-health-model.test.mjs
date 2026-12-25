// How Software Health sorts what it found: `node --test scripts/tests/`.
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { registerHooks } from "node:module";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { ModuleKind, ScriptTarget, transpileModule } from "typescript";

const hooks = registerHooks({
  resolve(specifier, context, next) {
    const base = specifier.startsWith(".") && context.parentURL ? new URL(`${specifier}.ts`, context.parentURL) : null;
    return base && existsSync(fileURLToPath(base)) ? next(base.href, context) : next(specifier, context);
  },
  load(url, context, next) {
    if (!url.endsWith(".ts")) return next(url, context);
    return { format: "module", shortCircuit: true, source: transpileModule(readFileSync(fileURLToPath(url), "utf8"), { compilerOptions: { target: ScriptTarget.ESNext, module: ModuleKind.ESNext } }).outputText };
  },
});
const model = await import("../../frontend/app/pages/system-cleaner/health-model.ts");
const { ICON_FILES, programIcon } = await import("../../frontend/app/pages/system-cleaner/program-icon.ts");
hooks.deregister();
const { areOpen, cleanupGroups, cleanupPlan, controlGroups, inOrder, items, MODULES, modulesOf, named, needsNoQuestion, programsOf, search } = model;

const finding = (id, module, actions, extra = {}) => ({ id, module, title: id, app: null, evidence: [], detail: "", path: null, size: null, enabled: null, confidence: null, flags: [], actions, cleanupAction: null, recommended: false, reviewReason: null, blocked: null, ...extra });
const cache = (id, extra) => finding(id, "redundant", ["recycle"], { cleanupAction: "recycle", recommended: true, size: 200, ...extra });
const discord = { kind: "program", name: "Discord" };
const rows = [
  cache("cache"),
  cache("logs", { blocked: discord, size: 30 }),
  cache("songs", { recommended: false, blocked: { kind: "program", name: "Spotify" }, size: 900 }),
  finding("registry", "broken", ["deleteKey", "forceClean"], { cleanupAction: "deleteKey", path: "HKCU\\Example" }),
  finding("folder", "leftovers", ["recycle"], { cleanupAction: "recycle", size: 100 }),
  finding("machine", "leftovers", ["recycle"], { cleanupAction: "recycle", recommended: true, blocked: { kind: "admin" } }),
  finding("key", "leftovers", [], { path: "HKCU\\Software\\Brave" }),
];
const ids = (groups) => Object.fromEntries(groups.map((group) => [group.id, group.rows.map((f) => f.id)]));

test("everything found stands in one place, by what it asks of the user", () => {
  assert.deepEqual(ids(cleanupGroups(rows, {})), { safe: ["cache"], open: ["logs"], look: ["songs", "folder", "registry"], admin: ["machine"], info: ["key"] });
  // One that stayed says why, over everything else; without the rights nothing else matters.
  const groups = cleanupGroups(rows, { folder: "Notepad has it open.", logs: "Discord did not close.", machine: "no" });
  assert.deepEqual(ids(groups), { failed: ["folder", "logs"], safe: ["cache"], look: ["songs", "registry"], admin: ["machine"], info: ["key"] });
  assert.equal(groups.find((group) => group.id === "info").folded, true);
  assert.deepEqual(cleanupGroups([], {}), []);
});
test("what is cleaned keeps its own action, and nothing goes that this account may not touch", () => {
  const all = new Set(rows.map((f) => f.id));
  assert.deepEqual(cleanupPlan(rows, all, {}).map((item) => [item.id, item.action]), [["cache", "recycle"], ["logs", "recycle"], ["songs", "recycle"], ["registry", "deleteKey"], ["folder", "recycle"]]);
  assert.equal(cleanupPlan(rows, new Set(["registry"]), { registry: "forceClean" })[0].action, "forceClean");
  assert.equal(cleanupPlan(rows, new Set(["registry"]), { registry: "disable" })[0].action, "deleteKey");
  assert.deepEqual(cleanupPlan([finding("startup", "hibernation", ["disable"])], new Set(["startup"]), {}), [], "a switch is not cleaned");
});
test("only files that are surely left over go without a question", () => {
  const ask = (...chosen) => !needsNoQuestion(rows, cleanupPlan(rows, new Set(chosen), {}));
  assert.equal(ask("cache"), false);
  for (const id of ["logs", "songs", "registry", "folder"]) assert.equal(ask("cache", id), true, id);
});
test("the programs in the way are named once, in a sentence", () => {
  const steam = cache("web", { blocked: { kind: "program", name: "Steam" } });
  assert.deepEqual(programsOf([steam, rows[1], rows[1], rows[5]]), ["Discord", "Steam"]);
  assert.equal(areOpen(["Discord"]), "Discord is open");
  assert.equal(areOpen(["Discord", "Steam"]), "Discord and Steam are open");
  assert.equal(named(["Discord", "Slack", "Steam"]), "Discord, Slack and Steam");
  assert.deepEqual([items(1), items(2)], ["1 item", "2 items"]);
});
test("the search looks at names, programs and paths, and leaves everything without words", () => {
  assert.deepEqual(search(rows, " hkcu ").map((f) => f.id), ["registry", "key"]);
  assert.deepEqual(search([cache("a", { app: "Steam" })], "steam").length, 1);
  assert.equal(search(rows, "  "), rows);
});
test("what is on comes first, then the largest, then by name", () => {
  const on = finding("on", "permissions", ["revoke"], { enabled: true }), off = finding("off", "permissions", ["allow"], { enabled: false });
  assert.deepEqual(inOrder([off, on]).map((f) => f.id), ["on", "off"]);
  assert.deepEqual(inOrder([cache("b"), cache("a"), cache("c", { size: 300 })]).map((f) => f.id), ["c", "a", "b"]);
});
test("app controls stand by kind, with a button for all only where there is more than one", () => {
  const site = (id, blocked = null) => finding(id, "notifications", ["block"], { flags: ["Website"], blocked });
  const chrome = { kind: "program", name: "Google Chrome" };
  const camera = finding("zoom", "permissions", ["revoke"], { flags: ["Camera"], enabled: true });
  const groups = controlGroups([site("a", chrome), site("b", chrome), camera, finding("odd", "suspicious", [], { flags: ["Something new"] })]);
  assert.deepEqual(ids(groups), { camera: ["zoom"], websites: ["a", "b"], other: ["odd"] });
  assert.equal(groups[0].all, undefined);
  assert.deepEqual(groups[1].all, { action: "block", label: "Block all" });
  assert.match(groups[1].note, /^Google Chrome has to close/);
  // Without the rights for one of the two, one is left.
  assert.equal(controlGroups([camera, { ...camera, id: "other", blocked: { kind: "admin" } }])[0].all, undefined);
});
test("every scan of the backend has its place, and every kind it gives has a group", () => {
  const scans = readFileSync(new URL("../../backend/src/cleaner/health/mod.rs", import.meta.url), "utf8").match(/pub const MODULES: \[&str; 8\] = \[([\s\S]*?)\]/)[1].match(/"\w+"/g).map((name) => name.slice(1, -1));
  assert.deepEqual(MODULES.map((m) => m.id).sort(), scans.sort());
  assert.deepEqual([...modulesOf("cleanup"), ...modulesOf("controls")], MODULES.map((m) => m.id));
  assert.deepEqual([modulesOf("permissions"), modulesOf("history")], [["permissions"], []]);
  // The first flag of a finding is its kind (scans.rs).
  const text = readFileSync(new URL("../../backend/src/cleaner/health/scans.rs", import.meta.url), "utf8").split("#[cfg(test)]")[0];
  let found = 0;
  for (const [, module, rest] of text.matchAll(/finding\("(hibernation|notifications|suspicious)"([\s\S]*?)out\.push/g)) {
    const flag = rest.match(/f\.flags = vec!\["([^"]+)"/)?.[1];
    assert.ok(flag, `a finding of ${module} without a kind`);
    assert.notEqual(controlGroups([finding("x", module, [], { flags: [flag] })])[0].id, "other", `${module}: ${flag}`);
    found++;
  }
  assert.ok(found >= 9, `${found} kinds`);
  for (const label of ["Camera", "Microphone", "Location", "Background"]) {
    assert.ok(text.includes(`"${label}"`));
    assert.notEqual(controlGroups([finding("x", "permissions", [], { flags: [label] })])[0].id, "other", label);
  }
});
test("programs are known by the names others give them, and every icon is there", () => {
  for (const file of ICON_FILES) assert.ok(existsSync(new URL(`../../frontend/public/icons/installapps/${file}.svg`, import.meta.url)), file);
  const file = (...names) => programIcon(...names)?.match(/installapps\/(.+)\.svg/)?.[1] ?? null;
  assert.equal(file("Discord logs"), "Discord");
  assert.equal(file("Discord PTB"), "Discord-PTB");
  assert.equal(file("GoogleChromeAutoLaunch_1A2B"), "Google-Chrome");
  assert.equal(file("EpicGamesLauncher"), "Epic-Games-Launcher");
  assert.equal(file("npm download cache"), "Node-js-LTS");
  assert.equal(file("Old folder", "Steam"), "Steam", "the program it belongs to");
  for (const other of ["Discordia", "Gitter", "iTop", "", null]) assert.equal(file(other), null, String(other));
  // Every program the backend has a cache rule for shows its own face, where MYLE has it.
  const rules = readFileSync(new URL("../../backend/src/cleaner/health/scans.rs", import.meta.url), "utf8").matchAll(/Rule \{\s+app: "([^"]+)"/g);
  assert.deepEqual([...new Set([...rules].map(([, app]) => app))].filter((app) => !file(app)), ["Adobe", "Unity"]);
});
test("the button that cleans stands over the results, which scroll by themselves", () => {
  const page = readFileSync(new URL("../../frontend/app/pages/system-cleaner/SoftwareHealth.svelte", import.meta.url), "utf8");
  assert.ok(page.indexOf("health.clean()") > 0 && page.indexOf("health.clean()") < page.indexOf('class="results"'));
  // A height of its own, whatever is in it: with "auto" the page grew with the list, and the button went out of sight.
  assert.match(page, /\.workspace \{[^}]*flex: 1 1 0px;/);
  assert.match(page, /\.results \{[^}]*overflow-y: auto;/);
});
