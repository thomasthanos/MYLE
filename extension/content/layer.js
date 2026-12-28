// How MYLE looks on a page: the mark in a field, the menu under it and the card in the corner, all in one closed shadow root in the browser's top layer; and which clicks on them count.
(() => {
  const my = Object.getOwnPropertyDescriptor(globalThis, "__myle")?.value;
  if (!my || my.layer) return;
  const { settings, siteName, visible, closestDeep, deepActive } = my;

  /** How long the menu must be on screen, still, before a click on it counts. */
  const ARM_MS = 500;
  /** MYLE's figure, traced from the app's icon. Drawn and not a picture: a page may refuse pictures from elsewhere, and asking it to allow one would tell it the extension is here. */
  const MARK = '<svg class="mark" viewBox="0 0 64 64" aria-hidden="true">' +
    '<path fill="#fff" d="M32.1 .6l-1.5 1.8-4 1.5-2.5 .3-2.7-.9-1.1 .6 0 1 1.4 1.7 .3 1-.4 .8-1.5 1.7-1.1 2.3 .2 1.5-.7 2 0 1 .7 1.2 .7 3.3-1.1 1.5-.9 3.5-' +
    '1.5 1.2-.8 1.3 .1 4-.7 2-.1 2.2-1.3 2.1-2.3 2.4-1.2 1.8-.8 2-.3 2.7 .6 3.3 1.3 2.5 1.5 1.8 4.5 3.5 2 1 5.5 1.7 8.2 1.6 7.8-1.3 3-.8 3.5-1.8 2-1.6 .8-1' +
    '.1 .8-2.8 .2-3 0-2.2-.6-4 1.1-2.3 .3-1.2 0-3 1.2-3-.1-1.1-1.5-2.7-.6-3 1.3-2.7 1.3-1.5 1.4-1 .5-6.3-.4-2.3-1-1.7-1.5-1.5-.4-2.2-.8-1.5-3.5-3-8-3.8-2.5' +
    ' .6-3.8-1.1-1 0z"/>' +
    '<path fill="#1a1518" d="M32.9 1.8l0 1.4-1.5 .1-4.3 1.6-3.2 .3-2-.4 1.2 2.2 1.4 1.4-2.4 1.1-1 1-.8 1.6 .1 .7 1.3-.2-1.1 1.3-1.1 2.5 .4 .3 1-.3-.6 2 .1 ' +
    '.7 .3 0 .7-.8 .3 .1-.3 4.2-1.5 .7-.8 3.6-2.5 2.2 .4 3.5-1 2.5 .2 2.3-2 2.7-2.9 3.3-.7 1.5-.6 2.2 .3 2.8 1.3 3.2 1.3 1.6 3.7 3 4.8 2.2 6.7 1.8 2.5 .1 1' +
    '.8 .7 8.7-1.5 2.5-.8 2.9-1.6 2.2-2.2 .8-3 0-6-.7-2.8 1.4-2.5 .3-1.2-.4-2.5 1.6-3.3-.5-1.5-1.4-1.5-.1-2-.6-1.2 2-4.5 .8-.5 .5-1.9 .2-.3 .8 .8 .3-1.6-.4' +
    '-3.3 .4-.5 0-1.7-1.3-1.9-1.5-.6-.2-3-.8-1.6-.3-.1-.5 .4-2.1-2.7-4.6-2.3-.8 .2-2-1.3-.7 .8-6-1.5z"/>' +
    '<path fill="#f4c8a8" d="M29.9 15.6l-2.5 1.4-1.8 2-.3-.4-.4-2-.6 .3-2 3 0 2.5 .3 .7 6.3 2-1.3-1.3-2.8-2.2-.2-.4 .3-.1 1.8 1 3.1 2.8-.5 .7 1.8 1.6 1.5 .' +
    '3 1.8-.6 0-.8 4.5-.8 1.7 0 .3 .3-3.8 1-.2 .3 .5 .3 4 .9 2.5 1.1 1.5-.4 2.7 .2 .4-.4 .1-.5-1.1-.7-1.1-1.5-.3-.1-.5 .9-.7-2-1.1-.6-.7-1-1.5-3.8-2.5 1.9-' +
    '1.7 .5-.3-.3 .5-1.8-.2-.3-4.5 3.3-1-2.2-.8 .6-.5-.6-.3-1.5 .2-3-.1-.3-.5 0zM30.1 29.3l-1.4 2.1-.8 .5-1.5 .1-3.3-1-.3 .1 0 .8 .6 1.3 2 2.1 3.2 1.9 3.5 ' +
    '.8 3.8 0 2.2-.3 3-1.3 2.3-1.9 1.2 .7 2.3-.3 1.5-1.2 .8-1.8 0-1.5-.8-.8-.5 0-1.3 1 1.5-.1 .6 .6-1.7 .3-.1 .5 .2 .7-.7 .2-.8 1.3-.5-.2 .6-1 .1-1-.9 0-.5' +
    '-.4-.8 0-.6 .4-1.9 2.8-1.2 .5-1 0-3-.5-2.3-.9-1-1.4-.6-2.8-.6-.3-1.3 0z"/>' +
    '<path fill="#2a66d9" d="M20.9 23.6l-.3 1.3 .8 .8 .7-1.4 1.3-.2-.5-.3-2-.2zM29.4 26.7l0 2.2 1.5-.3 2 1.1 .4-1.3 .8-.4 5.3 .4-1-.6-1.8-.3-2.7 0-1.3 .6-1' +
    '.2-.1-2-1.3zM19.1 27.8l-1.5 1.5-.3 .8 1.5 3.8-1.2-.7-.2 .1-.6 1.8 .2 1.3 .1 .2 .8-.4 1 .1 2.5 1 3.5 4 .3-.2-.4-.7 .3-.9 1.3-.2 .6 1.1-.7 2 1.1 .5 .4-4' +
    '.8-4.2-2.8-1-.4-1.6-1.5-2.2-3.3 0-.7 1.1-1-.3-.6-.5 0zM42.1 29.4l.3 2 .7-.2 .5-1.3-.2-.3-1.3-.2zM49.4 33l-.2 .6 .4 .5 .1 .8-1.8 1.3-6.8 1.8-4.7 .5-3.5' +
    ' 0-.8 .3-.5 .8-.3 1.3-.1 2.7 .4 .4 1-.1 .1-1-.6-1 .4-.8 .9-.5 1.3 .8 0 1-.7 .7 .4 .6 4.7-2.1 2.5-.6 5 .3 .8 .5 1.2 1.7 1.1-1.9 0-2-.3-.5-.8 .5 0-.5 1.' +
    '8-2.5 .6-1.2-.8-2-.6-.5-.2 .1zM31.9 48.6l-.6 .8-1 4 0 5 .6 3.2 2 .4 .4-.4-.3-2.2 0-5.8 .8-4.5-.7-.5-1.2 0z"/>' +
    '<path fill="#e4e6e2" d="M18.1 37.1l-1.7 1.2-1.9 2.6-2.1 2.1-1.1 1.6-.8 2.8 .3 2.7 .8 2 2.4 2.8 1.4 .9 1.2-3.9 1.2-2.5 2.7-3.8-1.9-1.1-3.7 .6 0-.2 1.4-' +
    '.8-.9-.1-.2-.4 2.8 0-1.1-1.2 2.2 1 .8-.5 .7-1.7-.6 3.4 .9 .6 1.2-.2 1 .4 1.7-2.8-.2-.7-3.5-3.6-2.2-1.3-.8 .1zM25.9 40.4l-.4 .5 .1 1-2.4 4.5-.3 1.5-.3 ' +
    '.2-.1-.5 .5-1.5-.4-.7-.5 .1-2.4 1.9-1 1.2-2.2 4.8-.5 2.7 1.8 1.8 2.1 1 5 1.5 5 1.1 .4-.4-.5-4.7 .2-2.8 1.3-5.2-3.9-.6 0 .4 1.8 .9 0 .3-.3 0-1.3-.5-3-2' +
    '.2-.9 2.7 0 3-.3 .7 .4 1.5-.4 .4-.5-.2 .1-1.2-.7-1.5 .1-1.7 .5 .4 .1-.2 .8-4.2 1.8-4 .5-1.8-.2-.2zM41.6 41.6l-2 .5-4.5 2-.5 .3 0 .5 2.3 4 .7 .3 .4-.3 ' +
    '.3-2.5 .8-1.5 .4 0-.5 1 .1 1.3 2.8-2.6 1.7-1 1.4-.2-3.1 1.8-2.2 2.2-.9 1.5 .3 .3 1.3-.4 2.5-.2 .2 .3-2.9 .7 3.4 1.5 .7 .8-2.4-.9 1.5 2.1 0 .5-2.3-2.3-' +
    '2.2-1.2-1.3-.3-.3 .3 .2 2.3-.6 2.5-.4 .2-.4-.5-.6-4.5-.4-.3-.7 .3-.6 2.5 0 5.5 .3 1.5 .8 1.1 1.5 .3 3-.3 4-1 2.5-1.3 1.5-1.2 1-1.8 .6-2.8 0-4.2-.6-2.8' +
    '-1.1-2-.1-1-.6-.5-2-.6-3 .1zM33.4 42.1l-.1 1.8 .6 1.4-.2-2.9-.3-.3zM26.4 43.1l-.6 .5-1 2.3 .6 .8 1-.1 1-2.5-.2-.5-.8-.5zM32.4 44.6l-1.5 .3-.9 2.2 3.4 ' +
    '1 .7 .5 .3 .8 .5 .1 .3-.4-1-2-1.3-2.5-.5 0zM34.1 45.3l0 .6 1.6 2.7 .9 3.1 .1-1.6-.2-1.2-2.4-3.6z"/>' +
    "</svg>";
  /** Line icons (Lucide's shapes, ISC licence). */
  const GLYPHS = {
    lock: '<rect x="4" y="11" width="16" height="10" rx="2.5"/><path d="M8 11V7.5a4 4 0 0 1 8 0V11"/>',
    open: '<path d="M14 4h6v6"/><path d="m20 4-8.5 8.5"/><path d="M18 14.5V19a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h4.5"/>',
    sparkle: '<path d="M12 3.5 13.9 9 19.5 11 13.9 13 12 18.5 10.1 13 4.5 11 10.1 9z"/><path d="M19 3v4M17 5h4"/>',
    key: '<circle cx="8" cy="15" r="4"/><path d="m10.8 12.2 8.7-8.7"/><path d="m17 6 2.5 2.5"/><path d="m14.5 8.5 2.5 2.5"/>',
    plus: '<path d="M12 5v14M5 12h14"/>',
    check: '<path d="m5 12.5 4.5 4.5L19 7.5"/>',
    close: '<path d="M6 6l12 12M18 6 6 18"/>',
    card: '<rect x="3" y="5.5" width="18" height="13" rx="2.5"/><path d="M3 10h18M7 15h3"/>',
    home: '<path d="M4 11.5 12 4.5l8 7"/><path d="M6 10v9h12v-9"/><path d="M10 19v-5h4v5"/>',
    at: '<circle cx="12" cy="12" r="3.6"/><path d="M15.6 8.4v4.8a2.4 2.4 0 0 0 4.8 0V12a8.4 8.4 0 1 0-3.4 6.7"/>',
    alert: '<path d="M12 4 2.8 19.5h18.4z"/><path d="M12 10v4.5M12 17v.01"/>',
  };
  const glyph = (name) =>
    `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" ` +
    `stroke-linejoin="round" aria-hidden="true">${GLYPHS[name]}</svg>`;

  // The app's own colours, for each of its themes.
  const STYLE = `
    :host {
      all: initial !important; display: block !important; position: fixed !important;
      inset: 0 auto auto 0 !important; width: 0 !important; height: 0 !important;
      min-width: 0 !important; min-height: 0 !important; margin: 0 !important; padding: 0 !important;
      border: 0 !important; overflow: visible !important; z-index: 2147483647 !important;
      opacity: 1 !important; visibility: visible !important; transform: none !important;
      filter: none !important; clip-path: none !important; mask: none !important;
      mix-blend-mode: normal !important; transition: none !important; animation: none !important;
      background: none !important;
    }
    :host(:not(:popover-open)) { display: none !important; }
    :host::backdrop { display: none !important; }
    [hidden] { display: none !important; }
    .ui { --bg-1: #2a2a2e; --bg-2: #232326; --well: #131315; --ink: #f3f3f4; --ink-2: #c3c3c9; --ink-3: #a4a4aa;
      --line: rgba(255,255,255,.09); --rim: rgba(255,255,255,.13); --hover: rgba(255,255,255,.07); --chosen: rgba(255,255,255,.12);
      --btn: #3a3a3f; --btn-2: #45454b; --main: #ececee; --main-2: #fff; --main-ink: #18181a; --ring: rgba(236,236,238,.55);
      --ok: #74d19a; --warn: #e7b761; color: var(--ink); color-scheme: dark; }
    .ui.navy { --bg-1: #262d3d; --bg-2: #1e2431; --well: #141820; --ink: #f2f3f5; --ink-2: #b7c0d3; --ink-3: #9ba7bd;
      --line: rgba(194,208,255,.11); --rim: rgba(194,208,255,.18); --hover: rgba(194,208,255,.08); --chosen: #303a55;
      --btn: #35425d; --btn-2: #404f6e; --main: #5d50b4; --main-2: #6658be; --main-ink: #fff; --ring: rgba(145,158,230,.65);
      --ok: #2fcb95; --warn: #f5b454; }
    .panel, .card { position: fixed; box-sizing: border-box; color: var(--ink);
      background: linear-gradient(180deg, var(--bg-1), var(--bg-2)); border: 1px solid var(--rim);
      box-shadow: inset 0 1px 0 rgba(255,255,255,.07), 0 2px 4px rgba(0,0,0,.35), 0 20px 48px -12px rgba(0,0,0,.7);
      font: 13px/1.4 "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif; text-align: left; }
    .mark { width: 20px; height: 20px; flex: none; }
    button { all: unset; box-sizing: border-box; cursor: pointer; -webkit-user-select: none; user-select: none; }
    button:focus-visible, input:focus-visible { box-shadow: 0 0 0 2px var(--ring); }

    .badge { position: fixed; display: grid; place-items: center; width: 22px; height: 22px;
      border-radius: 7px; opacity: 0; transform: scale(.8);
      transition: opacity 140ms cubic-bezier(.22,1,.36,1), transform 140ms cubic-bezier(.22,1,.36,1); }
    .badge.on { opacity: 1; transform: none; }
    .badge .mark { filter: drop-shadow(0 1px 2px rgba(0,0,0,.4)); transition: transform 140ms cubic-bezier(.22,1,.36,1); }
    .badge:hover .mark, .badge.open .mark { transform: scale(1.12); }

    .panel { display: flex; flex-direction: column; max-width: calc(100vw - 16px);
      max-height: min(384px, calc(100vh - 16px)); border-radius: 16px; overflow: hidden; }
    .head { display: flex; flex: none; align-items: center; gap: 8px; padding: 10px 14px 9px; border-bottom: 1px solid var(--line);
      font-size: 12px; font-weight: 650; }
    .head span { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--ink-3); font-weight: 400; }
    .rows { display: grid; gap: 1px; min-height: 0; padding: 5px; overflow: auto; overscroll-behavior: contain; }
    .item { display: flex; width: 100%; min-width: 0; align-items: center; gap: 11px; padding: 8px 10px; border-radius: 11px; }
    .item:hover { background: var(--hover); }
    .item:focus-visible { background: var(--hover); box-shadow: inset 0 0 0 2px var(--ring); }
    .avatar { --hue: 235; flex: none; display: grid; place-items: center; box-sizing: border-box; width: 32px; height: 32px;
      overflow: hidden; border-radius: 9px; border: 1px solid hsl(var(--hue) 30% 62% / .3);
      background: linear-gradient(145deg, hsl(var(--hue) 28% 38%), hsl(var(--hue) 30% 22%));
      color: hsl(var(--hue) 55% 88%); font-weight: 650; font-size: 13px; }
    .avatar.image { border-color: transparent; background: linear-gradient(180deg, #fff, #ececf2); }
    .avatar img { width: 62%; height: 62%; object-fit: contain; }
    .avatar.glyph { border-color: transparent; background: var(--well); box-shadow: inset 0 1px 3px rgba(0,0,0,.6), inset 0 -1px 0 rgba(255,255,255,.04); color: var(--ink); }
    .avatar svg { width: 16px; height: 16px; }
    .text { display: grid; flex: 1; min-width: 0; gap: 1px; }
    .text b, .text small { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .text b { font-weight: 600; }
    .text small { color: var(--ink-3); font-size: 12px; }
    .text .other { color: var(--warn); }
    .label { padding: 9px 10px 4px; color: var(--ink-3); font-size: 11px; font-weight: 600; }
    .note { padding: 9px 12px 11px; color: var(--ink-2); font-size: 12.5px; }

    .card { top: 16px; right: 16px; display: grid; gap: 12px; width: 356px; max-width: calc(100vw - 32px);
      max-height: calc(100vh - 32px); padding: 16px; overflow: auto; border-radius: 20px; }
    .title { display: flex; align-items: center; gap: 10px; min-width: 0; font-size: 14px; font-weight: 650; }
    .title .mark { width: 22px; height: 22px; }
    .title span { flex: 1; min-width: 0; overflow-wrap: anywhere; }
    .title button { display: grid; place-items: center; flex: none; width: 28px; height: 28px; margin: -4px -6px -4px 0; border-radius: 9px; color: var(--ink-3); }
    .title button:hover { background: var(--hover); color: var(--ink); }
    .title button svg { width: 15px; height: 15px; }
    .card p { margin: 0; color: var(--ink-2); overflow-wrap: anywhere; }
    .row { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 8px; }
    .row .quiet { margin-right: auto; background: none; box-shadow: none; padding-inline: 8px; color: var(--ink-3); font-weight: 400; }
    .row .quiet:hover { background: var(--hover); color: var(--ink); }
    .row button { padding: 7px 14px; border-radius: 11px; background: var(--btn); box-shadow: inset 0 1px 0 rgba(255,255,255,.08), 0 1px 3px rgba(0,0,0,.5); font-weight: 600; }
    .row button:hover { background: var(--btn-2); }
    .row button.primary { background: var(--main); color: var(--main-ink); }
    .row button.primary:hover { background: var(--main-2); }
    .row button:focus-visible { box-shadow: 0 0 0 2px var(--ring); }
    .row button:disabled { opacity: .5; cursor: default; }
    .choices { display: grid; gap: 1px; max-height: 214px; padding: 4px; overflow: auto; border-radius: 13px; background: var(--well); box-shadow: inset 0 1px 3px rgba(0,0,0,.55); }
    .choices .item { padding: 7px 8px; }
    .choices .item.on { background: var(--chosen); }
    .choices .tick { display: grid; place-items: center; flex: none; width: 18px; height: 18px; color: var(--ink); opacity: 0; }
    .choices .on .tick { opacity: 1; }
    .choices .tick svg { width: 16px; height: 16px; }
    .choices .item:disabled { cursor: default; background: none; opacity: 1; }
    .link { justify-self: start; margin: -4px 0; padding: 3px 0; color: var(--ink-3); font-size: 12px; text-decoration: underline; text-underline-offset: 3px; }
    .link:hover { color: var(--ink); }
    .fields { display: grid; gap: 8px; }
    .fields label { display: grid; grid-template-columns: 74px minmax(0,1fr); align-items: center; gap: 8px; color: var(--ink-3); font-size: 12px; }
    .fields input { all: unset; box-sizing: border-box; min-width: 0; height: 32px; padding: 0 11px; border-radius: 10px; background: var(--well);
      box-shadow: inset 0 1px 3px rgba(0,0,0,.6), inset 0 -1px 0 rgba(255,255,255,.04); color: var(--ink); font-size: 13px; }
    .fields input:focus { box-shadow: 0 0 0 2px var(--ring); }
    .fields .keep { display: flex; gap: 9px; padding: 2px 0; color: var(--ink-2); cursor: pointer; }
    .fields .keep input { all: revert; flex: none; width: 15px; height: 15px; margin: 0; accent-color: var(--main); }
    .note.careful { color: var(--warn); }

    .item, .row button { transition: opacity 160ms ease, transform 120ms ease, background 120ms ease; }
    .arming .item, .arming .row button { opacity: .55; }
    .nudge { animation: nudge 220ms ease; }
    @keyframes nudge { 30% { transform: scale(.97); } 60% { transform: translateX(-2px); } }
    @media (prefers-reduced-motion: reduce) {
      .badge, .badge .mark, .item, .row button { transition: none; }
      .nudge { animation: none; }
    }
    ::-webkit-scrollbar { width: 10px; height: 10px; }
    ::-webkit-scrollbar-track, ::-webkit-scrollbar-corner { background: transparent; }
    ::-webkit-scrollbar-button { display: none; }
    ::-webkit-scrollbar-thumb { min-height: 32px; border: 3px solid transparent; border-radius: 999px; background: rgba(255,255,255,.18) padding-box; }
    ::-webkit-scrollbar-thumb:hover { background-color: rgba(255,255,255,.3); }
    @supports not selector(::-webkit-scrollbar) {
      .rows, .card, .choices { scrollbar-width: thin; scrollbar-color: rgba(255,255,255,.2) transparent; }
    }`;

  // --- The element ------------------------------------------------------------------ Made the first time there is something to show: most pages never have any of it.

  let host = null;
  let root = null;
  let ui = null;
  let panel = null;
  let card = null;
  let badge = null;
  let topLayer = false;
  /** When each part last appeared, moved or changed. */
  const since = new Map();
  /* The parts the browser last saw fully visible, nothing over them (Chromium's IntersectionObserver v2; other browsers cannot tell). */
  const unobscured = new Set();
  let tracker = null;

  function build() {
    if (host) return;
    // A random tag name: a page cannot define it before the menu is made.
    host = document.createElement(`myle-${crypto.getRandomValues(new Uint32Array(2)).join("-")}`);
    my.host = host;
    topLayer = typeof host.showPopover === "function";
    if (topLayer) host.setAttribute("popover", "manual");
    root = host.attachShadow({ mode: "closed" });
    root.innerHTML = `<style>${STYLE}</style><div class="ui"><div class="panel" role="menu" aria-label="MYLE Passwords" hidden></div>` +
      '<div class="card" role="dialog" aria-label="MYLE Passwords" hidden></div>' +
      `<button class="badge" title="MYLE Passwords" aria-label="MYLE Passwords: this site's logins" hidden>${MARK}</button></div>`;
    ui = root.querySelector(".ui");
    panel = root.querySelector(".panel");
    card = root.querySelector(".card");
    badge = root.querySelector(".badge");
    for (const part of [panel, card]) since.set(part, 0);
    // A click on MYLE's menu is not a click on the page: dialogs that close on an outside click (Radix, Headless UI) never hear of it. Nor are the keys typed in its fields the page's shortcuts.
    for (const type of ["pointerdown", "mousedown", "pointerup", "mouseup", "click", "touchstart", "keydown", "keypress", "keyup", "beforeinput", "input", "paste"]) {
      host.addEventListener(type, (event) => event.stopPropagation());
    }
    tracker = "isVisible" in (globalThis.IntersectionObserverEntry?.prototype ?? {}) ?
      new IntersectionObserver((entries) => {
        for (const entry of entries) {
          if (entry.isVisible) unobscured.add(entry.target);
          else unobscured.delete(entry.target);
        }
      }, { trackVisibility: true, delay: 100 }) :
      null;
    // The page changing the menu's element (its style, or its place in the top layer) closes the menu, and the element is put back as it was.
    const guard = new MutationObserver(() => {
      guard.disconnect();
      for (const name of host.getAttributeNames()) if (name !== "popover") host.removeAttribute(name);
      if (topLayer) host.setAttribute("popover", "manual");
      interfered();
      guard.observe(host, { attributes: true });
    });
    guard.observe(host, { attributes: true });
    host.addEventListener("toggle", (event) => {
      // Closed by the page rather than by us.
      if (event.isTrusted && topLayer && !host.matches(":popover-open") && !(panel.hidden && card.hidden && badge.hidden)) interfered();
    });
    // A menu that is only a note goes with a click on it.
    panel.addEventListener("click", (event) => event.isTrusted && !panel.querySelector(".item") && hidePanel());
    // Pressing the badge leaves the focus in the field.
    badge.addEventListener("mousedown", (event) => event.preventDefault());
    badge.addEventListener("click", (event) => event.isTrusted && badgeFor && my.badgeClicked(badgeFor));
    root.addEventListener("keydown", onKeydown);
  }

  function mount(field) {
    build();
    ui.classList.toggle("navy", settings.theme === "navy");
    // A login form in a modal dialog: the menu goes inside the dialog, or the dialog (or its focus trap) would leave it unclickable. It stays in the top layer, drawn over everything wherever it sits.
    let parent = document.documentElement;
    try {
      const dialog = field ? closestDeep(field, 'dialog,[aria-modal="true"],[role="dialog"],[role="alertdialog"]') : null;
      if (dialog && (dialog.tagName !== "DIALOG" || dialog.matches(":modal"))) parent = dialog;
    } catch {
      // No :modal in this browser.
    }
    if (host.parentNode !== parent) {
      closeLayer();
      parent.append(host);
    }
  }

  function openLayer() {
    if (!topLayer) return;
    try {
      // Shown again, it goes back above anything the page put in the top layer.
      if (host.matches(":popover-open")) host.hidePopover();
      host.showPopover();
    } catch {
      // Not connected, or the page cancelled it: the menu stays hidden.
    }
  }

  function closeLayer() {
    if (!topLayer) return;
    try {
      if (host.matches(":popover-open")) host.hidePopover();
    } catch {
      // Already closed.
    }
  }

  const armTimers = new Map();

  /* A part just shown or moved waits ARM_MS before a click on it counts, and looks it: its items are dimmed until then. */
  function rearm(part) {
    since.set(part, performance.now());
    part.classList.add("arming");
    clearTimeout(armTimers.get(part));
    armTimers.set(part, setTimeout(() => part.classList.remove("arming"), ARM_MS));
  }

  function show(part) {
    part.hidden = false;
    rearm(part);
    tracker?.observe(part);
    openLayer();
  }

  function hide(part) {
    part.hidden = true;
    tracker?.unobserve(part);
    unobscured.delete(part);
    if (panel.hidden && card.hidden && badge.hidden) closeLayer();
  }

  /* The page changed or closed MYLE's element. A passkey request whose card was up is answered (refused) rather than left waiting with no card; anything else simply closes. */
  function interfered() {
    hidePanel();
    hideBadge();
    const id = question;
    if (!card.hidden && id) {
      closeQuestion();
      my.questionInterrupted?.(id);
    } else {
      hideCard();
    }
  }

  // --- Which clicks count --------------------------------------------------------------

  /* Why a click (or Enter) on the menu does not count, or "" when it is the user's own, on the menu as they could see it: not made up by a script, not the second click of a double click, not on a menu that just appeared or moved under the pointer, and not through something drawn over it ("covered"). */
  function refusal(event, part, button) {
    if (!event.isTrusted || event.detail > 1) return "fake";
    if (part.hidden || performance.now() - since.get(part) < ARM_MS) return "early";
    if (!host.isConnected || (topLayer && !host.matches(":popover-open"))) return "fake";
    if (tracker && !unobscured.has(part)) return "covered";
    if (!topLayer) {
      const page = getComputedStyle(document.documentElement);
      if (Number(page.opacity) < 1 || page.visibility !== "visible") return "covered";
    }
    // Enter or Space on the focused item, or a pointer on the menu itself.
    if (event.detail === 0) return root.activeElement === button ? "" : "fake";
    return document.elementFromPoint(event.clientX, event.clientY) === host ? "" : "covered";
  }

  /* Whether a click on `button` counts; if something covered the menu, says so (shown again, the menu comes back on top). */
  function genuine(event, button) {
    const part = panel.contains(button) ? panel : card;
    const why = refusal(event, part, button);
    if (why === "early") {
      // Seen, but not yet counted: a little shake says to wait a moment.
      button.classList.remove("nudge");
      void button.offsetWidth;
      button.classList.add("nudge");
    }
    if (why === "covered" && part === panel && anchor) {
      showNote(anchor, "Something on this page covered MYLE's menu, so nothing was filled. " +
        "Click the field again, or use the MYLE button in the toolbar.");
    }
    return !why;
  }

  // --- The menu -------------------------------------------------------------------------

  /** The field the menu is for (before it shows too, while MYLE is asked). */
  let anchor = null;
  let spot = "";
  /** It stands over the field, clear of the button below: a note that something was done. */
  let over = false;

  /** Fields MYLE had nothing for: there the browser's own suggestions stay. */
  const passed = new WeakSet();

  /* The browser draws its own suggestions ("Saved info") over everything in the page, MYLE's menu too, and an extension cannot draw above them. So a field MYLE's menu came to asks for none until the user leaves it, also while they type and the menu is closed; then it is as the page made it. It has to be so before the click that opens the menu is over: later, they are already there. */
  function hush(field) {
    const { quiet } = my;
    if (field === quiet.field) return;
    if (quiet.field) {
      const { field: left, was } = quiet;
      quiet.field = null;
      // Changed by the page meanwhile: the page's word stands.
      if (my.getAttr(left, "autocomplete") === "off") was === null ? left.removeAttribute("autocomplete") : left.setAttribute("autocomplete", was);
    }
    if (!field || passed.has(field)) return;
    const was = my.getAttr(field, "autocomplete");
    if (was === "off") return;
    Object.assign(quiet, { was, said: field.autocomplete });
    field.setAttribute("autocomplete", "off");
    quiet.field = field;
  }

  function moveTo(field) {
    anchor = field;
    if (field) hush(field);
    return field;
  }

  /** The field gets its own word back once neither the user nor the menu is at it. */
  function giveBack() {
    const { field } = my.quiet;
    if (field && field !== anchor && field !== deepActive()) hush(null);
  }
  // Another window in front leaves the field the page's active one: it is still the user's place.
  document.addEventListener("focusout", (event) => event.composedPath()[0] === my.quiet.field && setTimeout(giveBack, 0), true);
  addEventListener("pagehide", () => hush(null));

  /** MYLE has nothing to show at the field after all. */
  function nothingHere() {
    if (anchor) passed.add(anchor);
    hidePanel();
    hush(null);
  }

  const menuOpen = () => !!panel && !panel.hidden;
  /** The menu shows something to click, not only a note. */
  const menuHasItems = () => menuOpen() && !!panel.querySelector(".item");

  function hidePanel() {
    anchor = null;
    giveBack();
    spot = "";
    if (!panel) return;
    if (!panel.hidden) hide(panel);
    // Nothing of a closed menu is kept (its buttons hold logins' details).
    panel.replaceChildren();
    badge.classList.remove("open");
  }

  function place(field) {
    if (!field?.isConnected) return hidePanel();
    const r = field.getBoundingClientRect();
    if (r.bottom < 0 || r.top > innerHeight) return hidePanel();
    const viewport = document.documentElement.clientWidth || innerWidth;
    // As wide as the field, within reason.
    const width = Math.round(Math.min(Math.max(r.width, 292), 380, viewport - 16));
    panel.style.width = `${width}px`;
    const height = panel.offsetHeight;
    const left = Math.round(Math.max(8, Math.min(r.left, viewport - width - 8)));
    const [above, below] = [r.top - 6 - height, r.bottom + 6];
    const top = Math.round((over && above >= 8) || below + height > innerHeight - 8 ? Math.max(8, above) : below);
    panel.style.left = `${left}px`;
    panel.style.top = `${top}px`;
    // A menu that moved (the page scrolled, or moved the field) waits again.
    if (`${left},${top},${height}` !== spot) {
      spot = `${left},${top},${height}`;
      rearm(panel);
    }
  }

  function header() {
    const head = document.createElement("div");
    head.className = "head";
    head.innerHTML = MARK;
    const site = document.createElement("span");
    site.textContent = siteName;
    head.append("MYLE", site);
    return head;
  }

  function render(field, children, standsOver = false) {
    passed.delete(field);
    moveTo(field);
    over = standsOver;
    mount(field);
    const rows = document.createElement("div");
    rows.className = "rows";
    rows.append(...children);
    panel.replaceChildren(header(), rows);
    show(panel);
    place(field);
    follow();
  }

  function note(text) {
    const box = document.createElement("div");
    box.className = "note";
    box.textContent = text;
    return box;
  }

  function label(text) {
    const box = document.createElement("div");
    box.className = "label";
    box.textContent = text;
    return box;
  }

  /** `done`: says that something was done, over the field, and goes by itself. */
  function showNote(field, text, done = false) {
    if (!field?.isConnected) return;
    const shown = note(text);
    render(field, [shown], done);
    if (done) setTimeout(() => shown.isConnected && anchor === field && hidePanel(), 4500);
  }

  /* Leaves in the menu only the logins that go with what is typed in its field; none, and the menu goes until something matches again. A menu without logins simply closes. */
  function filterMenu(text) {
    if (!panel?.childElementCount) return;
    const words = my.plain(text.trim());
    const rows = [...panel.querySelectorAll("[data-find]")];
    if (!rows.length) return hidePanel();
    for (const row of rows) row.hidden = !!words && !row.dataset.find.includes(words);
    const any = rows.some((row) => !row.hidden);
    for (const extra of panel.querySelectorAll(".label, .item:not([data-find])")) extra.hidden = !!words;
    if (any && panel.hidden) {
      show(panel);
      place(anchor);
      follow();
    } else if (any) {
      place(anchor);
    } else if (!panel.hidden) {
      hide(panel);
    }
  }

  // --- The menu's rows -------------------------------------------------------------------

  /** A site's colour, the same every time (as in the app). */
  function hueOf(text) {
    let hash = 7;
    for (const char of text) hash = (hash * 31 + char.charCodeAt(0)) >>> 0;
    return hash % 360;
  }

  /* A login's avatar: its website's icon when the app has one, else its first letter on its site's colour. */
  function avatarFor(login, title) {
    const avatar = document.createElement("span");
    avatar.className = "avatar";
    avatar.style.setProperty("--hue", String(hueOf(login.site || title.toLowerCase())));
    const letter = (title.match(/[\p{L}\p{N}]/u)?.[0] ?? "?").toUpperCase();
    if (typeof login.icon === "string" && login.icon.startsWith("data:image/")) {
      const img = document.createElement("img");
      img.alt = "";
      img.draggable = false;
      // A page whose rules forbid such images: the letter instead.
      img.addEventListener("error", () => {
        avatar.classList.remove("image");
        avatar.replaceChildren(letter);
      });
      img.src = login.icon;
      avatar.classList.add("image");
      avatar.append(img);
    } else {
      avatar.textContent = letter;
    }
    return avatar;
  }

  function glyphAvatar(name) {
    const avatar = document.createElement("span");
    avatar.className = "avatar glyph";
    avatar.innerHTML = glyph(name);
    return avatar;
  }

  function item(title, sub, avatar, other) {
    const button = document.createElement("button");
    button.className = "item";
    button.setAttribute("role", "menuitem");
    const text = document.createElement("span");
    text.className = "text";
    const name = document.createElement("b");
    name.textContent = title;
    const small = document.createElement("small");
    small.textContent = sub;
    if (other) {
      // Saved for another host of this site: say which.
      const where = document.createElement("span");
      where.className = "other";
      where.textContent = ` · ${other}`;
      small.append(where);
    }
    text.append(name, small);
    button.append(avatar, text);
    button.title = [title, sub, other].filter(Boolean).join(" · ");
    return button;
  }

  /** The keys inside the menu: arrows between its rows, Esc or Tab back to the field. */
  function onKeydown(event) {
    if (!event.isTrusted || panel.hidden || !panel.contains(root.activeElement)) return;
    const items = [...panel.querySelectorAll(".item:not([hidden])")];
    const at = items.indexOf(root.activeElement);
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (!items.length) return;
      const step = event.key === "ArrowDown" ? 1 : -1;
      items[(at + step + items.length) % items.length].focus();
    } else if (event.key === "Escape" || event.key === "Tab") {
      event.preventDefault();
      const field = anchor;
      hidePanel();
      field?.focus();
    }
  }

  /** From the field into the menu; false when it has nothing to go to. */
  function enterMenu() {
    const first = menuOpen() && panel.querySelector(".item:not([hidden])");
    first?.focus();
    return !!first;
  }

  // --- The mark in the field ----------------------------------------------------------------- MYLE's face, drawn over the right end of the focused sign-in or 2FA field (in MYLE's own layer: the page's layout never changes). A click on it opens the menu; it fills nothing itself.

  let badgeFor = null;
  let badgeTimer = 0;
  const BADGE = 22;

  /* Where the badge goes in `field`, or null when it has no room. A field with room kept on its right holds the page's own icon there (show password, say): the badge sits just left of it. */
  function badgeSpot(field) {
    const r = field.getBoundingClientRect();
    if (r.width < 90 || r.height < 18 || r.bottom < 0 || r.top > innerHeight || r.right < 0 || r.left > innerWidth) return null;
    const padding = parseFloat(getComputedStyle(field).paddingRight) || 0;
    const right = padding > 24 ? r.right - padding - 2 : r.right - 6;
    return { left: Math.round(right - BADGE), top: Math.round(r.top + (r.height - BADGE) / 2) };
  }

  function placeBadge(at) {
    badge.style.left = `${at.left}px`;
    badge.style.top = `${at.top}px`;
  }

  function showBadge(field) {
    clearTimeout(badgeTimer);
    const at = badgeSpot(field);
    if (!at) return hideBadge();
    badgeFor = field;
    mount(field);
    placeBadge(at);
    if (badge.hidden) {
      badge.classList.remove("on");
      badge.hidden = false;
      openLayer();
      // Drawn first, then faded in.
      requestAnimationFrame(() => badgeFor === field && badge.classList.add("on"));
    } else if (topLayer && !host.matches(":popover-open")) {
      openLayer();
    }
    follow();
  }

  function hideBadge() {
    clearTimeout(badgeTimer);
    badgeFor = null;
    if (!badge || badge.hidden) return;
    badge.classList.remove("on", "open");
    hide(badge);
  }

  /** The badge's field lost the focus: a moment later, so a click on the badge itself still lands. */
  function badgeLeft() {
    clearTimeout(badgeTimer);
    badgeTimer = setTimeout(() => my.deepActive() !== badgeFor && hideBadge(), 180);
  }

  // --- Staying on the field ------------------------------------------------------------------ While the mark or the menu shows: at once when the page scrolls or changes size, and a few times a second for anything else that moves the field or takes it away. Nothing runs when neither shows.

  const FOLLOW_EVERY = 200;
  let following = 0;

  function keepUp() {
    const field = menuOpen() && anchor ? anchor : badgeFor;
    if (!field) return false;
    if (!field.isConnected || !visible(field)) {
      if (field === anchor) hidePanel();
      if (field === badgeFor) hideBadge();
      return false;
    }
    if (badgeFor) {
      const at = badgeSpot(badgeFor);
      if (at) placeBadge(at);
      else hideBadge();
    }
    if (menuOpen() && anchor) place(anchor);
    return true;
  }

  function follow() {
    if (following) return;
    following = setInterval(() => {
      if (keepUp()) return;
      clearInterval(following);
      following = 0;
    }, FOLLOW_EVERY);
  }
  addEventListener("scroll", () => following && keepUp(), { capture: true, passive: true });
  addEventListener("resize", () => following && keepUp());

  // --- The card in the corner -------------------------------------------------------------------- One at a time. A question (a passkey, a 2FA key) waits for its answer, and goes before an offer (to save a login), which comes back after it.

  /** The question on the card, by its id. */
  let question = null;
  /* Changes each time a question is drawn: a wait started for an earlier drawing ends ("Try again"), so a request is never carried on twice. */
  let drawing = {};
  /** The offer on the card, as a function that draws it; and one a question took the card from. */
  let offered = null;
  let setAside = null;

  const cardOpen = () => !!card && !card.hidden;

  /** The card's own parts: a title with MYLE's mark (and a cross, when it can simply be closed), what goes between, and the buttons. */
  function drawCard(title, between, buttons, onclose) {
    mount(null);
    const head = document.createElement("div");
    head.className = "title";
    head.innerHTML = MARK;
    const words = document.createElement("span");
    words.textContent = title;
    head.append(words);
    if (onclose) {
      const cross = document.createElement("button");
      cross.innerHTML = glyph("close");
      cross.title = "Not now";
      cross.setAttribute("aria-label", "Not now");
      cross.addEventListener("click", (event) => event.isTrusted && onclose());
      head.append(cross);
    }
    const row = document.createElement("div");
    row.className = "row";
    row.append(...buttons);
    card.replaceChildren(head, ...between, ...(buttons.length ? [row] : []));
    show(card);
  }

  function hideCard() {
    offered = null;
    if (cardOpen()) {
      hide(card);
      card.replaceChildren();
    }
  }

  /** A button for the card. */
  function cardButton(text, kind, run) {
    const button = document.createElement("button");
    button.textContent = text;
    if (kind) button.className = kind;
    button.addEventListener("click", (event) => {
      if (!button.disabled && genuine(event, button)) void run(button);
    });
    return button;
  }

  /* Asks something: a title, a line, what goes between, then the buttons ([label, primary, run]). Returns the line, to say what happens. */
  function ask(id, title, line, buttons, between = []) {
    if (!question && offered && cardOpen()) setAside = offered;
    question = id;
    drawing = {};
    const text = document.createElement("p");
    text.textContent = line;
    drawCard(title, [text, ...between], buttons.map(([words, primary, run]) =>
      cardButton(words, primary ? "primary" : "", (button) => question === id && run(button, text))));
    return text;
  }

  /** `id` has the card from now on, before there is anything to draw. */
  function claim(id) {
    question = id;
  }

  function closeQuestion() {
    const id = question;
    question = null;
    const back = setAside;
    setAside = null;
    hideCard();
    if (id) my.questionClosed?.(id);
    if (back) back();
    else my.cardFree?.();
  }

  /* Offers something, on a card that can be closed: `draw` puts it there. With a question on the card it waits for its answer. Returns how to take it back. */
  function offer(draw) {
    const again = () => {
      offered = again;
      draw();
    };
    if (question) setAside = again;
    else again();
    return () => {
      if (setAside === again) setAside = null;
      if (offered === again && !question) hideCard();
    };
  }

  /** Says something in the corner for a moment, when there is no field to say it at. */
  function tell(words) {
    let end = () => {};
    end = offer(() => drawCard(words, [], [], () => end()));
    setTimeout(end, 4000);
  }

  const icon = (name) => {
    const box = document.createElement("span");
    box.innerHTML = glyph(name);
    return box;
  };

  Object.assign(my, {
    layer: true, icon, note, label, item, avatarFor, glyphAvatar, genuine,
    render, showNote, hidePanel, nothingHere, menuOpen, menuHasItems, filterMenu, enterMenu,
    /** The field the menu is for; set while MYLE is asked what to show there. */
    anchor: () => anchor,
    setAnchor: moveTo,
    showBadge, hideBadge, badgeLeft, badgeOpened: () => badge.classList.add("open"), badgeField: () => badgeFor,
    ask, claim, closeQuestion, question: () => question, drawing: () => drawing,
    offer, tell, drawCard, cardButton, hideCard, cardOpen,
  });
})();
