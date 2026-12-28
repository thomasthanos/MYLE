// The Vault tab: everything in the vault, found by name; a login's website opened with it filled in; one item looked at, added or changed. A secret never comes here: it shows as dots, and MYLE copies it.

/** Each kind of item: what it is called, and its icon. */
const KINDS = {
  login: ["Login", "key"], card: ["Card", "card"], note: ["Secure note", "note"], identity: ["Identity", "user"], wifi: ["Wi-Fi", "wifi"], license: ["License", "license"],
  sshKey: ["SSH key", "key"],
};
const kindOfItem = (item) => KINDS[item.kind] ?? ["Item", "key"];
const FIELD_NAMES = {
  "card.holder": "Name on card", "card.number": "Card number", "card.expiry": "Expires", "card.cvv": "Security code", "card.pin": "PIN",
  "identity.firstName": "First name", "identity.lastName": "Last name", "identity.email": "Email", "identity.phone": "Phone", "identity.birthday": "Date of birth",
  "identity.company": "Company", "identity.street": "Street", "identity.city": "City", "identity.postcode": "Postcode", "identity.region": "Region",
  "identity.country": "Country", "identity.idNumber": "ID number", "identity.passport": "Passport", "identity.drivingLicense": "Driving license",
  "identity.taxNumber": "Tax number", "identity.socialNumber": "Social security number", "wifi.name": "Network", "wifi.password": "Password", "wifi.security": "Security",
  "license.key": "License key", "license.version": "Version", "license.email": "Registered to", "license.bought": "Bought on", "license.expires": "Expires on",
  "sshKey.public": "Public key", "sshKey.fingerprint": "Fingerprint", "sshKey.private": "Private key",
};
const fieldName = (field) => field.name || FIELD_NAMES[field.id] || "Field";
const DOTS = "••••••••";
/** A pause in the typing before MYLE is asked. */
const SEARCH_PAUSE = 120;

/** The words last searched for, to come back to. */
let vaultQuery = "";
let vaultTimer = null;
let vaultTurn = 0;

/** Its website's icon for a login, the kind's own for the rest. */
function itemAvatar(item) {
  if ((item.kind || "login") === "login") return avatarFor(item);
  return el("span", "avatar glyph", icon(kindOfItem(item)[1]));
}

/** A guarded item: MYLE asks that it is the user, and this waits. */
function saysGuarded(item) {
  if (item.guarded) note("Confirm in MYLE that it is you…");
}

/** A small button that has MYLE copy one of an item's values. */
function copyItemButton(token, item, field, name, shape = "copy") {
  const node = iconButton(shape, `Copy ${name}`);
  node.setAttribute("aria-label", `Copy ${name}: ${nameOf(item)}`);
  const { rest, done } = ticks(node, shape);
  node.addEventListener("click", async () => {
    if (token !== view || isBusy(node)) return;
    rest();
    setBusy(node, true);
    saysGuarded(item);
    const result = await send({ type: "copyItem", id: item.id, field, guarded: item.guarded === true });
    if (token !== view) return;
    setBusy(node, false);
    if (result?.ok) {
      done();
      return note(`Copied ${name} · clears in ${keptFor()}`);
    }
    learn(result);
    note(reasonFor(result?.error) ?? "MYLE could not copy that. Try again in MYLE.", false);
  });
  return node;
}

function itemText(item, sub) {
  const text = el("span", "text", el("b", "", nameOf(item)), el("small", "", [sub, item.guarded ? "asks first" : ""].filter(Boolean).join(" · ")));
  return text;
}

/** Opens a login's website and fills it in there; on its own website already, fills it in here. */
function goButton(token, item, current) {
  const here = item.here && Number.isInteger(current?.id);
  const node = button(here ? "Fill" : "Open", "fill");
  setTooltip(node, here ? "Fill this login in the page" : `Open ${item.site} and fill this login in`);
  node.setAttribute("aria-label", `${here ? "Fill" : "Open the website of"} ${nameOf(item)}`);
  node.addEventListener("click", async () => {
    if (token !== view || isBusy(node)) return;
    setBusy(node, true);
    if (here) saysGuarded(item);
    const result = await send(here ? { type: "fillTab", tabId: current.id, frameId: 0, id: item.id, guarded: item.guarded === true } :
      { type: "openSite", id: item.id, url: item.url, guarded: item.guarded === true });
    if (token !== view) return;
    if (result?.ok) return window.close();
    setBusy(node, false);
    learn(result);
    showFeedback(reasonFor(result?.error) ?? "MYLE could not do that just now. Try again.");
  });
  return node;
}

