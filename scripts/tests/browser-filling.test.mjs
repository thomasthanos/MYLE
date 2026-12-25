// Getting the browser extension from the app (BrowserFilling.svelte and Settings.svelte): `node --test scripts/tests/`.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
const read = async (path) => (await readFile(new URL(`../../${path}`, import.meta.url), "utf8")).replace(/\r\n/g, "\n");
const filling = await read("frontend/app/pages/password-manager/BrowserFilling.svelte");
const settings = await read("frontend/app/pages/settings/BrowserCard.svelte") + await read("frontend/app/pages/settings/search.svelte.ts");
const native = await read("backend/src/passwords/browser.rs");

test("every browser the app looks for is named in the setup, with its own page for extensions", () => {
  const known = [...native.slice(native.indexOf("const BROWSER_SPECS")).matchAll(/name: "([^"]+)"/g)].map(([, name]) => name).slice(0, 13);
  assert.equal(known.length, 13);
  for (const name of known.filter((name) => name !== "Chromium")) assert.ok(filling.includes(name), `${name} is named`);
  for (const [name, page] of [["Edge", "edge"], ["Brave", "brave"], ["Vivaldi", "vivaldi"], ["Opera", "opera"]]) {
    assert.ok(filling.includes(`${name}: "${page}://extensions"`), name);
  }
});
test("the extension's store page opens in the browser it is for, and only a store's page does", () => {
  assert.match(filling, /api\.browserOpenStore\(browser\.name, storeOf\(browser\)\)/);
  const opens = native.slice(native.indexOf("pub fn open_store"), native.indexOf("fn chromium_profile_has_extension"));
  assert.match(opens, /"https:\/\/chromewebstore\.google\.com\/", "https:\/\/addons\.mozilla\.org\/"/);
  assert.match(opens, /url\.starts_with\(store\)/);
});
test("a store page that cannot be opened is said, never swallowed", () => {
  assert.match(filling, /toast\.error\(\{ title: `Could not open the store in \$\{browser\.name\}`/);
});
test("the browser-contact listener is removed even when the dialog closes first", () => {
  assert.match(filling, /\.then\(\(unlisten\) => \(closed \? unlisten\(\) : \(stop = unlisten\)\)\)/);
});
test("Settings leads to the same setup, and finds it by search", () => {
  assert.match(settings, /<BrowserFilling onclose=/);
  assert.match(settings, /browser: "browser extension chrome web store/);
});
test("the store page is the official listing of MYLE Passwords, put in at build time", async () => {
  assert.match(await read("frontend/lib/extension.ts"), /import\.meta\.env\.VITE_EXTENSION_URL/);
  const pkg = JSON.parse(await read("package.json"));
  assert.equal(pkg.myle.extensionUrl, "https://chromewebstore.google.com/detail/mifjffbnaeeljjfboiglbcoaokgdilca");
  assert.match(pkg.myle.firefoxExtensionUrl, /^https:\/\/addons\.mozilla\.org\//);
});
