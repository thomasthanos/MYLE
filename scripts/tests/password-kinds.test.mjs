import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
// Cards, notes and the rest: the page's own table of them, and its agreement with the app's.
const page = "../../frontend/app/pages/password-manager/";
const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8");
const { KINDS, cardNumberProblem, editable, expiryNote, groupedNumber, inOrder, isLogin, kindOf, labelOf, saveable, subtitleOf, tidyExpiry } = await import(new URL(`${page}kinds.ts`, import.meta.url));
const field = (id, value, name = "") => ({ id, name, value, hidden: value === null });
const entry = (kind, fields = [], more = {}) => ({ id: "e", kind, title: "Entry", username: "", urls: [], notes: "", tags: [], fields, card: null, guarded: false, settled: [], files: [], ...more });

test("the page hides exactly the fields the app keeps secret", () => {
  const rust = /const SECRET: &\[&str\] = &\[([\s\S]*?)\];/.exec(read("../../backend/vault/src/kinds.rs"))[1];
  const secret = [...rust.matchAll(/"([^"]+)"/g)].map((match) => match[1]).sort();
  const hidden = KINDS.flatMap((kind) => kind.fields).filter((spec) => spec.hidden).map((spec) => spec.id).sort();
  assert.ok(secret.length > 5);
  assert.deepEqual(hidden, secret);
});

test("every field belongs to one kind, by its id", () => {
  const ids = KINDS.flatMap((kind) => kind.fields.map((spec) => spec.id));
  assert.equal(new Set(ids).size, ids.length);
  for (const kind of KINDS) for (const spec of kind.fields) assert.ok(spec.id.startsWith(`${kind.id}.`), spec.id);
  for (const kind of KINDS) if (kind.main) assert.ok(kind.fields.some((spec) => spec.id === kind.main), kind.main);
  // What an import brings has a place and a name on the page.
  const imported = [...read("../../backend/vault/src/import.rs").matchAll(/"((?:card|identity|wifi|license|sshKey)\.[A-Za-z0-9]+)"/g)].map((match) => match[1]);
  assert.ok(imported.length > 10);
  for (const id of new Set(imported)) assert.ok(ids.includes(id), id);
});

test("a card's number and date are read however they are typed", () => {
  for (const typed of ["3/29", "03/29", "0329", "03-2029", "3 / 2029", "032029"]) assert.equal(tidyExpiry(typed), "03/2029", typed);
  for (const odd of ["13/29", "soon", "", "3"]) assert.equal(tidyExpiry(odd), odd.trim(), "left as it is");
  assert.equal(groupedNumber("4111111111111111"), "4111 1111 1111 1111");
  assert.equal(groupedNumber("378282246310005"), "3782 822463 10005");
  assert.equal(groupedNumber("gift 12"), "gift 12");
  for (const good of ["4111 1111 1111 1111", "378282246310005", "5555-5555-5555-4444", ""]) assert.equal(cardNumberProblem(good), null, good);
  for (const bad of ["4111 1111 1111 1112", "4111", "41x1 1111 1111 1111"]) assert.ok(cardNumberProblem(bad), bad);
});

test("a card says it expired only once its month is over", () => {
  const card = entry("card", [field("card.expiry", "03/2029")]);
  const at = (text) => new Date(text).getTime();
  assert.equal(expiryNote(card, at("2029-02-01T12:00:00")), null);
  assert.equal(expiryNote(card, at("2029-03-31T20:00:00")).over, false, "its last day");
  assert.equal(expiryNote(card, at("2029-04-01T01:00:00")).over, true);
  assert.equal(expiryNote(entry("license", [field("license.expires", "2029-03-05")]), at("2029-03-06T01:00:00")).over, true);
  assert.equal(expiryNote(entry("card", [field("card.expiry", "whenever")])), null);
  assert.equal(expiryNote(entry("login")), null);
});

test("the editor sends back what it was not shown as unknown, never as empty", () => {
  const saved = [field("card.number", null), field("card.holder", "Ana"), field("a1", null, "PIN"), field("future.thing", "x")];
  const editing = editable("card", saved);
  assert.deepEqual(editing.map((f) => f.id), ["card.holder", "card.number", "card.expiry", "card.cvv", "card.pin", "a1", "future.thing"]);
  const sent = saveable(editing);
  assert.deepEqual(sent.map((f) => [f.id, f.value]), [["card.holder", "Ana"], ["card.number", null], ["a1", null], ["future.thing", "x"]]);
  assert.ok(sent.every((f) => (f.id === "card.number" || f.id === "a1") === f.hidden));
  // Emptied by the user, it goes; one just added has no id of the vault's yet.
  const changed = editing.map((f) => (f.id === "card.holder" ? { ...f, value: "" } : f.id === "card.expiry" ? { ...f, value: "3/29" } : f));
  const again = saveable([...changed, { id: "page-made", name: " Room ", value: "7", hidden: false, fresh: true }, { id: "page-made-2", name: "", value: "", hidden: false, fresh: true }]);
  assert.deepEqual(again.map((f) => [f.id, f.name, f.value]), [["card.number", "", null], ["card.expiry", "", "03/2029"], ["a1", "PIN", null], ["future.thing", "", "x"], ["", "Room", "7"]]);
});

test("each kind has a second line in the list, and an unknown one is still shown", () => {
  assert.equal(subtitleOf(entry("card", [field("card.holder", "Ana")], { card: { brand: "visa", last4: "1111" } })), "•••• 1111");
  assert.equal(subtitleOf(entry("card", [field("card.holder", "Ana")], { card: { brand: "", last4: "" } })), "Ana");
  assert.equal(subtitleOf(entry("identity", [field("identity.lastName", "P")])), "P");
  assert.equal(subtitleOf(entry("note", [], { notes: "\nfirst\nsecond" })), "first");
  assert.equal(subtitleOf(entry("note", [], { notes: null, guarded: true })), "Asks before it opens");
  assert.equal(subtitleOf(entry("wifi")), "Wi-Fi network");
  // One a newer MYLE made, and this one does not know.
  const later = entry("future", [field("future.thing", "x")]);
  assert.equal(subtitleOf(later), "Item");
  assert.equal(kindOf("future").many, "items");
  assert.equal(labelOf(inOrder(later)[0]), "future.thing");
  assert.ok(!isLogin(later) && isLogin({}) && isLogin({ kind: "login" }));
});

test("the user's own fields come after the kind's", () => {
  const mixed = entry("card", [field("z", "1", "Zone"), field("card.expiry", "01/2030"), field("card.holder", "Ana")]);
  assert.deepEqual(inOrder(mixed).map((f) => f.id), ["card.holder", "card.expiry", "z"]);
});
