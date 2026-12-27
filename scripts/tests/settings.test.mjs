// The Settings page: what it asks Windows about, its search, and the two themes side by side. `node --test scripts/tests/`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { registerHooks } from "node:module";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { compileModule } from "svelte/compiler";
import { ModuleKind, ScriptTarget, transpileModule } from "typescript";

const read = (path) => readFileSync(new URL("../../" + path, import.meta.url), "utf8").replace(/\r\n/g, "\n");
const page = new URL("../../frontend/app/pages/settings/", import.meta.url);
const stubs = {
  "@tauri-apps/api/core": "export const isTauri=()=>true; export const invoke=(c,a)=>globalThis.__native.invoke(c,a);",
  "../../../lib/errors": "export const errorMessage=(e)=>String(e);",
  "../../../lib/toast.svelte": "export const toast=globalThis.__native.toast;",
  "../password-manager/api": "export const passwordsApi={browserGet:()=>globalThis.__native.browsers()};",
  "../install-apps/icons": "export const bundledIconUrl=(url)=>url;",
};
const said = [];
globalThis.__native = { toast: Object.fromEntries(["error", "info", "success"].map((kind) => [kind, (text) => said.push([kind, text])])) };
registerHooks({
  resolve(specifier, context, next) {
    if (context.parentURL?.startsWith(new URL("../", page).href) && stubs[specifier]) return { url: "data:text/javascript," + encodeURIComponent(stubs[specifier]), shortCircuit: true };
    return next(specifier, context);
  },
  load(url, context, next) {
    if (!url.startsWith(page.href)) return next(url, context);
    const path = fileURLToPath(url);
    const plain = transpileModule(readFileSync(path, "utf8"), { compilerOptions: { target: ScriptTarget.ESNext, module: ModuleKind.ESNext } }).outputText;
    return { format: "module", source: compileModule(plain, { filename: path, generate: "client" }).js.code, shortCircuit: true };
  },
});
const { settingsState: s } = await import(new URL("state.svelte.ts", page));
const { CARDS, search, WORDS } = await import(new URL("search.svelte.ts", page));
const { browserIcon, browserProblem, browserState } = await import(new URL("../password-manager/browsers.ts", page));

test("what Windows cannot say about one setting does not hold up the others", async () => {
  const answers = { tray_get: true, publisher_get: { name: "ThomasT", machine: false }, cleanup_service_installed: false };
  globalThis.__native.invoke = async (command) => { if (command in answers) return answers[command]; throw "Access is denied."; };
  globalThis.__native.browsers = async () => { throw "The vault's folder cannot be read."; };
  await s.load();
  assert.deepEqual([s.keepInTray, s.publisher.name, s.startup.canChange], [true, "ThomasT", false]);
  assert.equal(s.browsers, null);
  assert.equal(s.browsersError, "The vault's folder cannot be read.");
});

test("a switch moves at once, and goes back with the reason when Windows refuses", async () => {
  const asked = [];
  globalThis.__native.invoke = async (command, args) => { asked.push([command, args]); if (command === "startup_set_enabled") throw "Access is denied."; };
  s.startup = { enabled: false, minimized: false, canChange: true };
  const saving = s.setStartup("enabled", true);
  assert.deepEqual([s.startup.enabled, s.busy], [true, "startup"]);
  await saving;
  assert.deepEqual([s.startup.enabled, s.busy], [false, null]);
  assert.deepEqual(said.splice(0), [["error", "Could not save this: Access is denied."]]);
  await s.setStartup("minimized", true);
  await s.setKeepInTray(false);
  assert.deepEqual([s.startup.minimized, s.keepInTray], [true, false]);
  assert.deepEqual(asked.slice(1), [["startup_set_minimized", { minimized: true }], ["tray_set", { enabled: false }]]);
});

test("the approval for the publisher is asked one at a time, and a no is no error", async () => {
  let answer = false, asked = 0;
  globalThis.__native.invoke = async () => { asked++; return answer; };
  s.publisher = { name: "ThomasT", machine: false };
  await Promise.all([s.trustPublisher(), s.trustPublisher(), s.removeOldService()]);
  assert.deepEqual([asked, s.publisher.machine, s.busy], [1, false, null]);
  assert.equal(said.splice(0)[0][0], "info");
  answer = true;
  await s.trustPublisher();
  assert.equal(s.publisher.machine, true);
  assert.equal(said.splice(0)[0][0], "success");
});

