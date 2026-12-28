import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { registerHooks } from "node:module";
// Emergency access: the emails' function, the page that says no, and the words in the app.
registerHooks({ resolve: (name, context, next) => next(/^\.\/[\w-]+$/.test(name) && context.parentURL?.endsWith(".ts") ? `${name}.ts` : name, context) });
const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8").replace(/\r\n/g, "\n");
const { handle, letter } = await import(new URL("../../supabase/functions/emergency/index.ts", import.meta.url));
const { deny, readRequest } = await import(new URL("../../site/assets/emergency.js", import.meta.url));
const { daysText, stateOf } = await import(new URL("../../frontend/app/pages/password-manager/shared.ts", import.meta.url));

const ID = "0f4c1c5e-6f43-4a53-9d0e-2b8f3c1d7a90";
const CONTACT = "22222222-2222-4222-8222-222222222222";
const VARS = { SUPABASE_URL: "http://db", SUPABASE_SERVICE_ROLE_KEY: "service", RESEND_API_KEY: "mail", MAIL_FROM: "MYLE <m@example.invalid>" };
/** The function, with the account and the mail service played by `answers`; what it called, in order. */
async function run(body, { answers = {}, headers = { authorization: "Bearer good" }, vars = VARS } = {}) {
  const calls = [];
  const call = async (url, init = {}) => {
    const name = url.includes("resend") ? "mail" : url.endsWith("/user") ? "user" : url.split("/rpc/")[1];
    calls.push([name, init.body ? JSON.parse(init.body) : null, init.headers]);
    const answer = answers[name] ?? { user: { id: CONTACT }, password_emergency_who: { to: "ana@example.invalid", from: "ben@example.invalid", days: 7 }, mail: {}, password_emergency_ask: "2027-01-04T10:00:00Z" }[name];
    return answer instanceof Response ? answer : Response.json(answer ?? null);
  };
  const response = await handle(new Request("http://f", { method: "POST", headers, body: JSON.stringify(body) }), (name) => vars[name], call);
  return { status: response.status, body: await response.json(), calls, names: calls.map(([name]) => name) };
}

