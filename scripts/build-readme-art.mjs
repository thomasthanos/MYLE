// Draws the README's animated art into docs/assets: one card per page of the
// app, the section titles, the link buttons, the ticker and the wave divider.
// Run it after changing the list below:  node scripts/build-readme-art.mjs
// Everything is CSS or SMIL inside the SVG: GitHub runs those, never scripts.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const assets = join(root, "docs", "assets");
const SANS = "'Segoe UI Variable Display','Segoe UI',Inter,system-ui,-apple-system,Helvetica,Arial,sans-serif";
const STILL = "@media (prefers-reduced-motion:reduce){*{animation:none!important}}";

const escape = (text) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/"/g, "&quot;");
function save(path, svg) {
  const file = join(assets, path);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, svg.trim() + "\n");
}

/** A Lucide icon's shapes (already a dependency of the app), each drawable. */
function icon(name) {
  const source = readFileSync(join(root, "node_modules/@lucide/svelte/dist/icons", `${name}.svelte`), "utf8");
  const data = JSON.parse(source.match(/const iconData = (\{.*\});/)[1]);
  return data.node
    .map(([tag, attrs]) => `<${tag} class="draw" pathLength="1" ${Object.entries(attrs).map(([k, v]) => `${k}="${v}"`).join(" ")}/>`)
    .join("");
}

// id, accent, icon, title, description lines (about 42 characters each).
const CARDS = [
  ["install-apps", "#9d8cff", "package-plus", "Install & Update", ["An app store on top of winget: install,", "update and track your programs, with", "your own list and app packs."]],
  ["uninstall-apps", "#ff6b8a", "package-minus", "Uninstall Apps", ["Remove programs, then review the files", "and Registry entries they leave behind."]],
  ["creative-hub", "#ffb454", "palette", "Creative Suite", ["Your own creative packages: download,", "unpack and run the setup in one click."]],
  ["spotify-hub", "#3ddc84", "audio-lines", "Spotify Hub", ["Dress up Spotify with Spicetify and a", "theme, or put it back to stock. Purge", "removes the leftovers."]],
  ["auto-clicker", "#ffd84d", "mouse-pointer-click", "Auto Clicker", ["Clicks at an interval, or a sequence of", "recorded points. F6 starts and stops."]],
  ["steam-helper", "#4fc3ff", "gamepad-2", "Steam Game Helper", ["Free games right now, twelve weekly", "picks and every deal, with co-op and", "story games first."]],
  ["password-manager", "#c08bff", "key-round", "Password Manager", ["End-to-end encrypted logins and 2FA", "codes, with Windows Hello, passkeys", "and browser filling."]],
  ["game-saves", "#2ee6c5", "save", "Game Saves", ["Finds your saves, keeps three snapshots,", "restores with a safety copy and backs up", "daily or weekly by itself."]],
  ["windows-optimization", "#45c8e6", "gauge", "Windows Optimization", ["Debloat and tune in three profiles,", "with a full undo and a restore point."]],
  ["system-cleaner", "#ff8a5c", "brush-cleaning", "System Cleaner", ["Clears junk and software leftovers and", "maps what fills your drives, and says", "honestly what is in use."]],
  ["system-maintenance", "#8be36b", "wrench", "System Maintenance", ["Windows diagnostics and repairs, one at", "a time, with their output on screen."]],
  ["settings", "#a9b6d8", "settings", "Settings", ["Account and sync, appearance, start-up", "and tray, and updates."]],
  ["project-backups", "#6aa8ff", "archive", "Project Backups", ["Zips projects into Google Drive or", "Dropbox, checked twice, with a diff", "between any two backups."]],
  ["github-releases", "#ff7ad9", "rocket", "GitHub Releases", ["Commit, build and release: version", "files, notes, tag and upload, or the", "tag's Actions workflow."]],
  ["steam-automation", "#66e0ff", "bot", "Steam Automation", ["Library, card farming, idling,", "achievements and inventory in one place."]],
  ["subtitle-translator", "#c6f062", "languages", "Subtitle Translator", ["Turns English MKV subtitles into Greek", "with DeepSeek."]],
];

