import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { registerHooks } from "node:module";
import vm from "node:vm";
import { ScriptTarget, transpileModule } from "typescript";
// The page's modules name each other without ".ts", as Vite takes them.
registerHooks({ resolve: (name, context, next) => next(/^\.\/[\w-]+$/.test(name) && context.parentURL?.endsWith(".ts") ? `${name}.ts` : name, context) });
// How safe the vault is, what a line of its activity says, and that every way to a guarded secret asks first.
const page = "../../frontend/app/pages/password-manager/";
const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8");
const { offerOf, scoreOf, verdictOf } = await import(new URL(`${page}safety.ts`, import.meta.url));
const { dayOf, sayEvent } = await import(new URL(`${page}activity.ts`, import.meta.url));
const logins = (count) => Array.from({ length: count }, (_, i) => ({ id: String(i), kind: "login", hasPassword: true }));
const score = (count, causes = {}) => scoreOf([...logins(count), { id: "card", kind: "card", hasPassword: false }], (entry) => causes[entry.id] ?? []);

test("the score falls with what is wrong, by the worst of it, and names the cause", () => {
  assert.equal(score(0).points, null, "no password, nothing to say");
  assert.deepEqual(score(4), { points: 100, lost: [] });
  const mixed = score(10, { 0: ["old", "leaked", "weak"], 1: ["reused"], 2: ["reused"], 3: ["old"] });
  assert.deepEqual(mixed.lost, [{ cause: "leaked", logins: 1, points: 10 }, { cause: "reused", logins: 2, points: 12 }, { cause: "old", logins: 1, points: 1 }]);
  assert.equal(mixed.points, 69, "a leaked password keeps it down however good the rest are");
  assert.equal(score(500, { 7: ["leaked"] }).points, 69);
  assert.equal(score(500, { 7: ["weak"] }).points, 89);
  assert.equal(score(500, { 7: ["old"] }).points, 99, "never a hundred with anything left to do");
  assert.equal(score(3, { 0: ["leaked"], 1: ["leaked"], 2: ["leaked"] }).points, 0);
  assert.deepEqual([100, 89, 60, 20].map(verdictOf), ["Excellent", "Good", "Needs work", "At risk"]);
});

test("a website is found by its own name or by the domain above it, never by a look-alike", () => {
  const sites = { "github.com": "https://docs.github.com/2fa", "drive.google.com": "", "example.co.uk": "x" };
  assert.deepEqual(offerOf("github.com", sites), { domain: "github.com", help: "https://docs.github.com/2fa" });
  assert.equal(offerOf("gist.github.com", sites).domain, "github.com");
  assert.equal(offerOf("login.example.co.uk", sites).domain, "example.co.uk");
  for (const other of ["google.com", "notgithub.com", "github.com.evil.io", "co.uk", "com", "constructor", "", null]) assert.equal(offerOf(other, sites), null, String(other));
});

test("the list of websites that goes out with MYLE is whole, and says where it is from", () => {
  const data = JSON.parse(read(`${page}two-factor.json`));
  assert.match(data.about, /2FA Directory.*MIT.*Passkeys Directory.*CC BY 4\.0.*2factorauth/s);
  assert.ok(Object.keys(data.totp).length > 1000 && Object.keys(data.passkey).length > 100);
  for (const host of ["accounts.google.com", "login.live.com", "github.com", "discord.com"]) {
    assert.ok(offerOf(host, data.totp), `${host}: codes`);
    assert.ok(offerOf(host, data.passkey), `${host}: passkeys`);
  }
  assert.ok(!offerOf("netflix.com", data.totp));
  for (const sites of [data.totp, data.passkey]) for (const [domain, help] of Object.entries(sites)) {
    assert.match(domain, /^[a-z0-9.-]+\.[a-z0-9-]+$/);
    assert.ok(help === "" || help.startsWith("https://"), help);
  }
});

