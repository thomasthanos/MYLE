import assert from "node:assert/strict";
import test from "node:test";
import { clock, earlierProgress, nextEpisode, percentOf } from "../../frontend/app/pages/subtitle-translator/watched.ts";

const untouched = { resume: 0, duration: 0, watched: false, at: 0, marked: 0 };
const seen = (at) => ({ ...untouched, duration: 1000, watched: true, at, marked: at });
const partly = (at, resume = 500) => ({ ...untouched, resume, duration: 1000, at });

test("Continue goes back to the unfinished episode that was played last", () => {
  assert.equal(nextEpisode([seen(1), partly(2), partly(5), untouched]), 2);
  // Seeing a watched episode again counts too, but not its credits.
  assert.equal(nextEpisode([{ ...seen(1), resume: 300, at: 9 }, partly(2)]), 0);
  assert.equal(nextEpisode([{ ...seen(1), resume: 950, at: 9 }, partly(2)]), 1);
});

test("after a finished episode Continue is the next one not watched", () => {
  assert.equal(nextEpisode([seen(1), seen(7), seen(3), untouched]), 3);
  assert.equal(nextEpisode([untouched, seen(7)]), 0);
  // Taken over together, with the same time: the last of them counts.
  assert.equal(nextEpisode([seen(1), seen(1), untouched]), 2);
});

test("there is no Continue before the first episode or after the last", () => {
  assert.equal(nextEpisode([]), null);
  assert.equal(nextEpisode([untouched, untouched]), null);
  assert.equal(nextEpisode([seen(1), seen(2)]), null);
});

test("earlier progress is read by path, whichever part of it there is", () => {
  assert.deepEqual(earlierProgress({ positions: { a: 4000.4 }, progress: { a: 10, b: 100, c: "x" } }), [
    { path: "a", position: 4000, percent: 10 },
    { path: "b", position: 0, percent: 100 },
    { path: "c", position: 0, percent: 0 },
  ]);
  assert.deepEqual(earlierProgress({}), []);
});

test("times and percentages", () => {
  assert.equal(clock(761_000), "12:41");
  assert.equal(clock(3_661_000), "1:01:01");
  assert.equal(percentOf(50, 0), 0);
  assert.equal(percentOf(50, 200), 25);
});
