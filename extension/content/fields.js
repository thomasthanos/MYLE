// Which fields of a page are which: a user name, a password (the one in use, or a new one), a 2FA code; and filling them the way typing does.
(() => {
  const my = Object.getOwnPropertyDescriptor(globalThis, "__myle")?.value;
  if (!my || my.fields) return;
  const { getAttr, autocompleteOf, queryAll, deepAll, deepActive, closestDeep, plain } = my;
  const LOCAL = ["localhost", "127.0.0.1"];

  // --- Words --------------------------------------------------------------------- What fields and forms call things, in the languages of the sites people use most: without accents and in lowercase (`plain`).

  /** A user name, an email or whatever else a site signs people in with. */
  const USER_WORDS = /user|login|log.?in|e.?mail|account|identifier|member.?(?:id|no|number)|customer.?(?:id|no|number)|χρηστ|λογαριασμ|ταχυδρομ|κινητο|benutzer|nutzer|anmelde|konto|kennung|identifiant|utilisateur|compte|courriel|usuari|correo|cuenta|utente|conta|gebruiker|uzytkownik|kullan[iı]c|логин|почт|пользовател/;
  /** On a field that signs in, not on one that only asks for an email. */
  const SIGN_IN_FIELD = /user.?(?:name|id)|login|log.?in|identifier|account.?(?:name|id)|χρηστ|benutzer|nutzername|anmelde|kennung|identifiant|utilisateur|usuari|utente|gebruikersnaam|uzytkownik|kullan[iı]c|логин|пользовател/;
  /** What a sign-in page, its form or its button says. */
  const SIGN_IN_WORDS = /log.?in|log.?on|sign.?in|sign.?on|\bsso\b|authenticat|συνδεση|συνδεθ|εισοδος|anmeld|einlogg|connexion|connecter|identifier|iniciar sesion|acceder|ingresar|accedi|\bentrar\b|inloggen|aanmelden|zaloguj|giris yap|oturum ac|во[ий]ти|вход/;
  /** A form that only collects an address: no sign-in. */
  const MAILING_WORDS = /newsletter|subscri|mailing|keep me posted|get updates|contact.?(?:us|form)|ενημερωτικ|επικοινων|kontakt|abonnier|abonne[rz]|suscrib|iscriviti|nieuwsbrief|подпис/;
  /** Making an account. */
  const SIGN_UP_WORDS = /sign.?up|regist|create (?:an |your |a new )?account|join (?:now|free|us)|εγγραφ|δημιουργ\S* (?:\S+ )?λογαριασμ|konto erstellen|neues konto|inscri|creer (?:un |votre )?compte|crear (?:una |tu )?cuenta|crea (?:un )?account|criar conta|zarejestruj|uye ol|kaydol|регистрац/;
  /** The password in use now, in a form that changes it. */
  const CURRENT_WORDS = /current|\bold|existing|present.?pass|τωριν|τρεχ|παλι|υπαρχ|aktuell|altes|bisherig|actuel|ancien|actual|antigu|anterior|attuale|vecchia|\batual|antiga|huidig|\boude?\b|obecn|stare|mevcut|eski|текущ|стар/;
  /** The new password, typed once more. */
  const REPEAT_WORDS = /confirm|repeat|again|re.?(?:type|enter)|verif|match|επιβεβαι|επαναλ|ξανα|wiederhol|bestatig|confirme|repet|conferma|ripet|herhaal|bevestig|powtorz|tekrar|повтор|подтвер/;

  /** A field's own labels, as the page writes them. */
  function labelsOf(field) {
    const named = (getAttr(field, "aria-labelledby") ?? "").split(/\s+/).filter(Boolean)
      .map((id) => field.getRootNode?.().getElementById?.(id)?.textContent ?? "");
    return [...named, ...[...(field.labels ?? [])].map((label) => label.textContent ?? "")].join(" ").slice(0, 400);
  }

  /** Everything a field says about itself, to look for words in. */
  const hintOf = (field) => plain([
    field.name, field.id, autocompleteOf(field), field.placeholder, getAttr(field, "aria-label") ?? "", field.title, labelsOf(field),
  ].join(" "));

  /** What the form around a field says: its own names, its heading and its buttons. */
  function wordsAround(field) {
    const box = field.form ?? containerOf(field);
    if (!box || box === document) return "";
    const names = box instanceof Element ? ["id", "class", "action", "name", "aria-label"].map((name) => getAttr(box, name) ?? "") : [];
    const buttons = queryAll(box, 'button, input[type="submit"], [role="button"], h1, h2, h3, legend')
      .slice(0, 12).map((el) => (el instanceof HTMLInputElement ? el.value : el.textContent) ?? "");
    return plain([...names, ...buttons].join(" ").slice(0, 3000));
  }

  // --- Seeing ----------------------------------------------------------------------

  /** On screen for the user: not hidden, see-through, tiny or off the page. */
  function visible(el) {
    const r = el.getBoundingClientRect();
    if (r.width <= 20 || r.height <= 10 || r.right + scrollX <= 0 || r.bottom + scrollY <= 0) return false;
    if (typeof el.checkVisibility === "function") {
      return el.checkVisibility({
        opacityProperty: true,
        visibilityProperty: true,
        checkOpacity: true,
        checkVisibilityCSS: true,
      });
    }
    const s = getComputedStyle(el);
    return s.visibility !== "hidden" && s.display !== "none" && Number(s.opacity) > 0;
  }

  const usable = (el) =>
    el instanceof HTMLInputElement && el.isConnected && !el.disabled && !el.readOnly && visible(el);

  const marked = (el, token) => new RegExp(`\\b${token}\\b`, "i").test(getAttr(el, "autocomplete") ?? "");

  /** A card's security code, by its marks or its name: no password, though many pages hide it like one, and no 2FA code. */
  const isCardCode = (el) => marked(el, "cc-csc") || /cvv|cvc|\bcsc\b|card.?(?:verif|security|code)|καρτας? .{0,20}ασφαλειας|kartenpruf|prufnummer|cryptogramme/.test(hintOf(el));

  /* The page's password fields, web components' included. A one-time code field typed as a password is a 2FA field, not one of them. */
  const passwordFields = () =>
    deepAll('input[type="password"]').filter((el) => usable(el) && !marked(el, "one-time-code") && !isCardCode(el));

  // --- User names ---------------------------------------------------------------------

  /** A search box (the site's header search, say): never a user name. */
  function isSearch(el) {
    if (el.type === "search" || getAttr(el, "role") === "searchbox") return true;
    if (/^(q|s|query|search|keywords?)$/i.test(el.name ?? "")) return true;
    return /search|query/i.test(`${el.id} ${el.name} ${el.placeholder} ${getAttr(el, "aria-label") ?? ""}`);
  }

  /* For a field outside any form: the part of the page it belongs to (its dialog, or the nearest box with another field in it). */
  function containerOf(field) {
    const dialog = closestDeep(field, 'dialog,[role="dialog"],[role="alertdialog"],[aria-modal="true"]');
    let scope = field.parentElement;
    for (let depth = 0; scope && depth < 6 && scope !== dialog; depth++, scope = scope.parentElement) {
      if (queryAll(scope, "input").some((el) => el !== field && usable(el))) return scope;
    }
    if (dialog) return dialog;
    const root = field.getRootNode?.();
    return root instanceof ShadowRoot ? root : (scope ?? document);
  }

  // Some sites ask for the email before showing a password field.
  function isUsernameOnly(field) {
    if (!(field instanceof HTMLInputElement) || !["text", "email", "tel"].includes(field.type)) return false;
    if (!usable(field)) return false;
    const hint = hintOf(field);
    return !/search|query|captcha|verification|one.time|otp|\bcode\b|κωδικος επαλ/.test(hint) &&
      (marked(field, "username") || field.type === "email" || USER_WORDS.test(hint));
  }

  /* How sure it is that a lone email or name field signs in: "step", the first half of a sign-in; "maybe", when nothing says: it gets no mark, and its menu opens only when there is a login to give; null for a form that only collects addresses (a newsletter's, a contact form's). */
  function stepKind(field) {
    if (marked(field, "username") || marked(field, "webauthn")) return "step";
    const around = wordsAround(field);
    if (MAILING_WORDS.test(around)) return null;
    if (SIGN_IN_FIELD.test(hintOf(field)) || SIGN_IN_WORDS.test(around)) return "step";
    return SIGN_IN_WORDS.test(plain(`${location.hostname} ${location.pathname}`.replace(/[-_/.]/g, " "))) ? "step" : "maybe";
  }

  /* The user name field that goes with a password field: the nearest visible text or email field before it, in the same form; outside a form, in the same part of the page and only one that looks like a user name (never the site's search box). */
  function usernameFor(password) {
    const fields = queryAll(password.form ?? containerOf(password), "input").filter(
      (el) => ["text", "email", "tel"].includes(el.type) && usable(el) && !isSearch(el),
    );
    const before = fields.filter((el) => el.compareDocumentPosition(password) & Node.DOCUMENT_POSITION_FOLLOWING);
    const preferred = before.filter((el) => {
      if (el.type === "email" || marked(el, "username")) return true;
      const hint = hintOf(el);
      return USER_WORDS.test(hint) || /name|\bid\b|phone/.test(hint);
    });
    return preferred.at(-1) ?? (password.form ? before.at(-1) : null) ?? null;
  }

  /* The user name a sent form goes with: the field beside its password, or the one a two-step sign-in carries along out of sight for password managers. "" when the page does not say. */
  function usernameSent(password) {
    const typed = usernameFor(password)?.value.trim();
    if (typed) return typed;
    const carried = queryAll(password.form ?? containerOf(password), "input").find((el) => el !== password &&
      ["text", "email", "hidden"].includes(el.type) && el.value && (marked(el, "username") || marked(el, "email") || el.type === "email"));
    return carried?.value.trim() ?? "";
  }

  /** Whether two fields are parts of one form (or of one formless group). */
  function together(a, b) {
    if (a.form || b.form) return a.form === b.form;
    return containerOf(a).contains(b);
  }

  /* What `field` is in a sign-in: "password", "user" (it goes with a password), "step" or "maybe" (`stepKind`); null for any other. */
  function loginKind(field) {
    if (!usable(field)) return null;
    const passwords = passwordFields();
    if (passwords.includes(field)) return "password";
    if (passwords.some((p) => usernameFor(p) === field)) return "user";
    // The site offers passkeys on it (autocomplete="username webauthn").
    if (marked(field, "webauthn")) return "step";
    // An email-first sign-in step: no password field beside it (yet), even with an unrelated password form elsewhere on the page.
    return isUsernameOnly(field) && !passwords.some((p) => together(p, field)) ? stepKind(field) : null;
  }

  const isLoginField = (field) => loginKind(field) !== null;

  // --- New passwords -------------------------------------------------------------------

  /** A form that makes an account, by what it says. */
  const isSignUp = (field) => SIGN_UP_WORDS.test(wordsAround(field)) ||
    SIGN_UP_WORDS.test(plain(location.pathname.replace(/[-_/.]/g, " ")));

  /* In a sign-up or password-change form, the fields a new password goes into (the new one and its repeat), when the clicked field is one of them. `marked`: the site says so (autocomplete="new-password", or a form that names the password in use, or asks for the new one twice). The password in use now is never one of them. */
  function newPasswordFields(field) {
    const none = { fields: [], marked: false };
    if (!(field instanceof HTMLInputElement) || field.type !== "password") return none;
    const all = passwordFields().filter((el) => el.form === field.form);
    const only = (fields, said) => (fields.includes(field) ? { fields, marked: said } : none);
    const flagged = all.filter((el) => marked(el, "new-password"));
    if (flagged.length) return only(flagged, true);
    const inUse = all.filter((el) => marked(el, "current-password") || CURRENT_WORDS.test(hintOf(el)));
    if (inUse.length) return only(all.filter((el) => !inUse.includes(el)), true);
    switch (all.length) {
      case 1:
        return only(isSignUp(field) ? all : [], false);
      case 2: {
        // New and its repeat, or the one in use and the new one: told apart by the second's words, or by a user name asked for as well. When nothing says, only the second can be a new one.
        const twice = REPEAT_WORDS.test(hintOf(all[1]));
        return only(twice || usernameFor(all[0]) ? all : [all[1]], twice);
      }
      case 3:
        return only(all.slice(1), false);
      default:
        return none;
    }
  }

  // --- 2FA codes ------------------------------------------------------------------------- A code field: the site says so, or its name says so, or it is a row of one-digit boxes.

  const CODE_WORDS = /one.?time|otp|2fa|mfa|two.?factor|authenticator|verification.?code|security.?code|auth.?code|passcode|κωδικος (?:επαληθευσης|μιας χρησης)|bestatigungscode|code de (?:verification|securite)|codigo de (?:verificacion|seguridad)|codice di verifica/;

  /* A box of a code split into one-character boxes: `maxlength=1`, or a narrow box among others of the same width. */
  const narrow = (el) => el.getBoundingClientRect().width <= 64;

  /** The row of one-character boxes a code is split into, around `field`. */
  function codeBoxes(field) {
    if (field.maxLength !== 1 && !narrow(field)) return [];
    const width = field.getBoundingClientRect().width;
    const box = (el) => usable(el) && ["text", "tel", "number", "password"].includes(el.type) &&
      (el.maxLength === 1 || (narrow(el) && Math.abs(el.getBoundingClientRect().width - width) <= 4));
    let scope = field.parentElement;
    for (let depth = 0; scope && depth < 3; depth++, scope = scope.parentElement) {
      const boxes = queryAll(scope, "input").filter(box);
      if (boxes.length > 8) return [];
      if (boxes.length >= 4) return boxes;
    }
    return [];
  }

  function isCodeField(field) {
    if (!(field instanceof HTMLInputElement) || !usable(field)) return false;
    if (marked(field, "one-time-code")) return true;
    if (isCardCode(field)) return false;
    if (!["text", "tel", "number"].includes(field.type)) return false;
    if (codeBoxes(field).length) return true;
    const hint = hintOf(field);
    if (CODE_WORDS.test(hint)) return true;
    // A short numeric field on its own: 6 to 8 digits, as codes are, and not named as a postal code, a phone number or a card's.
    if (/zip|postal|post.?code|phone|mobile|card|cvc|cvv|amount|year|price|qty|quantity|ταχ|τηλ|κινητ|αφμ|ποσο/.test(hint)) return false;
    const numeric = field.inputMode === "numeric" || field.type !== "text" || /\\d|0-9/.test(getAttr(field, "pattern") ?? "");
    return numeric && field.maxLength >= 6 && field.maxLength <= 8;
  }

  /** Types a 2FA code into its field, or digit by digit into its boxes. */
  function fillCode(field, code) {
    const boxes = codeBoxes(field);
    if (boxes.length >= code.length) {
      boxes.slice(0, code.length).forEach((box, i) => setValue(box, code[i]));
      return true;
    }
    if (!usable(field)) return false;
    setValue(field, code);
    return true;
  }

  // --- Filling ----------------------------------------------------------------------------

  /** A form that would send what is typed in it over plain http. */
  function insecureForm(field) {
    const form = field?.form;
    if (!form) return false;
    const targets = [getAttr(form, "action"), ...queryAll(form, "[formaction]").map((el) => getAttr(el, "formaction"))];
    return targets.some((target) => {
      if (!target) return false;
      try {
        const url = new URL(target, document.baseURI);
        return url.protocol === "http:" && !LOCAL.includes(url.hostname);
      } catch {
        return false;
      }
    });
  }

  /* Sets a value the way typing does, so the page's own code notices: through the browser's own setter (React's value tracking sees it), between the key and input events frameworks listen to (Vue, Angular, jQuery handlers), then change. The field keeps the focus. */
  function setValue(input, value) {
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
    input.focus();
    const key = { key: "Unidentified", bubbles: true, composed: true };
    const typed = { inputType: "insertReplacementText", data: value, bubbles: true, composed: true };
    input.dispatchEvent(new KeyboardEvent("keydown", { ...key, cancelable: true }));
    input.dispatchEvent(new InputEvent("beforeinput", typed));
    setter.call(input, value);
    input.dispatchEvent(new InputEvent("input", typed));
    input.dispatchEvent(new KeyboardEvent("keyup", key));
    input.dispatchEvent(new Event("change", { bubbles: true }));
  }

  /* The one password field of `passwords` a login goes into: the page's only one, or the one a password-change form asks the password in use for. */
  function onlyPassword(passwords) {
    if (passwords.length === 1) return passwords[0];
    const inUse = passwords.filter((el) => marked(el, "current-password") || CURRENT_WORDS.test(hintOf(el)));
    return inUse.length === 1 ? inUse[0] : null;
  }

  function fill(credentials, chosen) {
    const passwords = passwordFields();
    // From the toolbar, the focused field counts only when it is a sign-in field: the site's search box having the focus changes nothing.
    const focused = deepActive();
    const selected = [chosen, focused].find((el) =>
      usable(el) && (el === chosen || el.type === "password" || isLoginField(el)));
    const inForm = selected?.form ? passwords.filter((field) => field.form === selected.form) : [];
    const afterSelected = selected && !selected.form ? passwords.filter(
      (field) => selected.compareDocumentPosition(field) & Node.DOCUMENT_POSITION_FOLLOWING,
    ) : [];
    const password = selected?.type === "password" && passwords.includes(selected) ? selected :
      selected?.form ? onlyPassword(inForm) :
        afterSelected.length === 1 ? afterSelected[0] : onlyPassword(passwords);
    const username = password ? usernameFor(password) :
      (selected && isUsernameOnly(selected) ? selected : (() => {
        const candidates = deepAll("input").filter(isUsernameOnly);
        return candidates.length === 1 ? candidates[0] : null;
      })());
    // An email-only sign-in step can coexist with an unrelated password form. A clicked email field in its own form is still an unambiguous target.
    const emailOnlyStep = selected?.form && isUsernameOnly(selected) && inForm.length === 0;
    // Other multi-password pages may be registration or password-change forms. Filling only the user name there would falsely report success.
    if (passwords.length > 0 && credentials.password && !password && !emailOnlyStep)
      return { applied: false, error: "ambiguousFields" };
    if (insecureForm(password ?? username)) return { applied: false, error: "insecureForm" };
    let applied = false;
    if (username && credentials.username) {
      setValue(username, credentials.username);
      applied = true;
    }
    if (password && credentials.password) {
      setValue(password, credentials.password);
      applied = true;
    }
    return { applied, error: applied ? undefined : "noFields" };
  }

  /** What the toolbar popup needs to know of this frame's sign-in fields. */
  function inspection() {
    const passwords = passwordFields();
    const usernames = deepAll("input").filter(isUsernameOnly);
    const fields = [...passwords, ...usernames];
    const active = deepActive();
    return {
      fields: fields.length > 0,
      password: passwords.length > 0,
      focused: fields.includes(active),
      // Every sign-in field here sends over plain http: not worth a password.
      insecure: fields.length > 0 && fields.every(insecureForm),
    };
  }

  Object.assign(my, {
    fields: true, SIGN_IN_WORDS, SIGN_UP_WORDS, hintOf, visible, usable, marked, isCardCode, passwordFields, isUsernameOnly, stepKind, usernameSent,
    loginKind, isLoginField, isSignUp, newPasswordFields, codeBoxes, isCodeField, fillCode, insecureForm, setValue, fill, inspection,
  });
})();
