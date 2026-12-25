// The setup check in CI presses the uninstaller's own controls by name:
// `node --test scripts/tests/`.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

const read = (path) => readFile(new URL(`../../${path}`, import.meta.url), "utf8");

test("every control the setup check presses is in the uninstaller", async () => {
  const [script, page] = await Promise.all([read("scripts/smoke-test-setup.ps1"), read("frontend/installer/Uninstall.svelte")]);
  const pressed = [...script.matchAll(/Press-UninstallControl \$window "([^"]+)"/g)].map((match) => match[1]);
  assert.ok(pressed.length >= 4, "the check still presses the uninstaller's controls");
  for (const name of pressed) assert.ok(page.includes(`>${name}<`), `"${name}" is not in Uninstall.svelte`);
});
