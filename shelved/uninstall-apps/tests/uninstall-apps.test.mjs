import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const source = (path) => readFileSync(new URL("../../" + path, import.meta.url), "utf8");

test("the cleanup request sends opaque finding IDs and the preview's ID", () => {
  const api = source("frontend/app/pages/uninstall-apps/api.ts");
  assert.match(api, /"uninstall_apply", \{ previewId, findingIds \}/);
  assert.match(api, /"uninstall_apply_automatic", \{ previewId, onProgress: channel\(onProgress\) \}/);
  assert.match(api, /"uninstall_restore", \{ changeId \}/);
});

test("opening an installation folder sends only the selected app's ID", () => {
  const api = source("frontend/app/pages/uninstall-apps/api.ts");
  assert.match(api, /"uninstall_open_folder", \{ appId \}/);
});

test("the app's details can check registered kernel drivers using only its ID", () => {
  const api = source("frontend/app/pages/uninstall-apps/api.ts");
  const view = source("frontend/app/pages/uninstall-apps/UninstallApps.svelte");
  assert.match(api, /"uninstall_registered_drivers", \{ appId \}/);
  assert.match(view, /<KernelDrivers appId=\{selectedApp.id\}/);
  assert.match(source("backend/src/lib.rs"), /uninstall::uninstall_registered_drivers,/);
});

