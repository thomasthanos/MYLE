// The toolbar popup: whether MYLE is there and its vault unlocked, the logins saved for the site in the current tab and for the sign-in frames inside it, the whole vault, a generator, the site's 2FA codes and the extension's settings. It is part of the browser, not of the page, so it is also the safe way to fill a form embedded from another site. Copy buttons ask MYLE to put the text on the clipboard itself (marked secret, and cleared after a while): a saved password never comes to this page. These files run in order and share one scope: ui (this one: words, drawing, tooltips), logins, vault, generator, codes, settings, main (the tabs, the keys, the start).
const ext = globalThis.browser ?? globalThis.chrome;
const byId = (id) => document.getElementById(id);
const ui = {
  content: byId("content"),
  site: byId("site"),
  chip: byId("chip"),
  chipText: byId("chip-text"),
  gear: byId("gear"),
  searchRow: byId("search-row"),
  search: byId("search"),
  searchShortcut: byId("search-shortcut"),
  clearSearch: byId("clear-search"),
  live: byId("live"),
  toast: byId("toast"),
  open: byId("open"),
  version: byId("version"),
  appVersion: byId("app-version"),
  tooltip: byId("tooltip"),
};

/* One screen at a time: every flow (a list, a 2FA scan, a retry) takes a new view token, and a flow whose token is no longer the current one drops what it found, so a late list never covers a scanned 2FA key. */
let view = 0;
/** MYLE's last answer to `status`, and whether an answer said it is too old. */
let status = null;
let statusRevision = 0;
let oldApp = false;
let toastTimer;

// --- Words --------------------------------------------------------------------

/** Why a fill, copy or save did not happen, in a sentence (null: no sentence). */
function reasonFor(error) {
  switch (error) {
    case "noFields": return "No sign-in field is ready in this page or frame. Open the sign-in form and try again.";
    case "noContent":
    case "reloaded": return "This page is not ready for MYLE: reload it, then try again.";
    case "pageChanged": return "The page changed while filling. Open the sign-in form and try again.";
    case "ambiguousFields": return "This page has several password fields. Click the one to fill in the page, then try again.";
    case "insecureForm": return "This form would send your password over plain http, so it is not filled.";
    case "locked": return "Your vault locked meanwhile. Unlock it in MYLE and try again.";
    case "busy": return "Too many requests in the last minute. Wait a moment and try again.";
    case "wrongSite": return "That login is saved for another website.";
    case "notFound": return "That login is no longer in your vault.";
    case "notVerified": return "MYLE did not hear that it is you, so nothing was done.";
    case "noForm": return "The page's form changed. Open it and try again.";
    case "badKey": return "MYLE could not read that 2FA key.";
    case "noTotp": return "That login has no 2FA key.";
    case "empty": return "That login has nothing to copy there.";
    case "oldApp":
    case "unknownType": return "Update MYLE for this. Filling works as before.";
    case "vaultError": return "MYLE could not read your vault just now. Try again in a moment.";
    case "notRunning": return "MYLE is not running. Open it, then try again.";
    case "elevated": return "MYLE runs as administrator, so the browser cannot reach it. Start MYLE normally.";
    case "timeout": return "MYLE took too long to answer. Try again.";
    case "tooLarge": return "That was too large to send to MYLE.";
    default: return null;
  }
}

