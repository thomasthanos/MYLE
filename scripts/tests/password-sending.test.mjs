import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
// How a sent link stands, in words, and that sending a guarded entry asks first.
const page = "../../frontend/app/pages/password-manager/";
const { isOver, lastsText, leftUntil, opensText, standing } = await import(new URL(`${page}sending.ts`, import.meta.url));
const now = Date.parse("2026-12-28T12:00:00Z");
const link = (more = {}) => ({ id: "a", title: "T", password: false, opensLeft: 2, opened: 0, openedAt: null, wrong: 0, createdAt: "2026-12-28T11:00:00+00:00", expiresAt: "2026-12-29T11:00:00+00:00", ...more });

test("how long is left is said in the unit it is counted in", () => {
  const at = (minutes) => leftUntil(new Date(now + minutes * 60_000).toISOString(), now);
  assert.deepEqual([0.2, 1, 59, 60, 90, 47 * 60, 48 * 60, 7 * 1440].map(at), ["1 minute", "1 minute", "59 minutes", "1 hour", "2 hours", "47 hours", "2 days", "7 days"]);
  assert.equal(lastsText(link()), "24 hours");
  assert.deepEqual([1, 3].map(opensText), ["once", "3 times"]);
});
test("a link says how it stands, and why it is over", () => {
  assert.equal(standing(link(), now), "Not opened. Opens 2 times, for 23 hours");
  assert.equal(standing(link({ opened: 1, opensLeft: 1, wrong: 1 }), now), "Opened once, 1 wrong password tried. Opens 1 more time, for 23 hours");
  assert.equal(standing(link({ opened: 2, opensLeft: 0 }), now), "Over: opened 2 times");
  assert.equal(standing(link({ opensLeft: 0, wrong: 10 }), now), "Closed after 10 wrong passwords, not opened");
  assert.equal(standing(link({ expiresAt: "2026-12-28T11:59:00Z" }), now), "Its time passed: not opened");
  assert.deepEqual([link(), link({ opensLeft: 0 }), link({ expiresAt: "2026-12-28T11:59:00Z" })].map((each) => isOver(each, now)), [false, true, true]);
});
test("what is sent never comes to the page, and a guarded entry asks first", () => {
  const read = (path) => readFileSync(new URL(`${page}${path}`, import.meta.url), "utf8");
  assert.match(read("api.ts"), /shareSend: \(order\) => confirmed\(order\.id \?\? undefined, \(\) => api\.shareSend\(order\)\)/);
  const dialog = read("SendLink.svelte");
  assert.ok(!/api\.(?:reveal|copy)\(/.test(dialog), "the values are picked in Rust, by name");
  assert.ok(!/field: "totp"/.test(dialog), "a 2FA key is not among them");
});
