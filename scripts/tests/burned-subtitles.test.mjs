import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
// Subtitles in the picture of a video: what the page asks for is what the app takes, and what it fetches is fixed.
const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8").replace(/\r\n/g, "\n");
const dialog = read("../../frontend/app/pages/subtitle-translator/BurnedDialog.svelte");
const page = read("../../frontend/app/pages/subtitle-translator/SubtitleTranslator.svelte");
const job = read("../../backend/src/subtitle_translator/burned/mod.rs");
const fields = (text) => [...text.matchAll(/^\s*(?:pub )?([a-z_]+): /gm)].map(([, name]) => name.replace(/_(\w)/g, (_, letter) => letter.toUpperCase()));

test("the page and the app speak of the same options and plan", () => {
  const options = fields(job.split("pub(crate) struct Options {")[1].split("\n}")[0]);
  assert.deepEqual(options, ["read", "remove", "clean", "previewStart"]);
  assert.match(dialog, /BurnedOptions = \{ read: boolean; remove: boolean; clean: boolean; previewStart: number \| null \}/);
  const plan = fields(job.split("pub(crate) struct Plan {")[1].split("\n}")[0]);
  assert.deepEqual([...dialog.match(/type Plan = \{ ([^}]*) \}/)[1].matchAll(/(\w+): /g)].map(([, name]) => name), plan);
  assert.ok(page.includes('command("burned", { options })'));
});
test("the page knows a finished preview by its words", () => {
  const said = job.match(/format!\("(Preview ready[^"]*)"/)[1];
  assert.equal(said, "Preview ready, from {} on, with {}.");
  assert.ok(said.startsWith(page.match(/notice\?\.startsWith\("(Preview ready[^"]*)"\)/)[1]));
  assert.ok(page.includes("|Preview ready|"), "and shows it as good news");
});
test("both commands are there, under the name that only the owner may use", () => {
  const registered = read("../../backend/src/lib.rs");
  for (const name of ["subtitle_translator_burned_plan", "subtitle_translator_burned"]) assert.ok(registered.includes(`subtitle_translator::burned::${name},`), name);
});
test("the networks come from a fixed revision, over https, and only the known file is kept", () => {
  const models = read("../../backend/src/subtitle_translator/burned/models.rs");
  const urls = [...models.matchAll(/url: "([^"]+)"/g)].map(([, url]) => url);
  assert.equal(urls.length, 3);
  for (const url of urls) assert.match(url, /^https:\/\/huggingface\.co\/[\w.-]+\/[\w.-]+\/resolve\/[0-9a-f]{40}\/[\w.-]+\.(onnx|bin)$/);
  assert.equal([...models.matchAll(/sha256: "[0-9a-f]{64}"/g)].length, 3);
  assert.ok(models.indexOf("hash != self.sha256") > 0 && models.indexOf("hash != self.sha256") < models.indexOf("tokio::fs::rename"));
});
test("the pixel work is built for speed in the app and in tests", () => {
  const cargo = read("../../backend/Cargo.toml");
  for (const profile of ["release", "dev"]) assert.ok(cargo.includes(`[profile.${profile}.package.myle-burned]\nopt-level = 3`), profile);
});
