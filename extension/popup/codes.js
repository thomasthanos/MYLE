// The 2FA codes tab: the current codes of this site's logins, and reading a new key from the QR code a site shows.

let scanning = false;
let codeTimer = null;

/** One login's code, with how long it still lasts. */
function codeRow(token, login, tabId) {
  const digits = el("span", "digits", "••• •••");
  const ring = el("span", "ring");
  const copy = copyButton(token, login, tabId, "totp", "copy");
  const row = el("div", "login");
  row.setAttribute("role", "listitem");
  // A guarded login's code is not asked for by itself: copying it asks that it is the user.
  const guarded = login.guarded === true;
  row.append(avatarFor(login), el("span", "text", el("b", "", nameOf(login)), el("small", "", login.username || "No user name")), digits, ring, copy);
  let until = 0;
  let period = 30;
  let asking = false;
  return {
    row,
    async tick() {
      const left = Math.max(0, Math.ceil((until - Date.now()) / 1000));
      ring.style.setProperty("--left", String(left / period));
      ring.textContent = until ? String(left) : "";
      ring.classList.toggle("ending", until > 0 && left <= 5);
      if (left > 0 || asking || guarded) return;
      asking = true;
      const answer = await send({ type: "codeTab", tabId, frameId: login.frameId, id: login.id });
      asking = false;
      if (token !== view) return;
      if (!answer?.ok || typeof answer.code !== "string") {
        learn(answer);
        digits.textContent = "—";
        until = Date.now() + 10_000;
        return;
      }
      period = answer.period ?? 30;
      until = Date.now() + (answer.remaining ?? 0) * 1000;
      const half = Math.ceil(answer.code.length / 2);
      digits.textContent = `${answer.code.slice(0, half)} ${answer.code.slice(half)}`;
      setTooltip(digits, `${nameOf(login)}\n${answer.remaining} seconds left`);
    },
  };
}

/** What the tab ends with: how a new key gets into MYLE. */
function scanCard() {
  const scan = button("Read the QR code", "secondary", (node) => scanQr(node));
  scan.prepend(icon("scan"));
  return el("div", "card",
    el("b", "", "Turning 2FA on for this site?"),
    el("p", "", "Leave the site's QR code on screen and read it here: MYLE keeps the key and fills the codes from then on."), scan);
}

async function loadCodes() {
  const token = ++view;
  clearInterval(codeTimer);
  showLoading("Loading 2FA codes…");
  try {
    const current = await readTab(token);
    if (!current) return;
    const answer = await send({ type: "tabLogins", tabId: current.id });
    if (token !== view) return;
    if (!answer?.ok) {
      learn(answer);
      return showState(token, errorView(answer?.error));
    }
    const logins = answer.logins.filter((login) => login.totp);
    const rows = logins.map((login) => codeRow(token, login, current.id));
    const list = el("div", "list", ...rows.map(({ row }) => row));
    list.setAttribute("role", "list");
    list.setAttribute("aria-label", "2FA codes");
    ui.content.replaceChildren(...(logins.length ? [list] : [el("p", "hint", `No login for ${siteOf(current.url)} has a 2FA key in MYLE.`)]), scanCard());
    announce(`${logins.length} 2FA ${logins.length === 1 ? "code" : "codes"} for ${siteOf(current.url)}`);
    const tick = () => {
      if (token !== view) return clearInterval(codeTimer);
      for (const row of rows) void row.tick();
    };
    if (rows.length) {
      tick();
      codeTimer = setInterval(tick, 500);
    }
  } catch {
    showState(token, { title: "Could not read this tab", text: "Reload the page and try again.", actions: [["Try again", "retry"]] });
  }
}

