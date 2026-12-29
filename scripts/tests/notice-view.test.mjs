import assert from "node:assert/strict";
import test from "node:test";
import { registerHooks } from "node:module";
const hooks = registerHooks({ resolve: (specifier, context, next) => next(specifier.endsWith("steam-helper/model") ? `${specifier}.ts` : specifier, context) });
const { nameList, noticeView } = await import("../../frontend/notice/view.ts");
hooks.deregister();
const base = { games: 0, titles: [], failed: [], error: null, at: 0, offer: null };

test("a list of names stays short and counts the rest", () => {
  assert.equal(nameList([], 0), "");
  assert.equal(nameList(["A"], 1), "A");
  assert.equal(nameList(["A", "B"], 2), "A and B");
  assert.equal(nameList(["A", "B", "C"], 3), "A, B and C");
  assert.equal(nameList(["A", "B", "C"], 9), "A, B and 7 more");
  assert.equal(nameList(["A", "B", "C", "D"], 4), "A, B and 2 more");
});

test("a backup names its games, and one from an older MYLE still says something", () => {
  const view = noticeView({ ...base, kind: "backedUp", games: 1, titles: ["Hades II"] }, 0);
  assert.deepEqual([view.title, view.text, view.count], ["1 game backed up", "Hades II", 1]);
  assert.equal(noticeView({ ...base, kind: "backedUp", games: 3, titles: undefined }, 0).text, "Copied to your backup folder.");
});

test("a failure says how much was saved, or why nothing ran", () => {
  const some = noticeView({ ...base, kind: "failed", games: 3, failed: ["Hades II"] }, 0);
  assert.deepEqual([some.title, some.text, some.tone], ["3 of 4 games backed up", "Not saved: Hades II.", "bad"]);
  const none = noticeView({ ...base, kind: "failed", error: "G: is not connected" }, 0);
  assert.deepEqual([none.title, none.text, none.count], ["Backup did not run", "G: is not connected", 0]);
});

test("a free game leads with its name and how long it lasts", () => {
  const offer = { game: "PAYDAY 3", endsAt: 90_000, more: 2, label: "Free weekend" };
  const view = noticeView({ ...base, kind: "freeOnSteam", offer }, 0);
  assert.deepEqual([view.title, view.text, view.page], ["PAYDAY 3", "Free weekend · ends in 1d\n2 more games are free", "Steam Game Helper"]);
  assert.equal(noticeView({ ...base, kind: "freeOnSteam", offer: { game: "X", endsAt: null, more: 0 } }, 0).text, "Free on Steam");
});

test("a finished video is told by its name, and one that stopped by what happened", () => {
  const done = noticeView({ ...base, kind: "videoReady", title: "Demon Slayer" }, 0);
  assert.deepEqual([done.page, done.tone, done.title], ["AI Subtitle Translator", "good", "Demon Slayer"]);
  const stopped = noticeView({ ...base, kind: "videoReady", title: "Demon Slayer", error: "The drive is full." }, 0);
  assert.deepEqual([stopped.tone, stopped.text], ["bad", "The drive is full."]);
});
