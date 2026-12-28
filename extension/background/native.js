// Asking MYLE: the browser starts MYLE.exe for us (its native messaging host), which passes each request on to the app that is running.
const HOST = "com.thomasthanos.myle";

/** Why the browser could not reach MYLE, from the browser's own message. */
function hostProblem(detail) {
  // MYLE never registered with this browser, or the note it left is gone.
  if (/not found|no such native application/i.test(detail)) return "hostMissing";
  // This copy of the extension has an id MYLE does not know.
  if (/forbidden/i.test(detail)) return "hostForbidden";
  // MYLE started but turned the browser away, or stopped.
  if (/exited|communicating|unexpected/i.test(detail)) return "hostExited";
  return "noHost";
}

/* How long an answer may take. MYLE is started by the host when it is closed, which takes a few seconds; past this, the browser is told it is not there, so a page is never left waiting on a call that will not come back. */
const ANSWER_LIMIT = 30_000;
// Native verification has a total 120s deadline, plus time to start MYLE.
const PASSKEY_ANSWER_LIMIT = 150_000;

/* Requests that only read, so asking once more can never do anything twice: while MYLE starts, or hands over to its update, its pipe is gone for a moment. Saving, making a passkey, opening MYLE and reading a picture are never asked again. */
const ASK_AGAIN = new Set(["status", "logins", "known", "totpKnown", "passkeySites", "neverList", "fill", "totp", "copy",
  "search", "item", "copyItem", "siteCounts", "formItems", "formFill", "cardKnown", "elsewhere"]);
const ASK_AGAIN_AFTER = 400;

/** What MYLE is told about this copy with every request: its version, and the keys that open its menu. */
const about = { extVersion: ext.runtime.getManifest?.()?.version ?? "" };
void (async () => {
  try {
    const keys = (await ext.commands.getAll()).find((command) => command.name === "open-menu")?.shortcut;
    if (keys) about.extKeys = keys;
  } catch {
    // An older browser: no keys.
  }
})();

async function ask(message, limit = message.patient ? PASSKEY_ANSWER_LIMIT : ANSWER_LIMIT) {
  const answer = await askOnce(message, limit);
  const again = (ASK_AGAIN.has(message.type) && !message.patient) || (message.type === "passkeyList" && message.wake !== true);
  if (again && answer?.ok === false && (answer.error === "notRunning" || answer.error === "hostExited")) {
    // The program that lost the answer may be one MYLE has replaced since (an update): another is started.
    if (answer.error === "hostExited") closeLine();
    await new Promise((resolve) => setTimeout(resolve, ASK_AGAIN_AFTER));
    return askOnce(message, limit);
  }
  return answer;
}

async function askOnce(message, limit) {
  const request = { ...message, ...about };
  let deadline;
  try {
    return await Promise.race([
      isQuick(message) ? onLine(request) : ext.runtime.sendNativeMessage(HOST, request),
      new Promise((resolve) => {
        deadline = setTimeout(() => {
          resolve({ ok: false, error: "noHost", detail: "no answer in time" });
          // What comes after it on the line would wait as long.
          if (isQuick(message)) closeLine();
        }, limit);
      }),
    ]);
  } catch (error) {
    const detail = String(error?.message ?? error);
    return { ok: false, error: hostProblem(detail), detail };
  } finally {
    clearTimeout(deadline);
  }
}

// --- The line ------------------------------------------------------------------------ Quick requests share one MYLE.exe, which answers them in turn until a minute passes without any: a page with a sign-in form asks several things in a row, and starting a program for each took longer than answering. The slow ones (opening MYLE, a passkey waiting for the user, a picture) each get a program of their own, so nothing waits behind them.

const QUICK = new Set([
  "status", "logins", "known", "totpKnown", "passkeySites", "fill", "totp", "copy", "copyMade", "generate", "save", "saveTotp",
  "never", "neverList", "neverRemove", "search", "item", "copyItem", "saveItem", "openItem", "siteCounts", "formItems", "formFill",
  "cardKnown", "saveCard", "elsewhere", "trust", "username",
]);
/** Quick, unless the user confirms first that it is them (a guarded login): that takes as long as they take. */
const isQuick = (message) => QUICK.has(message.type) && !message.patient;
const LINE_IDLE = 60_000;
let line = null;

function onLine(request) {
  return new Promise((resolve, reject) => {
    line ??= openLine();
    clearTimeout(line.idle);
    line.waiting.push({ resolve, reject });
    line.port.postMessage(request);
  });
}

