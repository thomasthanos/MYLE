// Passkeys. Only the page itself asks (not a frame inside it), and the app gets the page's address from the browser; what the page sends is only checked for shape here, and judged in the app. A request to sign in or to make a passkey comes on a port of its own: the browser closes the port when the document goes away (a navigation, the tab closed, the page put in the back/forward cache) or the extension stops, and that cancels the request in MYLE, Windows Hello prompt included.

const list = (value) => Array.isArray(value) && value.length <= 64 && value.every((item) => text(item, 1400));
const passkeyOperations = new Map();
const passkeyOperationKey = (sender, requestId) =>
  `${sender.tab.id}:${sender.frameId}:${sender.documentId ?? new URL(sender.url).origin}:${requestId}`;
const PASSKEY_PORT = "myle-passkey";
/* Operations started by this worker; any other found in session storage was left by a worker that stopped (an update, a crash) and is cancelled. */
const ownOperations = new Set();
const operationKey = (id) => `passkeyOp:${id}`;

function cancelOperation(operation) {
  void ask({ type: "passkeyCancel", url: operation.url, operationId: operation.id });
}

/** Cancels in MYLE what an earlier worker of this extension left running. */
async function cancelLeftovers() {
  let stored;
  try {
    stored = (await ext.storage?.session?.get(null)) ?? {};
  } catch {
    return;
  }
  for (const [key, value] of Object.entries(stored)) {
    if (!key.startsWith("passkeyOp:") || ownOperations.has(value?.id)) continue;
    try {
      await ext.storage.session.remove(key);
    } catch {
      // Gone already.
    }
    if (text(value?.id, 80) && text(value?.url, 4096)) cancelOperation(value);
  }
}
void cancelLeftovers();

function rememberOperation(operation, keep) {
  try {
    const session = ext.storage?.session;
    if (!session) return;
    void (keep ? session.set({ [operationKey(operation.id)]: { id: operation.id, url: operation.url } }) :
      session.remove(operationKey(operation.id))).catch(() => {});
  } catch {
    // Not kept: only the leftover cancel after a crash is lost.
  }
}

/** A tab closed: whatever its pages had MYLE working on ends. */
function leavePasskeys(tabId) {
  for (const [key, operation] of passkeyOperations) {
    if (operation.tabId !== tabId) continue;
    passkeyOperations.delete(key);
    cancelOperation(operation);
  }
}

function cancelPasskey(message, sender) {
  if (sender.frameId !== 0 || !text(message.requestId, 80) || !message.requestId) return refused;
  const key = passkeyOperationKey(sender, message.requestId);
  const operation = passkeyOperations.get(key);
  if (!operation) return { ok: true };
  passkeyOperations.delete(key);
  return ask({ type: "passkeyCancel", url: operation.url, operationId: operation.id });
}

/* Asks MYLE to sign in or make a passkey, as one operation the page can withdraw. With `port`, the operation also ends when the port closes. */
async function runPasskey(request, sender, requestId, port) {
  if (requestId !== undefined && (!text(requestId, 80) || !requestId)) return refused;
  const key = passkeyOperationKey(sender, requestId ?? crypto.randomUUID());
  const previous = passkeyOperations.get(key);
  // The same request asked again while MYLE works on it: not a new one.
  if (previous) return { ok: false, error: "busy", inProgress: true };
  const operation = {
    id: crypto.randomUUID(), url: sender.url, tabId: sender.tab.id,
    frameId: sender.frameId, documentId: sender.documentId, at: Date.now(),
  };
  passkeyOperations.set(key, operation);
  ownOperations.add(operation.id);
  rememberOperation(operation, true);
  const gone = () => {
    if (passkeyOperations.get(key) !== operation) return;
    passkeyOperations.delete(key);
    cancelOperation(operation);
  };
  port?.onDisconnect.addListener(gone);
  try {
    const answer = await ask({ ...request, operationId: operation.id }, PASSKEY_ANSWER_LIMIT);
    if (answer?.error === "noHost" || answer?.error === "hostExited") cancelOperation(operation);
    return answer;
  } finally {
    port?.onDisconnect.removeListener(gone);
    if (passkeyOperations.get(key) === operation) passkeyOperations.delete(key);
    ownOperations.delete(operation.id);
    rememberOperation(operation, false);
  }
}

