// The page that opens a link sent from MYLE (site/share/): it opens what the Rust side makes, and its rules leave nothing in or out. The same link, token and ciphertext are in `backend/vault/src/share.rs`.
import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { ACCOUNT, PASSWORD_ROUNDS, VISITOR, decrypt, derive, readLink } from "../../site/assets/share-open.js";
const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), "utf8").replace(/\r\n/g, "\n");
const ID = "0f8fad5b-d9cb-469f-a165-70867728950e";
const LINK = `#${ID}.AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8`;
const rust = read("backend/vault/src/share.rs");
const SEALED = /open\(&plain, id, "([\w-]+)"\)/.exec(rust)[1];
const [, TOKEN, GUARDED] = /plain\.token\.as_ref\(\)\), "([0-9a-f]{64})"[\s\S]*?guarded\.token\.as_ref\(\)\), "([0-9a-f]{64})"/.exec(rust);

test("what MYLE encrypts opens on the page, and only with the whole link", async () => {
  const link = readLink(LINK);
  const made = await derive(link, "");
  assert.equal(made.token, TOKEN);
  assert.deepEqual(await decrypt(ID, made.key, SEALED), { title: "Test", text: "", parts: [{ name: "Password", value: "s3cret", hidden: true }] });
  assert.equal((await derive(link, "κωδικός", 1000)).token, GUARDED);
  const other = await derive({ id: ID, key: new Uint8Array(32) }, "");
  await assert.rejects(decrypt(ID, other.key, SEALED));
  await assert.rejects(decrypt("another", made.key, SEALED), "not under another link's name");
});
test("a link is taken whole or not at all, and says itself that it wants a password", () => {
  assert.equal(readLink(LINK).password, false);
  assert.equal(readLink(`${LINK}.p`).password, true);
  for (const bad of ["", "#", LINK.slice(0, -1), `${LINK}x`, `${LINK}.q`, LINK.replace(ID, "../x"), LINK.toUpperCase()]) assert.equal(readLink(bad), null, bad);
});
test("the page and MYLE mean the same account, page and work for a password", () => {
  const account = read("backend/vault/src/account.rs");
  assert.ok(account.includes(`SUPABASE_URL: &str = "${ACCOUNT}"`) && account.includes(`SUPABASE_ANON_KEY: &str = "${VISITOR}"`));
  assert.ok(rust.includes(`PASSWORD_ROUNDS: u32 = ${String(PASSWORD_ROUNDS).replace(/(\d{3})$/, "_$1")}`));
  assert.match(rust, /PAGE: &str = "https:\/\/make-your-life-easier\.pages\.dev\/share\/"/);
  assert.ok(read("site/_headers").includes(`connect-src ${ACCOUNT};`));
});
test("a visit alone opens nothing, and what was sent is only ever text", () => {
  const script = read("site/assets/share.js");
  assert.equal(script.match(/\bfetchSealed\(/g).length, 1);
  assert.match(script, /form\.addEventListener\("submit"/);
  for (const way of ["innerHTML", "outerHTML", "insertAdjacentHTML", "document.write", "eval("]) assert.ok(!script.includes(way), way);
  const html = read("site/share/index.html");
  assert.ok(!/<script(?![^>]*src=)|\son\w+=|style=/.test(html), "nothing inline: the page's own rules refuse it");
  assert.match(read("site/assets/share.css"), /\[hidden\] \{ display: none !important; \}/, "what is hidden stays so, whatever else is said of it");
});
