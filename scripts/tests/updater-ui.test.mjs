// MYLE's own updates as the windows show them, and what the release workflow reads out of the updater's code. `node --test scripts/tests/`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { registerHooks } from "node:module";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { compileModule } from "svelte/compiler";
import { ModuleKind, ScriptTarget, transpileModule } from "typescript";

const read = (path) => readFileSync(new URL("../../" + path, import.meta.url), "utf8").replace(/\r\n/g, "\n");
const lib = new URL("../../frontend/lib/", import.meta.url);
registerHooks({
  resolve(specifier, context, next) {
    if (context.parentURL?.startsWith(lib.href) && specifier === "@tauri-apps/api/core") return { url: "data:text/javascript,export const isTauri=()=>true; export const invoke=(c,a)=>globalThis.__native.invoke(c,a);", shortCircuit: true };
    if (context.parentURL?.startsWith(lib.href) && specifier === "@tauri-apps/api/event") return { url: "data:text/javascript,export const listen=(e,f)=>globalThis.__native.listen(e,f);", shortCircuit: true };
    if (context.parentURL?.startsWith(lib.href) && specifier.startsWith("./") && !specifier.endsWith(".ts")) return { url: new URL(specifier + ".ts", context.parentURL).href, shortCircuit: true };
    return next(specifier, context);
  },
  load(url, context, next) {
    if (!url.startsWith(lib.href) || !new URL(url).pathname.endsWith(".svelte.ts")) return next(url, context);
    const path = fileURLToPath(url);
    const plain = transpileModule(readFileSync(path, "utf8"), { compilerOptions: { target: ScriptTarget.ESNext, module: ModuleKind.ESNext } }).outputText;
    return { format: "module", source: compileModule(plain, { filename: path, generate: "client" }).js.code, shortCircuit: true };
  },
});
const { detail, fraction, headline, isWorking } = await import(new URL("update-text.ts", lib));

const nothing = { current: "13.2.4", step: "none", checking: false, release: null, checkedAt: null, problem: null, automatic: true, later: false, waitingFor: [], justUpdated: false };
const release = { version: "13.3.0", size: 13_606_875 };

test("each step of an update says which version it is about and what comes next", () => {
  const steps = ["available", "downloading", "verifying", "ready", "installing", "restarting", "installed"];
  for (const step of steps) assert.match(headline({ ...nothing, step, release }), /13\.3\.0/, step);
  assert.deepEqual(steps.filter(isWorking), ["verifying", "installing", "restarting"], "nothing to press meanwhile");
  assert.equal(headline({ ...nothing, checking: true }), "Looking for updates…");
  const asked = { ...nothing, checkedAt: Date.now() / 1000 };
  assert.equal(headline(asked), "Up to date");
  assert.equal(detail(asked), "Last checked just now");
  assert.equal(headline({ ...asked, problem: { during: "check", text: "No internet." } }), "Could not check for updates", "an old answer is no answer");
  assert.equal(headline(nothing) + detail(nothing), "Not checked yet", "not asked yet: nothing is claimed");
  assert.equal(detail({ ...nothing, step: "ready", release, later: true }), "It goes in the next time MYLE starts.");
  assert.match(detail({ ...nothing, step: "ready", release, waitingFor: ["Photoshop 2027", "A project backup"] }), /when this is done: Photoshop 2027, A project backup$/);
});

test("a download says how much, how fast and how long, and only what it knows", () => {
  const downloading = (progress) => detail({ ...nothing, step: "downloading", release }, progress);
  assert.equal(downloading(null), "Starting…");
  assert.equal(downloading({ downloaded: 512 * 1024, total: 1024 * 1024, perSecond: 128 * 1024 }), "512 KB of 1.0 MB · 128 KB/s · 4 s left");
  // The server's own size turned out wrong: no bar past its end, and none without a size.
  assert.equal(fraction({ downloaded: 150, total: 100, perSecond: null }), 1);
  assert.equal(fraction({ downloaded: 150, total: null, perSecond: null }), null);
  assert.equal(fraction(null), null);
});

