import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { registerHooks } from "node:module";
// Shared vaults, as the page treats them, and what the page, the app and the database have to agree on.
registerHooks({ resolve: (name, context, next) => next(/^\.\/[\w-]+$/.test(name) && context.parentURL?.endsWith(".ts") ? `${name}.ts` : name, context) });
const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8").replace(/\r\n/g, "\n");
const { inviteText, moveWarning, roleLabel, seenBy, whoIsIn } = await import(new URL("../../frontend/app/pages/password-manager/shared.ts", import.meta.url));
const sql = read("../../docs/supabase/password-spaces.sql");

test("who is in a shared vault is said in a line", () => {
  const space = (...names) => ({ members: [{ name: "Me", you: true }, ...names.map((name) => ({ name, you: false }))] });
  assert.equal(whoIsIn(space()), "Only you so far");
  assert.equal(whoIsIn(space("Ben")), "You and Ben");
  assert.equal(whoIsIn(space("Ben", "Eva")), "You, Ben and Eva");
  assert.equal(whoIsIn(space("Ben", "Eva", "Leo", "Zoe")), "You, Ben, Eva and 2 others");
  assert.deepEqual(["owner", "edit", "view", "later"].map(roleLabel), ["Owner", "Can change", "Can look", "Can look"], "a role of a newer MYLE is the least there is");
});
test("an invitation says who, to what, and what they may do there", () => {
  const to = (purpose) => inviteText({ from: "Ana", purpose });
  assert.equal(to({ kind: "space", name: "Family", role: "edit" }).title, "Ana shares “Family” with you");
  assert.match(to({ kind: "space", name: "Family", role: "view" }).text, /cannot change/);
  assert.match(to({ kind: "emergency", days: 1 }).text, /1 day to say no/);
});
test("moving a passkey or an SSH key to others is said beforehand", () => {
  const entry = (kind, passkeys = []) => ({ kind, passkeys });
  assert.equal(moveWarning([entry("login"), entry("card")]), null);
  assert.match(moveWarning([entry("login", [{}])]), /^Its passkeys/);
  assert.match(moveWarning([entry("login", [{}]), entry("sshKey")]), /^Their passkeys and SSH keys/);
});
test("what someone who left had seen is what is worth changing", () => {
  const entries = [{ vault: "a", hasPassword: true }, { vault: "a", hasPassword: false, kind: "note" }, { vault: "a", kind: "wifi" }, { vault: null, hasPassword: true }];
  assert.equal(seenBy(entries, "a").length, 2);
});
test("the app and the account hold a shared vault to the same limits", () => {
  const rust = read("../../backend/vault/src/spaces.rs");
  const most = (name) => Number(new RegExp(`${name}: usize = (\\d+)`).exec(rust)[1]);
  assert.deepEqual([most("MOST_ENTRIES"), most("MOST_MEMBERS"), most("MOST_SPACES")], [1000, 10, 10]);
  assert.match(sql, /where space_id = new\.space_id\) >= 3000/);
  assert.match(sql, /role <> 'removed'\) >= 10/);
  assert.match(sql, /where owner = me\) >= 10/);
  assert.match(sql, /length\(ciphertext\) <= 262144/);
});
test("every table of shared vaults is closed, and signed-out users call nothing", () => {
  const tables = [...sql.matchAll(/create table if not exists (public\.\w+)/g)].map(([, name]) => name);
  assert.equal(tables.length, 4);
  for (const table of tables) assert.match(sql, new RegExp(`alter table ${table.replace(".", "\\.")} enable row level security`));
  for (const [, name] of sql.matchAll(/create or replace function (public\.\w+)/g)) {
    assert.ok([...sql.matchAll(/revoke execute on function([\s\S]*?)from public, anon;/g)].some(([, list]) => list.includes(name)), name);
  }
  for (const [body] of sql.matchAll(/security definer[\s\S]{0,40}/g)) assert.match(body, /set search_path = ''/);
});
