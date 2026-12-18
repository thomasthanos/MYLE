import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const readManifest = (target) => JSON.parse(readFileSync(new URL(
  `../backend/target/${target}/.vite/manifest.json`, import.meta.url,
), "utf8"));

function staticImports(manifest, entry, seen = new Set()) {
  const chunk = manifest[entry];
  assert.ok(chunk, `Missing manifest entry ${entry}`);
  if (seen.has(chunk.file)) return seen;
  seen.add(chunk.file);
  for (const dependency of chunk.imports ?? []) staticImports(manifest, dependency, seen);
  return seen;
}

function requireLazy(manifest, name, parents) {
  const chunk = manifest[name];
  assert.equal(chunk?.isDynamicEntry, true, `Expected a lazy entry for ${name}`);
  for (const parent of parents) {
    assert.ok(!staticImports(manifest, parent).has(chunk.file), `${parent} statically includes ${name}`);
  }
}

const desktop = readManifest("web");
const mobile = readManifest("web-mobile");
const page = (name) => `app/pages/${name}.svelte`;
const ownerPages = [
  "github-releases/GithubReleases",
  "project-backups/ProjectBackups",
  "steam-automation/SteamAutomation",
  "subtitle-translator/SubtitleTranslator",
].map(page);
const optionalPages = [
  "password-manager/PasswordManager",
  "game-saves/GameSaves",
  "discord-quests/DiscordQuests",
].map(page);
const cleaner = page("system-cleaner/SystemCleaner");
const publicParents = Object.keys(desktop).filter(key => key.startsWith("app/pages/")
  && key.endsWith(".svelte") && desktop[key].isDynamicEntry && !ownerPages.includes(key));

for (const name of ownerPages) requireLazy(desktop, name, ["index.html", "splash.html", ...publicParents]);
for (const name of optionalPages) {
  requireLazy(desktop, name, ["index.html", "splash.html", ...publicParents.filter(parent => parent !== name)]);
}
for (const panel of [page("system-cleaner/SoftwareHealth"), page("disk-analyzer/DiskAnalyzer")]) {
  requireLazy(desktop, panel, ["index.html", cleaner]);
}
for (const panel of [page("uninstall-apps/UninstallHistory"), page("uninstall-apps/InstallMonitor")]) {
  requireLazy(desktop, panel, ["index.html", page("uninstall-apps/UninstallApps")]);
}
requireLazy(mobile, "mobile/SettingsSheet.svelte", ["mobile.html"]);
const scanner = Object.keys(mobile).find(key => key.includes("@tauri-apps/plugin-barcode-scanner/"));
assert.ok(scanner, "Missing barcode scanner entry");
requireLazy(mobile, scanner, ["mobile.html"]);
console.log("Verified desktop feature and owner boundaries, Cleaner tabs and mobile Settings/scanner chunks.");
