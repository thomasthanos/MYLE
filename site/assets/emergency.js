// "Say no" from the email about an emergency request. Nothing happens before the button is pressed: mail programs open links by themselves to look at them.
import { ACCOUNT, VISITOR } from "./share-open.js";

/** `#<id>.<token>`; null for anything else. */
export function readRequest(hash) {
  const found = /^#([0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12})\.([0-9a-f]{64})$/.exec(hash);
  return found && { p_id: found[1], p_token: found[2] };
}

/** Whether it was still there to say no to. */
export async function deny(request, call = fetch) {
  const answer = await call(`${ACCOUNT}/rest/v1/rpc/password_emergency_deny`, {
    method: "POST", referrerPolicy: "no-referrer", cache: "no-store",
    headers: { apikey: VISITOR, Authorization: `Bearer ${VISITOR}`, "Content-Type": "application/json" },
    body: JSON.stringify(request),
  });
  if (!answer.ok) throw new Error(String(answer.status));
  return (await answer.json()) === true;
}

if (typeof document !== "undefined") {
  const [heading, copy, button, note] = ["heading", "copy", "deny", "note"].map((id) => document.getElementById(`emergency-${id}`));
  const say = (title, text) => {
    heading.textContent = title;
    copy.textContent = text;
    heading.focus({ preventScroll: true });
  };
  const request = readRequest(location.hash);
  if (!request) {
    note.hidden = true;
    say("This link is not complete", "Open it from the email again, or copy all of it. You can answer in MYLE as well: Password Manager, Emergency access.");
  } else {
    button.hidden = false;
    button.addEventListener("click", async () => {
      button.disabled = true;
      try {
        const denied = await deny(request);
        button.hidden = note.hidden = true;
        if (denied) say("You said no", "They see nothing. If you no longer want them as your emergency contact, remove them in MYLE: Password Manager, Emergency access.");
        else say("There is nothing to say no to any more", "It was answered already, or they can see your passwords by now. Look in MYLE: Password Manager, Emergency access. There you can close it at any time.");
        history.replaceState(null, "", location.pathname);
      } catch {
        button.disabled = false;
        say("That did not work", "Check your connection and try again, or answer in MYLE: Password Manager, Emergency access.");
      }
    });
  }
  addEventListener("hashchange", () => location.hash && location.reload());
}
