// Builds every plugin of MYLE Passwords against the Android version Tauri
// asks for (.github/workflows/mobile.yml, after `tauri android init`).
// Tauri's own library refuses anything built against an older one, and the
// biometrics plugin still names 34. Only what the code is compiled against:
// the phones the app runs on (minSdk) stay the same.
//   node scripts/android-sdk.mjs backend/mobile/gen/android/build.gradle.kts
import { readFile, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";

/** What Tauri's Android library asks of everything that uses it. */
export const COMPILE_SDK = 36;

const MARK = "// MYLE: one compileSdk for every plugin";

const RULE = `
${MARK}
subprojects {
    pluginManager.withPlugin("com.android.library") {
        extensions.configure<com.android.build.api.variant.LibraryAndroidComponentsExtension>("androidComponents") {
            finalizeDsl { library ->
                if ((library.compileSdk ?: 0) < ${COMPILE_SDK}) library.compileSdk = ${COMPILE_SDK}
            }
        }
    }
}
`;

/** The project's root build file with the rule at its end, once. */
export function patchBuild(text) {
  if (text.includes(MARK)) return text;
  if (!text.includes("com.android.tools.build:gradle")) throw new Error("This is not the Android project's root build.gradle.kts.");
  return `${text.trimEnd()}\n${RULE}`;
}

async function main(file) {
  if (!file) throw new Error("usage: node scripts/android-sdk.mjs <build.gradle.kts>");
  await writeFile(file, patchBuild(await readFile(file, "utf8")));
  console.log(`Every plugin compiles against Android ${COMPILE_SDK} or newer`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main(process.argv[2]).catch((error) => {
    console.error(error.message);
    process.exit(1);
  });
}