/** Reads the site's 2FA QR code from the screen, then offers where to keep it. */
async function scanQr(node = null) {
  if (scanning) return;
  scanning = true;
  if (node) setBusy(node, true);
  const token = ++view;
  showLoading("Looking for a QR code…");
  try {
    const current = await activeTab();
    if (token !== view) return;
    const back = [["Back", "back"]];
    const unreadable = { title: "This page cannot be read", text: "2FA QR codes are read only on secure (https) pages.", actions: back };
    if (!Number.isInteger(current?.id) || kindOf(current?.url) !== "web") return showState(token, unreadable);
    const found = await send({ type: "scanTab", tabId: current.id });
    if (token !== view) return;
    if (!found?.ok || typeof found.link !== "string") {
      if (found?.error === "noQr") {
        return showState(token, { title: "No 2FA QR code found", text: "Show the site's QR code on screen, whole and not covered, then try again.", actions: back });
      }
      if (found?.error === "noCapture" || found?.error === "insecure") return showState(token, unreadable);
      learn(found);
      const why = errorView(found?.error);
      return showState(token, { ...why, actions: [...why.actions.filter(([, kind]) => kind === "open"), ...back] });
    }
    const answer = await send({ type: "tabLogins", tabId: current.id });
    if (token !== view) return;
    showScanResult(token, current.id, found, answer?.ok ? answer.logins.filter((login) => login.frameId === 0) : []);
  } catch {
    showState(token, { title: "Could not read this tab", text: "Reload the page and try again.", actions: [["Back", "back"]] });
  } finally {
    scanning = false;
  }
}

/* Where to keep a scanned key: a new login (the default), or a saved one. The key itself stays in this function's closure, never in the page. */
function showScanResult(token, tabId, found, logins) {
  if (token !== view) return;
  hideSearch();
  const info = found.info ?? {};
  const what = [info.issuer, info.account].filter(Boolean).join(" · ") || "this site";
  const fresh = button("Save as a new login", "primary", (node) => keep(token, tabId, null, found.link, node));
  const box = el("div", "scan", el("p", "found", "Found a 2FA key for ", el("b", "", what), "."), fresh);
  if (logins.length) {
    const list = el("div", "list", ...logins.map((login) => {
      const item = el("div", "login");
      item.setAttribute("role", "listitem");
      const save = button(login.totp ? "Replace key…" : "Save", "secondary", (node) => keep(token, tabId, login, found.link, node));
      save.setAttribute("aria-label", `${login.totp ? "Replace the 2FA key of" : "Keep the key with"} ${nameOf(login)}`);
      item.append(avatarFor(login), textFor(login, (login.username || "No user name") + (login.totp ? " · has a key" : "")), save);
      return item;
    }));
    list.setAttribute("role", "list");
    box.append(el("p", "hint", "Or keep it with a saved login:"), list);
  }
  const back = button("Back", "ghost", () => loadCodes());
  back.prepend(icon("back"));
  box.append(back);
  ui.content.replaceChildren(box);
  announce(`Found a 2FA key for ${what}.`);
  fresh.focus();
}

/* Keeps the scanned key. A login that already has a key is replaced only after a second, explicit click: the old key is gone after that. */
async function keep(token, tabId, login, link, node) {
  if (isBusy(node) || token !== view) return;
  if (login?.totp && node.dataset.confirm !== "yes") {
    node.dataset.confirm = "yes";
    node.textContent = "Replace the key";
    node.className = "btn danger";
    note(`${nameOf(login)} already has a 2FA key: replacing it removes the old one.`, false);
    return;
  }
  setBusy(node, true);
  const saved = await send({ type: "saveTotpTab", tabId, id: login?.id ?? null, secret: link });
  setBusy(node, false);
  if (token !== view) return;
  if (saved?.ok) {
    return showState(token, {
      title: saved.replaced ? "Key replaced" : "2FA key saved",
      text: "MYLE fills this site's codes from now on: click the code field when it asks.",
      actions: [["Back", "back"]],
    }, "ok");
  }
  learn(saved);
  showFeedback(reasonFor(saved?.error) ?? "That key could not be kept. Add it to the login in MYLE instead.");
}