function card([id, color, symbol, title, lines], index) {
  const delay = (index % 6) * 0.45;
  return `
<svg xmlns="http://www.w3.org/2000/svg" width="600" height="190" viewBox="0 0 600 190" role="img" aria-labelledby="t">
  <title id="t">${escape(`${title}: ${lines.join(" ")}`)}</title>
  <style>
    text{font-family:${SANS}}
    .draw{stroke-dasharray:1;animation:draw 7s ease-in-out ${delay}s infinite}
    .float{animation:float 3.6s ease-in-out ${delay}s infinite}
    .orb{animation:orb 8s ease-in-out ${delay}s infinite alternate}
    .comet{stroke-dasharray:13 87;animation:comet 6s linear -${index * 0.7}s infinite}
    .shine{animation:shine 7s cubic-bezier(.4,0,.2,1) ${delay}s infinite both}
    .arrow{animation:nudge 1.6s ease-in-out infinite}
    @keyframes draw{0%{stroke-dashoffset:1;opacity:.2}22%,100%{stroke-dashoffset:0;opacity:1}}
    @keyframes float{50%{transform:translateY(-5px)}}
    @keyframes orb{to{transform:translate(-90px,44px) scale(1.15)}}
    @keyframes comet{from{stroke-dashoffset:100}to{stroke-dashoffset:0}}
    @keyframes shine{0%{transform:translateX(-220px)}45%,100%{transform:translateX(760px)}}
    @keyframes nudge{50%{transform:translateX(6px)}}
    ${STILL}
  </style>
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1"><stop stop-color="#18203a"/><stop offset="1" stop-color="#0c1120"/></linearGradient>
    <radialGradient id="glow"><stop stop-color="${color}" stop-opacity=".42"/><stop offset="1" stop-color="${color}" stop-opacity="0"/></radialGradient>
    <linearGradient id="band" x1="0" y1="0" x2="1" y2="0"><stop stop-color="#fff" stop-opacity="0"/><stop offset=".5" stop-color="#fff" stop-opacity=".09"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></linearGradient>
    <clipPath id="clip"><rect x="5" y="5" width="590" height="180" rx="24"/></clipPath>
  </defs>
  <g clip-path="url(#clip)">
    <rect width="600" height="190" fill="url(#bg)"/>
    <circle class="orb" cx="545" cy="20" r="160" fill="url(#glow)"/>
    <g class="shine"><rect width="130" height="260" y="-35" fill="url(#band)" transform="skewX(-18)"/></g>
  </g>
  <rect x="5" y="5" width="590" height="180" rx="24" fill="none" stroke="${color}" stroke-opacity=".3" stroke-width="2"/>
  <rect class="comet" x="5" y="5" width="590" height="180" rx="24" fill="none" stroke="${color}" stroke-width="3" stroke-linecap="round" pathLength="100"/>
  <g class="float">
    <rect x="26" y="50" width="88" height="88" rx="24" fill="${color}" fill-opacity=".14" stroke="${color}" stroke-opacity=".55" stroke-width="2"/>
    <g transform="translate(46 70) scale(2)" fill="none" stroke="${color}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${icon(symbol)}</g>
  </g>
  <text x="134" y="62" font-size="29" font-weight="750" fill="#f5f6ff">${escape(title)}</text>
  ${lines.map((line, n) => `<text x="134" y="${99 + n * 29}" font-size="20" fill="#b3bcdc">${escape(line)}</text>`).join("\n  ")}
  <path class="arrow" d="M552 42h18m-7-7 7 7-7 7" fill="none" stroke="${color}" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"/>
</svg>`;
}

/** A gradient that keeps sliding sideways. */
const flowing = (id, width, colors, seconds = 6) => `
    <linearGradient id="${id}" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="${width}" y2="0" spreadMethod="repeat">
      ${[...colors, colors[0]].map((c, n) => `<stop offset="${(n / colors.length).toFixed(3)}" stop-color="${c}"/>`).join("")}
      <animateTransform attributeName="gradientTransform" type="translate" from="0 0" to="${width} 0" dur="${seconds}s" repeatCount="indefinite"/>
    </linearGradient>`;

// Mid tones: the titles sit on GitHub's own page, light or dark.
const RAINBOW = ["#7c6cff", "#e255c0", "#ff8a3d", "#12b3a8", "#2f9bea"];

const sparkle = (x, y, size, color, delay) =>
  `<g transform="translate(${x} ${y})"><path class="spark" style="animation-delay:${delay}s" d="M0 ${-size}Q${size * 0.18} ${-size * 0.18} ${size} 0Q${size * 0.18} ${size * 0.18} 0 ${size}Q${-size * 0.18} ${size * 0.18} ${-size} 0Q${-size * 0.18} ${-size * 0.18} 0 ${-size}Z" fill="${color}"/></g>`;

