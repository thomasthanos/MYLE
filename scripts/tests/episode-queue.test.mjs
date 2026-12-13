import assert from "node:assert/strict";
import test from "node:test";
import { dropFinished, enhanceQueue, unfinished } from "../../frontend/app/pages/subtitle-translator/episode-queue.ts";

const episode = (stage, enhanced) => ({ stage, enhanced });

test("a folder opens with only the episodes that have something left to make", () => {
  const episodes = [episode("done", true), episode("done", false), episode("pending", true), episode("failed", false)];
  assert.deepEqual([...unfinished(episodes)], [1, 2, 3]);
});

test("an episode leaves the selection once, when it gets finished", () => {
  const before = [episode("done", false), episode("done", false), episode("done", true)];
  const now = [episode("done", true), episode("done", false), episode("done", true)];
  // The last one was finished already and checked by hand: it stays checked.
  assert.deepEqual([...dropFinished(new Set([0, 1, 2]), before, now)], [1, 2]);
  const same = new Set([1, 2]);
  assert.equal(dropFinished(same, now, now), same);
});

test("episodes that are enhanced already are left out of the next run", () => {
  const episodes = [true, false, false, true].map((enhanced) => ({ enhanced }));
  assert.deepEqual(enhanceQueue(episodes, new Set([3, 2, 1, 0])), [1, 2]);
  assert.deepEqual(enhanceQueue(episodes, [2]), [2]);
  // Checking only enhanced episodes enhances them again.
  assert.deepEqual(enhanceQueue(episodes, [3, 0]), [0, 3]);
  assert.deepEqual(enhanceQueue(episodes, []), []);
});