function itemRow(token, item, current) {
  const row = el("div", "login");
  row.setAttribute("role", "listitem");
  const login = (item.kind || "login") === "login";
  const text = itemText(item, login ? item.username || "No user name" : [kindOfItem(item)[0], item.sub].filter(Boolean).join(" · "));
  text.classList.add("fills");
  setTooltip(text, [nameOf(item), item.site, "Click to see it"].filter(Boolean).join("\n"));
  text.addEventListener("click", () => void loadItem(item.id));
  const actions = el("span", "actions");
  if (login && item.username) actions.append(copyItemButton(token, item, "username", "the user name", "user"));
  if (item.hasPassword) actions.append(copyItemButton(token, item, "password", "the password", "key"));
  if (item.totp) actions.append(copyItemButton(token, item, "totp", "the 2FA code", "code"));
  if (item.main) actions.append(copyItemButton(token, item, item.main, `the ${FIELD_NAMES[item.main].toLowerCase()}`));
  let fill = null;
  if (login && item.url) actions.append(fill = goButton(token, item, current));
  else actions.append(iconButton("next", `Show ${nameOf(item)}`, () => loadItem(item.id)));
  row.append(itemAvatar(item), text, actions);
  return { login: { embedded: false }, item: row, fill, search: "" };
}

/** Fills the list with what goes with the words typed. */
async function searchVault(token) {
  const turn = ++vaultTurn;
  const query = ui.search.value.trim().slice(0, 200);
  vaultQuery = query;
  ui.clearSearch.hidden = !ui.search.value;
  ui.searchShortcut.hidden = !!ui.search.value;
  const current = await activeTab().catch(() => null);
  const answer = await send({ type: "search", query, url: current?.url });
  if (token !== view || turn !== vaultTurn) return;
  if (!answer?.ok || !Array.isArray(answer.items)) {
    learn(answer);
    return showState(token, errorView(answer?.error));
  }
  rows = answer.items.map((item) => itemRow(token, item, current));
  groups = [];
  const { total = rows.length } = answer;
  const count = query ? `${total} found` : `${total} ${total === 1 ? "item" : "items"}`;
  const add = button("New login", "ghost", () => editLogin(null));
  add.prepend(icon("plus"));
  const list = el("div", "list", ...rows.map((row) => row.item));
  list.setAttribute("role", "list");
  list.setAttribute("aria-label", "Your vault");
  ui.content.replaceChildren(el("div", "bar", el("span", "", count), add),
    ...(rows.length ? [list] : [el("p", "hint none", query ? "Nothing in your vault matches." : "Your vault is empty. Add your first login.")]),
    ...(total > rows.length ? [el("p", "hint", `The first ${rows.length} are here. Search to find the rest.`)] : []));
  announce(count);
}

function searchSoon() {
  clearTimeout(vaultTimer);
  const token = view;
  vaultTimer = setTimeout(() => void searchVault(token), SEARCH_PAUSE);
}

async function loadVault() {
  const token = ++view;
  showLoading("Loading your vault…");
  ui.searchRow.hidden = false;
  ui.search.value = vaultQuery;
  ui.search.placeholder = "Search your vault";
  ui.search.focus();
  await searchVault(token);
}

// --- One item ---------------------------------------------------------------------------

function backButton() {
  const node = button("Back", "ghost", () => loadVault());
  node.prepend(icon("back"));
  return node;
}

/** One line of an item: what it is called, what it says, and a way to copy it. */
function valueRow(token, item, name, value, field) {
  const row = el("div", "value", el("span", "text", el("small", "", name), el("b", "", value)));
  if (field) row.append(copyItemButton(token, item, field, `the ${name.toLowerCase()}`));
  return row;
}