test("Steam apps use the Windows app list and the same confirmed uninstall queue", () => {
  const view = source("frontend/app/pages/uninstall-apps/UninstallApps.svelte");
  const api = source("frontend/app/pages/uninstall-apps/api.ts");
  assert.doesNotMatch(view, /setCategory\("steam"\)|openSteamGame/);
  assert.match(view, /\(app\.kind === "store"\) === \(category === "microsoft"\)/);
  assert.match(api, /"uninstall_start", \{ appId, localRemoval, steamEntryOnly,/);
  assert.match(api, /"uninstall_batch", \{ appIds, localRemovals, steamEntries,/);
});

test("the Uninstall Apps backend commands are reachable through Tauri", () => {
  const backend = source("backend/src/lib.rs");
  for (const command of ["list", "sizes", "icon", "open_folder", "create_restore_point", "start", "preview", "preview_all", "apply", "apply_automatic", "history", "restore", "batch", "monitor_start", "monitor_stop"]) {
    assert.match(backend, new RegExp("uninstall::(?:monitor::)?uninstall_" + command + ","));
  }
});

test("every uninstall opens the confirmation dialog with its question and both remembered choices", () => {
  const dialog = source("frontend/app/pages/uninstall-apps/ConfirmUninstall.svelte");
  const options = source("frontend/app/pages/uninstall-apps/options.ts");
  const view = source("frontend/app/pages/uninstall-apps/UninstallApps.svelte");
  assert.match(dialog, /"Uninstall the selected program\?"/);
  assert.match(dialog, /`Uninstall the selected \$\{count\} programs\?`/);
  assert.match(dialog, /Create a restore point before uninstall/);
  assert.match(dialog, /Automatically remove residual files/);
  assert.match(dialog, /\{@attach portal\}/);
  assert.match(dialog, /\{@attach dialogFocus\}/);
  assert.match(dialog, /event\.key !== "Escape"/);
  assert.match(dialog, /<InstalledIcon \{app\} \/>/);
  assert.match(dialog, /class="btn danger"/);
  assert.match(options, /readFlag\("myle\.uninstall\.restorePoint", false\)/);
  assert.match(options, /readFlag\("myle\.uninstall\.autoClean", true\)/);
  assert.match(options, /writeFlag\("myle\.uninstall\.restorePoint", options\.restorePoint\)/);
  assert.match(options, /writeFlag\("myle\.uninstall\.autoClean", options\.autoCleanup\)/);
  // The trash button and "Uninstall selected (N)" both open the dialog with the remembered choices.
  assert.match(view, /feature\.start\(app, savedUninstallOptions\(\)\)/);
  assert.match(view, /feature\.batch\(savedUninstallOptions\(\)\)/);
  assert.match(view, /Uninstall selected \(\{uninstallCount\}\)/);
  assert.match(view, /<ConfirmUninstall request=\{confirming\}/);
});

test("a failed restore point asks through MYLE's confirmation before any uninstaller runs", () => {
  const view = source("frontend/app/pages/uninstall-apps/UninstallApps.svelte");
  assert.match(view, /title: "Restore point failed"/);
  assert.match(view, /confirmLabel: "Continue without it",\s*danger: true/);
});

test("review findings start unchecked and are grouped by kind", () => {
  const review = source("frontend/app/pages/uninstall-apps/LeftoverReview.svelte");
  const state = source("frontend/app/pages/uninstall-apps/state.svelte.ts");
  assert.doesNotMatch(review, /checked=\{true\}|selected = findings\.map/);
  assert.match(review, /checked=\{selected\.has\(finding\.id\)\}/);
  for (const label of ["Cache", "Files and folders", "Registry", "Services & drivers", "Scheduled tasks", "Firewall", "Very good", "Good", "Questionable", "Needs administrator", "Open location"]) {
    assert.ok(review.includes(`"${label}"`) || review.includes(`>${label}<`) || review.includes(`> ${label}<`), label);
  }
  assert.match(review, /Remove selected \(\{feature\.selected\.length\}\)/);
  assert.match(state, /#showPreview\(preview: Preview\) \{\s*this\.preview = preview;\s*this\.selected = \[\];/);
  assert.match(review, /role="dialog"/);
  assert.match(review, /\{@attach portal\}/);
  assert.doesNotMatch(source("frontend/app/pages/uninstall-apps/UninstallApps.svelte"), /kind: "review"/);
  // Thousands of rows are never drawn at once, and why an item is listed can be read without a mouse.
  assert.match(review, /section\.findings\.slice\(0, limit\)/);
  assert.match(review, /aria-expanded=\{explained\.has\(finding\.id\)\}/);
  // "Open location" uses MYLE's shared reveal command, which refuses network paths.
  assert.match(source("frontend/app/pages/uninstall-apps/api.ts"), /"cleaner_health_reveal", \{ path \}/);
  assert.match(source("backend/src/lib.rs"), /cleaner::health::cleaner_health_reveal,/);
});

test("Force uninstall is offered only for apps with canForce and asks first", () => {
  const view = source("frontend/app/pages/uninstall-apps/UninstallApps.svelte");
  const state = source("frontend/app/pages/uninstall-apps/state.svelte.ts");
  const api = source("frontend/app/pages/uninstall-apps/api.ts");
  const row = view.slice(view.indexOf("{#snippet appRow"));
  const menu = row.slice(row.indexOf("{:else if app.canForce}"), row.indexOf("{:else if app.canReviewStale}"));
  assert.match(menu, /Force uninstall/);
  assert.equal(row.split("Force uninstall").length - 1, 1, "the row offers it in the canForce menu only");
  assert.match(view, /\{#if selectedApp\.canForce && !selectedApp\.protected && !selectedApp\.component\}/);
  assert.match(state, /if \(this\.locked \|\| !app\.canForce\) return false;/);
  assert.match(state, /confirmLabel: "Force uninstall", danger: true/);
  assert.match(api, /"uninstall_start", \{ appId, localRemoval, steamEntryOnly, autoCleanup, force, onEvent: channel\(onEvent\) \}/);
});

test("the table shows plain sizes, short dates, and a finished run's toast", () => {
  const view = source("frontend/app/pages/uninstall-apps/UninstallApps.svelte");
  const sizeLabel = view.slice(view.indexOf("function sizeLabel"), view.indexOf("function sizeDetail"));
  assert.doesNotMatch(sizeLabel, /≈/);
  assert.match(view, /dateStyle: "short"/);
  assert.match(view, /toast\.success\(`Uninstalled \$\{removed\.length\} \$\{removed\.length === 1 \? "app" : "apps"\}/);
});

test("rows and failed uninstall jobs do not redirect to Windows Settings", () => {
  const view = source("frontend/app/pages/uninstall-apps/UninstallApps.svelte");
  const history = source("frontend/app/pages/uninstall-apps/UninstallHistory.svelte");
  assert.doesNotMatch(view.slice(view.indexOf("{#snippet appRow")), /feature\.open\("installed"\)/);
  assert.doesNotMatch(history, /feature\.open\("installed"\)/);
  assert.match(source("backend/src/main.rs"), /run_uninstall_vendor_helper\(\)/);
});