test("the user is written to before the waiting starts, and nothing starts without it", async () => {
  const asked = await run({ action: "ask", id: ID });
  assert.deepEqual([asked.status, asked.body, asked.names], [200, { opens: "2027-01-04T10:00:00Z" }, ["user", "password_emergency_who", "mail", "password_emergency_ask"]]);
  assert.equal(asked.calls[1][1].p_contact, CONTACT, "who asks is what the account says, not what was sent");
  const refused = await run({ action: "ask", id: ID }, { answers: { mail: new Response("{}", { status: 422 }) } });
  assert.deepEqual([refused.status, refused.body.error, refused.names.at(-1)], [502, "mail", "mail"]);
});
test("nobody asks without being the contact, or before it is set up", async () => {
  const stranger = await run({ action: "ask", id: ID }, { answers: { user: new Response("{}", { status: 401 }) } });
  assert.deepEqual([stranger.status, stranger.names], [401, ["user"]]);
  const denied = await run({ action: "ask", id: ID }, { answers: { password_emergency_who: { why: "denied" } } });
  assert.deepEqual([denied.status, denied.body.error, denied.names.includes("mail")], [409, "denied", false]);
  const bare = await run({ action: "ask", id: ID }, { vars: { ...VARS, RESEND_API_KEY: undefined } });
  assert.deepEqual([bare.status, bare.body.error, bare.calls.length], [503, "notSetUp", 0]);
  assert.equal((await run({ action: "ask", id: "1 or 1=1" })).status, 400);
  assert.equal((await run({ action: "ready" })).body.ready, true);
});
test("reminders go out only for the database's own schedule, and one that was not taken is tried again", async () => {
  for (const said of [false, null, "true"]) {
    const refused = await run({ action: "remind" }, { answers: { password_emergency_clock: said }, headers: { "x-cron-secret": "guess" } });
    assert.deepEqual([refused.status, refused.names], [403, ["password_emergency_clock"]]);
    assert.deepEqual(refused.calls[0][1], { p_secret: "guess" });
  }
  const due = (args) => Response.json(args.p_id === null ? [ID] : args.p_hash === null ? { to: "ana@example.invalid", from: "ben@example.invalid", opens: "2027-01-04T10:00:00Z" } : true);
  for (const [status, sent, calls] of [[200, 1, 4], [500, 0, 3]]) {
    const seen = [];
    const call = async (url, init) => {
      if (url.endsWith("password_emergency_clock")) return Response.json(true);
      if (url.includes("resend")) return seen.push("mail") && new Response("{}", { status });
      seen.push(JSON.parse(init.body));
      return due(JSON.parse(init.body));
    };
    const answer = await handle(new Request("http://f", { method: "POST", headers: { "x-cron-secret": "its own" }, body: '{"action":"remind"}' }), (name) => VARS[name], call);
    assert.deepEqual([(await answer.json()).sent, seen.length], [sent, calls], "marked only once it was taken");
  }
});
test("the email says who, until when and how to say no, and lets nothing be written into it", () => {
  const link = `https://make-your-life-easier.pages.dev/emergency/#${ID}.${"ab".repeat(32)}`;
  const mail = letter('<img src=x onerror="1">@evil.example', new Date("2027-01-04T10:00:00Z"), link, false);
  assert.ok(mail.text.includes(link) && mail.text.includes("Monday, 4 January 2027") && mail.html.includes("Say no"));
  assert.ok(!mail.html.includes("<img") && mail.html.includes("&#60;img"));
  assert.notEqual(letter("ben", new Date(), link, true).subject, mail.subject);
  assert.deepEqual(readRequest(new URL(link).hash), { p_id: ID, p_token: "ab".repeat(32) });
});
test("the page takes only a whole link, and can only say no", async () => {
  for (const bad of ["", "#", `#${ID}`, `#${ID}.abc`, `#${ID}.${"AB".repeat(32)}`, `#${ID}.${"ab".repeat(33)}`]) assert.equal(readRequest(bad), null, bad);
  let asked;
  const call = (answer) => async (url, init) => ((asked = [url, JSON.parse(init.body)]), Response.json(answer));
  assert.equal(await deny({ p_id: ID, p_token: "x" }, call(true)), true);
  assert.match(asked[0], /\/rpc\/password_emergency_deny$/);
  assert.equal(await deny({ p_id: ID, p_token: "x" }, call(false)), false);
  await assert.rejects(deny({}, async () => new Response("", { status: 500 })));
  const page = read("../../site/emergency/index.html");
  assert.ok(!/<script(?![^>]*src=)/.test(page) && !/ on\w+=| style=/.test(page), "its policy allows no code or style in the page");
});
test("once the time is up it is open, whatever the account still calls it", () => {
  const now = Date.parse("2027-01-04T10:00:00Z");
  assert.equal(stateOf({ state: "asked", opensAt: "2027-01-04T10:00:01Z" }, now), "asked");
  assert.equal(stateOf({ state: "asked", opensAt: "2027-01-04T09:59:59Z" }, now), "open");
  assert.equal(stateOf({ state: "ready", opensAt: null }, now), "ready");
  assert.deepEqual([daysText(1), daysText(7)], ["1 day", "7 days"]);
});
test("nobody becomes a contact before the master password was right, on the PC and on the phone", () => {
  for (const path of ["../../backend/src/passwords/emergency.rs", "../../backend/mobile/src/emergency.rs"]) {
    const command = read(path).split("pub async fn passwords_emergency_confirm")[1].split("\n}\n")[0];
    assert.ok(command.indexOf("verify_master(&master)).await?;") > 0 && command.indexOf("verify_master") < command.indexOf("emergency::confirm("), path);
  }
});
test("only the function may ask, and a signed-out visitor may only say no", () => {
  const sql = read("../../docs/supabase/password-emergency.sql");
  const grants = [...sql.matchAll(/grant execute on function([\s\S]*?)to ([\w, ]+);/g)].map(([, functions, to]) => [functions, to.trim()]);
  const to = (name) => grants.filter(([functions]) => functions.includes(`public.${name}(`)).map(([, roles]) => roles);
  for (const name of ["password_emergency_who", "password_emergency_ask", "password_emergency_remind", "password_emergency_clock"]) assert.deepEqual(to(name), ["service_role"], name);
  assert.deepEqual(grants.filter(([, roles]) => roles.includes("anon")).map(([functions]) => functions.trim()), ["public.password_emergency_deny(uuid, text)"]);
  for (const [body] of sql.matchAll(/security definer[\s\S]{0,40}/g)) assert.match(body, /set search_path = ''/);
});