/* What the popup says in place of the list after `error`: a title, a sentence and the actions offered (`open`, `retry` or `back`). */
function errorView(error) {
  switch (error) {
    case "locked":
      return { title: "Your vault is locked", text: "Unlock it in MYLE to see this site's logins.", actions: [["Unlock in MYLE", "open"]] };
    case "noVault":
      return { title: "No vault yet", text: "Create your password vault in MYLE first.", actions: [["Open MYLE", "open"]] };
    case "notRunning":
      return { title: "MYLE is not running", text: "Open it to fill in your logins.", actions: [["Open MYLE", "open"]] };
    case "disabled":
      return { title: "Browser filling is off", text: "Turn it on in MYLE: Password Manager → Vault settings → Browser filling.", actions: [["Open MYLE", "open"]] };
    case "hostMissing":
      return {
        title: "This browser is not connected",
        text: "MYLE is not set up for this browser, or Browser filling is turned off in MYLE (Password Manager → Vault settings → Browser filling). Opening MYLE connects your browsers by itself.",
        actions: [["Open MYLE", "open"], ["Try again", "retry"]],
      };
    case "hostForbidden":
      return {
        title: "MYLE does not know this copy",
        text: "Update MYLE to the latest version (it knows the Chrome Web Store copy), or load the extension from MYLE's folder.",
        actions: [["Open MYLE", "open"], ["Try again", "retry"]],
      };
    case "hostExited":
    case "noHost":
      return { title: "MYLE could not answer", text: "Make sure MYLE is installed and up to date, then try again.", actions: [["Try again", "retry"]] };
    case "vaultError":
      return { title: "The vault could not be read", text: reasonFor("vaultError"), actions: [["Try again", "retry"]] };
    case "insecure":
      return { title: "Not a secure page", text: "Logins are filled only on https pages, and on this computer's own sites.", actions: [] };
    case "busy":
      return { title: "Busy", text: reasonFor("busy"), actions: [["Try again", "retry"]] };
    case "elevated":
      return {
        title: "MYLE runs as administrator",
        text: "The browser cannot reach a MYLE started as administrator. Close MYLE and start it normally (not \"Run as administrator\").",
        actions: [["Try again", "retry"]],
      };
    case "timeout":
      return { title: "MYLE did not answer in time", text: reasonFor("timeout"), actions: [["Try again", "retry"]] };
    case "oldApp":
    case "unknownType":
      return { title: "Update MYLE", text: "This MYLE is older than the extension and does not know this yet.", actions: [["Open MYLE", "open"]] };
    case "reloaded":
    case "noContent":
      return { title: "Reload the page", text: "The browser updated MYLE Passwords and this page still runs the old copy. Reload it, then try again.", actions: [] };
    default:
      return { title: "Something went wrong", text: "Reload the page and try again.", actions: [["Try again", "retry"]] };
  }
}

/* The header's chip from MYLE's `status` answer: `tone` ok, warn, bad or idle, and `action` (`open`) when a click on it helps. */
function chipFor(answer, tooOld = false) {
  if (!answer) return { tone: "idle", text: "Checking…", title: "Asking MYLE…", action: null };
  if (answer.ok) {
    if (tooOld) return { tone: "warn", text: "Update MYLE", title: "This MYLE is older than the extension: update it for every feature.", action: "open" };
    if (answer.enabled === false) return { tone: "warn", text: "Filling off", title: "Browser filling is off in MYLE. Click to open MYLE.", action: "open" };
    if (answer.state === "unlocked") return { tone: "ok", text: "Unlocked", title: "MYLE is connected and your vault is unlocked", action: null };
    if (answer.state === "locked") return { tone: "warn", text: "Locked", title: "Your vault is locked. Click to unlock it in MYLE.", action: "open" };
    if (answer.state === "new") return { tone: "warn", text: "No vault", title: "Create your vault in MYLE first. Click to open MYLE.", action: "open" };
    return { tone: "ok", text: "Connected", title: "MYLE is connected", action: null };
  }
  switch (answer.error) {
    case "notRunning":
      return { tone: "idle", text: "Not running", title: "MYLE is not running. Click to open it.", action: "open" };
    case "disabled":
      return { tone: "warn", text: "Filling off", title: "Browser filling is off in MYLE. Click to open MYLE.", action: "open" };
    case "noVault":
      return { tone: "warn", text: "No vault", title: "Create your vault in MYLE first. Click to open MYLE.", action: "open" };
    case "vaultError":
      return { tone: "bad", text: "Vault error", title: reasonFor("vaultError"), action: null };
    case "elevated":
      return { tone: "bad", text: "Run as admin", title: reasonFor("elevated"), action: null };
    case "oldApp":
      return { tone: "warn", text: "Update MYLE", title: "This MYLE is older than the extension: update it for every feature.", action: "open" };
    default:
      return { tone: "bad", text: "Not connected", title: errorView(answer.error).text, action: "open" };
  }
}

/** How long MYLE keeps what it copies, as it says itself. */
const keptFor = () => {
  const seconds = Number.isFinite(status?.clipboardSeconds) ? status.clipboardSeconds : 30;
  return seconds >= 60 ? `${Math.round(seconds / 60)} min` : `${seconds} s`;
};

/** What a copy button says once MYLE has copied. */
function copiedText(field) {
  const what = { username: "User name", password: "Password" }[field] ?? "2FA code";
  return `${what} copied · clears in ${keptFor()}`;
}

