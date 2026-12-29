import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { registerHooks } from "node:module";
// What the translator's page says and does with what the app tells it.
const hooks = registerHooks({ resolve: (specifier, context, next) => next(/lib\/format$|^\.\/clock$/.test(specifier) ? `${specifier}.ts` : specifier, context) });
const { asked, canRemove, costNote, defaults, dollars, found, higherLimit, leftOf, LOOKS, nameOf, problemOf, restored, steps, trackOf } = await import("../../frontend/app/pages/subtitle-translator/model.ts");
hooks.deregister();
const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), "utf8").replace(/\r\n/g, "\n");

const text = { index: 3, title: "English", language: "eng", codec: "ass", format: "ass", forced: false, file: null };
const video = (extra = {}) => ({ path: "C:\\Videos\\Film.mp4", duration: 5400, height: 1080, tracks: [], selected: null, sound: true, ...extra });
const view = (extra = {}) => ({ video: video(), words: "unknown", output: null, progress: null, step: null, ...extra });
const running = (extra = {}) => ({ label: "Translating to Greek…", done: 25, total: 100, cancelling: false, waitingUntil: null, api: null, left: 90, offline: false, ...extra });
const states = (list) => list.map((step) => step.state);

test("it says where the words are, and offers to listen only when there is something to hear", () => {
  assert.equal(found(view({ words: "picture" }), null), "Has English subtitles in the picture. MYLE reads them from there.");
  assert.match(found(view({ words: "nowhere" }), null), /MYLE can listen to what is said instead\.$/);
  assert.match(found(view({ words: "nowhere", video: video({ sound: false }) }), null), /no sound either\.$/);
  assert.equal(found(view(), text), "Has English subtitles in the file.");
  assert.equal(found(view(), { ...text, language: "jpn", title: "Film.ja.srt", file: "C:\\Videos\\Film.ja.srt" }), "Has Japanese subtitles in a file: Film.ja.srt");
  assert.match(found(view(), { ...text, language: "jpn", title: "Film.heard.srt", file: "C:\\Videos\\MYLE Output\\Subtitles\\Film.heard.srt" }), /has listened/);
});

test("with both switches off the picture is left alone, and each switch counts by itself", () => {
  const choices = asked(defaults());
  assert.deepEqual([choices.remove, choices.clean], [false, false]);
  const burned = view({ words: "picture" });
  assert.deepEqual(steps(burned, choices, null)[1], { name: "Picture", state: "next", note: "Read, not changed", value: null });
  assert.equal(steps(burned, { ...choices, remove: true }, null)[1].note, "Old subtitles go");
  assert.equal(steps(burned, { ...choices, remove: true, clean: true }, null)[1].note, "Old subtitles go, gets cleaner");
  // There is nothing to take out of a picture whose subtitles are text.
  assert.equal(steps(view({ words: "track" }), { ...choices, remove: true }, text)[1].state, "off");
  assert.equal(steps(view({ words: "track" }), { ...choices, clean: true }, text)[1].note, "Gets cleaner");
  const readBefore = { ...text, title: "English, read from the picture", file: "C:\\Videos\\MYLE Output\\Subtitles\\Film.read.ass" };
  assert.ok(canRemove(view(), readBefore) && !canRemove(view(), text));
  assert.equal(steps(view({ words: "track" }), { ...choices, remove: true }, readBefore)[1].state, "next");
});

test("the four steps follow what runs", () => {
  const choices = { ...asked(defaults()), remove: true };
  const idle = view({ words: "picture" });
  assert.deepEqual(states(steps(idle, choices, null)), ["next", "next", "next", "next"]);
  const list = steps({ ...idle, progress: running(), step: 1 }, choices, null);
  assert.deepEqual(states(list), ["done", "running", "next", "next"]);
  assert.deepEqual([list[1].note, list[1].value], ["25% · 2 min left", 0.25]);
  const made = view({ words: "track", video: video({ path: "C:\\Videos\\MYLE Output\\Film.clean.mkv" }), output: { cues: 540, carried: "x.mkv", burned: null } });
  assert.deepEqual(states(steps(made, choices, text)), ["done", "done", "done", "done"]);
  assert.deepEqual(states(steps(made, { ...choices, result: "burned" }, text)), ["done", "done", "done", "next"]);
  assert.deepEqual(states(steps(made, { ...choices, result: "file" }, text)), ["done", "done", "done", "off"]);
  assert.equal(steps({ ...idle, progress: running({ offline: true }), step: 2 }, choices, null)[2].note, "No connection. Trying again…");
  assert.equal(leftOf(5400), "1 h 30 min left");
});

