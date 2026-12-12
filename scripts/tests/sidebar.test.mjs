import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { canOpen, isSidebarToggle, nextFocus, pageForShortcut, sections, shortcutOf, tooltipPosition } from "../../frontend/lib/sidebar.ts";
// The registry's order and groups (frontend/app/pages/registry.ts).
const registry = readFileSync(new URL("../../frontend/app/pages/registry.ts", import.meta.url), "utf8");
const all = [...registry.matchAll(/\{ id: "([a-z-]+)",\s+label: "[^"]+",\s+group: "([a-z]+)",([^\n]*)/g)].map(
  ([, id, group, rest]) => ({ id, group, ownerOnly: rest.includes("ownerOnly: true"), numbered: !rest.includes("numbered: false"), lazy: false }),
);
for (const page of all) {
  const entry = registry.slice(registry.indexOf(`id: "${page.id}"`)).split(/\n {2}\{ id:|\n\] as const/)[0];
  page.lazy = entry.includes("load: () => import(");
}
const everyone = all.filter((page) => !page.ownerOnly);
const keys = (key, extra = {}) => ({ key, ctrlKey: true, shiftKey: false, altKey: false, metaKey: false, ...extra });
test("the registry lists every page once, grouped", () => {
  assert.equal(all.length, 17);
  assert.equal(new Set(all.map((page) => page.id)).size, all.length);
  assert.equal(all[0].id, "install-apps", "the page the app opens on comes first");
  assert.ok(all.every((page) => page.lazy), "only the selected launch destination should load its page module");
  assert.deepEqual(
    sections(all).map((section) => [section.group, section.pages.map((page) => page.id)]),
    [
      ["apps", ["install-apps", "uninstall-apps", "creative-hub", "spotify-hub", "auto-clicker", "steam-helper", "discord-quests"]],
      ["data", ["password-manager", "game-saves"]],
      ["system", ["windows-optimization", "system-cleaner", "system-maintenance"]],
      ["owner", ["project-backups", "github-releases", "steam-automation", "subtitle-translator"]],
    ],
  );
  assert.deepEqual(all.filter((page) => page.group === "bottom").map((page) => page.id), ["settings"]);
});
test("Auto Clicker and Steam Game Helper are available to everyone with sequential shortcuts", () => {
  assert.ok(everyone.some((page) => page.id === "auto-clicker"));
  assert.equal(shortcutOf(everyone, "auto-clicker"), "Ctrl+4");
  assert.ok(everyone.some((page) => page.id === "steam-helper"));
  assert.equal(shortcutOf(everyone, "steam-helper"), "Ctrl+5");
});
test("Discord Quests follows the local setting for owners and other users", () => {
  const quests = all.find((page) => page.id === "discord-quests");
  assert.ok(quests, "Discord Quests has a sidebar entry");
  for (const owner of [false, true]) {
    assert.equal(canOpen(quests, owner, false), false);
    assert.equal(canOpen(quests, owner, true), true);
  }
  assert.equal(shortcutOf(all, quests.id), null);
  assert.equal(canOpen(all.find((page) => page.id === "project-backups"), false, true), false);
});
test("the owner-only pages are their own group, loaded only when opened", () => {
  const owner = all.filter((page) => page.ownerOnly);
  assert.deepEqual(owner.map((page) => page.id).sort(), ["github-releases", "project-backups", "steam-automation", "subtitle-translator"]);
  for (const page of owner) {
    assert.equal(page.group, "owner", page.id);
    assert.ok(page.lazy, `${page.id} is not loaded lazily`);
  }
  assert.ok(all.filter((page) => page.group === "owner").every((page) => page.ownerOnly));
  // Nothing imports them eagerly.
  assert.ok(!/^import (GithubReleases|ProjectBackups|SteamHelper|SteamAutomation|SubtitleTranslator) from/m.test(registry));
  // Everyone else never sees the group.
  assert.ok(!sections(everyone).some((section) => section.group === "owner"));
});
test("numbered shortcuts follow the sidebar order and Ctrl+comma stays available", () => {
  assert.equal(shortcutOf(everyone, "install-apps"), "Ctrl+1");
  assert.equal(shortcutOf(everyone, "uninstall-apps"), null);
  assert.equal(pageForShortcut(everyone, keys("1")).id, "install-apps");
  assert.equal(pageForShortcut(everyone, keys(",")).id, "settings");
  // The same numbers for everyone: the owner's pages come after.
  for (const page of everyone) {
    if (page.group !== "bottom") assert.equal(shortcutOf(all, page.id), shortcutOf(everyone, page.id));
  }
  // Disk Analyzer lives in System Cleaner; Maintenance is the tenth page (Ctrl+0).
  assert.equal(pageForShortcut(everyone, keys("8")).id, "windows-optimization");
  assert.equal(pageForShortcut(everyone, keys("9")).id, "system-cleaner");
  assert.equal(pageForShortcut(everyone, keys("0")).id, "system-maintenance");
  assert.equal(shortcutOf(everyone, "disk-analyzer"), null);
  assert.equal(pageForShortcut(all, keys("0")).id, "system-maintenance");
  // Not a shortcut.
  assert.equal(pageForShortcut(everyone, keys("1", { shiftKey: true })), undefined);
  assert.equal(pageForShortcut(all, keys("1", { ctrlKey: false })), undefined);
  assert.equal(pageForShortcut(all, keys("b")), undefined);
});
test("Ctrl+period opens Settings, including when matching its physical key", () => {
  assert.equal(pageForShortcut(everyone, keys("."))?.id, "settings");
  assert.equal(pageForShortcut(everyone, keys(".", { code: "Period" }))?.id, "settings");
  assert.equal(pageForShortcut(everyone, keys(",", { code: "Comma" }))?.id, "settings");
  assert.equal(shortcutOf(everyone, "settings"), "Ctrl+.");
});
test("Ctrl+Shift+1..3 open the owner pages only when available", () => {
  assert.equal(pageForShortcut(all, keys("1", { code: "Digit1", shiftKey: true }))?.id, "project-backups");
  assert.equal(shortcutOf(all, "project-backups"), "Ctrl+Shift+1");
  assert.equal(pageForShortcut(all, keys("2", { code: "Digit2", shiftKey: true }))?.id, "github-releases");
  assert.equal(shortcutOf(all, "github-releases"), "Ctrl+Shift+2");
  assert.equal(pageForShortcut(all, keys("3", { code: "Digit3", shiftKey: true }))?.id, "steam-automation");
  assert.equal(shortcutOf(all, "steam-automation"), "Ctrl+Shift+3");
  assert.equal(shortcutOf(all, "subtitle-translator"), null);

  assert.equal(pageForShortcut(everyone, keys("1", { code: "Digit1", shiftKey: true })), undefined);
  assert.equal(pageForShortcut(everyone, keys("2", { code: "Digit2", shiftKey: true })), undefined);
  assert.equal(pageForShortcut(everyone, keys("3", { code: "Digit3", shiftKey: true })), undefined);
  assert.equal(shortcutOf(everyone, "project-backups"), null);
  assert.equal(shortcutOf(everyone, "github-releases"), null);
  assert.equal(shortcutOf(everyone, "steam-automation"), null);
});
test("sidebar toggle accepts the B key in Latin and Greek keyboard layouts", () => {
  for (const [key, code] of [["b", "KeyB"], ["B", "KeyB"], ["β", "KeyB"], ["Β", "KeyB"]]) {
    assert.equal(isSidebarToggle(keys(key, { code })), true, `${key} / ${code}`);
  }
  assert.equal(isSidebarToggle(keys("b")), true, "fallback when key codes are unavailable");
  assert.equal(isSidebarToggle(keys("β", { code: "KeyV" })), false);
  for (const modifier of ["shiftKey", "altKey", "metaKey"]) {
    assert.equal(isSidebarToggle(keys("b", { code: "KeyB", [modifier]: true })), false);
    assert.equal(pageForShortcut(all, keys(".", { code: "Period", [modifier]: true })), undefined);
    assert.equal(pageForShortcut(all, keys("0", { code: "Digit0", [modifier]: true })), undefined);
  }
  assert.equal(isSidebarToggle(keys("b", { code: "KeyB", ctrlKey: false })), false);
});
test("arrow keys move through the sidebar and wrap", () => {
  assert.equal(nextFocus(0, 5, "ArrowDown"), 1);
  assert.equal(nextFocus(4, 5, "ArrowDown"), 0);
  assert.equal(nextFocus(0, 5, "ArrowUp"), 4);
  assert.equal(nextFocus(-1, 5, "ArrowDown"), 0);
  assert.equal(nextFocus(-1, 5, "ArrowUp"), 4);
  assert.equal(nextFocus(2, 5, "Home"), 0);
  assert.equal(nextFocus(2, 5, "End"), 4);
  assert.equal(nextFocus(2, 5, "Enter"), null);
  assert.equal(nextFocus(0, 0, "ArrowDown"), null);
});
test("sidebar tooltip leaves space for its shadow at the bottom and points into the button", () => {
  const position = tooltipPosition(673, 76, 720);
  assert.ok(position, "the tooltip must use a viewport-aware position");
  assert.ok(position.top + 76 <= 688, "32px remain for the shadow and window edge");
  const arrowY = position.top + position.arrow;
  assert.ok(arrowY >= 653 && arrowY <= 693, "the arrow still touches the 40px button");
  assert.ok(position.arrow >= 18 && position.arrow <= 58, "the arrow avoids the rounded corners");
});
test("tooltip placement adapts to taller content and keeps middle tooltips centred", () => {
  const middle = tooltipPosition(300, 100, 720);
  assert.deepEqual(middle, { top: 250, arrow: 50 });
  const tall = tooltipPosition(660, 164, 720);
  assert.ok(tall && tall.top + 164 <= 688);
  assert.equal(tall.top + tall.arrow, 660);
  const nearTop = tooltipPosition(50, 104, 720);
  assert.ok(nearTop && nearTop.top >= 32);
});