function openLine() {
  const opened = { port: ext.runtime.connectNative(HOST), waiting: [], idle: 0 };
  opened.port.onMessage.addListener((answer) => {
    opened.waiting.shift()?.resolve(answer);
    if (!opened.waiting.length) opened.idle = setTimeout(() => line === opened && closeLine(), LINE_IDLE);
  });
  opened.port.onDisconnect.addListener((port) => {
    const problem = ext.runtime.lastError ?? port?.error;
    if (line === opened) line = null;
    clearTimeout(opened.idle);
    for (const { reject } of opened.waiting.splice(0)) reject(new Error(problem?.message ?? "Native host has exited."));
  });
  return opened;
}

/** Ends the line; whoever still waits on it hears that the program is gone. */
function closeLine() {
  const closing = line;
  if (!closing) return;
  line = null;
  clearTimeout(closing.idle);
  closing.port.disconnect();
  for (const { reject } of closing.waiting.splice(0)) reject(new Error("Native host has exited."));
}

// --- MYLE itself ------------------------------------------------------------------------

let lastOpen = 0;

/* Brings MYLE forward, at most every two seconds; a second ask within that time says so (`throttled`), since nothing new happens. */
function openApp() {
  if (Date.now() - lastOpen < 2000) return { ok: true, throttled: true };
  lastOpen = Date.now();
  return ask({ type: "open" });
}

/** How often a locked MYLE is looked at while something waits for it. */
const LOOK_EVERY = 1000;

/* Waits (two minutes at most) for the user to unlock the vault in MYLE; `stopped()` ends the wait early (the page no longer needs it). The wait covers MYLE being started here too, so a page that asked while it was closed carries on by itself once it is open and unlocked. */
async function whenUnlocked(stopped = () => false, limit = 120_000) {
  return (await untilUnlocked(stopped, limit)).unlocked;
}

/* Polls MYLE until its vault is open, `stopped()` or `limit` ms, answering with the last thing seen. `unlocked` only when MYLE said so; a status that names no vault state ends the wait at once instead of polling for two minutes and then blaming the vault: that answer means a copy of MYLE this extension does not understand. */
async function untilUnlocked(stopped, limit) {
  const until = Date.now() + limit;
  let state = "unknown";
  let detail = "";
  while (Date.now() < until && !stopped()) {
    const status = await ask({ type: "status" });
    if (stopped()) return { unlocked: false, state, detail };
    const answer = (value, note = "") => ({ unlocked: false, state: value, detail: note });
    if (!status?.ok) {
      state = String(status?.error ?? "noHost");
      detail = String(status?.detail ?? "");
      if (state === "disabled" || state === "noVault") return answer(state, detail);
    } else {
      detail = JSON.stringify(status);
      state = typeof status.state === "string" && status.state ? status.state : "noState";
      if (state === "new") return answer("noVault", detail);
      if (status.enabled === false) return answer("disabled", detail);
      if (state === "unlocked") return { unlocked: true, state, detail };
      if (state === "noState") return answer(state, detail);
    }
    await new Promise((resolve) => setTimeout(resolve, LOOK_EVERY));
  }
  return { unlocked: false, state, detail };
}

/* What MYLE says of itself, kept for this extension's own pages and menus: the theme they are drawn in. A copy loaded from MYLE's folder also loads itself again once an update of MYLE has put a newer one there. */
async function learn(status) {
  if (!status?.ok) return;
  const theme = status.theme === "navy" ? "navy" : "dark";
  try {
    const kept = await ext.storage.local.get(["theme", "reloadedFor"]);
    if (typeof status.theme === "string" && kept.theme !== theme) await ext.storage.local.set({ theme });
    const newer = status.extension;
    if (!text(newer, 20) || !isNewer(newer, about.extVersion) || kept.reloadedFor === newer || busy()) return;
    const self = await ext.management?.getSelf?.();
    if (self?.installType !== "development") return;
    // Once for each version: a folder that did not change after all is not loaded over and over.
    await ext.storage.local.set({ reloadedFor: newer });
    ext.runtime.reload();
  } catch {
    // Learned the next time.
  }
}

/** Whether version `a` comes after `b`. */
function isNewer(a, b) {
  const [left, right] = [a, b].map((version) => version.split(".").map(Number));
  for (let i = 0; i < Math.max(left.length, right.length); i++) {
    const [x, y] = [left[i] ?? 0, right[i] ?? 0];
    if (x !== y) return x > y;
  }
  return false;
}