const rememberPasskeySite = (rpId, has) => (text(rpId, 253) && rpId ? remember(PASSKEY_SITES, rpId, has) : Promise.resolve());

/** Whether MYLE had a passkey for `rpId` (or the page's host) last time. */
async function passkeySiteKnown(rpId, sender) {
  const site = rpId || hostOf(sender.url) && new URL(sender.url).hostname;
  return text(site, 253) && !!site && (await remembered(PASSKEY_SITES)).includes(await fingerprint(site));
}

async function listPasskeys(message, sender, rpId) {
  const allow = list(message.allow) ? message.allow : [];
  if (overLimit(sender.tab.id, "passkeyList")) return { ok: false, error: "busy" };
  const answer = await ask({ type: "passkeyList", url: sender.url, rpId, allow, wake: message.wake === true });
  if (answer?.ok && Array.isArray(answer.passkeys)) {
    void syncMemory();
    // Only a full list says the site has none; a short "allow" list may just name another account's.
    if (answer.passkeys.length || !allow.length) await rememberPasskeySite(answer.rpId, answer.passkeys.length > 0);
    return answer;
  }
  // MYLE locked, or not running: whether it is worth asking the user to open it.
  if (answer?.error === "locked" || answer?.error === "notRunning") {
    return { ...answer, known: await passkeySiteKnown(rpId, sender) };
  }
  return answer;
}

function passkey(message, sender, port) {
  if (sender.frameId !== 0) return refused;
  const rpId = message.rpId ?? null;
  if (rpId !== null && !text(rpId, 253)) return refused;
  const verification = text(message.userVerification, 20) ? message.userVerification : "preferred";
  switch (message.type) {
    case "passkeyList":
      return listPasskeys(message, sender, rpId);
    case "passkeyGet":
      if (!text(message.challenge, 1400) || !text(message.credentialId, 1400)) return refused;
      return runPasskey({
        type: "passkeyGet",
        url: sender.url,
        rpId,
        challenge: message.challenge,
        credentialId: message.credentialId,
        userVerification: verification,
      }, sender, message.requestId, port);
    case "passkeyCreate": {
      const algorithms = Array.isArray(message.algorithms) && message.algorithms.length <= 32 &&
        message.algorithms.every(Number.isInteger) ? message.algorithms : [];
      if (!text(message.challenge, 1400) || !text(message.userId, 100) || !list(message.exclude ?? [])) return refused;
      return createPasskey({
        type: "passkeyCreate",
        url: sender.url,
        rpId,
        rpName: text(message.rpName, 200) ? message.rpName : "",
        userId: message.userId,
        userName: text(message.userName, 256) ? message.userName : "",
        userDisplayName: text(message.userDisplayName, 256) ? message.userDisplayName : "",
        challenge: message.challenge,
        algorithms,
        exclude: message.exclude ?? [],
        userVerification: verification,
      }, sender, message.requestId, port);
    }
    default:
      return refused;
  }
}

async function createPasskey(request, sender, requestId, port) {
  const answer = await runPasskey(request, sender, requestId, port);
  if (answer?.ok) {
    const rpId = request.rpId || hostOf(request.url) && new URL(request.url).hostname;
    await rememberPasskeySite(rpId, true);
  }
  return answer;
}

// One port per passkey request: one question, one answer, then it closes.
ext.runtime.onConnect?.addListener((port) => {
  if (port.name !== PASSKEY_PORT) return;
  if (port.sender?.id !== ext.runtime.id || fromPopup(port.sender)) {
    port.disconnect();
    return;
  }
  let asked = false;
  port.onMessage.addListener((message) => {
    if (asked) return;
    asked = true;
    const sender = port.sender;
    const work = fromPage(sender) && (message?.type === "passkeyGet" || message?.type === "passkeyCreate") ?
      passkey(message, sender, port) : refused;
    Promise.resolve(work).catch(() => ({ ok: false, error: "failed" })).then((answer) => {
      try {
        port.postMessage(answer ?? refused);
        port.disconnect();
      } catch {
        // The page left meanwhile; its operation was cancelled with the port.
      }
    });
  });
});