/* `web` (https, or this computer's own sites), `insecure` (plain http) or `other` (a browser page, a file…). */
function kindOf(url) {
  if (typeof url !== "string") return "other";
  if (/^https:\/\//i.test(url) || /^http:\/\/(?:localhost|127\.0\.0\.1)(?::\d+)?(?:[/?#]|$)/i.test(url)) return "web";
  return /^http:\/\//i.test(url) ? "insecure" : "other";
}

/** The site of a web page's address, without `www.` ("" for anything else). */
function siteOf(url) {
  if (kindOf(url) === "other") return "";
  try {
    return new URL(url).hostname.replace(/^www\./, "");
  } catch {
    return "";
  }
}

/** A site's colour, the same every time (as in the app). */
function hueOf(text) {
  let hash = 7;
  for (const char of text) hash = (hash * 31 + char.charCodeAt(0)) >>> 0;
  return hash % 360;
}

const nameOf = (login) => login.title || login.site || "Login";

// --- Drawing --------------------------------------------------------------------

// Lucide's shapes (ISC licence), drawn here so no markup is parsed.
const ICONS = {
  user: [["path", { d: "M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2" }], ["circle", { cx: 12, cy: 7, r: 4 }]],
  key: [
    ["path", { d: "M2.586 17.414A2 2 0 0 0 2 18.828V21a1 1 0 0 0 1 1h3a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h1a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h.172a2 2 0 0 0 1.414-.586l.814-.814a6.5 6.5 0 1 0-4-4z" }],
    ["circle", { cx: 16.5, cy: 7.5, r: 0.5, fill: "currentColor" }],
  ],
  code: [
    ["path", { d: "M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z" }],
    ["path", { d: "m9 12 2 2 4-4" }],
  ],
  copy: [["rect", { width: 14, height: 14, x: 8, y: 8, rx: 2 }], ["path", { d: "M4 16a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2" }]],
  check: [["path", { d: "M20 6 9 17l-5-5" }]],
  back: [["path", { d: "m12 19-7-7 7-7" }], ["path", { d: "M19 12H5" }]],
  again: [["path", { d: "M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8" }], ["path", { d: "M21 3v5h-5" }], ["path", { d: "M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16" }], ["path", { d: "M8 16H3v5" }]],
  scan: [["path", { d: "M3 7V5a2 2 0 0 1 2-2h2" }], ["path", { d: "M17 3h2a2 2 0 0 1 2 2v2" }], ["path", { d: "M21 17v2a2 2 0 0 1-2 2h-2" }], ["path", { d: "M7 21H5a2 2 0 0 1-2-2v-2" }], ["path", { d: "M7 12h10" }]],
  card: [["rect", { width: 20, height: 14, x: 2, y: 5, rx: 2 }], ["path", { d: "M2 10h20" }]],
  note: [["path", { d: "M16 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2V8Z" }], ["path", { d: "M15 3v4a2 2 0 0 0 2 2h4" }]],
  wifi: [["path", { d: "M12 20h.01" }], ["path", { d: "M2 8.82a15 15 0 0 1 20 0" }], ["path", { d: "M5 12.859a10 10 0 0 1 14 0" }], ["path", { d: "M8.5 16.429a5 5 0 0 1 7 0" }]],
  license: [["circle", { cx: 12, cy: 8, r: 6 }], ["path", { d: "M15.477 12.89 17 22l-5-3-5 3 1.523-9.11" }]],
  plus: [["path", { d: "M5 12h14" }], ["path", { d: "M12 5v14" }]],
  next: [["path", { d: "m9 18 6-6-6-6" }]],
  close: [["path", { d: "M18 6 6 18" }], ["path", { d: "m6 6 12 12" }]],
  lock: [["rect", { width: 18, height: 11, x: 3, y: 11, rx: 2, ry: 2 }], ["path", { d: "M7 11V7a5 5 0 0 1 10 0v4" }]],
  globe: [["circle", { cx: 12, cy: 12, r: 10 }], ["path", { d: "M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20" }], ["path", { d: "M2 12h20" }]],
  alert: [["circle", { cx: 12, cy: 12, r: 10 }], ["path", { d: "M12 8v4" }], ["path", { d: "M12 16h.01" }]],
};

function icon(name) {
  const NS = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(NS, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  for (const [tag, attrs] of ICONS[name]) {
    const shape = document.createElementNS(NS, tag);
    for (const [key, value] of Object.entries(attrs)) shape.setAttribute(key, String(value));
    svg.append(shape);
  }
  return svg;
}

/** An element with a class and its children, strings among them. */
function el(tag, className = "", ...children) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  node.append(...children);
  return node;
}

/** A button: `kind` primary, secondary, ghost or danger. */
function button(text, kind = "secondary", onClick = null) {
  const node = el("button", `btn ${kind}`, text);
  node.type = "button";
  if (onClick) node.addEventListener("click", () => void onClick(node));
  return node;
}

/** A button with only an icon, named for the tooltip and for a screen reader. */
function iconButton(shape, label, onClick) {
  const node = el("button", "icon-btn", icon(shape));
  node.type = "button";
  node.setAttribute("aria-label", label);
  setTooltip(node, label);
  if (onClick) node.addEventListener("click", () => void onClick(node));
  return node;
}

/** In-flight state that keeps the button focusable (no `disabled`). */
function setBusy(node, busy) {
  if (busy) node.setAttribute("aria-busy", "true");
  else node.removeAttribute("aria-busy");
  node.classList.toggle("pending", busy);
}

function isBusy(node) {
  return node.getAttribute("aria-busy") === "true";
}

/** The website's icon when MYLE has one, else the first letter on the site's colour. */
function avatarFor(login) {
  const avatar = el("span", "avatar");
  const title = nameOf(login);
  avatar.style.setProperty("--hue", String(hueOf(login.site || title.toLowerCase())));
  const letter = (title.match(/[\p{L}\p{N}]/u)?.[0] ?? "?").toUpperCase();
  if (typeof login.icon === "string" && login.icon.startsWith("data:image/")) {
    const img = document.createElement("img");
    img.alt = "";
    img.addEventListener("error", () => {
      avatar.classList.remove("image");
      avatar.replaceChildren(letter);
    });
    img.src = login.icon;
    avatar.classList.add("image");
    avatar.append(img);
  } else {
    avatar.textContent = letter;
  }
  return avatar;
}

/** A short note at the bottom: what a button just did. */
function note(text, good = true) {
  clearTimeout(toastTimer);
  ui.toast.textContent = text;
  ui.toast.classList.toggle("bad", !good);
  ui.toast.hidden = false;
  toastTimer = setTimeout(() => (ui.toast.hidden = true), good ? 2600 : 5000);
}

/** Tells a screen reader what the popup shows now. */
function announce(text) {
  ui.live.textContent = text;
}

/** Turns a copy button's icon into a tick for a moment. One restore timer per button, cleared on every click, so a failure never keeps an earlier success's tick. */
function ticks(node, shape) {
  let restore = null;
  const rest = () => {
    clearTimeout(restore);
    restore = null;
    node.classList.remove("done");
    node.replaceChildren(icon(shape));
  };
  const done = () => {
    node.replaceChildren(icon("check"));
    node.classList.add("done");
    restore = setTimeout(rest, 1600);
  };
  return { rest, done };
}

// --- Tooltips --------------------------------------------------------------------- The first line is the name of the thing, the rest what it is about.

let tooltipTarget = null;
let tooltipTimer = null;
let tooltipHidden = 0;

function setTooltip(node, text) {
  if (text) node.dataset.tooltip = text;
  else delete node.dataset.tooltip;
}

function hideTooltip() {
  clearTimeout(tooltipTimer);
  if (!ui.tooltip || ui.tooltip.hidden) return;
  ui.tooltip.hidden = true;
  tooltipTarget = null;
  tooltipHidden = Date.now();
}

function showTooltip(target) {
  const [first, ...rest] = (target.dataset?.tooltip ?? "").split("\n").map((line) => line.trim()).filter(Boolean);
  if (!first || !target.isConnected) return hideTooltip();
  tooltipTarget = target;
  ui.tooltip.replaceChildren(rest.length ? el("b", "", first) : first, ...rest.map((line) => el("span", "", line)));
  ui.tooltip.hidden = false;
  const [at, tip] = [target.getBoundingClientRect(), ui.tooltip.getBoundingClientRect()];
  const width = document.documentElement.clientWidth;
  const left = Math.max(8, Math.min(at.left + (at.width - tip.width) / 2, width - tip.width - 8));
  const above = at.top - tip.height - 8;
  ui.tooltip.style.left = `${Math.round(left)}px`;
  ui.tooltip.style.top = `${Math.round(above >= 6 ? above : at.bottom + 8)}px`;
  ui.tooltip.style.setProperty("--arrow", `${Math.round(at.left + at.width / 2 - left)}px`);
  ui.tooltip.classList.toggle("under", above < 6);
}

function onPointerOver(event) {
  const target = event.target?.closest?.("[data-tooltip]");
  if (!target) return hideTooltip();
  if (target === tooltipTarget) return;
  clearTimeout(tooltipTimer);
  tooltipTimer = setTimeout(() => showTooltip(target), Date.now() - tooltipHidden < 300 ? 20 : 350);
}

// --- What MYLE says --------------------------------------------------------------------

function send(message) {
  try {
    return Promise.resolve(ext.runtime.sendMessage(message)).then(
      (reply) => reply ?? { ok: false, error: "noHost" },
      () => ({ ok: false, error: "noHost" }),
    );
  } catch {
    return Promise.resolve({ ok: false, error: "noHost" });
  }
}

const wearTheme = (theme) => document.documentElement?.classList.toggle("navy", theme === "navy");

function renderChip() {
  const chip = chipFor(status, oldApp);
  ui.chip.className = `chip ${chip.tone}${chip.action ? " action" : ""}`;
  ui.chipText.textContent = chip.text;
  setTooltip(ui.chip, chip.title);
  ui.chip.setAttribute("aria-label", `${chip.text}. ${chip.title}`);
  ui.chip.setAttribute("aria-disabled", chip.action ? "false" : "true");
  ui.chip.hidden = false;
  const version = status?.ok && typeof status.appVersion === "string" ? status.appVersion : "";
  ui.appVersion.textContent = version ? `MYLE ${version}` : "";
  ui.appVersion.hidden = !version;
}

/** What an answer says about MYLE, kept for the chip. */
function learn(answer) {
  if (!answer || answer.ok) return;
  if (answer.error === "oldApp" || answer.error === "unknownType") {
    oldApp = true;
    renderChip();
    return;
  }
  if (answer.error === "locked") status = { ...status, ok: true, enabled: true, state: "locked" };
  else if (answer.error === "noVault") status = { ...status, ok: true, enabled: true, state: "new" };
  else if (["notRunning", "disabled", "hostMissing", "hostForbidden", "hostExited", "noHost", "vaultError"].includes(answer.error)) status = answer;
  else return;
  statusRevision++;
  renderChip();
}

async function refreshStatus() {
  const revision = ++statusRevision;
  const answer = await send({ type: "status" });
  if (revision !== statusRevision) return;
  status = answer;
  if (answer?.ok && typeof answer.theme === "string") wearTheme(answer.theme);
  renderChip();
}

// --- Screens ------------------------------------------------------------------------------

function showLoading(text = "Loading logins…") {
  hideSearch();
  const skeleton = el("div", "skeleton", el("i"), el("i"), el("i"));
  skeleton.setAttribute("aria-hidden", "true");
  ui.content.replaceChildren(skeleton);
  announce(text);
}

/** A message in place of the list, with its actions. */
function showState(token, { title, text, actions = [] }, tone = "") {
  if (token !== view) return;
  hideSearch();
  const box = el("div", `state ${tone}`.trim(),
    el("span", "state-icon", icon(tone === "ok" ? "check" : title.includes("locked") ? "lock" : title.startsWith("Not a") ? "globe" : "alert")),
    el("b", "", title), el("p", "", text));
  if (actions.length) {
    box.append(el("div", "state-actions", ...actions.map(([label, kind], index) =>
      button(label, index === 0 ? "primary" : "secondary", (node) => act(kind, node)))));
  }
  ui.content.replaceChildren(box);
  announce(`${title}. ${text}`);
  box.querySelector?.("button")?.focus();
}

/** Runs a state's action. */
function act(kind, node) {
  if (kind === "open") return openApp(node);
  if (kind === "retry") return refresh();
  if (kind === "add") return editLogin(null);
  return showTab(tab);
}

/** A message at the top of the list, for a fill or save that did not happen. */
function showFeedback(text) {
  for (const old of [...ui.content.children]) if (old.classList.contains("feedback")) old.remove();
  const line = el("p", "feedback", text);
  line.setAttribute("role", "alert");
  ui.content.prepend(line);
}

/* Brings MYLE forward (its unlock prompt when locked). The popup closes only when MYLE answered; otherwise it says why. */
async function openApp(node = null) {
  if (node && isBusy(node)) return false;
  if (node) setBusy(node, true);
  const reply = await send({ type: "open" });
  if (node) setBusy(node, false);
  if (reply?.ok) {
    window.close();
    return true;
  }
  learn(reply);
  note(errorView(reply?.error).text, false);
  return false;
}

async function activeTab() {
  const [found] = await ext.tabs.query({ active: true, currentWindow: true });
  return found;
}