function title(text) {
  const half = Math.round(text.length * 12.4);
  return `
<svg xmlns="http://www.w3.org/2000/svg" width="640" height="84" viewBox="0 0 640 84" role="img" aria-labelledby="t">
  <title id="t">${escape(text)}</title>
  <style>
    .spark{transform-box:fill-box;transform-origin:center;animation:spark 2.4s ease-in-out infinite}
    .dash{animation:dash 3.2s ease-in-out infinite}
    @keyframes spark{0%,100%{transform:scale(.35) rotate(0);opacity:.35}50%{transform:scale(1) rotate(90deg);opacity:1}}
    @keyframes dash{0%,100%{transform:translateX(-90px)}50%{transform:translateX(90px)}}
    ${STILL}
  </style>
  <defs>${flowing("flow", 320, RAINBOW)}
  </defs>
  <text x="320" y="49" text-anchor="middle" font-family="${SANS}" font-size="42" font-weight="800" letter-spacing="-.5" fill="url(#flow)">${escape(text)}</text>
  <rect x="200" y="68" width="240" height="4" rx="2" fill="url(#flow)" opacity=".28"/>
  <g class="dash"><rect x="285" y="68" width="70" height="4" rx="2" fill="url(#flow)"/></g>
  ${sparkle(320 - half - 34, 30, 13, "#e255c0", 0)}
  ${sparkle(320 + half + 34, 36, 15, "#2f9bea", 0.8)}
  ${sparkle(320 + half + 58, 15, 8, "#ff8a3d", 1.5)}
</svg>`;
}

function group(text, color) {
  const half = Math.round(text.length * 7.6) + 18;
  return `
<svg xmlns="http://www.w3.org/2000/svg" width="640" height="40" viewBox="0 0 640 40" role="img" aria-labelledby="t">
  <title id="t">${escape(text)}</title>
  <style>
    .run{stroke-dasharray:18 10;animation:run 1.4s linear infinite}
    .dot{animation:dot 2s ease-in-out infinite}
    @keyframes run{to{stroke-dashoffset:-28}}
    @keyframes dot{50%{opacity:.25}}
    ${STILL}
  </style>
  <path class="run" d="M${320 - half - 24} 20H60" stroke="${color}" stroke-width="3" stroke-linecap="round" opacity=".55"/>
  <path class="run" d="M${320 + half + 24} 20H580" stroke="${color}" stroke-width="3" stroke-linecap="round" opacity=".55"/>
  <circle class="dot" cx="${320 - half - 8}" cy="20" r="5" fill="${color}"/>
  <circle class="dot" cx="${320 + half + 8}" cy="20" r="5" fill="${color}" style="animation-delay:1s"/>
  <text x="320" y="26" text-anchor="middle" font-family="${SANS}" font-size="17" font-weight="800" letter-spacing="2.5" fill="${color}">${escape(text.toUpperCase())}</text>
</svg>`;
}

function button(text, color) {
  const width = Math.round(text.length * 9.4) + 52;
  return `
<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="44" viewBox="0 0 ${width} 44" role="img" aria-labelledby="t">
  <title id="t">${escape(text)}</title>
  <style>
    .dot{animation:dot 2.2s ease-in-out infinite}
    .ring{stroke-dasharray:16 84;animation:ring 3.6s linear infinite}
    @keyframes dot{50%{opacity:.3}}
    @keyframes ring{from{stroke-dashoffset:100}to{stroke-dashoffset:0}}
    ${STILL}
  </style>
  <rect x="2" y="2" width="${width - 4}" height="40" rx="20" fill="#141b30" stroke="${color}" stroke-opacity=".45" stroke-width="2"/>
  <rect class="ring" x="2" y="2" width="${width - 4}" height="40" rx="20" fill="none" stroke="${color}" stroke-width="2.5" pathLength="100"/>
  <circle class="dot" cx="21" cy="22" r="5" fill="${color}"/>
  <text x="${width / 2 + 9}" y="27" text-anchor="middle" font-family="${SANS}" font-size="15" font-weight="700" fill="#f3f5ff" textLength="${width - 52}" lengthAdjust="spacingAndGlyphs">${escape(text)}</text>
</svg>`;
}