test("a line of the activity reads as a sentence", () => {
  const line = (what, field = "", place = "") => sayEvent({ at: 0, id: "", title: "", what, field, place });
  assert.equal(line("copied", "password"), "Copied the password");
  assert.equal(line("filled", "totp", "github.com"), "Filled in the 2FA code on github.com");
  assert.equal(line("filled", "password", "RiotClientUx"), "Filled in the password in RiotClientUx");
  assert.equal(line("shown", "card.number"), "Showed the card number");
  assert.equal(line("shown", "PIN"), "Showed “PIN”");
  assert.equal(line("changed", "totp"), "Changed the 2FA key");
  assert.equal(line("changed"), "Changed");
  assert.equal(line("other"), "Used");
  const now = new Date(2026, 11, 28, 0, 5);
  const at = (...when) => new Date(...when).getTime() / 1000;
  assert.equal(dayOf(at(2026, 11, 28, 0, 1), now), "Today");
  assert.equal(dayOf(at(2026, 11, 27, 23, 59), now), "Yesterday");
  assert.match(dayOf(at(2026, 11, 20, 12, 0), now), /20/);
});

/** `asking` from api.ts, over a made-up native side. */
function asked(native, confirm) {
  const source = read(`${page}api.ts`);
  const block = source.slice(source.indexOf("/** What a guarded entry's secret answers with"), source.indexOf("/* A plain browser (`npx vite`)")).replace(/^export /gm, "");
  const context = vm.createContext({ errorMessage: (error) => (error instanceof Error ? error.message : String(error)) });
  vm.runInContext(transpileModule(`${block}\nglobalThis.made = { asking, onConfirmFirst };`, { compilerOptions: { target: ScriptTarget.ESNext } }).outputText, context);
  context.made.onConfirmFirst(confirm);
  return context.made.asking(native);
}

test("every call that gives out a secret asks when the entry says so, and goes on by itself", async () => {
  const calls = { reveal: ["bank", "card.number"], history: ["bank"], copy: ["bank", "password"], wifiQr: ["bank"], windowsFill: ["bank", "both"], save: [{ id: "bank" }] };
  for (const [name, given] of Object.entries(calls)) {
    let open = false; const seen = [];
    const native = { [name]: async (...sent) => { seen.push(sent); if (!open) throw "confirmFirst"; return "given"; } };
    const api = asked(native, async (id) => { assert.equal(id, "bank"); open = true; return true; });
    assert.equal(await api[name](...given), "given", name);
    assert.deepEqual(seen, [given, given], `${name}: the same call again`);
  }
});

test("a refusal gives nothing and is not asked twice, and other errors pass as they are", async () => {
  let questions = 0, tries = 0;
  const refusing = asked({ reveal: async () => { tries++; throw "confirmFirst"; } }, async () => { questions++; return false; });
  await assert.rejects(refusing.reveal("bank"), /did not confirm/);
  assert.deepEqual([questions, tries], [1, 1]);
  const locked = asked({ reveal: async () => { throw "The vault is locked."; } }, async () => assert.fail("nothing to ask"));
  await assert.rejects(locked.reveal("bank"), (error) => error === "The vault is locked.");
});

test("the native side marks what waits for the user the way the page looks for it", () => {
  const name = /CONFIRM_FIRST: &str = "([^"]+)"/.exec(read("../../backend/vault/src/vault.rs"))[1];
  assert.equal(name, /CONFIRM_FIRST = "([^"]+)"/.exec(read(`${page}api.ts`))[1]);
  // Both apps answer every command the page has for this.
  const commands = ["passwords_confirm", "passwords_activity", "passwords_devices", "passwords_device_remove", "passwords_leaks", "passwords_check_leaks", "passwords_settle", "passwords_change_address", "passwords_set_weekly_leak_check", "passwords_wifi_qr"];
  for (const app of ["../../backend/src/lib.rs", "../../backend/mobile/src/lib.rs"]) for (const command of commands) assert.match(read(app), new RegExp(`::${command},`), `${app}: ${command}`);
});
