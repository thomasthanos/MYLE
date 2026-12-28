// The page of a link sent from MYLE. Nothing is asked for until the button is pressed: the preview a chat makes of a link opens this page too, and must not use it up.
import { decrypt, derive, fetchSealed, readLink } from "./share-open.js";

const byId = (id) => document.getElementById(id);
const [heading, copy, form, content, note, password] = ["share-heading", "share-copy", "share-form", "share-content", "share-note", "share-password"].map(byId);
const typed = password.querySelector("input");
const open = form.querySelector("button");
const link = readLink(location.hash);

function say(title, text) {
  heading.textContent = title;
  copy.textContent = text;
  heading.focus({ preventScroll: true });
}

function over(title, text) {
  form.hidden = true;
  note.hidden = true;
  say(title, text);
}

function button(text, label, run) {
  const node = document.createElement("button");
  node.type = "button";
  node.textContent = text;
  node.setAttribute("aria-label", label);
  node.addEventListener("click", () => void run(node));
  return node;
}

function copyButton(name, value) {
  return button("Copy", `Copy ${name}`, async (node) => {
    try {
      await navigator.clipboard.writeText(value);
      node.textContent = "Copied";
    } catch {
      node.textContent = "Select it and copy";
    }
    setTimeout(() => (node.textContent = "Copy"), 2000);
  });
}

function row({ name, value, hidden }) {
  const line = document.createElement("div");
  line.className = "share-row";
  const words = document.createElement("div");
  const label = document.createElement("small");
  label.textContent = name;
  const shown = document.createElement("span");
  const dots = "••••••••••";
  shown.className = hidden ? "secret" : "";
  shown.textContent = hidden ? dots : value;
  words.append(label, shown);
  line.append(words);
  if (hidden) {
    line.append(button("Show", `Show ${name}`, (node) => {
      const now = shown.textContent === dots;
      shown.textContent = now ? value : dots;
      node.textContent = now ? "Hide" : "Show";
    }));
  }
  line.append(copyButton(name, value));
  return line;
}

function show({ title, parts, text }, left, until) {
  form.hidden = true;
  const rows = parts.map(row);
  if (text) {
    const box = document.createElement("div");
    box.className = "share-text";
    const said = document.createElement("p");
    said.textContent = text;
    box.append(said, copyButton("the text", text));
    rows.push(box);
  }
  content.replaceChildren(...rows);
  content.hidden = false;
  say(title || "Here it is", left > 0 ?
    `The link opens ${left} more ${left === 1 ? "time" : "times"}, until ${new Date(until).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" })}.` :
    "That was the last time this link opens. Save what you need before you close the page.");
  // Not left in the browser's history or its address bar, for the next one at this device.
  history.replaceState(null, "", location.pathname);
}

/** What was given already, when only opening it here failed. */
let given = null;

async function start() {
  open.disabled = true;
  open.textContent = "Opening…";
  try {
    const made = await derive(link, link.password ? typed.value : "");
    given ??= await fetchSealed(link.id, made.token);
    const answer = given;
    if (answer.ok) return show(await decrypt(link.id, made.key, answer.ciphertext), answer.left, answer.until);
    given = null;
    if (answer.why === "password" && link.password && answer.left > 0) {
      say("That is not its password", `Check it and try again. ${answer.left} more ${answer.left === 1 ? "try" : "tries"}, and the link closes.`);
      typed.select();
      return;
    }
    over("This link is over", "It was opened as often as it could be, its time has passed, or the one who sent it ended it. Ask them for a new one.");
  } catch {
    say("It could not be opened", "Check your connection and try again.");
  } finally {
    open.disabled = false;
    open.textContent = "Open it";
  }
}

if (!link) {
  over("This link is not whole", "A part of it is missing: copy all of it, up to its last character, and open it again.");
} else if (!globalThis.crypto?.subtle) {
  over("This browser cannot open it", "Open the link in a newer browser.");
} else {
  password.hidden = !link.password;
  typed.required = link.password;
  form.hidden = false;
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    if (!open.disabled) void start();
  });
}
// The same page with another link in its address.
addEventListener("hashchange", () => location.hash && location.reload());
