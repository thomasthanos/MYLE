// The menu under a sign-in field or a 2FA field: which logins, passkeys and codes it offers, and when it opens; and what a right click on the page asks for.
(() => {
  const my = Object.getOwnPropertyDescriptor(globalThis, "__myle")?.value;
  if (!my || my.menu) return;
  const {
    ext, settings, settled, somethingWaits, send, siteName, plain, marked, deepAll, deepActive, usable, hintOf, loginKind, isLoginField, isSignUp, isUsernameOnly, newPasswordFields, isCodeField,
    codeBoxes, fillCode, insecureForm, setValue, fill, inspection, render, showNote, hidePanel, nothingHere, menuOpen, menuHasItems, filterMenu,
    enterMenu, note, label, item, avatarFor, glyphAvatar, genuine, anchor, setAnchor, showBadge, hideBadge, badgeLeft, badgeField,
    ask, closeQuestion, question, tell,
  } = my;

  // --- Words --------------------------------------------------------------------

  const problems = {
    ambiguousFields: "This page has several password fields. Click the one to fill, then pick the login again.",
    insecureForm: "This form would send your password over plain http, so MYLE does not fill it.",
    locked: "Your vault is locked. Unlock it in MYLE, then try again.",
    busy: "Too many requests just now. Try again in a minute.",
    wrongSite: "That login is saved for another website.",
    notFound: "That login is no longer in your vault.",
    notRunning: "MYLE is not running. Open it, then try again.",
    noTotp: "That login has no 2FA key in MYLE any more.",
    badKey: "MYLE could not read that 2FA key.",
    reloaded: "MYLE Passwords was updated. Reload this page to use it.",
    vaultError: "MYLE could not read your vault just now. Try again in a moment.",
    elevated: "MYLE runs as administrator, so this browser cannot reach it. Close MYLE and start it normally.",
    timeout: "MYLE took too long to answer. Try again.",
    notVerified: "MYLE did not hear that it is you, so nothing was filled in.",
    oldApp: "Update MYLE for this.",
  };
  /** A guarded login: MYLE asks for Windows Hello (or the master password) and the page waits. */
  const guardedNote = "This one asks that it is you: confirm it in MYLE…";

  /** What the menu says when MYLE did not answer with logins. */
  function problemItems(answer, field, passkeyLocked = false, unlockLabel = "") {
    switch (answer?.error) {
      case "locked":
        return [openButton(unlockLabel || (passkeyLocked ? "Unlock MYLE to use your passkey" : "Unlock your vault in MYLE"), "lock", field)];
      case "noVault":
        return [openButton("Create your vault in MYLE", "lock")];
      case "notRunning":
        return [openButton(passkeyLocked ? "Open MYLE to use your passkey" : "Open MYLE to fill in", "open", field)];
      case "disabled":
        return [note("Browser filling is off in MYLE. Turn it on: Password Manager → Vault settings → Browser filling.")];
      case "hostMissing":
        return [note("This browser is not connected to MYLE: MYLE is not set up for it, or Browser filling is off " +
          "(Password Manager → Vault settings → Browser filling). Opening MYLE connects your browsers by itself.")];
      case "hostForbidden":
        return [note("MYLE does not know this copy of the extension. Update MYLE, or load the copy from MYLE's folder.")];
      case "hostExited":
      case "noHost":
        return [note("MYLE could not answer this browser. Make sure MYLE is installed and up to date.")];
      case "embedded":
        return [note(`This sign-in form comes from ${answer.site}, inside ${answer.top}. ` +
          "To fill it, use the MYLE button in the browser's toolbar.")];
      case "busy":
      case "reloaded":
      case "vaultError":
      case "elevated":
      case "timeout":
        return [note(problems[answer.error])];
      default:
        return [];
    }
  }

  // --- What the menu offers --------------------------------------------------------

  const nameOf = (login) => login.title || login.site || "Login";

  /** `row`, found by its login's name and user name while the user types. */
  function findable(row, login) {
    row.dataset.find = plain(`${nameOf(login)} ${login.username ?? ""} ${login.site ?? ""}`);
    return row;
  }

  function entryButton(login) {
    const title = nameOf(login);
    const button = item(title, `${login.username || "No user name"}${login.guarded ? " · asks first" : ""}`, avatarFor(login, title), login.exact ? "" : login.site);
    button.addEventListener("click", (event) => genuine(event, button) && void fillLogin(login, anchor()));
    return findable(button, login);
  }

  /** The plain field a login was asked for by a right click: it takes the user name. */
  let askedFor = null;

  async function fillLogin(login, field) {
    hidePanel();
    // Checked before the password is even asked for.
    if (insecureForm(field)) return showNote(field, problems.insecureForm);
    if (login.guarded) showNote(field, guardedNote);
    const answer = await send({ type: "fill", id: login.id, guarded: login.guarded === true });
    if (login.guarded) hidePanel();
    const result = answer?.ok ? fill(answer, field) : { applied: false, error: answer?.error };
    if (!result.applied && answer?.ok && answer.username && field === askedFor && usable(field) && field.type !== "password") {
      return void setValue(field, answer.username);
    }
    if (!result.applied) {
      showNote(field, problems[result.error] ?? (answer?.ok ?
        "That sign-in field changed. Click it again and retry." :
        "Could not fill this login. Check its website in MYLE."));
    }
  }

  /* A code with this few seconds left is not worth typing: the next one is waited for (sites refuse a code that expired on the way). */
  const CODE_ENDING = 3;

  /** The login's current 2FA code, a fresh one when it is about to change. */
  async function freshCode({ id, guarded }) {
    const answer = await send({ type: "totp", id, guarded: guarded === true });
    if (!answer?.ok || !Number.isFinite(answer.remaining) || answer.remaining > CODE_ENDING) return answer;
    await new Promise((resolve) => setTimeout(resolve, (Math.max(0, answer.remaining) + 0.4) * 1000));
    return send({ type: "totp", id });
  }

  function codeButton(login) {
    const title = nameOf(login);
    const button = item(title, `2FA code · ${login.username || "No user name"}`, avatarFor(login, title), login.exact ? "" : login.site);
    button.addEventListener("click", async (event) => {
      if (!genuine(event, button)) return;
      const field = anchor();
      hidePanel();
      if (login.guarded) showNote(field, guardedNote);
      const answer = await freshCode(login);
      if (login.guarded) hidePanel();
      if (!answer?.ok || typeof answer.code !== "string" || !/^\d{6,8}$/.test(answer.code)) {
        return showNote(field, problems[answer?.error] ?? "MYLE could not make the code just now.");
      }
      if (!fillCode(field, answer.code)) showNote(field, "The code field changed. Click it again and retry.");
    });
    return button;
  }

  function suggestButton(fields) {
    const button = item("Use a strong password", "Made by MYLE, and kept when you send the form", glyphAvatar("sparkle"));
    button.addEventListener("click", (event) => genuine(event, button) && void putStrong(fields, anchor()));
    return button;
  }

  /** A new password in `fields`; `field` is where a word about it goes. */
  async function putStrong(fields, field) {
    hidePanel();
    if (insecureForm(fields[0])) return showNote(field, problems.insecureForm);
    const answer = await send({ type: "generate" });
    if (!answer?.ok || typeof answer.password !== "string") {
      return showNote(field, problems[answer?.error] ?? "MYLE could not make a password just now.");
    }
    if (!fields.every(usable)) return showNote(field, "The form changed. Click the password field again.");
    for (const target of fields) {
      setValue(target, answer.password);
      my.approve(target, answer.password);
    }
    showNote(field, "A strong password is filled in. When you send the form, MYLE offers to save it.", true);
  }

  /* Making an account: a user name nobody would know the user by, and an email address of its own for this website when an alias service is set up in MYLE (`answer.aliases`; an older MYLE does not say). */
  function newNameItems(field, answer) {
    if (typeof answer.aliases !== "boolean" || field.type === "password" || field.value || !isSignUp(field)) return [];
    const email = field.type === "email" || /e.?mail|ταχυδρομ|courriel|correo|почт/.test(hintOf(field));
    const make = (title, sub, glyphName, type, name) => {
      const button = item(title, sub, glyphAvatar(glyphName));
      button.addEventListener("click", async (event) => {
        if (!genuine(event, button)) return;
        const target = anchor();
        hidePanel();
        const made = await send({ type });
        if (!made?.ok || typeof made[name] !== "string") {
          // The service's own words, when it is the one that would not.
          return showNote(target, made?.error === "aliasRefused" && made.detail ? made.detail : problems[made?.error] ?? "MYLE could not make one just now.");
        }
        if (!usable(target)) return showNote(target, "The form changed. Click the field again.");
        setValue(target, made[name]);
      });
      return button;
    };
    return [
      ...(email && answer.aliases ? [make("New email alias", "For this website alone, forwards to you", "at", "alias", "alias")] : []),
      // A field for an email alone takes no other name.
      ...(field.type !== "email" && !(email && !/user/.test(hintOf(field))) ? [make("Random user name", "Two words and a number", "sparkle", "username", "username")] : []),
    ];
  }

  /** This website's name is made to look like `like`, which the vault has a login for. */
  function carefulItems(like) {
    const warning = note(`Careful: this is ${siteName}, not ${like}, which your vault has a login for.`);
    warning.classList.add("careful");
    const right = item("This website is right", "MYLE does not ask about it again", glyphAvatar("check"));
    right.addEventListener("click", (event) => {
      if (!genuine(event, right)) return;
      hidePanel();
      void send({ type: "trust" });
    });
    return [warning, right];
  }

  /* Opens MYLE; with `field`, the menu comes back on its own, with the logins (and passkeys), as soon as the vault is unlocked. */
  function openButton(label, glyphName, field = null) {
    const button = item(label, field ? "Opens MYLE · this menu comes back once it is unlocked" : "Opens MYLE on this PC", glyphAvatar(glyphName));
    button.addEventListener("click", async (event) => {
      if (!genuine(event, button)) return;
      const target = field ?? anchor();
      hidePanel();
      void send({ type: "open" });
      if (!field || !target?.isConnected) return;
      showNote(target, "Unlock your vault in MYLE: your logins show here as soon as it opens.");
      const waited = await send({ type: "waitUnlocked" });
      if (!target.isConnected) return;
      if (waited?.unlocked) {
        target.focus();
        void open(target);
      } else if (anchor() === target) {
        hidePanel();
      }
    });
    return button;
  }

  /* The logins whose user name this page already shows: on a password step (Google's, say) the account chosen before, from a user name field, visible or hidden, or the page's own text. Empty when none, or all. */
  function accountsOnPage(logins, field) {
    const typed = deepAll("input")
      .filter((el) => el !== field && el.type !== "password" && el.value &&
        (marked(el, "username") || marked(el, "email") || /user|mail|login|identifier|account/i.test(`${el.name} ${el.id}`)))
      .map((el) => el.value.trim().toLowerCase());
    const text = (document.body?.innerText ?? "").slice(0, 60_000).toLowerCase();
    const named = logins.filter((login) => {
      const name = (login.username ?? "").trim().toLowerCase();
      if (name.length < 3) return false;
      if (typed.includes(name)) return true;
      // A whole word of the page, not part of a longer one.
      const escaped = name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      return new RegExp(`(^|[^\\p{L}\\p{N}._@-])${escaped}($|[^\\p{L}\\p{N}._@-])`, "u").test(text);
    });
    return named.length < logins.length ? named : [];
  }

  // --- Showing it ---------------------------------------------------------------------

  /* Fields that showed a menu with nothing to click (only a note): it is not shown again on every click there; the mark still shows it. */
  const noted = new WeakSet();

  /* Shows `items` for `field`, unless they are only a note already shown there (`forced`: asked from the mark, shown anyway). */
  function offerItems(field, items, forced) {
    const notesOnly = items.every((el) => el.classList?.contains("note"));
    if (notesOnly && !forced && noted.has(field)) return nothingHere();
    if (notesOnly) noted.add(field);
    render(field, items);
  }

  /* On a 2FA code field: the codes of this site's logins that have a key. Nothing at all when none has (the code may come by SMS or email). */
  async function showCodesFor(field, forced = false) {
    setAnchor(field);
    const answer = await send({ type: "logins" });
    if (anchor() !== field || !field.isConnected) return;
    if (!answer?.ok) {
      const items = problemItems(answer, field, false, "Unlock your vault in MYLE for the 2FA code");
      return items.length ? offerItems(field, items, forced) : nothingHere();
    }
    const withCodes = (answer.logins ?? []).filter((login) => login.totp === true);
    if (!withCodes.length) {
      return forced ?
        offerItems(field, [note(`No login for ${siteName} in MYLE has a 2FA key. Add it in MYLE, or read the site's QR code from the MYLE button in the toolbar.`)], true) :
        nothingHere();
    }
    // The account the page already names comes first.
    const named = accountsOnPage(withCodes, field);
    render(field, [...named, ...withCodes.filter((login) => !named.includes(login))].map(codeButton));
  }

  /* On a sign-in field: this site's passkeys and logins, and a new password where one is asked for. By itself (not `forced` from the mark) it opens only when it has something to give: a field that may just want an email address (a newsletter's) shows nothing when no login is saved here, or while the vault is locked. */
  async function showLoginsFor(field, forced = false) {
    setAnchor(field);
    const fresh = newPasswordFields(field);
    const sure = loginKind(field) !== "maybe";
    const [answer, choices] = await Promise.all([send({ type: "logins" }), my.passkeyChoices()]);
    const { items: passkeys, locked: passkeyLocked } = choices;
    if (anchor() !== field || !field.isConnected) return;
    const items = [...passkeys];
    if (answer?.ok) {
      const logins = answer.logins ?? [];
      // A new password only while the vault is open, so it can be saved.
      const suggestion = fresh.fields.length ? suggestButton(fresh.fields) : null;
      if (suggestion && fresh.marked) items.push(suggestion);
      // The accounts the page already names, then the rest.
      const named = accountsOnPage(logins, field);
      items.push(...named.map(entryButton));
      if (named.length) items.push(label("Other logins for this site"));
      items.push(...logins.filter((login) => !named.includes(login)).map(entryButton));
      if (suggestion && !fresh.marked) items.push(suggestion);
      items.push(...newNameItems(field, answer));
      if (typeof answer.like === "string" && answer.like) items.unshift(...carefulItems(answer.like));
      if (!items.length) {
        if (!forced) return nothingHere();
        items.push(note(`No saved login for ${siteName}. Sign in as usual and MYLE offers to keep it, or add this website to a login in MYLE.`));
      }
    } else {
      if (sure || forced || passkeys.length) items.push(...problemItems(answer, field, passkeyLocked));
      if (!items.length) return nothingHere();
    }
    offerItems(field, items, forced);
    // Typed before the menu came: only what goes with it.
    if (answer?.ok && field.type !== "password" && field.value) filterMenu(field.value);
  }

  /* An account's email beside its user name: it is not what goes with the password, so it has no logins, only a new address. */
  const isNewName = (field) => !isLoginField(field) && !isCodeField(field) && isUsernameOnly(field) && isSignUp(field);

  async function showNewNamesFor(field, forced = false) {
    setAnchor(field);
    const answer = await send({ type: "logins" });
    if (anchor() !== field || !field.isConnected) return;
    const items = answer?.ok ? newNameItems(field, answer) : forced ? problemItems(answer, field) : [];
    return items.length ? render(field, items) : nothingHere();
  }

  /** The menu for `field`: its codes, a new name, or its logins. */
  const open = (field, forced = false) =>
    (isCodeField(field) && !isLoginField(field) ? showCodesFor(field, forced) : isNewName(field) ? showNewNamesFor(field, forced) : showLoginsFor(field, forced));

  /** Opens the menu for a clicked field, if it is a sign-in or 2FA field, or one of a card's or an address's form. */
  function clicked(field) {
    const form = field && my.formAt?.(field);
    if (form) {
      if (anchor() !== field || !menuHasItems()) void my.openForm(field, form.kind);
      return true;
    }
    if (!field || !(isLoginField(field) || isCodeField(field) || isNewName(field))) return false;
    // Clicked again while the menu shows only a note: look again.
    if (anchor() !== field || !menuHasItems()) void open(field);
    return true;
  }

  // --- When it opens -------------------------------------------------------------------------

  const inMenu = (path) => my.host !== null && path.includes(my.host);

  // A click (not mere focus, which pages move around by themselves) opens it.
  document.addEventListener(
    "mousedown",
    (event) => {
      if (!event.isTrusted || event.button !== 0) return;
      const path = event.composedPath();
      if (inMenu(path)) return;
      const field = path.find((el) => el instanceof HTMLInputElement);
      if (clicked(field)) return;
      hidePanel();
      // Some sign-in forms keep their fields read-only until they get the focus (against the browser's own autofill): looked at again then.
      if (field?.readOnly && ["text", "email", "tel", "password"].includes(field.type)) {
        setTimeout(() => !field.readOnly && deepActive() === field && clicked(field), 0);
      }
    },
    true,
  );

  /* The field that has the focus gets MYLE's mark when it surely signs in, or takes a code. */
  document.addEventListener(
    "focusin",
    (event) => {
      if (!event.isTrusted) return;
      const path = event.composedPath();
      if (inMenu(path)) return;
      const field = path.find((el) => el instanceof HTMLInputElement);
      const wanted = field && settings.mark && !codeBoxes(field).length &&
        (["password", "user", "step"].includes(loginKind(field)) || isCodeField(field) || my.marksForm?.(field));
      if (wanted) showBadge(field);
      else hideBadge();
    },
    true,
  );
  document.addEventListener("focusout", (event) => {
    if (event.isTrusted && badgeField() && event.composedPath()[0] === badgeField()) badgeLeft();
  }, true);

  /** A click on the mark: the menu, whatever there is to say; a second one closes it. */
  my.badgeClicked = (field) => {
    if (menuOpen() && anchor() === field) return hidePanel();
    if (deepActive() !== field) field.focus();
    my.badgeOpened();
    const form = my.formAt?.(field);
    if (form) void my.openForm(field, form.kind, true);
    else void open(field, true);
  };

  document.addEventListener(
    "input",
    (event) => {
      const field = event.composedPath()[0];
      if (!event.isTrusted || field !== anchor()) return;
      // A user name being typed narrows the menu down; a password being typed needs none.
      if (field.type !== "password") filterMenu(field.value);
      else if (menuOpen()) hidePanel();
    },
    true,
  );

  document.addEventListener(
    "keydown",
    (event) => {
      if (!event.isTrusted) return;
      const target = event.composedPath()[0];
      if (target === my.host) return; // Keys inside the menu are the menu's (layer.js).
      if (event.key === "Escape" && menuOpen()) hidePanel();
      else if (event.key === "Escape" && badgeField()) hideBadge();
      else if (event.key === "ArrowDown" && target === anchor() && enterMenu()) event.preventDefault();
    },
    true,
  );

  addEventListener("pagehide", hidePanel);

  // --- From the toolbar and the keyboard ---------------------------------------------------------

  /* The keys for the menu (Ctrl+Shift+L): for the field that has the focus, or the page's own sign-in field. */
  function openFromKeys() {
    // Every frame hears the keys: only the one the user is in answers.
    if (window === window.top ? document.activeElement instanceof HTMLIFrameElement : !document.hasFocus()) return false;
    const focused = deepActive();
    const fits = (field) => field instanceof HTMLInputElement && (isLoginField(field) || isCodeField(field));
    const form = focused instanceof HTMLInputElement && my.formAt?.(focused);
    if (form) {
      void my.openForm(focused, form.kind, true);
      return true;
    }
    const field = fits(focused) ? focused :
      deepAll("input").filter((el) => fits(el) && loginKind(el) !== "maybe").sort((a, b) => (loginKind(a) === "password") - (loginKind(b) === "password"))[0];
    if (!field) return false;
    if (deepActive() !== field) field.focus();
    void open(field, true);
    return true;
  }

  // --- From a right click ------------------------------------------------------------------------

  let rightClicked = null;
  document.addEventListener("contextmenu", (event) => {
    if (event.isTrusted) rightClicked = event.composedPath().find((el) => el instanceof HTMLInputElement) ?? null;
  }, true);

  /** What each thing to copy is called, and which logins have it. */
  const COPIES = {
    username: ["user name", (login) => !!login.username],
    password: ["password", (login) => login.hasPassword !== false],
    totp: ["2FA code", (login) => login.totp === true],
  };

  async function copyLogin(login, what) {
    if (login.guarded) tell(guardedNote);
    const answer = await send({ type: "copyHere", id: login.id, field: what, guarded: login.guarded === true });
    const [name] = COPIES[what];
    tell(answer?.ok ? `The ${name} of ${login.username || nameOf(login)} is copied.` : problems[answer?.error] ?? "MYLE could not copy that just now.");
  }

  /** Copies from the site's login; from one of several, on MYLE's card. */
  async function copyFrom(what) {
    const [name, has] = COPIES[what];
    const answer = await send({ type: "logins" });
    if (!answer?.ok) return tell(problems[answer?.error] ?? "MYLE could not answer. Open it, then try again.");
    const logins = (answer.logins ?? []).filter(has);
    if (!logins.length) return tell(`No login for ${siteName} in your vault has a ${name}.`);
    if (logins.length === 1) return copyLogin(logins[0], what);
    if (question()) return;
    const list = document.createElement("div");
    list.className = "choices";
    list.append(...logins.map((login) => {
      const row = item(nameOf(login), login.username || "No user name", avatarFor(login, nameOf(login)), login.exact ? "" : login.site);
      row.addEventListener("click", (event) => {
        if (!genuine(event, row)) return;
        closeQuestion();
        void copyLogin(login, what);
      });
      return row;
    }));
    ask("copy", `Copy a ${name}`, `Of which login for ${siteName}?`, [["Cancel", false, closeQuestion]], [list]);
  }

  function chosen(what) {
    if (Object.hasOwn(COPIES, what)) return void copyFrom(what);
    const field = rightClicked?.isConnected ? rightClicked : deepActive();
    if (!(field instanceof HTMLInputElement) || !usable(field)) return;
    if (what === "strong") {
      const fresh = newPasswordFields(field).fields;
      return void putStrong(fresh.length ? fresh : [field], field);
    }
    if (what !== "fill") return;
    askedFor = field;
    if (deepActive() !== field) field.focus();
    const form = my.formAt?.(field);
    if (form) void my.openForm(field, form.kind, true);
    else void open(field, true);
  }

  // --- Opened from the toolbar popup with a login to fill in ----------------------------------------

  const LAUNCH_WAIT = 20_000;
  async function fillLaunched() {
    if (!(await send({ type: "launched" }))?.id) return;
    const until = Date.now() + LAUNCH_WAIT;
    while (Date.now() < until) {
      const field = deepAll("input").find((el) => ["password", "user", "step"].includes(loginKind(el)));
      if (field) {
        const login = await send({ type: "launched", taken: true });
        if (login?.id) await fillLogin(login, field);
        return;
      }
      await new Promise((resolve) => setTimeout(resolve, 400));
    }
  }
  if (window === window.top) void settled.then(() => somethingWaits() && fillLaunched());

  // The popup's census of the tab's frames, its "Fill" and the keys land here.
  ext.runtime.onMessage.addListener((message, sender, sendResponse) => {
    if (sender.id !== ext.runtime.id) return;
    if (message?.type === "census" && typeof message.round === "string") {
      // Answered with a message of our own, so the browser tells the extension which frame and address this is; never through sendResponse, which would end the census at the first frame.
      void send({ type: "present", round: message.round, ...inspection(), ...my.formsHere?.() });
    } else if (message?.type === "apply") {
      sendResponse(message.origin === location.origin ?
        fill(message, null) : { applied: false, error: "pageChanged" });
    } else if (message?.type === "openMenu") {
      sendResponse({ opened: openFromKeys() });
    } else if (message?.type === "chosen") {
      chosen(message.what);
    }
  });

  Object.assign(my, { menu: true, problems, problemItems, guardedNote, open, showCodesFor, accountsOnPage });
})();
