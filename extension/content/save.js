// Offering to save a login: what the user typed and sent, the wait to see whether it went through, and the card that asks.
(() => {
  const my = Object.getOwnPropertyDescriptor(globalThis, "__myle")?.value;
  if (!my || my.save) return;
  const {
    ext, settings, settled, somethingWaits, send, siteName, plain, getAttr, queryAll, deepAll, visible, marked, passwordFields,
    isCardCode, isUsernameOnly, stepKind, usernameSent, newPasswordFields, icon, avatarFor, glyphAvatar, item, offer, drawCard, cardButton, question,
  } = my;

  // --- What was sent -----------------------------------------------------------------

  /** What the user typed (or picked in the menu) into each password field. */
  const approved = new WeakMap();
  /** The user name field typed in last: in a two-step sign-in it is on its own, often outside any form. */
  let lastName = null;
  document.addEventListener(
    "input",
    (event) => {
      const field = event.composedPath()[0];
      if (!event.isTrusted || !(field instanceof HTMLInputElement)) return;
      if (field.type === "password") approved.set(field, field.value);
      else if (isUsernameOnly(field)) lastName = field;
    },
    true,
  );

  /** In a sign-up or password-change form, the new password; else the one. */
  function sentPassword(fields) {
    const flagged = fields.find((el) => marked(el, "new-password"));
    if (flagged) return flagged;
    // The form's own words tell the new one from the one in use.
    const fresh = fields.length > 1 ? fields.find((el) => newPasswordFields(el).fields.includes(el)) : null;
    if (fresh) return fresh;
    const [last, before] = [fields.at(-1), fields.at(-2)];
    return before && before.value === last.value ? last : fields[0];
  }

  let lastSent = "";

  /* A form with a password was sent. Kept by the extension until a page of the site shows that it went through. */
  function captureFrom(form) {
    const fields = (form ? queryAll(form, 'input[type="password"]') : deepAll('input[type="password"]')).filter((el) => el.value && !isCardCode(el));
    if (!fields.length) return captureName(form);
    // The hidden "security code" of a card's form.
    if (my.formAt?.(fields[0])?.kind === "card") return;
    const password = sentPassword(fields);
    // Only what the user typed: a value a script put there is never offered.
    if (approved.get(password) !== password.value) return;
    const username = usernameSent(fields[0]);
    // The click on the button and the form's submit are one sending.
    const key = `${username}\n${password.value}`;
    if (key === lastSent) return;
    lastSent = key;
    setTimeout(() => lastSent === key && (lastSent = ""), 5000);
    // The next page looks for the offer only when it knows there may be one: said first, before this page goes.
    waits();
    void send({ type: "submitted", username, password: password.value }).then(() => {
      // A 2FA step that comes on this same page (a web app): watched for.
      void my.watchForCode?.();
      if (window === window.top) void watchOutcome(password);
    });
  }

  /** For the next few minutes, pages ask the extension whether something waits for them. */
  function waits() {
    try {
      void ext.storage.local.set({ recent: Date.now() + 5 * 60_000 }).catch(() => {});
    } catch {
      // This copy has lost its extension.
    }
  }

  /* The first step of a two-step sign-in: the user name, kept for the password's step of this tab. */
  function captureName(form) {
    const field = (form ? queryAll(form, "input") : [lastName]).find((el) =>
      isUsernameOnly(el) && el.value.trim() && stepKind(el) === "step");
    if (field) void send({ type: "step", username: field.value.trim().slice(0, 256) });
  }

  /** How long a sign-in that stays on its page may take, and how often it is looked at. */
  const OUTCOME_WAIT = 30_000;
  const OUTCOME_EVERY = 500;
  let watching = null;

  /* A sign-in that stays on this page (a web app changing its own view): once its form is gone or the address changed, the offer shows here. A form still there after a while was refused, or waits for something else: the login is then offered by the next page, if one comes. */
  async function watchOutcome(password) {
    const turn = (watching = {});
    const sentFrom = location.href;
    const until = Date.now() + OUTCOME_WAIT;
    while (Date.now() < until) {
      await new Promise((resolve) => setTimeout(resolve, OUTCOME_EVERY));
      if (watching !== turn) return;
      if (location.href !== sentFrom || !password.isConnected || !visible(password)) {
        // A moment for what comes after it to be drawn: the form again with an error, or the way in.
        await new Promise((resolve) => setTimeout(resolve, OUTCOME_EVERY));
        if (watching === turn && await offerSave()) return;
      }
    }
  }

  document.addEventListener(
    "submit",
    (event) => event.isTrusted && event.target instanceof HTMLFormElement && captureFrom(event.target),
    true,
  );
  document.addEventListener(
    "keydown",
    (event) => {
      if (!event.isTrusted || event.key !== "Enter") return;
      const target = event.composedPath()[0];
      if (target instanceof HTMLInputElement && (target.type === "password" || isUsernameOnly(target))) captureFrom(target.form);
    },
    true,
  );

  /** What a button that sends a sign-in or sign-up says. */
  const SEND_WORDS = /log.?in|sign.?in|sign.?on|continue|\bnext\b|sign.?up|register|create (?:an |your )?account|save|change password|update password|συνδεση|εισοδος|εγγραφη|συνεχεια|επομενο|αποθηκευση|αλλαγη κωδικου|anmelden|einloggen|weiter|registrieren|speichern|connexion|se connecter|suivant|continuer|s'inscrire|iniciar sesion|siguiente|continuar|accedi|avanti|continua|entrar|inloggen|volgende|zaloguj|dalej|giris yap|devam|во[ий]ти|далее|продолжить/;
  const says = (el) => plain((el.textContent ?? "").slice(0, 200));

  /* The part of the page around `el` that holds a password field, if any (a link or a div acting as the button of a formless sign-in). */
  function passwordGroupOf(el) {
    let scope = el.parentElement;
    for (let depth = 0; scope && depth < 6; depth++, scope = scope.parentElement) {
      if (queryAll(scope, 'input[type="password"]').length) return scope;
    }
    return null;
  }

  // Many sign-in pages send with a script, not a form: a click on a submit button, on a link or element acting as one, or Enter in the field, counts too.
  document.addEventListener(
    "click",
    (event) => {
      if (!event.isTrusted) return;
      const path = event.composedPath();
      const button = path.find(
        (el) => el instanceof HTMLButtonElement || (el instanceof HTMLInputElement && el.type === "submit"),
      );
      if (button) {
        if (button.type === "submit" || SEND_WORDS.test(says(button))) captureFrom(button.form ?? passwordGroupOf(button));
        return;
      }
      const control = path.find((el) => el instanceof HTMLAnchorElement ||
        (el instanceof Element && getAttr(el, "role") === "button"));
      if (!control || !SEND_WORDS.test(says(control))) return;
      const group = control.closest("form") ?? passwordGroupOf(control);
      if (group) captureFrom(group);
    },
    true,
  );

  // --- The card ----------------------------------------------------------------------------

  let offerShown = "";
  /** An offer came while a question (a passkey, a 2FA key) was on the card: asked for again after it. */
  let afterQuestion = false;

  /* Asks the extension whether a login waits to be saved, and offers it here. True once there is nothing more to look for. */
  async function offerSave() {
    if (!settings.offers) return true;
    if (question()) {
      afterQuestion = true;
      return true;
    }
    // The sign-in form is shown again: the password was most likely refused. The login waits (for the next page) rather than being offered now.
    if (passwordFields().length) return false;
    const pending = await send({ type: "pending" });
    if (typeof pending?.nonce !== "string" || offerShown === pending.nonce) return true;
    offerShown = pending.nonce;
    showOffer(pending);
    return true;
  }

  my.cardFree = () => {
    if (!afterQuestion) return;
    afterQuestion = false;
    void offerSave();
  };

  /** A line of the card's small form. */
  function cardField(name, value) {
    const box = document.createElement("label");
    const input = document.createElement("input");
    input.value = value;
    input.autocomplete = "off";
    input.spellcheck = false;
    box.append(name, input);
    return { box, input };
  }

  /* "Save this login?": as a new one, whose name and user name can be changed, or in one of the site's own. The list to choose from is there at once only when nothing says which one it is (a password-change form names nobody). */
  function showOffer(pending) {
    const logins = Array.isArray(pending.logins) ? pending.logins : [];
    const text = document.createElement("p");
    const say = (words) => (text.textContent = words);
    const name = cardField("Name", pending.title || pending.site || siteName);
    const user = cardField("User name", pending.username ?? "");
    const fields = document.createElement("div");
    fields.className = "fields";
    fields.append(name.box, user.box);
    const choices = document.createElement("div");
    choices.className = "choices";
    choices.setAttribute("role", "radiogroup");
    choices.setAttribute("aria-label", "Save as");
    /** The login it goes into; null for a new one. */
    let into = logins.find((login) => login.id === pending.into) ?? null;
    choices.hidden = !logins.length || !!pending.username || (into !== null && logins.length === 1);
    /** The one it goes into, while the list is not there. */
    const target = document.createElement("div");
    target.className = "choices";
    const other = document.createElement("button");
    other.className = "link";
    other.addEventListener("click", (event) => {
      if (!event.isTrusted) return;
      choices.hidden = false;
      choose(into);
    });
    const rows = [];
    const save = cardButton("Save", "primary", run);
    let over = false;
    let end = () => {};
    // A question that took the card meanwhile keeps it.
    const card = (between, row) => !question() && drawCard(title(), between, row, over ? null : later);
    const title = () => (over ? "MYLE" : logins.length && pending.into ? "Update the saved password?" : "Save this login?");
    /** Says how it went, then goes. */
    const settle = (words, ms) => {
      say(words);
      card([text], []);
      setTimeout(end, ms);
    };

    function choose(login) {
      into = login;
      for (const row of rows) {
        const on = row.login === login;
        row.button.classList.toggle("on", on);
        row.button.setAttribute("aria-checked", String(on));
      }
      fields.hidden = login !== null;
      target.hidden = login === null || !choices.hidden;
      target.replaceChildren(...(target.hidden ? [] : [choice(login, false)]));
      other.hidden = !logins.length || !choices.hidden;
      other.textContent = login ? "It is another login…" : "Put it in a login you have…";
      save.textContent = login ? "Update" : "Save";
      say(login ?
        `The password of ${login.username || login.title || pending.site} is replaced. The one it has now stays in its history.` :
        `Kept encrypted in your MYLE vault.`);
      if (pending.locked) text.append(pending.closed ? " MYLE is not running: Save opens it for you to unlock." : " Your vault is locked: Save opens MYLE for you to unlock it.");
    }

    /** A row of the list, or (not `live`) the one that stands for it. */
    function choice(login, live = true) {
      const button = item(login ? login.title || login.site : "A new login", login ? login.username || "No user name" : `For ${pending.site}`,
        login ? avatarFor(login, login.title || login.site || "?") : glyphAvatar("plus"), login && !login.exact ? login.site : "");
      if (!live) {
        button.disabled = true;
        return button;
      }
      button.setAttribute("role", "radio");
      const tick = icon("check");
      tick.className = "tick";
      button.append(tick);
      button.addEventListener("click", (event) => event.isTrusted && choose(login));
      rows.push({ login, button });
      return button;
    }
    if (logins.length) choices.append(...logins.map((login) => choice(login)), choice(null));

    async function run(button) {
      button.disabled = true;
      if (pending.locked) say("Unlock your vault in MYLE: the login is saved as soon as it opens.");
      const answer = await send({
        type: "save", nonce: pending.nonce, id: into?.id ?? null,
        title: name.input.value.trim().slice(0, 200), username: user.input.value.trim().slice(0, 256),
      });
      over = answer?.ok === true || answer?.error === "expired";
      if (answer?.ok) return settle(answer.already ? "It was already in your vault." : answer.updated ? "The saved password is updated." : "Saved in your vault.", 2200);
      if (answer?.error === "expired") return settle("This offer has expired. Add the login in MYLE instead.", 4000);
      button.disabled = false;
      say(answer?.error === "locked" ? "Your vault is still locked. Unlock it in MYLE, then press Save again." :
        my.problems[answer?.error] ?? "It could not be saved. Try again, or add it in MYLE.");
    }

    const later = () => {
      over = true;
      end();
      void send({ type: "dismiss", nonce: pending.nonce });
    };
    const never = cardButton("Never here", "quiet", () => {
      over = true;
      void send({ type: "never", nonce: pending.nonce });
      settle(`MYLE no longer asks on ${pending.site}. The list is in the toolbar button's settings.`, 3600);
    });
    never.title = `Never offer to save logins on ${pending.site}`;
    const buttons = [never, cardButton("Not now", "", later), save];

    choose(into);
    let told = false;
    end = offer(() => {
      if (over) return end();
      card([target, choices, fields, text, other], buttons);
      if (told) return;
      told = true;
      // Still here after a moment (not a page that redirects on): the offer is made, and not shown again on a reload or another page.
      setTimeout(() => !document.hidden && void send({ type: "offerSettled", nonce: pending.nonce }), 2000);
      // Left alone it goes, as the extension's own copy of the login does.
      setTimeout(() => !over && later(), pending.wait ?? 180_000);
    });
  }

  Object.assign(my, { save: true, offerSave, captureFrom, approve: (field, value) => approved.set(field, value), wasTyped: (field) => approved.get(field) === field.value });

  // The offer shows once, in the page itself, not in its frames; and the extension is woken only when something waits.
  if (window === window.top) void settled.then(() => somethingWaits() && offerSave());
})();
