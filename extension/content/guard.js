// The right website? A password typed by hand where the vault has no login: MYLE looks, as the user leaves the field, whether it is the password of another website, and whether this one's name is made to look like one the vault knows. If so it asks, and the form waits for the answer. On a website the vault knows nothing is looked at, and a MYLE that does not answer at once holds nothing up.
(() => {
  const my = Object.getOwnPropertyDescriptor(globalThis, "__myle")?.value;
  if (!my || my.guard) return;
  const { settings, send, siteName, queryAll, deepAll, marked, newPasswordFields, isCardCode, setValue, wasTyped, ask, closeQuestion, question, visible } = my;

  /** Longer than this, and the form goes: a slow MYLE never stops a sign-in. */
  const PATIENCE = 1500;
  const ID = "guard";
  /** What is known of each password field: `{ value, state }`, `asking`, `fine` or `held`. */
  const looked = new WeakMap();
  /** Whether this website is watched, asked once a password is being typed (a promise); null: not asked yet. */
  let watch = null;
  /** The user said this website is right. */
  let trusted = false;
  /** What goes on once they have: the sending that was stopped. */
  let onward = null;

  const watched = () => (watch ??= send({ type: "guard" }).then((answer) => {
    // Locked, or not running: looked at again with the next password.
    if (!answer?.ok) setTimeout(() => (watch = null), 10_000);
    return answer?.watch === true;
  }));

  const worth = (field) => field instanceof HTMLInputElement && field.type === "password" && !trusted && settings.guard &&
    field.value.length >= 4 && wasTyped(field) && !isCardCode(field);

  /** Looks at what is typed in `field`, once for each password. */
  function look(field) {
    const known = looked.get(field);
    if (known?.value === field.value) return known;
    const mine = { value: field.value, state: "asking", found: null, done: null };
    looked.set(field, mine);
    mine.done = (async () => {
      const answer = await watched() ? await send({ type: "elsewhere", password: mine.value }) : null;
      const of = Array.isArray(answer?.of) ? answer.of : [];
      const like = typeof answer?.like === "string" ? answer.like : "";
      mine.found = answer?.ok && (of.length || like) ? { of, like } : null;
      mine.state = mine.found && !trusted ? "held" : "fine";
      return mine;
    })();
    return mine;
  }

  /** The words for what was found. */
  function wordsFor({ of, like }, field) {
    const named = of.map((login) => (login.title && login.title !== login.site ? `${login.title} (${login.site})` : login.site)).join(", ");
    if (like) {
      return [`This is not ${like}`, named ?
        `You are on ${siteName}, and the password you typed is the one of ${named}. The name is made to look like it: someone may be after your password.` :
        `You are on ${siteName}. Your vault has a login for ${like}, and the two names are easily taken for each other.`];
    }
    if (marked(field, "new-password") || newPasswordFields(field).fields.length) {
      return ["You use this password already", `It is the password of ${named}. If one of the two websites loses it, the other is open too: a new one is safer.`];
    }
    return ["This password is of another website", `You are on ${siteName}, and the password you typed is the one of ${named}.`];
  }

  /** Asks, if nothing else is being asked. True while the question is up. */
  function warn(field, mine) {
    if (mine.state !== "held") return false;
    if (question()) return question() === ID;
    if (window !== window.top && (innerWidth < 320 || innerHeight < 220)) return false;
    const [title, line] = wordsFor(mine.found, field);
    ask(ID, title, line, [
      ["It is right", false, () => {
        trusted = true;
        const go = onward;
        onward = null;
        closeQuestion();
        void send({ type: "trust" });
        go?.();
      }],
      ["Clear the password", true, () => {
        onward = null;
        for (const other of deepAll('input[type="password"]')) if (other.value === mine.value) setValue(other, "");
        looked.delete(field);
        closeQuestion();
      }],
    ]);
    return true;
  }

  document.addEventListener("input", (event) => {
    const field = event.composedPath()[0];
    // Asked with the first letters, so the answer is there by the time the form is sent.
    if (event.isTrusted && field instanceof HTMLInputElement && field.type === "password" && !trusted && settings.guard) void watched();
  }, true);
  document.addEventListener("focusout", (event) => {
    const field = event.composedPath()[0];
    if (event.isTrusted && worth(field)) void look(field).done.then((mine) => field.value === mine.value && field.isConnected && visible(field) && warn(field, mine));
  }, true);

  /** The password fields of what is being sent that are not known to be fine. */
  const inDoubt = (scope) => queryAll(scope, 'input[type="password"]').filter(worth).map((field) => [field, look(field)]).filter(([, mine]) => mine.state !== "fine");

  // Before the page hears of it, and before MYLE's own look at what was sent (save.js).
  addEventListener("submit", (event) => {
    const form = event.target;
    if (!event.isTrusted || !(form instanceof HTMLFormElement)) return;
    const doubts = inDoubt(form);
    if (!doubts.length) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    const { submitter } = event;
    const again = () => form.isConnected && HTMLFormElement.prototype.requestSubmit.call(form, submitter?.form === form ? submitter : undefined);
    const held = doubts.find(([, mine]) => mine.state === "held");
    if (held) {
      onward = again;
      if (!warn(...held)) letGo(doubts, again);
      return;
    }
    const patience = new Promise((resolve) => setTimeout(resolve, PATIENCE));
    void Promise.race([Promise.all(doubts.map(([, mine]) => mine.done)), patience]).then(() => {
      const found = doubts.find(([, mine]) => mine.state === "held");
      onward = again;
      if (!found || !warn(...found)) letGo(doubts, again);
    });
  }, true);

  function letGo(doubts, again) {
    onward = null;
    for (const [, mine] of doubts) mine.state = "fine";
    again();
  }

  // A sign-in sent by a script of the page: its button, and Enter, wait while the question is up.
  const waiting = (event) => {
    if (!event.isTrusted || question() !== ID || event.composedPath().includes(my.host)) return;
    if (event.type === "keydown" && event.key !== "Enter") return;
    const control = event.composedPath().find((el) => el instanceof HTMLButtonElement || (el instanceof HTMLInputElement && (event.type === "keydown" || el.type === "submit")) ||
      (el instanceof Element && my.getAttr(el, "role") === "button"));
    if (!control) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    if (event.type === "click") onward = () => control.isConnected && control.click();
  };
  addEventListener("click", waiting, true);
  addEventListener("keydown", waiting, true);

  Object.assign(my, { guard: true });
})();
