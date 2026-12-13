import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const workflow = readFileSync(new URL("../../.github/workflows/release.yml", import.meta.url), "utf8");

test("arguments splatted to gh stay a list when there is only one of them", () => {
  const splatted = new Set([...workflow.matchAll(/^\s+gh release .*$/gm)]
    .flatMap(([line]) => [...line.matchAll(/ @(\w+)/g)].map(([, name]) => name)));
  assert.deepEqual([...splatted].sort(), ["body", "edit"]);
  for (const name of splatted) {
    // `$x = if (…) { @("--one") }` is a string, not a list of one: 13.0.7 was never published to GitHub.
    assert.match(workflow, new RegExp(`^\\s+\\$${name} = @\\(if `, "m"), `$${name} is built with @( )`);
  }
});
