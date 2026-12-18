import assert from "node:assert/strict";
import test from "node:test";
import { WarmUp } from "../../frontend/app/warm-up.ts";

function harness() {
  const idle = new Set();
  const queue = new WarmUp(work => {
    idle.add(work);
    return () => idle.delete(work);
  });
  async function step() {
    const work = idle.values().next().value;
    idle.delete(work);
    await work?.();
  }
  return { idle, queue, step };
}

test("idle work is prioritized and runs one job at a time", async () => {
  const { idle, queue, step } = harness();
  const called = [];
  let release;
  queue.enqueue("owner", 20, async () => { called.push("owner"); });
  queue.enqueue("uninstall", 1, async () => {
    called.push("uninstall");
    await new Promise(resolve => { release = resolve; });
  });
  const first = step();
  assert.deepEqual(called, ["uninstall"]);
  assert.equal(idle.size, 0);
  release();
  await first;
  await step();
  assert.deepEqual(called, ["uninstall", "owner"]);
});

test("revoked owner work is dropped and active preloads are signalled", async () => {
  const { idle, queue, step } = harness();
  let signal;
  let release;
  queue.enqueue("owner-1", 1, async incoming => {
    signal = incoming;
    await new Promise(resolve => { release = resolve; });
  });
  queue.enqueue("owner-2", 2, async () => assert.fail("revoked module was requested"));
  const first = step();
  queue.remove("owner-1");
  queue.remove("owner-2");
  assert.equal(signal.aborted, true);
  release();
  await first;
  assert.equal(idle.size, 0);
});

test("a successful page is reused, and a failed page does not block the rest", async () => {
  const { idle, queue, step } = harness();
  let calls = 0;
  const work = async () => { calls++; };
  queue.enqueue("failure", 1, async () => { throw new Error("offline"); });
  queue.enqueue("settings", 2, work);
  await step();
  await step();
  queue.enqueue("settings", 1, work);
  assert.equal(calls, 1);
  assert.equal(idle.size, 0);
  queue.enqueue("failure", 1, work);
  queue.close();
  assert.equal(idle.size, 0);
});
