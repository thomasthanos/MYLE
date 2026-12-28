// The settings of the extension itself, kept by the browser, and the websites MYLE never offers to save logins on, kept in the vault.

const SETTINGS = [
  ["offers", "Offer to save logins and cards", "After you sign in or pay with one that is not in your vault, or change a password.", true],
  ["mark", "MYLE's mark in sign-in fields", "Off, the menu still opens with a click in the field.", true],
  ["count", "Number on the icon", "How many logins you have for the website in front.", true],
  ["guard", "Watch for look-alike websites", "Tells you when a password you type belongs to another website, or a website's name imitates one of yours.", true],
  ["debug", "Debug log", "Writes each passkey step to the page's console (F12). Never a password or a key.", false],
];

function settingRow([key, title, about, usual], kept) {
  const box = document.createElement("input");
  box.type = "checkbox";
  box.className = "switch";
  box.setAttribute("role", "switch");
  box.checked = typeof kept[key] === "boolean" ? kept[key] : usual;
  box.addEventListener("change", () => {
    void ext.storage.local.set({ [key]: box.checked });
    if (key === "debug") note(box.checked ? "Debug log on: reload the page, then open its console (F12)." : "Debug log off.");
  });
  return el("label", "setting", el("span", "", el("b", "", title), el("small", "", about)), box);
}

/** The keys that open the menu in a page, and where the browser lets them be changed. */
async function keysRow() {
  let keys = "";
  try {
    keys = (await ext.commands.getAll()).find((command) => command.name === "open-menu")?.shortcut ?? "";
  } catch {
    // An older browser.
  }
  const shown = keys ? el("span", "keys", ...keys.split("+").map((key) => el("kbd", "", key))) : el("span", "keys", "Not set");
  const row = el("div", "setting", el("span", "", el("b", "", "Open the menu in a page"), el("small", "", "Its logins, passkeys and codes, from the keyboard.")), shown);
  if (ext.commands?.openShortcutSettings || !globalThis.browser) {
    row.append(button("Change…", "secondary", () => {
      if (ext.commands.openShortcutSettings) void ext.commands.openShortcutSettings();
      else void ext.tabs.create({ url: "chrome://extensions/shortcuts" });
    }));
  }
  return row;
}

async function neverSection(token) {
  const answer = await send({ type: "neverList" });
  if (token !== view) return null;
  if (!answer?.ok || !Array.isArray(answer.sites)) {
    if (answer?.error === "unknownType") return null;
    learn(answer);
    return el("p", "hint", answer?.error === "locked" ? "Unlock your vault in MYLE to see the websites it never asks about." : errorView(answer?.error).text);
  }
  if (!answer.sites.length) return el("p", "hint", "None. “Never here” on the card that offers to save a login adds the website.");
  const list = el("div", "list", ...answer.sites.map((site) => {
    const item = el("div", "login short");
    item.setAttribute("role", "listitem");
    item.append(el("span", "text", el("b", "", site)), iconButton("close", `Ask on ${site} again`, async (node) => {
      if (isBusy(node)) return;
      setBusy(node, true);
      const result = await send({ type: "neverRemove", site });
      setBusy(node, false);
      if (!result?.ok) return note(reasonFor(result?.error) ?? "MYLE could not change the list. Try again.", false);
      item.remove();
      note(`MYLE asks on ${site} again.`);
    }));
    return item;
  }));
  list.setAttribute("role", "list");
  list.setAttribute("aria-label", "Websites MYLE never asks about");
  return list;
}

async function loadSettings() {
  const token = ++view;
  hideSearch();
  announce("Settings");
  const [kept, keys] = await Promise.all([
    Promise.resolve(ext.storage.local.get(SETTINGS.map(([key]) => key))).catch(() => ({})), keysRow(),
  ]);
  if (token !== view) return;
  const never = el("div", "");
  ui.content.replaceChildren(el("div", "settings",
    el("div", "group-box", ...SETTINGS.map((setting) => settingRow(setting, kept ?? {})), keys),
    el("h2", "group-title", "Never asks to save on"), never));
  const section = await neverSection(token);
  if (token === view && section) never.replaceWith(section);
}
