// The Generator tab: a new password or passphrase, made by MYLE the way the user likes them. The settings are MYLE's own, the same as in the app and for "Use a strong password" in a page.

const GENERATOR_DEFAULTS = {
  kind: "password", length: 20, lower: true, upper: true, digits: true, symbols: true, avoidAmbiguous: false,
  words: 5, separator: "-", capitalize: true, number: true,
};
const CHARACTERS = [["lower", "a-z"], ["upper", "A-Z"], ["digits", "0-9"], ["symbols", "!@#"]];
const SEPARATORS = [["-", "-"], [".", "."], ["_", "_"], ["+", "+"], ["", "None"]];
const STRENGTHS = { weak: ["Weak", 1], fair: ["Fair", 2], strong: ["Strong", 3] };

/** A password with its digits and signs in their own colours, so no letter is taken for another. */
function coloured(value) {
  const line = el("span", "secret");
  for (const part of value.match(/\d+|[^\p{L}\d]+|\p{L}+/gu) ?? []) {
    line.append(/^\d/.test(part) ? el("i", "digit", part) : /^\p{L}/u.test(part) ? part : el("i", "sign", part));
  }
  return line;
}

/** Buttons of which one is chosen. */
function choiceRow(label, choices, current, choose) {
  const row = el("div", "choices", ...choices.map(([value, text]) => {
    const node = button(text, "chip-btn", () => choose(value));
    node.setAttribute("aria-pressed", String(current(value)));
    return node;
  }));
  row.setAttribute("role", "group");
  row.setAttribute("aria-label", label);
  return row;
}

async function loadGenerator() {
  const token = ++view;
  hideSearch();
  announce("Password generator");
  const options = { ...GENERATOR_DEFAULTS, ...(status?.generator ?? {}) };
  let made = "";
  let turn = 0;
  let waiting = null;

  const value = el("div", "made-value");
  value.setAttribute("aria-live", "polite");
  const meter = el("span", "meter");
  const again = iconButton("again", "Make another", () => make());
  const controls = el("div", "controls");
  const copy = button("Copy", "primary", async (node) => {
    if (!made || isBusy(node)) return;
    setBusy(node, true);
    // Copied by MYLE: kept out of Windows' clipboard history, and cleared after a while.
    const result = await send({ type: "copyMade", text: made });
    setBusy(node, false);
    if (token !== view) return;
    if (!result?.ok) return note(reasonFor(result?.error) ?? "MYLE could not copy that. Try again.", false);
    note(`Copied · clears in ${keptFor()}`);
    // Liked: the next ones are made this way too.
    void send({ type: "generate", options, keep: true });
  });

  async function make() {
    const mine = ++turn;
    const answer = await send({ type: "generate", options });
    if (token !== view || mine !== turn) return;
    if (!answer?.ok || typeof answer.password !== "string") {
      learn(answer);
      return showState(token, errorView(answer?.error));
    }
    made = answer.password;
    value.replaceChildren(coloured(made));
    const [name, bars] = STRENGTHS[answer.strength] ?? ["", 0];
    meter.className = `meter ${answer.strength ?? ""}`;
    meter.replaceChildren(...[1, 2, 3].map((bar) => el("i", bar <= bars ? "on" : "")), name);
  }

  /** A slider asks many times: MYLE hears the last of them. */
  function makeSoon() {
    clearTimeout(waiting);
    waiting = setTimeout(make, 60);
  }

  function set(key, next) {
    options[key] = next;
    draw();
    void make();
  }

  function slider(label, key, min, max, unit) {
    const shown = el("strong", "", `${options[key]} ${unit}`);
    const input = document.createElement("input");
    Object.assign(input, { type: "range", min, max, value: options[key] });
    const fill = () => input.style.setProperty("--at", `${((options[key] - min) / (max - min)) * 100}%`);
    input.setAttribute("aria-label", label);
    input.addEventListener("input", () => {
      options[key] = Number(input.value);
      shown.textContent = `${options[key]} ${unit}`;
      fill();
      makeSoon();
    });
    fill();
    return el("label", "slider", el("span", "", label, shown), input);
  }

  function draw() {
    const words = options.kind === "passphrase";
    const chosen = CHARACTERS.filter(([key]) => options[key]);
    controls.replaceChildren(...(words ? [
      slider("Length", "words", 3, 12, "words"),
      choiceRow("Between the words", SEPARATORS, (separator) => options.separator === separator, (separator) => set("separator", separator)),
      choiceRow("In the words", [["capitalize", "Capitals"], ["number", "A digit"]], (key) => options[key], (key) => set(key, !options[key])),
    ] : [
      slider("Length", "length", 8, 64, "characters"),
      choiceRow("Characters", [...CHARACTERS, ["avoidAmbiguous", "No look-alikes"]], (key) => options[key], (key) => {
        // At least one kind of character stays chosen.
        if (key !== "avoidAmbiguous" && options[key] && chosen.length === 1) return;
        set(key, !options[key]);
      }),
    ]));
    for (const [node, kind] of [[password, "password"], [phrase, "passphrase"]]) node.setAttribute("aria-checked", String(options.kind === kind));
  }

  const [password, phrase] = [["Password", "password"], ["Passphrase", "passphrase"]].map(([text, kind]) => {
    const node = button(text, "", () => options.kind !== kind && set("kind", kind));
    node.className = "";
    node.setAttribute("role", "radio");
    return node;
  });
  const kinds = el("div", "segmented", password, phrase);
  kinds.setAttribute("role", "radiogroup");
  kinds.setAttribute("aria-label", "What to make");
  ui.content.replaceChildren(el("div", "generator", kinds, el("div", "made", value, again), el("div", "rating", meter, copy), controls));
  draw();
  await make();
}