test("every window hears the same state, from the moment it asks", async () => {
  const heard = new Map(), asked = [];
  globalThis.__native = {
    listen: async (event, run) => { heard.set(event, run); return () => {}; },
    invoke: async (command, args) => {
      asked.push([command, args]);
      if (command === "update_get") return { ...nothing, step: "ready", release };
      if (command === "update_install") throw "The updater is busy.";
    },
  };
  const { updater } = await import(new URL("updater.svelte.ts", lib));
  await Promise.all([updater.start(), updater.start()]);
  assert.deepEqual(asked, [["update_get", undefined]], "asked once, after it listens");
  assert.deepEqual([...heard.keys()].sort(), ["update-progress", "update-state"]);
  assert.equal(updater.state.step, "ready");
  heard.get("update-state")({ payload: { ...nothing, step: "downloading", release } });
  heard.get("update-progress")({ payload: { downloaded: 1, total: 2, perSecond: null } });
  assert.equal(updater.state.step, "downloading");
  assert.equal(updater.progress.downloaded, 1);
  // What goes wrong is in the state, so nothing is thrown at the button.
  await updater.install();
  await updater.setAutomatic(false);
  assert.deepEqual(asked.slice(1), [["update_install", undefined], ["update_set_automatic", { enabled: false }]]);
});

test("the pages use the very commands Rust has", () => {
  const rust = read("backend/src/updater/state.rs"), table = read("backend/src/lib.rs");
  const commands = [...rust.matchAll(/#\[tauri::command\]\npub (?:async )?fn (\w+)/g)].map(([, name]) => name);
  assert.equal(commands.length, 8);
  const pages = read("frontend/lib/updater.svelte.ts") + read("frontend/splash/Splash.svelte");
  for (const command of commands) {
    assert.ok(table.includes("updater::state::" + command + ","), command + " is registered");
    assert.ok(pages.includes('"' + command + '"'), command + " is used");
  }
  // The names of the steps and of the state's parts, on both sides.
  const steps = rust.match(/pub enum Step \{([\s\S]*?)\n\}/)[1].match(/^ {4}([A-Z]\w+),/gm).map((line) => line.trim().slice(0, -1).toLowerCase());
  const known = read("frontend/lib/update-text.ts").match(/export type UpdateStep =([\s\S]*?);/)[1].match(/"\w+"/g).map((name) => name.slice(1, -1));
  assert.deepEqual(known.sort(), steps.sort());
});

test("the release workflow still finds the feed and the signers in the updater's code", () => {
  const workflow = read(".github/workflows/release.yml");
  const feed = [...workflow.matchAll(/Select-String -Path (\S+) -Pattern 'UPDATE_FEED/g)].map(([, path]) => path);
  assert.deepEqual(feed, ["backend/src/updater/feed.rs", "backend/src/updater/feed.rs"]);
  assert.match(read(feed[0]), /UPDATE_FEED: &str = "https:\/\/downloads\.thomast\.uk\/latest\.json"/);
  const signers = workflow.match(/Get-Content (\S+) -Raw\), 'RELEASE_SIGNERS/)[1];
  assert.equal(read(signers).match(/RELEASE_SIGNERS: &\[&str\] = &\[([^\]]*)\]/)[1].match(/"[0-9A-F]{40}"/g).length, 2);
});

test("the splash's first frame has the theme's own colours and the icon, without any script of ours", () => {
  const html = read("frontend/splash.html"), tokens = read("frontend/styles/tokens.css"), opening = read("backend/src/opening.rs");
  const colour = (theme) => tokens.slice(tokens.search(theme)).match(/--bg-0: (#\w{6})/)[1];
  const dark = colour(/--bg-0/), navy = colour(/:root\.dark,/);
  assert.ok(html.includes("html { background: " + dark + ";") && html.includes("html.dark { background: " + navy + ";"));
  const rgb = (hex) => [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16)).join(", ");
  assert.ok(opening.includes("Color(" + rgb(dark) + ", 255)") && opening.includes("Color(" + rgb(navy) + ", 255)"), "the window's own colour");
  assert.match(html, /<img id="startup-icon" src="\/lib\/assets\/logo\.png"/);
  // The buttons of a start that gets nowhere: their names in Rust, which shows them.
  for (const name of ["restart", "close"]) assert.ok(html.includes('id="startup-' + name + '"') && opening.includes("pub fn startup_" + name + "("));
});
