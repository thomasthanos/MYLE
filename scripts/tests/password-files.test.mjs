import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { registerHooks } from "node:module";
// Files on entries and SSH keys, as the page treats them.
registerHooks({ resolve: (name, context, next) => next(/^\.\/[\w-]+$/.test(name) && context.parentURL?.endsWith(".ts") ? `${name}.ts` : name, context) });
const page = "../../frontend/app/pages/password-manager/";
const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8").replace(/\r\n/g, "\n");
const { FILE_MOST, canShow, kindOfFile, placeNote } = await import(new URL(`${page}files.ts`, import.meta.url));
const { KINDS, editable, saveable, subtitleOf } = await import(new URL(`${page}kinds.ts`, import.meta.url));
const { sayEvent } = await import(new URL(`${page}activity.ts`, import.meta.url));

test("a file's name says only which icon it has; what may be shown is a picture a page shows safely", () => {
  assert.deepEqual(["a.PNG", "b.pdf", "server.pem", "c", "d.exe"].map(kindOfFile), ["picture", "text", "key", "other", "other"]);
  assert.deepEqual(["a.jpeg", "a.webp", "a.svg", "a.heic", "a.html", "png"].map(canShow), [true, true, false, false, false, false]);
  const rust = read("../../backend/vault/src/files.rs");
  assert.match(rust, /LARGEST: usize = 10 \* 1024 \* 1024;/);
  assert.equal(FILE_MOST, 10 * 1024 * 1024);
  assert.ok(!/image\/svg/.test(rust), "an SVG can hold a script");
});
test("a file that is only here is said to be, and why", () => {
  const place = (here, inAccount) => ({ id: "a", here, inAccount });
  assert.equal(placeNote(undefined, "synced", "PC"), null);
  assert.equal(placeNote(place(true, true), "synced", "PC"), null, "here and safe: nothing to say");
  assert.deepEqual([placeNote(place(false, true), "synced", "PC").text, placeNote(place(true, false), "synced", "PC").text], ["in your account", "only on this PC"]);
  assert.equal(placeNote(place(true, false), "synced", "PC").warn, true);
  assert.equal(placeNote(place(true, false), "signedOut", "PC").warn, false, "nobody asked for it to be anywhere else");
});
test("an SSH key is shown and never edited, and its private half never listed", () => {
  const field = (id, value) => ({ id, name: "", value, hidden: value === null });
  const saved = [field("sshKey.public", "ssh-ed25519 AAAA me"), field("sshKey.fingerprint", "SHA256:x"), field("sshKey.private", null), { ...field("own", "laptop"), name: "Where" }];
  assert.deepEqual(editable("sshKey", saved).map((each) => each.id), ["own"]);
  assert.deepEqual(saveable(editable("sshKey", saved)).map((each) => each.id), ["own"], "the app keeps the rest as it is");
  assert.equal(subtitleOf({ kind: "sshKey", fields: saved, notes: "" }), "SHA256:x");
  assert.ok(KINDS.find((kind) => kind.id === "sshKey").fields.every((spec) => spec.fixed));
  assert.match(read("../../backend/vault/src/vault.rs"), /field\.id\.starts_with\("sshKey\."\)/);
});
test("a signature is told apart from a passkey in what was done", () => {
  const event = { at: 1, id: "a", title: "T", what: "signedIn" };
  assert.equal(sayEvent({ ...event, field: "sshKey.private", place: "git (from Code)" }), "Signed with it for git (from Code)");
  assert.equal(sayEvent({ ...event, field: "", place: "github.com" }), "Signed in with the passkey on github.com");
});
test("whatever gives a file out asks first for a guarded entry, and no key of one comes to the page", () => {
  const api = read(`${page}api.ts`);
  for (const way of ["fileShow", "fileSave"]) assert.match(api, new RegExp(`${way}: \\(id, file\\) => confirmed\\(id, \\(\\) => api\\.${way}\\(id, file\\)\\)`));
  const info = /pub struct FileInfo \{([\s\S]*?)\n\}/.exec(read("../../backend/vault/src/files.rs"))[1];
  assert.ok(!/key/.test(info));
});
