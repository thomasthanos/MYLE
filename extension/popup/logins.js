// The Logins tab: the logins of the page in front, and of the sign-in frames inside it.

/** The list's rows, in keyboard navigation order, and the groups they stand in. */
let rows = [];
let groups = [];

function hideSearch() {
  ui.searchRow.hidden = true;
  rows = [];
  groups = [];
}

const COPY = {
  username: { label: "Copy the user name", shape: "user" },
  password: { label: "Copy the password", shape: "key" },
  totp: { label: "Copy the 2FA code", shape: "code" },
};

/** A small button that has MYLE copy one field of the login. */
function copyButton(token, login, tabId, field, shape = COPY[field].shape) {
  const { label } = COPY[field];
  const node = iconButton(shape, label);
  node.setAttribute("aria-label", `${label}: ${nameOf(login)}${login.embedded ? ` from ${login.frameSite}` : ""}`);
  const { rest, done } = ticks(node, shape);
  node.addEventListener("click", async () => {
    if (token !== view || isBusy(node)) return;
    rest();
    setBusy(node, true);
    saysGuarded(login);
    const result = await send({ type: "copyTab", tabId, frameId: login.frameId, id: login.id, field, guarded: login.guarded === true });
    if (token !== view) return;
    setBusy(node, false);
    if (result?.ok) {
      done();
      note(copiedText(field));
    } else {
      learn(result);
      note(reasonFor(result?.error) ?? "MYLE could not copy that. Try again in MYLE.", false);
    }
  });
  return node;
}

/** A login's name and user name, and which of the site's hosts it is saved for. */
function textFor(login, sub = login.username || "No user name") {
  const text = el("span", "text", el("b", "", nameOf(login)), el("small", "", login.guarded ? `${sub} · asks first` : sub));
  if (!login.exact && login.site) text.append(el("span", "other", login.site));
  return text;
}

/* Makes `fill` (and the name beside it: the button is where the keyboard goes) have `message` filled in; the popup goes once it is. */
function fills(token, fill, text, item, message) {
  const run = async () => {
    if (token !== view || isBusy(fill)) return;
    setBusy(fill, true);
    fill.textContent = "Filling…";
    saysGuarded(item);
    const result = await send({ ...message, guarded: item.guarded === true });
    if (token !== view) return;
    if (result?.ok && (result.applied || result.filled)) {
      window.close();
      return;
    }
    setBusy(fill, false);
    fill.textContent = "Fill";
    learn(result);
    showFeedback(reasonFor(result?.error) ?? "This could not be filled in. Try the field in the page.");
    fill.focus();
  };
  fill.addEventListener("click", run);
  text.addEventListener("click", run);
  text.classList.add("fills");
}

/** A card or an address, for a form this page (or a frame in it) has. */
function formRow(token, item, form, tabId) {
  const row = el("div", "login");
  row.setAttribute("role", "listitem");
  const text = itemText(item, [item.sub, item.expired ? "expired" : ""].filter(Boolean).join(" · "));
  const fill = button("Fill", "fill");
  fill.setAttribute("aria-label", `Fill ${nameOf(item)} in the form of ${form.site}`);
  fills(token, fill, text, item, { type: "fillForm", tabId, kind: form.kind, site: form.site, id: item.id });
  const actions = el("span", "actions");
  if (item.main) actions.append(copyItemButton(token, item, item.main, `the ${FIELD_NAMES[item.main].toLowerCase()}`));
  actions.append(fill);
  row.append(itemAvatar(item), text, actions);
  return { login: { embedded: form.embedded }, item: row, fill, search: [item.title, item.sub].join(" ").toLowerCase() };
}

function rowFor(token, login, tabId) {
  const name = nameOf(login);
  const item = el("div", "login");
  item.setAttribute("role", "listitem");
  const text = textFor(login);
  setTooltip(text, [name, login.username || "No user name", login.embedded ? `Sign-in frame from ${login.frameSite}` : login.site].filter(Boolean).join("\n"));
  const actions = el("span", "actions");
  const hasPassword = login.hasPassword !== false;
  if (login.username) actions.append(copyButton(token, login, tabId, "username"));
  if (hasPassword) actions.append(copyButton(token, login, tabId, "password"));
  if (login.totp) actions.append(copyButton(token, login, tabId, "totp"));

  let fill = null;
  if (hasPassword || login.username) {
    fill = button("Fill", "fill");
    setTooltip(fill, hasPassword ? "Fill this login in the page (Enter)" : "Fill the user name in the page");
    fill.setAttribute("aria-label", `${hasPassword ? "Fill" : "Fill the user name of"} ${name}${login.embedded ? ` on ${login.frameSite}` : ""}`);
    fills(token, fill, text, login, { type: "fillTab", tabId, frameId: login.frameId, id: login.id });
    actions.append(fill);
  }
  item.append(avatarFor(login), text, actions);
  const search = [login.title, login.username, login.site, login.frameSite].filter(Boolean).join(" ").toLowerCase();
  return { login, item, fill, search };
}

