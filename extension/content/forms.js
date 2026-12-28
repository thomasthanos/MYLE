// Cards and addresses: which fields of a page ask for them, filling them at the user's click, and offering to keep a card the user typed.
(() => {
  const my = Object.getOwnPropertyDescriptor(globalThis, "__myle")?.value;
  if (!my || my.forms) return;
  const {
    ext, settings, settled, somethingWaits, send, plain, queryAll, deepAll, visible, hintOf, usable, loginKind, isCardCode, insecureForm,
    setValue, problems, problemItems, guardedNote, render, showNote, hidePanel, nothingHere, note, label, item, glyphAvatar, genuine, anchor, setAnchor, ask, closeQuestion,
    question, offer, drawCard, cardButton,
  } = my;

  // --- Which field is which ----------------------------------------------------------- By the names browsers agreed on (autocomplete="cc-number"), else by what the field is called, in the languages of the sites people use most (`plain`: lowercase, no accents). `\b` knows only Latin letters, so Greek and Russian words go without it.

  const TOKENS = {
    "cc-number": "card.number", "cc-name": "card.holder", "cc-given-name": "holder.first", "cc-family-name": "holder.last", "cc-exp": "card.expiry",
    "cc-exp-month": "expiry.month", "cc-exp-year": "expiry.year", "cc-csc": "card.cvv", "given-name": "identity.firstName", "family-name": "identity.lastName",
    "name": "identity.name", "email": "identity.email", "tel": "identity.phone", "tel-national": "identity.phone", "organization": "identity.company",
    "street-address": "identity.street", "address-line1": "identity.street", "address-level2": "identity.city", "address-level1": "identity.region",
    "postal-code": "identity.postcode", "country": "identity.country", "country-name": "identity.country", "bday": "identity.birthday",
  };
  /** Cards that are no payment cards. */
  const GIFT_WORDS = /gift|promo|coupon|voucher|loyalty|membership|κουπον|δωρο(?:καρτ|επιταγ)/;
  /** A "security code" is a card's beside a card's number; on its own it is a 2FA code's name as well. */
  const CODE_MAYBE = /security.?code|verification.?(?:code|number|value)|κωδικος ασφαλειας|sicherheitscode|code de securite|codigo de seguridad|codice di sicurezza|beveiligingscode|guvenlik kodu/;
  const MAYBE_CODE = "card.cvv?";
  /** Asked in this order: "card security code" is no card number, "address city" no street. */
  const CARD_WORDS = [
    ["card.number", /card.?(?:number|num\b|no\b)|cc.?(?:number|num|no\b)|cardnum|αριθμ\S* (?:της |χρεωστικης |πιστωτικης )*καρτας|karten.?(?:nummer|nr)|numero (?:de (?:la |votre )?|della |do )?(?:carte|tarjeta|carta|cartao)|kaart.?nummer|numer karty|kart num|номер карты/],
    ["expiry.month", /(?:exp|card|cc|ληξ|ablauf|gultig|caduc|scad|valid|verval)[\s\S]{0,24}(?:month|\bmm\b|μηνα|monat|mois|\bmes\b|mese|maand|miesiac)/],
    ["expiry.year", /(?:exp|card|cc|ληξ|ablauf|gultig|caduc|scad|valid|verval)[\s\S]{0,24}(?:year|\byy(?:yy)?\b|ετος|jahr|annee|\bano\b|anno|jaar|\brok\b)/],
    ["card.expiry", /expir|\bexp\b|exp.?date|\bmm ?[/-] ?(?:yy|jj|aa)|μμ ?\/ ?εε|ληξη|ablaufdatum|gultig bis|caducidad|vencimiento|scadenza|validade|vervaldatum|waznosci|son kullanma|срок де[ий]ствия/],
    ["card.holder", /(?:name|ονομα|nome|nom|nombre|naam)[\s\S]{0,14}(?:on |card|καρτα|carte|tarjeta|carta|kaart)|card.?(?:holder|name|owner)|cc.?name|κατοχο|karteninhaber|titulaire|titular|titolare|kart sahibi|posiadacz|держател/],
  ];
  const ADDRESS_WORDS = [
    ["", /user.?name|\blogin\b|search|coupon|promo|gift|captcha|comment|message|αναζητ|κουπον|σχολι/],
    ["identity.email", /e.?mail|ηλεκτρονικ\S* (?:διευθυνση|ταχυδρομει)|courriel|correo/],
    ["identity.phone", /phone|mobile|τηλεφων|κινητο|telefon|telephone|movil|cellulare|handy|телефон/],
    ["identity.postcode", /\bzip|postal|post.?code|\bplz\b|postleit|ταχ\S* κωδ|(?:^|\s)τ\.? ?κ\.?(?:\s|$)|\bcap\b|\bcep\b|posta kodu|kod pocztowy|индекс/],
    ["identity.lastName", /last.?name|family.?name|sur.?name|επωνυμο|επιθετο|nachname|familienname|nom de famille|apellido|cognome|sobrenome|achternaam|nazwisko|soyad|фамилия/],
    ["identity.name", /full.?name|your.?name|ονοματεπωνυμο|vor.? und nachname|nom complet|nombre completo|nome completo|фио/],
    ["identity.firstName", /first.?name|given.?name|fore.?name|(?:^|\s)ονομα(?:\s|$)|vorname|prenom|\bnombre\b|\bnome\b|voornaam|\bimie\b|(?:^|\s)имя/],
    ["identity.company", /company|organi[sz]ation|business.?name|εταιρ|επωνυμια|\bfirma\b|societe|entreprise|empresa|azienda|bedrijf|sirket|компания/],
    ["", /address.?(?:line)?.?[23]|line.?[23]\b|apartment|\bsuite\b|\bapt\b|\bfloor\b|οροφος/],
    ["identity.city", /\bcity|city\b|\btown|πολη|\bort\b|\bstadt|ville\b|ciudad|citta|cidade|\bplaats|\bstad\b|miasto|sehir|город/],
    ["identity.country", /country|χωρα|\bland\b|\bpays\b|\bpais\b|\bpaese\b|\bkraj\b|\bulke\b|страна/],
    ["identity.region", /\bstate\b|province|region|county|νομος|περιφερεια|bundesland|departement|provincia|\bestado\b|provincie|wojewod|область/],
    ["identity.street", /street|address|διευθυνση|(?:^|\s)οδος|stra(?:ss|ß)e|adresse|direccion|indirizzo|endereco|straat|\bulica|\badres|адрес|улица/],
  ];
  const isCard = (part) => /^(?:card|holder|expiry)\./.test(part);
  const FILLABLE = "input, select, textarea";
  const TYPES = ["text", "tel", "email", "number", "month", "date", "password", "search"];

  /** On screen, and one the user could change. */
  const open = (el) => (el instanceof HTMLInputElement ? usable(el) && TYPES.includes(el.type) :
    (el instanceof HTMLSelectElement || el instanceof HTMLTextAreaElement) && el.isConnected && !el.disabled && visible(el));

  /** Which part of a card or an address a field asks for, or "". */
  function partOf(el) {
    for (const token of (my.getAttr(el, "autocomplete") ?? "").toLowerCase().split(/\s+/)) if (Object.hasOwn(TOKENS, token)) return TOKENS[token];
    const own = hintOf(el);
    if (GIFT_WORDS.test(own)) return "";
    if (isCardCode(el)) return "card.cvv";
    if (el.type === "password") return CODE_MAYBE.test(own) ? MAYBE_CODE : "";
    // Words written together in a name (`cardNumber`, `billing_city`) are told apart first.
    const hint = `${plain([el.name, el.id].join(" ").replace(/([a-z\d])([A-Z])/g, "$1 $2")).replace(/[_\-.[\]]+/g, " ")} ${own}`;
    const card = CARD_WORDS.filter(([, words]) => words.test(hint)).map(([part]) => part);
    // "Expiry date (MM/YY)" is both in one field.
    if (card[0] === "expiry.month" && card.includes("expiry.year")) return "card.expiry";
    if (card.length) return card[0];
    if (CODE_MAYBE.test(hint)) return MAYBE_CODE;
    if (el.type === "email") return "identity.email";
    return ADDRESS_WORDS.find(([, words]) => words.test(hint))?.[0] ?? "";
  }

  /* What was found in each form just now: a page of many fields asks about the same few over and over. Kept for the task at hand only, as the page may change after it. */
  let seen = null;

  /** The parts in one form (or group of fields), each with its fields in the page's order. */
  function partsIn(scope) {
    if (!seen) {
      seen = new Map();
      queueMicrotask(() => (seen = null));
    }
    if (seen.has(scope)) return seen.get(scope);
    const parts = new Map();
    seen.set(scope, parts);
    for (const el of queryAll(scope, FILLABLE)) {
      const part = open(el) ? partOf(el) : "";
      if (part) parts.set(part, [...(parts.get(part) ?? []), el]);
    }
    const codes = parts.get(MAYBE_CODE);
    parts.delete(MAYBE_CODE);
    if (codes && parts.has("card.number") && !parts.has("card.cvv")) parts.set("card.cvv", codes);
    return parts;
  }

  /* Whether these are enough to be a card's or an address's form: a number with its date or code, or a field the page itself marks as a card's (a payment company's frame has only one); an address has two of a street, a city and a postcode. */
  function kindsOf(parts) {
    const has = (...names) => names.filter((name) => parts.has(name)).length;
    const said = [...parts].some(([part, fields]) => isCard(part) && fields.some((el) => /\bcc-/i.test(my.getAttr(el, "autocomplete") ?? "")));
    return {
      card: said || (has("card.number") > 0 && has("card.expiry", "expiry.month", "expiry.year", "card.cvv") > 0),
      identity: has("identity.street", "identity.city", "identity.postcode") >= 2,
    };
  }

  /** The card's or address's form `field` is in: `{ kind, parts }`, or null. */
  function formAt(field) {
    if (!open(field)) return null;
    const part = partOf(field);
    if (!part) return null;
    const kind = isCard(part) ? "card" : "identity";
    // The user name or password of an account made along with an address signs in: that is the login's menu.
    if (kind === "identity" && ["password", "user"].includes(loginKind(field))) return null;
    let scope = field.form ?? field.parentElement;
    for (let depth = 0; scope && depth < 9; depth++, scope = field.form ? null : scope.parentElement) {
      const parts = partsIn(scope);
      if (kindsOf(parts)[kind] && (part !== MAYBE_CODE || parts.get("card.cvv")?.includes(field))) return { kind, parts: new Map([...parts].filter(([name]) => isCard(name) === (kind === "card"))) };
    }
    return null;
  }

  /** The first form of this kind in this frame. */
  function formHere(kind) {
    for (const el of deepAll(FILLABLE)) {
      const found = formAt(el);
      if (found?.kind === kind) return found;
    }
    return null;
  }

  /** What the vault is asked for: the page's parts, by the vault's own fields. */
  const VAULT = {
    "holder.first": ["card.holder"], "holder.last": ["card.holder"], "expiry.month": ["card.expiry"], "expiry.year": ["card.expiry"],
    "identity.name": ["identity.firstName", "identity.lastName"],
  };
  const wantsOf = (parts) => [...new Set([...parts.keys()].flatMap((part) => VAULT[part] ?? [part]))];

  /** What the toolbar popup needs to know of this frame's forms (menu.js, the census). */
  function formsHere() {
    const found = {};
    for (const kind of ["card", "identity"]) {
      const form = formHere(kind);
      found[kind] = form && !insecureForm([...form.parts.values()][0][0]) ? wantsOf(form.parts) : [];
    }
    return found;
  }

  // --- Filling ---------------------------------------------------------------------------

  /** Sets a list's or a large text field's value, as choosing or typing does. */
  function write(el, value) {
    if (el instanceof HTMLInputElement) return setValue(el, value);
    const kind = el instanceof HTMLSelectElement ? HTMLSelectElement : HTMLTextAreaElement;
    el.focus();
    Object.getOwnPropertyDescriptor(kind.prototype, "value").set.call(el, value);
    el.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  }

  /** Chooses the option any of `wanted` names, by its value or its words. False when none does. */
  function choose(select, wanted) {
    const names = wanted.filter(Boolean).map((name) => plain(name).trim());
    const said = (option) => [option.value, option.textContent ?? "", option.label ?? ""].map((words) => plain(words).trim());
    const options = [...select.options].filter((option) => !option.disabled);
    const found = options.find((option) => said(option).some((words) => names.includes(words))) ??
      // "03 - March", "Greece (GR)": the whole word, among others.
      options.find((option) => said(option).some((words) => words.split(/[^\p{L}\p{N}]+/u).some((word) => names.includes(word))));
    if (!found) return false;
    write(select, found.value);
    return true;
  }

  const languages = () => [...new Set([document.documentElement.lang, ...(navigator.languages ?? []), "en", "el"].filter(Boolean))];

  /** A country by every name it goes by: "Greece", "GR", "Ελλάδα". */
  function countryNames(country) {
    const wanted = plain(country).trim();
    const speakers = languages().flatMap((language) => {
      try {
        return [new Intl.DisplayNames([language], { type: "region", fallback: "none" })];
      } catch {
        return [];
      }
    });
    const letters = [..."ABCDEFGHIJKLMNOPQRSTUVWXYZ"];
    for (const code of letters.flatMap((a) => letters.map((b) => a + b))) {
      const names = speakers.map((speaker) => speaker.of(code)).filter(Boolean);
      if (names.length && (wanted === code.toLowerCase() || names.some((name) => plain(name) === wanted))) return [country, code, ...names];
    }
    return [country];
  }

  function monthNames(month) {
    return languages().flatMap((language) => {
      try {
        return ["long", "short"].map((style) => new Intl.DateTimeFormat(language, { month: style, timeZone: "UTC" }).format(Date.UTC(2024, month - 1, 1)));
      } catch {
        return [];
      }
    });
  }

  /** A card's date the way its field asks for it. */
  function expiryFor(el, month, year) {
    if (el.type === "month") return `${year}-${month}`;
    const says = plain(`${el.placeholder ?? ""} ${my.getAttr(el, "aria-label") ?? ""}`);
    const long = /(?:y|j|a|ε|г){4}/.test(says) || (el.maxLength === 7 && !/(?:y|j|a|ε|г){2}/.test(says));
    if (el.maxLength === 4) return `${month}${year.slice(-2)}`;
    return `${month}/${long ? year : year.slice(-2)}`;
  }

  /** What goes in one field of a part, or null when the vault has nothing for it. */
  function valueFor(part, el, values) {
    const holder = (values["card.holder"] ?? "").trim();
    const [month, year] = (values["card.expiry"] ?? "").split("/").map((bit) => bit.trim());
    const full = [values["identity.firstName"], values["identity.lastName"]].filter(Boolean).join(" ");
    switch (part) {
      case "holder.first": return holder.split(/\s+/).slice(0, -1).join(" ") || holder;
      case "holder.last": return holder.split(/\s+/).at(-1) ?? "";
      case "card.expiry": return month && year ? expiryFor(el, month.padStart(2, "0"), year) : "";
      case "expiry.month": return month ? month.padStart(2, "0") : "";
      case "expiry.year": return year ? (el.maxLength === 2 ? year.slice(-2) : year) : "";
      case "card.number": return (values[part] ?? "").replace(/\D/g, "");
      case "identity.name": return full;
      default: return values[part] ?? "";
    }
  }

  function writePart(part, el, value) {
    if (!(el instanceof HTMLSelectElement)) {
      if (part === "identity.country" && el.maxLength === 2) return void write(el, countryNames(value)[1] ?? value);
      return void write(el, value);
    }
    if (part === "expiry.month") return choose(el, [value, String(Number(value)), ...monthNames(Number(value))]);
    if (part === "expiry.year") return choose(el, [value, value.slice(-2)]);
    if (part === "identity.country") return choose(el, countryNames(value));
    return choose(el, [value]);
  }

  /* Fills a form's fields that are there and on screen, and no others. Says how many it filled, and whether one was left for the user: nothing in the vault for it, or a list without such a choice. */
  function fillForm({ parts }, values) {
    let filled = 0;
    let missing = null;
    for (const [part, fields] of parts) {
      const live = fields.filter(open);
      if (!live.length) continue;
      // A number split over four boxes.
      if (part === "card.number" && live.length >= 3 && live.every((el) => el.maxLength > 0 && el.maxLength <= 6)) {
        let rest = valueFor(part, live[0], values);
        for (const el of live) {
          write(el, rest.slice(0, el.maxLength));
          rest = rest.slice(el.maxLength);
        }
        filled++;
        continue;
      }
      const value = valueFor(part, live[0], values);
      if (value && writePart(part, live[0], value) !== false) filled++;
      else if (isCard(part) || value) missing ??= live[0];
    }
    return { filled, missing };
  }

  // --- The menu -------------------------------------------------------------------------------

  const BRANDS = { visa: "Visa", mastercard: "Mastercard", amex: "American Express", discover: "Discover", diners: "Diners Club", jcb: "JCB", maestro: "Maestro", unionpay: "UnionPay" };
  const ONE = { card: ["card", "card"], identity: ["address", "home"] };

  /** A card or an address, as a row of the menu or of MYLE's card. */
  function rowFor(found) {
    const [, shape] = ONE[found.kind] ?? ONE.card;
    const sub = [BRANDS[found.brand], found.sub, found.expired ? "expired" : ""].filter(Boolean).join(" · ");
    return item(found.title, sub, glyphAvatar(shape), "");
  }

  const words = {
    ...problems,
    empty: "MYLE has nothing for these fields. Add it to the item in MYLE.",
    noForm: "The form changed. Click it again and retry.",
    pageChanged: "The form changed. Click it again and retry.",
    oldApp: "Update MYLE to fill in cards and addresses.",
  };

  /** Fills `form` with `found`, at the user's click; `field` is where a word about it goes. */
  async function use(found, field) {
    hidePanel();
    if (insecureForm(field)) return showNote(field, "This form would send it over plain http, so MYLE does not fill it.");
    const form = formAt(field);
    if (!form) return showNote(field, words.noForm);
    if (found.guarded) showNote(field, guardedNote);
    const answer = await send({ type: "formFill", id: found.id, wants: wantsOf(form.parts), guarded: found.guarded === true });
    if (!answer?.ok) return showNote(field, words[answer?.error] ?? "MYLE could not fill this in just now.");
    const now = formAt(field);
    const { filled, missing } = now ? fillForm(now, answer.values) : { filled: 0 };
    if (!filled) return showNote(field, words.noForm);
    hidePanel();
    if (missing) {
      missing.focus();
      if (partOf(missing) === "card.cvv") showNote(missing, "The security code is not in your vault: type it here.", true);
    }
  }

  /** Room for a menu: a payment company's frame for a single field has none. */
  const roomy = () => window === window.top || (innerHeight >= 200 && innerWidth >= 220);
  /** The page around was asked once by itself; the mark in the field asks again. */
  let relayed = false;

  /** A card's field always has MYLE's mark; an address's once the vault was seen to have one. */
  let addresses = false;
  function marksForm(field) {
    const form = formAt(field);
    return !!form && (form.kind === "card" || addresses);
  }

  async function openForm(field, kind, forced = false) {
    setAnchor(field);
    if (!roomy()) {
      if (relayed && !forced) return;
      relayed = true;
      return void send({ type: "formWanted", kind, forced });
    }
    const answer = await send({ type: "formItems", kind });
    if (kind === "identity" && answer?.ok) addresses = answer.items.length > 0;
    if (anchor() !== field || !field.isConnected) return;
    const [name] = ONE[kind];
    if (!answer?.ok) {
      if (!forced && (kind !== "card" || answer?.error !== "locked")) return nothingHere();
      const items = answer?.error === "oldApp" ? [note(words.oldApp)] : problemItems(answer, field, false, `Unlock your vault to fill in ${kind === "card" ? "a card" : "an address"}`);
      return items.length ? render(field, items) : nothingHere();
    }
    if (!answer.items.length) {
      return forced ? render(field, [note(`No ${name} in your vault yet. Add one in MYLE: Password Manager → New.`)]) : nothingHere();
    }
    const rows = answer.items.map((found) => {
      const row = rowFor(found);
      row.addEventListener("click", (event) => genuine(event, row) && void use(found, field));
      return row;
    });
    // Whose form it is, when it is not this page's own.
    render(field, answer.top ? [label(`This form is from ${answer.site}, inside ${answer.top}`), ...rows] : rows);
  }

  // --- Asked by a frame too small for a menu ------------------------------------------------------

  const ASK_ID = "form";
  let turnedDown = false;

  /** MYLE's card with the vault's cards (or addresses), for the frame of `site` that asked. */
  async function askFor(kind, site, forced) {
    if (question() || (turnedDown && !forced)) return;
    const answer = await send({ type: "formItems", kind });
    if (question()) return;
    const [name] = ONE[kind];
    if (!answer?.ok || !answer.items.length) {
      if (forced) my.tell(answer?.ok ? `No ${name} in your vault yet. Add one in MYLE.` : words[answer?.error] ?? "MYLE could not answer just now.");
      return;
    }
    const list = document.createElement("div");
    list.className = "choices";
    let line = null;
    for (const found of answer.items) {
      const row = rowFor(found);
      row.addEventListener("click", async (event) => {
        if (!genuine(event, row)) return;
        line.textContent = found.guarded ? guardedNote : "Filling it in…";
        const result = await send({ type: "formAnswer", id: found.id, guarded: found.guarded === true });
        if (question() !== ASK_ID) return;
        if (!result?.ok) return void (line.textContent = words[result?.error] ?? "MYLE could not fill this in just now.");
        closeQuestion();
        if (result.missing) my.tell("Filled in. What your vault does not have is left for you to type.");
      });
      list.append(row);
    }
    line = ask(ASK_ID, kind === "card" ? "Pay with a card in your vault?" : "Fill in an address?", `The form is from ${site}, inside this page: it gets the ${name} you pick.`,
      [["Not now", false, () => {
        turnedDown = true;
        closeQuestion();
      }]], [list]);
  }

  // --- Keeping a card that was typed ----------------------------------------------------------------

  /** Card fields the user typed in: a value a script put there is never offered. */
  const typed = new WeakSet();
  document.addEventListener("input", (event) => {
    const field = event.composedPath()[0];
    if (event.isTrusted && field instanceof HTMLInputElement && /^[\d\s-]{12,23}$/.test(field.value) && partOf(field) === "card.number") typed.add(field);
  }, true);

  /** A card number's own check digit (Luhn). */
  function realNumber(number) {
    if (!/^\d{12,19}$/.test(number) || /^(\d)\1+$/.test(number)) return false;
    const sum = [...number].reverse().reduce((total, digit, at) => {
      const twice = Number(digit) * (at % 2 ? 2 : 1);
      return total + (twice > 9 ? twice - 9 : twice);
    }, 0);
    return sum % 10 === 0;
  }

  /** `MM/YYYY` from what the form says, or "". */
  function expiryIn(parts) {
    const value = (part) => parts.get(part)?.[0].value.trim() ?? "";
    const iso = /^(\d{4})-(\d\d)$/.exec(value("card.expiry"));
    const [month, year] = iso ? [iso[2], iso[1]] : /^(\d\d?)\s*[/\-. ]?\s*(\d{4}|\d\d)$/.exec(value("card.expiry"))?.slice(1) ??
      [value("expiry.month"), value("expiry.year")].map((bit) => /\d+/.exec(bit)?.[0] ?? "");
    if (!(Number(month) >= 1 && Number(month) <= 12) || !/^\d{2}(?:\d{2})?$/.test(year)) return "";
    return `${month.padStart(2, "0")}/${year.length === 2 ? `20${year}` : year}`;
  }

  let lastCard = "";
  /** A form with a card the user typed was sent. */
  function captureCard(scope) {
    if (!settings.offers || !scope) return;
    const parts = partsIn(scope);
    const field = parts.get("card.number")?.find((el) => typed.has(el));
    const number = field?.value.replace(/\D/g, "") ?? "";
    if (!field || number === lastCard || !realNumber(number)) return;
    lastCard = number;
    const value = (part) => (parts.get(part)?.[0].value ?? "").trim();
    const holder = value("card.holder") || [value("holder.first"), value("holder.last")].filter(Boolean).join(" ");
    const code = value("card.cvv");
    void send({ type: "cardSent", number, expiry: expiryIn(parts), holder: holder.slice(0, 200), code: /^\d{3,4}$/.test(code) ? code : "" });
  }

  const PAY_WORDS = /\bpay\b|payment|\bbuy\b|order|checkout|purchase|continue|\bnext\b|complete|confirm|save|add card|subscribe|donate|πληρωμ|παραγγελ|αγορα|συνεχεια|ολοκληρ|αποθηκευ|προσθηκη|bezahl|zahlung|kauf|bestell|weiter|payer|commander|acheter|valider|pagar|comprar|continuar|\bpaga|acquista|ordina|continua|betaal|bestel|zap[lł]ac|kupuj|odeme|satin al|оплат|купить|заказ/;
  document.addEventListener("submit", (event) => event.isTrusted && event.target instanceof HTMLFormElement && captureCard(event.target), true);
  document.addEventListener("click", (event) => {
    if (!event.isTrusted) return;
    const button = event.composedPath().find((el) => el instanceof HTMLButtonElement || (el instanceof Element && my.getAttr(el, "role") === "button"));
    if (!button || !PAY_WORDS.test(plain((button.textContent ?? "").slice(0, 200)))) return;
    let scope = button.form ?? button.parentElement;
    for (let depth = 0; scope && depth < 8; depth++, scope = scope.parentElement) {
      if (partsIn(scope).has("card.number")) return captureCard(scope);
      if (scope === button.form) return;
    }
  }, true);

  let offering = "";
  /** "Save this card?", on the page after it was sent, or on the same one once a moment passed. */
  async function offerCard() {
    if (!settings.offers || window !== window.top) return;
    const pending = await send({ type: "pendingCard" });
    if (typeof pending?.nonce !== "string" || pending.nonce === offering) return;
    offering = pending.nonce;
    const line = document.createElement("p");
    line.textContent = `The card ending in ${pending.last4}${pending.expiry ? `, good until ${pending.expiry}` : ""}, kept encrypted in your MYLE vault. It asks that it is you each time it is used.`;
    const fields = document.createElement("div");
    fields.className = "fields";
    const box = document.createElement("label");
    const name = document.createElement("input");
    Object.assign(name, { value: `Card ${pending.last4}`, autocomplete: "off", spellcheck: false });
    box.append("Name", name);
    fields.append(box);
    const tick = document.createElement("input");
    if (pending.code) {
      // Off unless it is asked for: with it, the card is all there.
      const keep = document.createElement("label");
      keep.className = "keep";
      tick.type = "checkbox";
      keep.append(tick, "Keep the security code (CVV) too");
      fields.append(keep);
    }
    let over = false;
    let end = () => {};
    const later = () => {
      over = true;
      end();
      void send({ type: "cardDismiss", nonce: pending.nonce });
    };
    const settle = (said, ms) => {
      over = true;
      line.textContent = said;
      if (!question()) drawCard("MYLE", [line], [], null);
      setTimeout(end, ms);
    };
    const save = cardButton("Save", "primary", async (button) => {
      button.disabled = true;
      const answer = await send({ type: "cardSave", nonce: pending.nonce, title: name.value.trim().slice(0, 200), code: tick.checked });
      if (answer?.ok) return settle("The card is in your vault.", 2200);
      if (answer?.error === "expired") return settle("This offer has expired. Add the card in MYLE instead.", 4000);
      button.disabled = false;
      line.textContent = words[answer?.error] ?? "It could not be saved. Try again, or add it in MYLE.";
    });
    end = offer(() => (over ? end() : question() || drawCard("Save this card?", [line, fields], [cardButton("Not now", "", later), save], later)));
    setTimeout(() => !over && later(), pending.wait ?? 180_000);
  }

  // --- Asked by the extension --------------------------------------------------------------------------

  ext.runtime.onMessage.addListener((message, sender, sendResponse) => {
    if (sender.id !== ext.runtime.id) return;
    if (message?.type === "applyForm") {
      const form = message.origin === location.origin && ["card", "identity"].includes(message.kind) ? formHere(message.kind) : null;
      if (!form || insecureForm([...form.parts.values()][0][0])) return sendResponse({ filled: 0 });
      const { filled, missing } = fillForm(form, message.values ?? {});
      sendResponse({ filled, missing: missing !== null });
    } else if (message?.type === "formAsk" && window === window.top) {
      void askFor(message.kind === "identity" ? "identity" : "card", String(message.site ?? ""), message.forced === true);
      sendResponse({ shown: true });
    } else if (message?.type === "cardOffer" && window === window.top) {
      // A payment that goes through mostly leaves the page: then the next one offers it.
      setTimeout(() => void offerCard(), 3000);
    }
  });
  if (window === window.top) void settled.then(() => somethingWaits() && offerCard());

  Object.assign(my, { forms: true, formAt, openForm, marksForm, formsHere });
})();
