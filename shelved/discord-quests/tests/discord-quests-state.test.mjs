import assert from "node:assert/strict";
import test from "node:test";
import { registerHooks } from "node:module";
import { existsSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { transpileModule, ScriptTarget, ModuleKind } from "typescript";
import { compileModule } from "svelte/compiler";

// The real page state; only the native calls are replaced.
Object.defineProperty(globalThis, "localStorage", { configurable: true, value: { getItem: () => null, setItem() {} } });
Object.defineProperty(globalThis, "isTauri", { configurable: true, value: true });
const hooks = registerHooks({
  resolve(specifier, context, next) {
    if (specifier === "svelte/reactivity") {
      return next(new URL("../../node_modules/svelte/src/reactivity/index-client.js", import.meta.url).href, context);
    }
    if (specifier.startsWith(".") && context.parentURL) {
      const base = new URL(specifier, context.parentURL);
      for (const suffix of [".ts", ".svelte.ts"]) {
        if (existsSync(fileURLToPath(base) + suffix)) return next(base.href + suffix, context);
      }
    }
    return next(specifier, context);
  },
  load(url, context, next) {
    if (!url.endsWith(".svelte.ts")) return next(url, context);
    const source = transpileModule(readFileSync(fileURLToPath(url), "utf8"), {
      compilerOptions: { target: ScriptTarget.ESNext, module: ModuleKind.ESNext },
    }).outputText;
    return { format: "module", source: compileModule(source, { filename: fileURLToPath(url), generate: "client" }).js.code, shortCircuit: true };
  },
});
const { discordQuests: page } = await import("../../frontend/app/pages/discord-quests/state.svelte.ts");
const { discordQuestsApi: api } = await import("../../frontend/app/pages/discord-quests/api.ts");
const { toast } = await import("../../frontend/lib/toast.svelte.ts");
hooks.deregister();

const session = (autoPilot) => ({ state: null, autoPilot, quest: null, method: null, startedAt: null, progressSeconds: 0, targetSeconds: 0, fraction: 0, etaSeconds: null, queue: [], completed: 0, stoppedReason: null, lastError: null });
const account = { id: "1", username: "n", displayName: "N", avatarUrl: null };
const status = (changes = {}) => ({
  hasToken: true, tokenRefused: false, tokenBackup: "saved", account: null, presence: { running: true, ipc: true, pid: 1, note: null },
  settings: { autoPilot: true }, session: session(true), unsupportedTasks: [], ...changes,
});
const messages = () => toast.visible.map((item) => item.title ?? item.message ?? "");

test.beforeEach(() => {
  page.status = null;
  page.session = null;
  page.quests = [];
  page.error = null;
  while (toast.visible.length) toast.dismiss(toast.visible[0].id);
  api.logs = async () => [];
});

test("a sign-in Discord ended is told once on the page, and a new one brings the quests back", async () => {
  let refused = false;
  const dead = async () => { refused = true; throw new Error("Discord ended this sign-in."); };
  api.status = async () => status({ tokenRefused: refused });
  api.quests = dead;
  api.account = dead;
  await page.load(true);
  await new Promise((resolve) => setTimeout(resolve));
  assert.equal(page.tokenRefused, true);
  assert.equal(page.autoPilot, true, "the switch stays as the user left it");
  assert.deepEqual(messages(), [], "the card says it; no message on top");

  refused = false;
  api.setToken = async () => account;
  api.quests = async () => ({ quests: [], access: { suspendedUntil: null, enrolmentBlockedUntil: null, excluded: 0 } });
  assert.equal(await page.saveToken("x"), true);
  assert.equal(page.tokenRefused, false);
  assert.equal(page.error, null);
  assert.equal(page.account.displayName, "N");
});

test("a call that fails for another reason does not ask for a new sign-in", async () => {
  api.status = async () => status({ account });
  api.quests = async () => { throw new Error("Discord took too long to answer."); };
  await page.load(true);
  assert.equal(page.tokenRefused, false);
  assert.match(page.error, /too long/);
});