function showList(token, logins, current, forms = []) {
  if (token !== view) return;
  const site = siteOf(current.url);
  const byFrameSite = new Map([["", []]]);
  for (const login of logins) {
    const host = login.embedded ? login.frameSite || "Embedded sign-in" : "";
    if (!byFrameSite.has(host)) byFrameSite.set(host, []);
    byFrameSite.get(host).push(rowFor(token, login, current.id));
  }
  const several = byFrameSite.size + forms.length > 1;
  const sections = [...byFrameSite].filter(([, entries]) => entries.length)
    .map(([host, entries]) => [host ? `Sign-in frame · ${host}` : `Logins for ${site}`, entries, !!host || several]);
  // Whose form it is, when it is a payment company's in this page.
  for (const form of forms) {
    const what = form.kind === "card" ? "Card" : "Address";
    sections.push([form.embedded ? `${what} form of ${form.site}, in this page` : `${what} for this page's form`, form.items.map((item) => formRow(token, item, form, current.id)), true]);
  }
  groups = sections.map(([title, entries, titled]) => {
    const heading = el("h2", "group-title", title);
    heading.setAttribute("tabindex", "-1");
    const list = el("div", "list", ...entries.map((row) => row.item));
    list.setAttribute("role", "list");
    list.setAttribute("aria-label", heading.textContent);
    const section = el("section", "group", ...(titled ? [heading] : []), list);
    return { section, heading, entries };
  });
  rows = groups.flatMap(({ entries }) => entries);
  ui.content.replaceChildren(...groups.map(({ section }) => section));
  ui.search.value = "";
  ui.search.placeholder = `Search ${rows.length} ${forms.length ? "items" : "logins"}`;
  ui.clearSearch.hidden = true;
  ui.searchShortcut.hidden = false;
  const searching = rows.length >= 4;
  ui.searchRow.hidden = !searching;
  announce(`${rows.length} ${forms.length ? "items" : rows.length === 1 ? "login" : "logins"} for ${site}`);
  if (searching) ui.search.focus();
  else if (rows[0].login.embedded) groups[0].heading.focus();
  else focusRow(rows[0]);
}

/** Shows the rows that match every word typed; answers how many are shown. */
function filter() {
  // The Vault tab's search is MYLE's: the list here is only the first of it.
  if (tab === "vault") return searchSoon();
  const words = ui.search.value.toLowerCase().split(/\s+/).filter(Boolean);
  ui.clearSearch.hidden = !ui.search.value;
  ui.searchShortcut.hidden = !!ui.search.value;
  let shown = 0;
  for (const row of rows) {
    row.item.hidden = !words.every((word) => row.search.includes(word));
    if (!row.item.hidden) shown++;
  }
  for (const { section, entries } of groups) section.hidden = entries.every((row) => row.item.hidden);
  if (rows.length) announce(`${shown} of ${rows.length} logins shown`);
  for (const old of [...ui.content.children]) if (old.classList.contains("none")) old.remove();
  if (rows.length && !shown) ui.content.append(el("p", "hint none", "No login matches."));
  return shown;
}

/** The rows still shown, in order. */
function shownRows() {
  return rows.filter((row) => !row.item.hidden);
}

/** The control a row is reached by: its Fill, else its first button. */
function focusRow(row) {
  (row.fill ?? row.item.querySelector?.("button"))?.focus();
}

/* The page in front, when logins can be for it: { current }; else what stands in the way, already on screen (null). */
async function readTab(token) {
  const current = await activeTab();
  if (token !== view) return null;
  const kind = kindOf(current?.url);
  ui.site.textContent = siteOf(current?.url) || "Not a web page";
  if (!Number.isInteger(current?.id) || kind === "other") {
    showState(token, { title: "Not a web page", text: "Open a website's sign-in page to fill in a login.", actions: [] });
    return null;
  }
  if (kind === "insecure") {
    showState(token, errorView("insecure"));
    return null;
  }
  return current;
}

/** The logins of the current tab, or what stands in their way. */
async function loadLogins() {
  const token = ++view;
  showLoading();
  try {
    const current = await readTab(token);
    if (!current) return;
    const answer = await send({ type: "tabLogins", tabId: current.id });
    if (token !== view) return;
    if (!answer?.ok) {
      learn(answer);
      return showState(token, errorView(answer?.error));
    }
    const forms = Array.isArray(answer.forms) ? answer.forms : [];
    if (!answer.logins.length && typeof answer.like === "string" && answer.like) {
      return showState(token, {
        title: "Is this the right website?",
        text: `You are on ${siteOf(current.url)}. Your vault has a login for ${answer.like}, and the two names are easily taken for each other.`, actions: [],
      });
    }
    if (!answer.logins.length && !forms.length) {
      return showState(token, {
        title: "No saved login",
        text: `Nothing is saved for ${siteOf(current.url)} yet. Sign in as usual and MYLE offers to keep it, or add it now.`,
        actions: [["Add a login", "add"]],
      });
    }
    showList(token, answer.logins, current, forms);
  } catch {
    showState(token, { title: "Could not read this tab", text: "Reload the page and try again.", actions: [["Try again", "retry"]] });
  }
}

// --- Its keys -----------------------------------------------------------------------

function onSearchKey(event) {
  if (event.isComposing || event.repeat) return;
  const shown = shownRows();
  const first = shown[0];
  if (event.key === "Enter" && first) {
    event.preventDefault();
    if (shown.length === 1 && first.fill && !first.login.embedded) first.fill.click();
    else focusRow(first);
  } else if (event.key === "ArrowDown" && first) {
    event.preventDefault();
    focusRow(first);
  } else if (event.key === "Escape" && ui.search.value) {
    // The first Esc clears the search; the next closes the popup.
    event.preventDefault();
    clearSearch();
  }
}

function clearSearch() {
  ui.search.value = "";
  filter();
  ui.search.focus();
}

function onListKey(event) {
  if (event.key === "Enter" && event.repeat) {
    event.preventDefault();
    return;
  }
  if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
  const shown = shownRows();
  const at = shown.findIndex((row) => row.item.contains(document.activeElement));
  if (at < 0) return;
  event.preventDefault();
  if (event.key === "Home") return focusRow(shown[0]);
  if (event.key === "End") return focusRow(shown[shown.length - 1]);
  const next = at + (event.key === "ArrowDown" ? 1 : -1);
  if (next < 0 && !ui.searchRow.hidden) return ui.search.focus();
  focusRow(shown[Math.max(0, Math.min(next, shown.length - 1))]);
}
