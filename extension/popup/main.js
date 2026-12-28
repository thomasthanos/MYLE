// The popup's tabs and keys, and its start.

const TABS = { logins: loadLogins, vault: loadVault, generator: loadGenerator, codes: loadCodes };
/** The tab on screen; `settings` is a screen of its own, over any of them. */
let tab = "logins";

function showTab(next) {
  const inSettings = next === "settings";
  if (!inSettings) tab = next;
  ui.gear.setAttribute("aria-pressed", String(inSettings));
  ui.gear.classList.toggle("on", inSettings);
  for (const name of Object.keys(TABS)) {
    const node = byId(`tab-${name}`);
    const on = !inSettings && name === next;
    node.setAttribute("aria-selected", String(on));
    if (on || (inSettings && name === tab)) node.removeAttribute("tabindex");
    else node.setAttribute("tabindex", "-1");
  }
  ui.content.setAttribute("aria-labelledby", inSettings ? "gear" : `tab-${next}`);
  return inSettings ? loadSettings() : TABS[next]();
}

/** Reads the current page and the desktop connection again. */
async function refresh() {
  await Promise.all([refreshStatus(), showTab(tab)]);
}

function onTabKey(event) {
  const names = Object.keys(TABS);
  const at = names.findIndex((name) => byId(`tab-${name}`) === document.activeElement);
  const to = { ArrowRight: at + 1, ArrowLeft: at - 1, Home: 0, End: names.length - 1 }[event.key];
  if (at < 0 || to === undefined) return;
  event.preventDefault();
  const name = names[(to + names.length) % names.length];
  void showTab(name);
  byId(`tab-${name}`).focus();
}

function onPageKey(event) {
  if (event.key === "/" && !ui.searchRow.hidden && document.activeElement !== ui.search) {
    event.preventDefault();
    ui.search.focus();
  }
}

function start() {
  void Promise.resolve(ext.storage.local.get("theme")).then((found) => wearTheme(found?.theme), () => {});
  ui.search.addEventListener("input", filter);
  ui.search.addEventListener("keydown", onSearchKey);
  ui.clearSearch.addEventListener("click", clearSearch);
  ui.content.addEventListener("keydown", onListKey);
  document.addEventListener("keydown", onPageKey);
  ui.open.addEventListener("click", () => void openApp(ui.open));
  ui.gear.addEventListener("click", () => void showTab(ui.gear.getAttribute("aria-pressed") === "true" ? tab : "settings"));
  ui.chip.addEventListener("click", () => {
    if (chipFor(status, oldApp).action) void openApp(ui.chip);
  });
  for (const name of Object.keys(TABS)) {
    byId(`tab-${name}`).addEventListener("click", () => void showTab(name));
    byId(`tab-${name}`).addEventListener("keydown", onTabKey);
  }
  document.addEventListener("pointerover", onPointerOver);
  document.addEventListener("pointerdown", hideTooltip);
  document.addEventListener("scroll", hideTooltip, true);
  ui.version.textContent = `Extension ${ext.runtime.getManifest().version}`;
  renderChip();
  // MYLE's state and the tab's logins are asked for side by side.
  void refresh();
}

start();