test("each problem has plain words and a button that helps", () => {
  const app = ["translate.rs", "make.rs", "heard.rs", "media.rs"].map((file) => read(`backend/src/subtitle_translator/${file}`)).join("\n");
  for (const [said, fix] of [
    ["Add a DeepSeek key in GitHub Releases → AI and account settings.", "key"],
    ["DeepSeek rejected the saved key. Update it in AI and account settings.", "key"],
    ["Groq's free share for today is used up. Add a DeepSeek key, or go on tomorrow: what is translated is kept.", "key"],
    ["The next request would exceed what may be spent on this one. Raise the limit to go on: what is translated is kept.", "limit"],
    ["The DeepSeek account has insufficient credit.", "again"],
    ["Couldn't reach DeepSeek. Check your connection and try again.", "again"],
    ["This FFmpeg cannot listen to speech. Update FFmpeg from Install & Update Apps.", "apps"],
    ["Nobody speaks in this video, as far as MYLE can hear.", "choose"],
    ["No subtitles with text were found in this video.", "choose"],
  ]) {
    assert.ok(app.includes(said), `the app still says: ${said}`);
    assert.equal(problemOf(said).fix, fix, said);
  }
  assert.equal(problemOf(""), null);
  assert.equal(problemOf("There is not enough room on this drive: it takes up to 12 GB, and 3 GB are free.").title, "The drive is too full");
  assert.equal(problemOf("Something is running already. Wait for it, or stop it first.").fix, null);
});

test("a stop is no error, and the page finds the episodes without words by what the app says", () => {
  const sources = ["mod.rs", "make.rs", "queue.rs", "burned/mod.rs", "media.rs"].map((file) => read(`backend/src/subtitle_translator/${file}`)).join("\n");
  assert.ok(sources.includes("if stopped && error.is_some() {\n            (session.notice, session.error) = (error, None);"));
  const page = read("frontend/app/pages/subtitle-translator/SubtitleTranslator.svelte");
  const start = page.match(/detail\?\.startsWith\("([^"]+)"\)/)[1];
  assert.ok(sources.includes(`Some("${start}`), "an episode without words is told apart by its first words");
});

test("money is told before it is spent", () => {
  const cost = { lines: 1000, likely: 0.034, limit: 0.071, rough: false };
  const both = { hasKey: true, hasGroq: true };
  assert.equal(costNote(cost, { groqFirst: true, budgetCents: 50 }, both), "Free with Groq, or up to $0.03");
  assert.equal(costNote(cost, { groqFirst: false, budgetCents: 50 }, both), "About $0.03");
  assert.equal(costNote(cost, { groqFirst: true, budgetCents: 50 }, { hasKey: false, hasGroq: true }), "Free with Groq");
  assert.equal(costNote({ ...cost, likely: 0, limit: 0 }, { groqFirst: true, budgetCents: 50 }, both), "Translated before: free");
  assert.equal(higherLimit(5, cost), 10);
  assert.equal(higherLimit(5, { ...cost, limit: 0.5 }), 60);
  assert.equal(higherLimit(50, null), 100);
  assert.deepEqual([dollars(0), dollars(0.004), dollars(1.5)], ["nothing", "less than 1¢", "$1.50"]);
});

test("what was chosen is kept, and what makes no sense is not", () => {
  assert.deepEqual(restored(null), defaults());
  const kept = restored({ remove: true, result: "hologram", budgetCents: -4, look: { kind: "manga", colour: "red", size: 900 }, card: { on: true, text: "Ομάδα" }, extra: 1 });
  assert.deepEqual([kept.remove, kept.result, kept.budgetCents, kept.look.kind, kept.look.colour, kept.look.size, "extra" in kept], [true, "track", 0, "manga", "#d4537e", 160, false]);
  assert.deepEqual(asked(kept).card, { text: "Ομάδα", at: 600, seconds: 5 });
  assert.equal(asked({ ...kept, card: { ...kept.card, on: false } }).card, null);
  assert.equal(asked({ ...kept, card: { ...kept.card, text: "  " } }).card, null);
});

test("the page and the app speak of the same choices, looks and results", () => {
  const make = read("backend/src/subtitle_translator/make.rs"), style = read("backend/src/subtitle_translator/style.rs");
  const fields = [...make.split("pub(crate) struct Choices {")[1].split("\n}")[0].matchAll(/pub\(super\) (\w+):/g)].map(([, name]) => name.replace(/_(\w)/g, (_, letter) => letter.toUpperCase()));
  assert.deepEqual(Object.keys(asked(defaults())).sort(), fields.sort());
  const kinds = [...style.split("pub(super) enum Kind {")[1].split("\n}")[0].matchAll(/^ {4}(\w+),/gm)].map(([, name]) => name.toLowerCase());
  assert.deepEqual(LOOKS.map((look) => look.kind), kinds);
  const registered = read("backend/src/lib.rs"), page = read("frontend/app/pages/subtitle-translator/SubtitleTranslator.svelte");
  const commands = new Set([...page.matchAll(/(?:command\("|"subtitle_translator_)(\w+)"/g)].map(([, name]) => name));
  for (const name of [...commands, "names", "set_names", "frame"]) assert.ok(registered.includes(`::subtitle_translator_${name},`), name);
});

test("names lose what MYLE adds to them, and the best track is taken unless one is picked", () => {
  assert.equal(nameOf("C:\\Videos\\MYLE Output\\Film.clean.2.greek.mkv"), "Film");
  assert.equal(nameOf("C:\\Videos\\Mr. Clean.mkv"), "Mr. Clean");
  const tracks = view({ video: video({ tracks: [text, { ...text, index: 4, format: null }, { ...text, index: 5 }], selected: 3 }) });
  assert.deepEqual([trackOf(tracks, null)?.index, trackOf(tracks, 5)?.index, trackOf(tracks, 4)], [3, 5, null]);
});
