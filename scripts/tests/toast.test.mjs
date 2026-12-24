import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { transpileModule, ScriptTarget, ModuleKind } from "typescript";
import { compileModule } from "svelte/compiler";

const file = new URL("../../frontend/lib/toast.svelte.ts", import.meta.url);
const source = transpileModule(readFileSync(file, "utf8"), { compilerOptions: { target: ScriptTarget.ESNext, module: ModuleKind.ESNext } }).outputText;
const code = compileModule(source, { filename: "toast.svelte.js", generate: "client" }).js.code
  .replace(/(from |import )(["'])(svelte[^"']*)\2/g, (_, word, quote, name) => `${word}${quote}${import.meta.resolve(name)}${quote}`);
const { toast } = await import(`data:text/javascript;base64,${Buffer.from(code).toString("base64")}`);
const titles = () => toast.visible.map((t) => t.title);
const empty = () => { while (toast.visible.length) toast.dismiss(toast.visible[0].id); };

test("a message goes by itself, but not while it is held", (t) => {
  t.mock.timers.enable({ apis: ["setTimeout", "Date"] });
  toast.info("Read me");
  const { id, life } = toast.visible[0];
  assert.equal(life, 5000);
  t.mock.timers.tick(4000);
  toast.hold(id);
  toast.hold(id);
  t.mock.timers.tick(60_000);
  assert.deepEqual(titles(), ["Read me"]);
  toast.release(id);
  t.mock.timers.tick(999);
  assert.deepEqual(titles(), ["Read me"]);
  t.mock.timers.tick(1);
  assert.deepEqual(titles(), []);
});

test("said again while held, it gets its whole time once let go", (t) => {
  t.mock.timers.enable({ apis: ["setTimeout", "Date"] });
  toast.success("Saved");
  toast.hold(toast.visible[0].id);
  toast.success("Saved");
  t.mock.timers.tick(20_000);
  assert.equal(toast.visible[0].count, 2);
  toast.release(toast.visible[0].id);
  t.mock.timers.tick(4999);
  assert.equal(toast.visible.length, 1);
  t.mock.timers.tick(1);
  assert.equal(toast.visible.length, 0);
});

test("an error stays, and makes room only when others wait", (t) => {
  t.mock.timers.enable({ apis: ["setTimeout", "Date"] });
  toast.error("One");
  toast.error("Two");
  t.mock.timers.tick(60_000);
  assert.deepEqual([titles(), toast.visible[0].life], [["One", "Two"], null]);
  toast.info("Three");
  assert.equal(toast.visible[0].life, 12_000);
  t.mock.timers.tick(12_000);
  assert.deepEqual(titles(), ["Three"]);
  empty();
});