test("the page uses the very commands Rust has", () => {
  const table = read("backend/src/lib.rs"), state = read("frontend/app/pages/settings/state.svelte.ts");
  const commands = [...state.matchAll(/(?:invoke|ask)<?[^(]*\("(\w+)"/g)].map(([, name]) => name);
  assert.equal(new Set(commands).size, 9);
  for (const name of commands) assert.match(table, new RegExp("\\b" + name + "\\b"), name);
});

test("a search leaves the light on what was meant, and every setting has a card", () => {
  assert.ok(Object.values(CARDS).every((words) => !search.away(words)), "nothing typed: nothing steps back");
  const lit = (query) => { search.query = query; return Object.keys(WORDS).filter((name) => !search.away(WORDS[name])); };
  assert.deepEqual(lit("  Start WINDOWS "), ["startup"]);
  assert.deepEqual(lit("navy"), ["theme"]);
  assert.deepEqual(lit("2fa"), ["browser"]);
  assert.deepEqual(lit("nothing like it"), []);
  for (const words of Object.values(WORDS)) assert.ok(Object.values(CARDS).some((card) => card.includes(words)));
  search.query = "";
});

test("a browser is told to reload only the copy that cannot bring the newer one by itself", () => {
  const state = (copy, version, extensionInstalled = true) => browserState({ name: "Chrome", family: "chromium", extensionInstalled, contact: copy === null ? null : { browser: "Chrome", at: 1, copy, version } }, "12.0.0").label;
  assert.deepEqual([state("folder", "11.9.9"), state("", "9.0.0")], ["Reload it", "Reload it"]);
  assert.deepEqual([state("store", "11.0.0"), state("firefox", "11.0.0"), state("folder", "12.0.0"), state("folder", undefined)], Array(4).fill("Connected"));
  assert.deepEqual([state(null), state(null, undefined, false)], ["Waiting", "Not added"]);
  assert.equal(browserIcon("Edge"), "/icons/installapps/Microsoft-Edge.svg");
  assert.equal(browserIcon("Thorium"), null);
});

test("what stands between MYLE and the browsers is said only while filling in is on", () => {
  const setup = { enabled: true, registrationError: null, serverListening: true };
  assert.equal(browserProblem(null) ?? browserProblem(setup), null);
  assert.equal(browserProblem({ ...setup, enabled: false, registrationError: "Access is denied." }), null);
  assert.match(browserProblem({ ...setup, elevated: true, registrationError: "Access is denied." }).title, /administrator/);
  assert.deepEqual(browserProblem({ ...setup, registrationError: "Access is denied." }), { title: "The browsers cannot find MYLE", text: "Access is denied.", repair: true });
  assert.equal(browserProblem({ ...setup, serverListening: false }).repair, true);
});

test("a part of a page can wear either theme: each names all the colours of the other", () => {
  const css = read("frontend/styles/tokens.css").replace(/\/\*[\s\S]*?\*\//g, "");
  const names = (selector) => { const at = css.indexOf(selector + " {"); assert.notEqual(at, -1, selector); return [...css.slice(at, css.indexOf("\n}", at)).matchAll(/(--[\w-]+)\s*:/g)].map(([, name]) => name).sort(); };
  const dark = names(":root:where(:not(.dark)),\n.in-dark"), navy = names(":root.dark,\n.in-navy");
  assert.deepEqual(dark, navy);
  assert.ok(names(":root,\n.in-dark,\n.in-navy").every((name) => !dark.includes(name)), "the style is theirs both");
});

test("with Windows' animations off, only what has a transition of its own gets one", () => {
  // Without this every element glides, sizes included, and the picture of the themes hung the page as the window was resized.
  const calm = read("frontend/styles/base.css").split("@media (prefers-reduced-motion: reduce)")[1] ?? "";
  const none = calm.search(/\*,\s*\*::before,\s*\*::after \{ transition-property: none; \}/);
  assert.ok(none >= 0, "the starting value `all` is taken back");
  assert.ok(none < calm.indexOf("transition-duration: 1ms !important"));
});

test("the picture of the themes is never drawn at scale 0", () => {
  const card = read("frontend/app/pages/settings/ThemeCard.svelte");
  const [, formula] = card.match(/const scale = \$derived\((.+)\);/) ?? [];
  const scaleAt = new Function("width", "WIDTH", `return ${formula}`);
  assert.deepEqual([0, 520, 1040, 2000].map((width) => scaleAt(width, 1040)), [1, 0.5, 1, 1]);
  assert.match(card, /style:--scale=\{scale\}/);
});
