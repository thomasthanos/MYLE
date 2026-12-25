// Sizes, times and downloads as every page writes them. `node --test scripts/tests/`.
import assert from "node:assert/strict";
import { registerHooks } from "node:module";
import test from "node:test";

const lib = new URL("../../frontend/lib/", import.meta.url);
const hooks = registerHooks({
  resolve(specifier, context, next) {
    return next(context.parentURL?.startsWith(lib.href) && specifier.startsWith("./") ? specifier + ".ts" : specifier, context);
  },
});
const { ago, formatAmount, formatBytes, formatClock, formatDuration, formatLeft, formatRelative, formatRemaining, formatTransfer } = await import(new URL("format.ts", lib));
hooks.deregister();

const MINUTE = 60_000, HOUR = 60 * MINUTE, DAY = 24 * HOUR;

test("how long ago reads right inside a sentence, and by itself", () => {
  const before = (ms) => Date.now() - ms;
  assert.equal(ago(before(5_000)), "just now");
  assert.equal(ago(before(-20_000)), "just now", "another device's clock is a little ahead");
  assert.equal(ago(before(MINUTE)), "1 minute ago");
  assert.equal(ago(before(5 * MINUTE)), "5 minutes ago");
  assert.equal(ago(before(3 * HOUR)), "3 hours ago");
  assert.equal(ago(before(DAY)), "yesterday");
  assert.equal(ago(before(4 * DAY)), "4 days ago");
  assert.match(ago(before(60 * DAY)), /\d{4}/, "a date after a month");
  assert.equal(ago(null), "never");
  assert.equal(ago("not a date"), "at an unknown time");
  assert.equal(ago(before(5 * MINUTE) / 1000), "5 minutes ago", "seconds are taken too");
  assert.equal(formatRelative(before(5_000)), "Just now");
  assert.equal(formatRelative(before(DAY)), "Yesterday");
  assert.equal(formatRelative(null), "Never");
});

test("how long something took names two units at most", () => {
  assert.deepEqual([0, 42.4, 60, 185, 3_600, 7_830].map(formatDuration), ["0s", "42s", "1m", "3m 5s", "1h", "2h 10m"]);
});

test("a place in a video is written like a clock", () => {
  assert.deepEqual([0, 5.9, 761, 3_661].map(formatClock), ["0:00", "0:05", "12:41", "1:01:01"]);
});

test("a download says how much, how fast and how long, and only what it knows", () => {
  const MB = 1024 * 1024, KB = 1024;
  assert.equal(formatTransfer({ downloaded: 0, total: MB, perSecond: null }), "0 B of 1.0 MB");
  assert.equal(formatTransfer({ downloaded: 512 * KB, total: MB, perSecond: 128 * KB }), "512 KB of 1.0 MB · 128 KB/s · 4 s left");
  assert.equal(formatTransfer({ downloaded: 512 * KB, total: null, perSecond: 128 * KB }), "512 KB · 128 KB/s");
  assert.equal(formatTransfer({ downloaded: MB, total: MB, perSecond: 128 * KB }), "1.0 MB of 1.0 MB · 128 KB/s");
  // A card has them apart: the time beside the percentage, the rest under it.
  const known = { downloaded: 512 * KB, total: MB, perSecond: 128 * KB };
  assert.deepEqual([formatAmount(known), formatRemaining(known)], ["512 KB of 1.0 MB · 128 KB/s", "4 s left"]);
  assert.deepEqual([{ ...known, perSecond: null }, { ...known, total: null }, { ...known, downloaded: MB }].map(formatRemaining), ["", "", ""]);
  assert.equal(formatLeft(0.2), "1 s left");
  assert.equal(formatLeft(61), "2 min left");
});

test("sizes keep one decimal until it stops mattering", () => {
  assert.deepEqual([0, 900, 1536, 150 * 1024 ** 2, 1.25 * 1024 ** 3].map((bytes) => formatBytes(bytes)), ["0 B", "900 B", "1.5 KB", "150 MB", "1.3 GB"]);
});