async function loadItem(id) {
  const token = ++view;
  showLoading("Loading it…");
  const answer = await send({ type: "item", id });
  if (token !== view) return;
  if (!answer?.ok || !answer.item) {
    learn(answer);
    return showState(token, { ...errorView(answer?.error), actions: [["Back", "back"]] });
  }
  const { item } = answer;
  const login = (item.kind || "login") === "login";
  const lines = [];
  if (item.username) lines.push(valueRow(token, item, "User name", item.username, "username"));
  if (item.hasPassword) lines.push(valueRow(token, item, "Password", DOTS, "password"));
  if (item.totp) lines.push(valueRow(token, item, "2FA code", "••• •••", "totp"));
  for (const field of item.fields ?? []) {
    // A value that is `null` is a secret: MYLE has it, and copies it.
    if (field.value !== "") lines.push(valueRow(token, item, fieldName(field), field.value ?? DOTS, field.id));
  }
  for (const url of item.urls ?? []) lines.push(valueRow(token, item, "Website", url, null));
  if (item.hasNotes) lines.push(valueRow(token, item, "Notes", DOTS, "notes"));
  const box = el("div", "group-box", ...(lines.length ? lines : [el("p", "hint", "There is nothing in it yet.")]));
  const buttons = el("div", "bar end", backButton());
  const show = button("Show in MYLE", "secondary", async (node) => {
    if (isBusy(node)) return;
    setBusy(node, true);
    const result = await send({ type: "openItem", id: item.id });
    if (result?.ok) return window.close();
    setBusy(node, false);
    learn(result);
    note(reasonFor(result?.error) ?? "MYLE could not be opened.", false);
  });
  buttons.append(show);
  // In a shared vault, not everyone may change it.
  if (login && !item.fixed) buttons.append(button("Edit", "primary", () => editLogin(item)));
  ui.content.replaceChildren(el("div", "item-head", itemAvatar(item), itemText(item, kindOfItem(item)[0])), box, buttons);
  announce(nameOf(item));
}

// --- Adding and changing a login --------------------------------------------------------------

function inputRow(name, value, options = {}) {
  const input = document.createElement("input");
  Object.assign(input, { type: "text", value, autocomplete: "off", spellcheck: false, ...options });
  input.setAttribute("aria-label", name);
  return { input, row: el("label", "input-row", el("small", "", name), input) };
}

/** `item`: the login to change; null for a new one, for the website in front. */
async function editLogin(item) {
  const token = ++view;
  hideSearch();
  const current = item ? null : await activeTab().catch(() => null);
  if (token !== view) return;
  const site = kindOf(current?.url) === "web" ? siteOf(current.url) : "";
  const title = inputRow("Name", item?.title ?? site, { maxLength: 200 });
  const username = inputRow("User name", item?.username ?? "", { maxLength: 256 });
  const password = inputRow("Password", "", { type: "password", maxLength: 512, placeholder: item?.hasPassword ? "As it is now" : "" });
  const websites = (item?.urls?.length ? item.urls : [site ? new URL(current.url).origin : ""]).map((url, at) =>
    inputRow(at ? `Website ${at + 1}` : "Website", url, { maxLength: 2048 }));
  password.row.append(iconButton("again", "Make a strong one", async (node) => {
    if (isBusy(node)) return;
    setBusy(node, true);
    const made = await send({ type: "generate", options: status?.generator ?? null });
    setBusy(node, false);
    if (token !== view) return;
    if (!made?.ok || typeof made.password !== "string") {
      learn(made);
      return note(reasonFor(made?.error) ?? "MYLE could not make a password just now.", false);
    }
    // Shown: it is a new one, and nobody has seen it yet.
    Object.assign(password.input, { type: "text", value: made.password });
  }));
  const save = button("Save", "primary", async (node) => {
    if (token !== view || isBusy(node)) return;
    if (!title.input.value.trim()) {
      title.input.focus();
      return note("Give it a name.", false);
    }
    setBusy(node, true);
    const answer = await send({
      type: "saveItem", id: item?.id ?? null, title: title.input.value.trim(), username: username.input.value.trim(),
      password: password.input.value || null, urls: websites.map(({ input }) => input.value.trim()).filter(Boolean),
    });
    if (token !== view) return;
    setBusy(node, false);
    if (answer?.ok) {
      note("Saved in your vault.");
      return loadItem(answer.id);
    }
    learn(answer);
    note({ empty: "Type a user name or a password.", noTitle: "Give it a name." }[answer?.error] ?? reasonFor(answer?.error) ?? "It could not be saved. Try again, or use MYLE.", false);
  });
  const form = el("div", "group-box editor", title.row, username.row, password.row, ...websites.map(({ row }) => row));
  form.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && !event.isComposing && event.target?.tagName === "INPUT") save.click();
  });
  const back = button("Cancel", "ghost", () => (item ? loadItem(item.id) : showTab(tab)));
  ui.content.replaceChildren(el("h2", "group-title", item ? "Change the login" : "New login"), form, el("div", "bar end", back, save));
  announce(item ? "Change the login" : "New login");
  (title.input.value ? username : title).input.focus();
}
