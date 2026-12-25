// The Android version the plugins are built against: `node --test scripts/tests/`.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { COMPILE_SDK, patchBuild } from "../android-sdk.mjs";

const template = `buildscript {
    dependencies {
        classpath("com.android.tools.build:gradle:9.5.2")
    }
}

tasks.register("clean").configure {
    delete("build")
}

`;

test("the root build file gets the rule once, and keeps what it had", () => {
  const once = patchBuild(template);
  assert.ok(once.startsWith(template.trimEnd()));
  assert.match(once, new RegExp(`library\\.compileSdk = ${COMPILE_SDK}`));
  assert.equal(patchBuild(once), once);
});

test("another file is refused", () => {
  assert.throws(() => patchBuild("android { compileSdk = 34 }"), /root build\.gradle\.kts/);
});

test("the phone build runs it before the APK is built", async () => {
  const workflow = await readFile(new URL("../../.github/workflows/mobile.yml", import.meta.url), "utf8");
  const [init, sdk, build] = ["tauri android init", "node scripts/android-sdk.mjs", "tauri android build"].map((s) => workflow.indexOf(s));
  assert.ok(init > 0 && init < sdk && sdk < build);
});
