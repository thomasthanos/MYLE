import assert from "node:assert/strict";
import test from "node:test";
import { warmUp } from "../../frontend/app/warm-up.ts";

const pages = ["a", "owner", "b"].map((id) => ({ id, load: async () => ({ default: id }) }));
const run = (options = {}) => {
  const calls = [];
  const controller = options.controller ?? new AbortController();
  const looks = { a: async () => calls.push("look a"), owner: async () => calls.push("look owner"), b: async () => calls.push("look b") };
  const done = warmUp(
    options.pages ?? pages,
    options.load ?? (async (id) => { calls.push(`code ${id}`); options.onLoad?.(id); }),
    options.isOpenable ?? (() => true),
    controller.signal,
    options.looks ?? looks,
    async () => { calls.push("idle"); },
  );
  return { calls, done };
};

test("every page's code comes first, then what it shows, with a pause before each", async () => {
  const { calls, done } = run();
  await done;
  assert.deepEqual(calls.filter((call) => call !== "idle"), ["code a", "code owner", "code b", "look a", "look owner", "look b"]);
  assert.equal(calls.filter((call) => call === "idle").length, 6);
});

test("a page the user may not open is left alone", async () => {
  const { calls, done } = run({ isOpenable: (id) => id !== "owner" });
  await done;
  assert.ok(!calls.some((call) => call.includes("owner")));
});

test("closing stops it, and one page that fails does not stop the others", async () => {
  const controller = new AbortController();
  const stopped = run({ controller, onLoad: (id) => id === "owner" && controller.abort() });
  await stopped.done;
  assert.deepEqual(stopped.calls.filter((call) => call !== "idle"), ["code a", "code owner"]);

  const looks = { a: async () => { throw new Error("offline"); }, b: async () => { seen.push("b"); } };
  const seen = [];
  await run({ looks, load: async () => { throw new Error("gone"); } }).done;
  assert.deepEqual(seen, ["b"]);
});