function ticker(words) {
  let x = 0;
  const chips = words.map(([word, color]) => {
    const width = Math.round(word.length * 9.6) + 54;
    const chip = `<rect x="${x}" y="10" width="${width}" height="40" rx="20" fill="#141b30" stroke="${color}" stroke-opacity=".6" stroke-width="1.5"/><circle cx="${x + 22}" cy="30" r="5" fill="${color}"/><text x="${x + 36}" y="36" font-size="17" font-weight="650" fill="#eef0ff" textLength="${width - 54}" lengthAdjust="spacingAndGlyphs">${escape(word)}</text>`;
    x += width + 14;
    return chip;
  }).join("");
  return `
<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="60" viewBox="0 0 1200 60" role="img" aria-labelledby="t">
  <title id="t">${escape(words.map(([w]) => w).join(", "))}</title>
  <style>
    text{font-family:${SANS}}
    .track{animation:slide ${Math.round(x / 55)}s linear infinite}
    @keyframes slide{to{transform:translateX(-${x}px)}}
    ${STILL}
  </style>
  <defs>
    <linearGradient id="fade" x1="0" y1="0" x2="1200" y2="0" gradientUnits="userSpaceOnUse"><stop stop-color="#000"/><stop offset=".12" stop-color="#fff"/><stop offset=".88" stop-color="#fff"/><stop offset="1" stop-color="#000"/></linearGradient>
    <mask id="edges" maskUnits="userSpaceOnUse" x="0" y="0" width="1200" height="60"><rect width="1200" height="60" fill="url(#fade)"/></mask>
  </defs>
  <g mask="url(#edges)"><g class="track"><g>${chips}</g><g transform="translate(${x} 0)">${chips}</g></g></g>
</svg>`;
}

function wave() {
  // One period is 300 wide, so sliding by 300 or 600 loops without a seam.
  const line = (height) => `M-600 20${Array.from({ length: 16 }, (_, n) => `q75 ${n % 2 ? height : -height} 150 0`).join("")}`;
  return `
<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="40" viewBox="0 0 1200 40" role="presentation">
  <style>
    .a{animation:a 5s linear infinite}
    .b{animation:b 8s linear infinite}
    @keyframes a{to{transform:translateX(300px)}}
    @keyframes b{from{transform:translateX(300px)}to{transform:translateX(0)}}
    ${STILL}
  </style>
  <defs>${flowing("flow", 600, RAINBOW, 8)}
    <linearGradient id="fade" x1="0" y1="0" x2="1200" y2="0" gradientUnits="userSpaceOnUse"><stop stop-color="#000"/><stop offset=".2" stop-color="#fff"/><stop offset=".8" stop-color="#fff"/><stop offset="1" stop-color="#000"/></linearGradient>
    <mask id="edges" maskUnits="userSpaceOnUse" x="0" y="0" width="1200" height="40"><rect width="1200" height="40" fill="url(#fade)"/></mask>
  </defs>
  <g mask="url(#edges)" fill="none" stroke="url(#flow)" stroke-linecap="round">
    <path class="a" d="${line(22)}" stroke-width="2.5"/>
    <path class="b" d="${line(-15)}" stroke-width="1.5" opacity=".55"/>
  </g>
</svg>`;
}

CARDS.forEach((entry, index) => save(`cards/${entry[0]}.svg`, card(entry, index)));

for (const [file, text] of [["inside", "What's inside"], ["install", "Install"], ["how", "How it works"], ["developers", "For developers"], ["license", "License"]]) {
  save(`titles/${file}.svg`, title(text));
}
for (const [file, text, color] of [["apps", "Apps & Tools", "#8b7bff"], ["data", "Your Data", "#14b89c"], ["system", "System", "#f0803c"], ["owner", "Owner Tools", "#e255a8"], ["mobile", "Phone & Browser", "#2f9bea"]]) {
  save(`titles/group-${file}.svg`, group(text, color));
}
for (const [file, text, color] of [["inside", "Features", "#9d8cff"], ["install", "Install", "#3ddc84"], ["how", "How it works", "#45c8e6"], ["developers", "Developers", "#ffb454"], ["releases", "Releases", "#ff7ad9"], ["license", "License", "#ffd84d"]]) {
  save(`nav/${file}.svg`, button(text, color));
}
save("ticker.svg", ticker([
  ["winget installs", "#9d8cff"], ["Game save backups", "#2ee6c5"], ["Spicetify themes", "#3ddc84"], ["Debloat with undo", "#45c8e6"],
  ["System repair", "#8be36b"], ["Disk cleanup", "#ff8a5c"], ["Encrypted vault", "#c08bff"], ["Passkeys & 2FA", "#ff7ad9"],
  ["Free Steam games", "#4fc3ff"], ["Auto clicker", "#ffd84d"], ["Verified updates", "#6aa8ff"],
]));
save("divider.svg", wave());
console.log(`Drew ${CARDS.length} cards, the titles, the buttons, the ticker and the divider.`);
