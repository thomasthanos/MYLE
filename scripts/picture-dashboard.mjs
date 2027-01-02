// Pictures of the Touch Dashboard at every size it is made for, with made-up readings, and a check of each: nothing scrolls,
// nothing to touch is smaller than 56 px, no letters are smaller than 16, and no words are cut off, on top of others, or
// hard to tell from what is behind them. What has to be pressed or dragged for a picture is touched, as on the real screen,
// and where a layout is made that way, what MYLE got of it is checked. Only a name that somebody gave themselves may be cut
// off.
//
//   node scripts/picture-dashboard.mjs [folder] [part of a name]
//
// With a folder the pictures are kept there. Needs Edge, which every Windows has.
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createServer } from "vite";

const [folder, only = ""] = process.argv.slice(2);
const AT_ONCE = 6;
/** For one picture, in milliseconds. */
const PATIENCE = 20_000;
const SIZES = { "1024x600": [1024, 600], "800x480": [800, 480], "1280x800": [1280, 800], "1920x1080": [1920, 1080], "600x1024": [600, 1024], "1366x768": [1366, 768] };

/** Runs in the page before its own code: MYLE, as far as the page asks it. */
function pretend({ options = {}, trial = true, missing = false, friends = 4, names, me = {}, discord = {}, favourites = 4, inbox = "on", news = false, withheld, declined = false, fans = { 3: "Front" }, profiles, game = null, lost = false, refuses, earlier = 0, song = {}, cover = true }) {
  const GB = 1024 ** 3, callbacks = new Map();
  let last = 0;
  const wave = (seconds, middle, swing, pace) => middle + swing * Math.sin(seconds / pace) * Math.cos(seconds / (pace * 2.7) + middle);
  const shapes = { load: [38, 30, 17], temperature: [44, 5, 60], power: [70, 25, 23], clock: [4200, 800, 31], fan: [1000, 60, 90], used: [18 * GB, GB, 80], down: [2e7, 2e7, 25], up: [1e6, 8e5, 14] };
  const known = (value) => ({ value });
  const device = (kind, id, name, readings, more = {}) => ({ id, kind, name, main: true, readings, ...more });
  const not = (state) => ({ state });
  const devices = () => missing ? [
    device("cpu", "cpu", "Core i5-13600K", { load: known(41), clock: not("waiting"), power: not("notSupported"), temperature: not("needsApproval") }),
    device("memory", "memory", "Memory", { used: { value: 18.4 * GB, state: "stale" }, total: known(31.8 * GB) }),
    device("gpu", "gpu:1.0", "RTX 5060 Ti", { load: not("driverMissing"), temperature: not("driverMissing"), used: not("driverMissing") }, { limit: 89 }),
    device("disk", "disk:a", "Samsung SSD 990 EVO Plus 1TB", { load: known(3), temperature: not("disconnected") }, { detail: "C:" }),
    device("network", "net:a", "Ethernet", { down: not("disconnected"), up: not("disconnected") }),
  ] : [
    device("cpu", "cpu", "Core i5-13600K", { load: { value: 53, peak: 71 }, ...Object.fromEntries(Array.from({ length: 20 }, (_, core) => [`load.${core + 1}`, known((core * 37) % 101)])), clock: known(4210), "clock.1": known(5190), power: known(87), ...(withheld ? { temperature: not(withheld) } : { temperature: known(83), "temperature.1": known(81) }) }, { limit: 100 }),
    device("board", "board", "MAG Z790 TOMAHAWK MAX WIFI", withheld ? { "fan.1": not(withheld) } : { "fan.1": known(1180), "fan.2": known(2410), "fan.3": known(805), "fan.4": known(0), "temperature.1": known(82.5), "temperature.2": known(38), "temperature.3": known(61), "temperature.4": known(55.5) }),
    device("memory", "memory", "Memory", { used: known(18.6 * GB), total: known(31.8 * GB), ...(withheld ? { temperature: not(withheld) } : { temperature: known(41.25), "temperature.2": known(41.25), "temperature.4": known(39.5) }) }, { limit: 85 }),
    device("gpu", "gpu:1.0", "RTX 5060 Ti", { load: { value: 100, peak: 100 }, temperature: known(71), power: known(178), clock: known(2850), fan: known(1002), "fan.1": known(1000), used: known(11.2 * GB), total: known(15.9 * GB) }, { limit: 89 }),
    device("gpu", "gpu:0.2", "UHD Graphics 770", { load: known(2), temperature: not("notSupported"), used: known(0.5 * GB), total: known(15.9 * GB) }, { main: false }),
    device("disk", "disk:a", "Samsung SSD 990 EVO Plus 1TB", { load: known(12), temperature: known(48), read: known(2.2e6), write: known(4.7e7), wear: known(8) }, { detail: "C:", limit: 81 }),
    device("disk", "disk:b", "Samsung SSD 970 EVO Plus 250GB", { load: known(0), temperature: known(40), read: known(0), write: known(0), wear: known(33) }, { limit: 85, main: false }),
    device("disk", "disk:c", "ADATA SX8200PNP", { load: known(64), temperature: known(67), read: known(1.9e8), write: known(3e5), wear: known(50) }, { detail: "D:", limit: 75, main: false }),
    device("disk", "disk:d", "Samsung SSD 860 EVO 1TB", { load: known(31), temperature: known(33), read: known(0), write: known(9.7e7), wear: known(19) }, { detail: "A: E:", main: false }),
    ...[["C", "", 606, 931], ["A", "Projects", 370, 391], ["D", "games", 224, 477], ["E", "SSD", 437, 541]].map(([letter, detail, used, total], index) => device("volume", `volume:${letter}`, `${letter}:`, { used: known(used * GB), total: known(total * GB) }, { detail, main: !index })),
    device("network", "net:a", "Ethernet", { down: known(3.66e7), up: known(1.02e6) }, { detail: "Ethernet Controller I225-V" }),
  ];
  const face = (hue) => `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><rect width="8" height="8" fill="hsl(${hue} 60% 45%)"/><circle cx="4" cy="3" r="1.6" fill="#fff"/><path d="M1 8a3 3 0 0 1 6 0" fill="#fff"/></svg>`)}`;
  const everybody = names ?? ["Alex", "Anna", "Christos", "Dimitris", "Eleni", "George", "Ioanna", "Katerina", "Maria", "Nikos", "Petros", "Sofia"].slice(0, friends);
  const place = (id, name, more = {}) => ({ id, name, server: "My server", favourite: true, who: [], count: 0, limit: 0, gone: false, ...more });
  const places = [
    place("10", "General", { who: ["Alex", "Anna", "Christos"], count: 5 }), place("11", "Gaming", { who: ["Sofia", "Petros"], count: 2, limit: 5 }), place("12", "Αίθουσα αναμονής"), place("13", "The old channel", { gone: true }),
    place("14", "Konstantinos and the others", { who: ["Sofia", "Petros", "Nikos", "Maria"], count: 12, server: "A server with a long name" }), place("15", "AFK"),
  ];
  const now = Date.now(), full = (options.messages ?? "names") === "full";
  const written = [
    ["Maria (#general)", "έρχεσαι;", 1], ["Nikos", "gg", 4], ["Konstantinos-Alexandros (#a-channel-with-a-long-name)", "I will be there in ten minutes, start without me and keep a place free, if there is one left by then", 9], ["Alex", "https://example.com/a/very/long/address/that/does/not/end", 31], ["Sofia (#general)", "καλησπέρα", 55], ["Petros", "👍", 80],
  ].map(([title, words, ago], index) => ({ id: String(9 - index), title, words: full ? words : null, picture: index % 2 ? face(index * 60) : null, at: now - (index || !news ? ago * 60_000 : 1000) }));
  const plays = song && { title: "Αστέρια στον ουρανό", by: "Some band", from: "Spotify", plays: true, can: { play: true, next: true, previous: true }, ...song };
  // Names, and what has them in it.
  window.names = [...(song ? [plays.title, plays.by] : []), ...(names ?? []), ...Object.values(fans), ...(profiles ?? []).flatMap(({ name, pages }) => [name, ...pages.map((page) => page.name)]), "Konstantinos", "A server with a long name", "Sofia", "Αίθουσα", "The old channel", ...written.flatMap(({ title, words }) => [title, words]).filter(Boolean)];
  const voice = {
    channel: "General", channelId: "10", server: "My server", ping: 24, refused: false, going: null, leaving: false, stuck: null,
    me: { name: "Θωμάς", picture: face(210), speaking: true, muted: false, deafened: false, byServer: false, ...me },
    people: everybody.map((name, index) => ({
      id: name, name, picture: index % 3 === 1 ? null : face(index * 47), speaking: index === 0 || index === 10, muted: index === 3, deafened: false,
      silenced: index === 2 && everybody.length > 4, volume: [100, 70, 130, 200][index % 4], favourite: index === 0, failed: false,
    })),
  };
  const shown = { standing: "on", old: false, faded: false, talking: false, rival: false, ...discord };
  shown.voice = "voice" in discord ? discord.voice && { ...voice, ...discord.voice } : voice;
  if (me.muted || me.deafened) voice.me.speaking = false;
  const { layout = "", ...chosen } = options;
  const made = { text: "", fahrenheit: false, bits: false, pace: 1000, dim: 0, card: null, keep: true, messages: "names", ...chosen };
  const first = { id: 1, name: "Everyday", when: [], pages: [{ id: 1, name: "Home", ready: layout, own: {} }] };
  const kept = (window.kept = { profiles: profiles ?? [first], profile: 1, version: 0, game, lost, options: made, fans });
  const keep = (what) => (given) => { if (refuses) return Promise.reject(refuses); what(given); kept.version++; setTimeout(window.tell); };
  const before = Array.from({ length: earlier }, (_, index) => ({ at: Date.UTC(2027, 0, 2, 21, 5) - index * 7.3e6, profiles: [{ ...first, pages: [{ ...first.pages[0], ready: ["big", "discord", "readings"][index % 3] }] }, ...(index % 2 ? [{ ...first, id: 2 }] : [])] }));
  let messages = 0, tellVoice, songs = 0, tellSong;
  window.pressed = [];
  /** Discord takes it, and says so. */
  const change = (what) => () => { what(); tellVoice(); };
  const answers = {
    touch_dashboard_voice: ({ voice: { id } }) => {
      tellVoice = () => callbacks.get(id)?.({ index: messages++, message: structuredClone(shown) });
      setTimeout(tellVoice);
    },
    touch_dashboard_media: ({ media: { id } }) => {
      tellSong = () => callbacks.get(id)?.({ index: songs, message: { playing: structuredClone(plays), ...(songs++ ? {} : { picture: song && cover ? face(20) : null }) } });
      setTimeout(tellSong);
    },
    touch_dashboard_press: ({ what }) => {
      window.pressed.push(what);
      if (what === "play" || what === "pause") plays.plays = what === "play";
      setTimeout(tellSong, 60);
    },
    touch_dashboard_mute: ({ on }) => change(() => Object.assign(shown.voice.me, { muted: on, speaking: false }))(),
    touch_dashboard_deafen: ({ on }) => change(() => Object.assign(shown.voice.me, { deafened: on, speaking: false }))(),
    touch_dashboard_channels: () => ({ favourites: places.slice(0, favourites), servers: ["A server with a long name and more", "Friends", "Games", "My server", "Study", "Work", "Zoo"].map((name, index) => ({ id: String(index + 1), name })) }),
    touch_dashboard_server: () => [...places.filter(({ gone }) => !gone).map((one, index) => ({ ...one, favourite: index < 3 })), place("16", "Music", { favourite: false }), place("17", "Full house", { favourite: false, who: ["Sofia"], count: 2, limit: 2 })],
    touch_dashboard_messages: ({ messages: { id } }) => { setTimeout(() => callbacks.get(id)?.({ index: 0, message: { standing: inbox, list: inbox === "on" ? written : [] } })); },
    touch_dashboard_volume: ({ person, percent }) => change(() => { shown.voice.people.find(({ id }) => id === person).volume = percent; })(),
    touch_dashboard_feed: ({ kinds, feed }) => {
      let index = 0;
      const send = () => callbacks.get(feed.id)?.({ index: index++, message: { devices: devices().filter(({ kind }) => window.shown.includes(kind)), fans, profile: kept.profile, layouts: kept.version, editing: false, tookFocus: false, called: 0, trial: trial ? { touches: 12, focusChanged: 0, tookFocus: 0, refused: 0, cursorWrong: 3, answered: 21 } : null } });
      window.shown = kinds;
      window.tell = send;
      setTimeout(send);
      return { onPanel: true, trial, options: made, layouts: structuredClone(kept) };
    },
    touch_dashboard_layouts: () => structuredClone(kept),
    touch_dashboard_save_profile: keep(({ profile }) => { kept.profiles = kept.profiles.some(({ id }) => id === profile.id) ? kept.profiles.map((one) => (one.id === profile.id ? profile : one)) : [...kept.profiles, profile]; }),
    touch_dashboard_remove_profile: keep(({ id }) => { kept.profiles = kept.profiles.filter((one) => one.id !== id); kept.profile = kept.profiles[0].id; }),
    touch_dashboard_choose_profile: keep(({ id }) => { kept.profile = id; }),
    touch_dashboard_restore: keep(({ at }) => { kept.profiles = before.find((one) => one.at === at).profiles; }),
    touch_dashboard_earlier: () => before,
    // Windows asks, and nobody has answered yet, or said no.
    touch_dashboard_sensors_approve: () => (declined ? Promise.reject("Windows did not get your OK.") : new Promise(() => {})),
    touch_dashboard_show: ({ kinds }) => { window.shown = kinds; setTimeout(window.tell); },
    touch_dashboard_history: ({ metric }) => {
      const shape = shapes[metric.split(".")[0]];
      if (!shape || missing) return [];
      // A minute in which nothing was read.
      return Array.from({ length: 300 }, (_, index) => 300 - index).filter((ago) => ago < 150 || ago > 175).map((ago) => {
        const mean = Math.max(0, wave(300 - ago, ...shape));
        return [ago, mean, metric === "load" ? Math.min(100, mean + 6 + 9 * Math.abs(Math.sin(ago))) : mean];
      });
    },
  };
  window.__TAURI_INTERNALS__ = {
    transformCallback: (callback) => (callbacks.set(++last, callback), last),
    unregisterCallback: (id) => callbacks.delete(id),
    invoke: async (command, given) => answers[command]?.(given) ?? null,
  };
}

/** Runs in the page: what is wrong with what it shows. */
async function look(picture) {
  const problems = [], texts = [];
  const page = document.scrollingElement;
  if (page.scrollWidth > innerWidth || page.scrollHeight > innerHeight) problems.push("the page scrolls");
  const name = (element) => (element.ariaLabel || element.textContent.trim() || element.className).slice(0, 40);
  const shows = (element) => element.checkVisibility({ opacityProperty: true, visibilityProperty: true }) && element.getClientRects().length > 0;
  for (const element of document.querySelectorAll("button, a, input:not([type=file]), select, [role=slider], label.btn")) {
    if (!shows(element) || element.closest("[inert]")) continue;
    const { width, height, left, right, top, bottom } = element.getBoundingClientRect();
    if (Math.min(width, height) < 55.5) problems.push(`too small to touch: "${name(element)}" ${Math.round(width)} x ${Math.round(height)}`);
    if (left < 0 || right > innerWidth + 1 || ((top < 0 || bottom > innerHeight + 1) && !element.closest("[data-scrolls]"))) problems.push(`off the screen: "${name(element)}"`);
  }
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (walker.nextNode()) {
    const text = walker.currentNode.textContent.trim(), element = walker.currentNode.parentElement;
    if (!text || !shows(element) || element.closest("script, style, option")) continue;
    if (parseFloat(getComputedStyle(element).fontSize) < 16) problems.push(`too small to read: "${text}"`);
    const range = document.createRange();
    range.selectNodeContents(walker.currentNode);
    const box = range.getBoundingClientRect();
    let hidden = false;
    for (let around = element; around && around !== document.body; around = around.parentElement) {
      const style = getComputedStyle(around), frame = around.getBoundingClientRect();
      if (style.overflowY === "auto") { hidden = box.bottom > frame.bottom || box.top < frame.top; break; }
      if (style.overflowX !== "hidden") continue;
      // Letters stand higher and lower than the line they are on.
      if (box.right > frame.right + 1 || box.left < frame.left - 1 || box.bottom > frame.bottom + 6 || box.top < frame.top - 6) {
        if (!window.names.some((name) => text.includes(name))) problems.push(`cut off: "${text}"`);
        hidden = true;
        break;
      }
    }
    if (!hidden) texts.push({ text, box, element });
  }
  // Under an opened card there is a whole view that is not to be seen.
  const above = document.querySelector("[data-over]");
  const seen = texts.filter(({ element }) => !above || above.contains(element) || element.closest("footer"));
  seen.forEach((one, index) => {
    for (const other of seen.slice(index + 1)) {
      const wide = Math.min(one.box.right, other.box.right) - Math.max(one.box.left, other.box.left);
      const high = Math.min(one.box.bottom, other.box.bottom) - Math.max(one.box.top, other.box.top);
      if (wide > 2 && high > Math.min(one.box.height, other.box.height) * 0.4) problems.push(`on top of each other: "${one.text}" and "${other.text}"`);
    }
  });
  // The lightest and the darkest point where a word is: its letters, and what is behind them.
  const image = await createImageBitmap(await (await fetch(`data:image/png;base64,${picture}`)).blob());
  const canvas = new OffscreenCanvas(image.width, image.height).getContext("2d", { willReadFrequently: true });
  canvas.drawImage(image, 0, 0);
  const light = (red, green, blue) => [red, green, blue].map((part) => part / 255).map((part) => (part <= 0.03928 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4)).reduce((sum, part, index) => sum + part * [0.2126, 0.7152, 0.0722][index], 0);
  for (const { text, box } of seen) {
    const width = Math.min(Math.floor(box.width), innerWidth - Math.ceil(box.left)), height = Math.min(Math.floor(box.height), innerHeight - Math.ceil(box.top));
    // A dash is hardly there, and that is right.
    if (width < 4 || height < 4 || text === "–") continue;
    const { data } = canvas.getImageData(Math.ceil(box.left), Math.ceil(box.top), width, height);
    let least = 1, most = 0;
    for (let at = 0; at < data.length; at += 4) {
      const here = light(data[at], data[at + 1], data[at + 2]);
      least = Math.min(least, here);
      most = Math.max(most, here);
    }
    const contrast = (most + 0.05) / (least + 0.05);
    if (contrast < 3) problems.push(`hard to read: "${text}" ${contrast.toFixed(1)}`);
  }
  return [...new Set(problems)];
}

/** A page that was made by hand, with everything that a card can be. */
const OWN = { "8x4": [
  { id: 1, kind: "cpu", x: 0, y: 0, w: 2, h: 2, colour: "blue" }, { id: 2, kind: "gpu", x: 2, y: 0, w: 2, h: 1, warn: [60, 70] }, { id: 3, kind: "gpu", x: 2, y: 1, w: 2, h: 1, sensors: [{ kind: "gpu", device: "gpu:0.2", metric: "load" }] },
  { id: 4, kind: "reading", x: 4, y: 0, w: 1, h: 1, sensors: [{ kind: "cpu", metric: "temperature" }], warn: [80, 95] }, { id: 5, kind: "reading", x: 5, y: 0, w: 1, h: 1, sensors: [{ kind: "network", metric: "down" }], colour: "cyan" },
  { id: 6, kind: "reading", x: 6, y: 0, w: 2, h: 1, look: "bar", sensors: [{ kind: "memory", metric: "used" }], colour: "pink" }, { id: 7, kind: "reading", x: 4, y: 1, w: 2, h: 1, sensors: [{ kind: "board", metric: "fan.1" }], warn: [1500, 900] },
  { id: 8, kind: "reading", x: 6, y: 1, w: 2, h: 1, look: "graph", minutes: 1, sensors: [{ kind: "cpu", metric: "power" }], colour: "cyan" }, { id: 9, kind: "cooling", x: 0, y: 2, w: 2, h: 2, hidden: [{ kind: "board", metric: "fan.2" }, { kind: "disk", metric: "temperature" }] },
  { id: 10, kind: "reading", x: 2, y: 2, w: 2, h: 2, look: "graph", sensors: [{ kind: "cpu", metric: "load" }, { kind: "gpu", metric: "load" }, { kind: "gpu", metric: "temperature" }], colour: "blue" },
  { id: 11, kind: "reading", x: 4, y: 2, w: 2, h: 2, look: "bar", sensors: [{ kind: "disk", device: "disk:c", metric: "temperature" }] }, { id: 12, kind: "reading", x: 6, y: 2, w: 2, h: 2, sensors: [{ kind: "gpu", metric: "power" }] },
] };
const profile = (id, name, own, more = {}) => ({ id, name, when: [], pages: [{ id: 1, name: "Home", ready: "", own }], ...more });
/** What plays and what time it is, in every size. */
const MEDIA = { "8x4": [
  { id: 1, kind: "media", x: 0, y: 0, w: 2, h: 1 }, { id: 2, kind: "media", x: 2, y: 0, w: 4, h: 1 }, { id: 3, kind: "clock", x: 6, y: 0, w: 1, h: 1 }, { id: 4, kind: "clock", x: 7, y: 0, w: 1, h: 1, colour: "pink" },
  { id: 5, kind: "media", x: 0, y: 1, w: 2, h: 2, colour: "cyan" }, { id: 6, kind: "media", x: 2, y: 1, w: 4, h: 2 }, { id: 7, kind: "clock", x: 6, y: 1, w: 2, h: 1 }, { id: 8, kind: "clock", x: 6, y: 2, w: 2, h: 2 },
  { id: 9, kind: "clock", x: 0, y: 3, w: 4, h: 1 }, { id: 10, kind: "memory", x: 4, y: 3, w: 2, h: 1 },
] };
const MEDIA_LARGE = { "8x4": [{ id: 1, kind: "media", x: 0, y: 0, w: 5, h: 4 }, { id: 2, kind: "clock", x: 5, y: 0, w: 3, h: 2 }, { id: 3, kind: "media", x: 5, y: 2, w: 3, h: 2 }] };
const PAGES = [{ ...profile(1, "Everyday", OWN), pages: [{ id: 1, name: "Home", ready: "discord", own: {} }, { id: 2, name: "Numbers", ready: "", own: OWN }, { id: 3, name: "With a name that is long", ready: "readings", own: {} }] }];
/** Where the button with this name is, or a friend's card, as soon as it is there. */
const find = (text) => `(async () => {
  let found;
  const wanted = (button) => (button.ariaLabel ? button.ariaLabel.startsWith(${JSON.stringify(text)}) : button.textContent.trim() === ${JSON.stringify(text)});
  const begins = (button) => button.textContent.trim().startsWith(${JSON.stringify(`${text} `)});
  while (!(found = [wanted, begins].map((like) => [...document.querySelectorAll("button, [role=slider]")].find(like)).find(Boolean))) await new Promise((next) => setTimeout(next, 20));
  found.scrollIntoView({ block: "nearest" });
  const { x, y, width, height } = found.getBoundingClientRect();
  return [x + width / 2, y + height / 2];
})()`;
const without = (standing, more = {}) => ({ discord: { standing, voice: null, ...more } });
const STATES = {
  normal: {},
  muted: { then: ["Mute"] },
  deafened: { then: ["Deafen"] },
  "discord-off": { given: without("off", { old: true }) },
  missing: { given: { missing: true } },
};
const NOWHERE = { friends: 0, me: { speaking: false }, discord: { voice: { channel: null, channelId: null, server: null, ping: null } } };
/** The longest words there are, and everything that can be the matter. */
const DISCORD = {
  "talking-muted": { me: { muted: true }, discord: { talking: true } },
  "talking-deafened": { me: { muted: true, deafened: true }, discord: { talking: true } },
  "muted-by-server": { me: { muted: true, byServer: true } },
  faded: { discord: { standing: "closed", faded: true } },
  refused: { discord: { voice: { refused: true } } },
  rival: { me: { muted: true }, discord: { rival: true, voice: { refused: true } } },
  "in-no-channel": { ...NOWHERE, favourites: 0 },
  "in-no-channel-with-favourites": { ...NOWHERE, favourites: 6 },
  "alone-in-the-channel": { friends: 0 },
  "one-friend": { friends: 1 },
  "eight-friends": { friends: 8 },
  "twelve-friends": { friends: 12 },
  "twelve-friends-deafened": { friends: 12, me: { deafened: true, speaking: false } },
  "long-names": { names: ["Konstantinos-Alexandros Papadopoulos", "xXx_TheDestroyerOfWorlds_xXx", "Αικατερίνη Παπαδοπούλου", "W".repeat(32)], discord: { voice: { channel: "Konstantinos and the others", server: "A server with a long name" } } },
  "another-account": without("another"),
  "application-gone": without("wrongApplication"),
  closed: without("closed"),
};
/** The view with the channels and the messages. */
const VOICE = {
  names: {},
  full: { options: { messages: "full" }, friends: 8, favourites: 6 },
  muted: { me: { muted: true }, friends: 12 },
  "talking-muted": { me: { muted: true }, discord: { talking: true } },
  "on-the-way": { favourites: 6, discord: { voice: { going: "11", stuck: { channel: "14", why: "notIn" } } } },
  leaving: { discord: { voice: { leaving: true } } },
  nowhere: { ...NOWHERE, favourites: 0 },
  "messages-off": { inbox: "off", options: { messages: "off" } },
  "messages-need-an-ok": { inbox: "needsOk" },
  "messages-denied": { inbox: "denied" },
  "no-discord": without("wrongApplication"),
  "large-letters": { friends: 8, favourites: 6, options: { text: "large", messages: "full" }, me: { deafened: true } },
};
const GRID = { "1024x600": "8x4", "800x480": "6x3", "1280x800": "10x6", "1920x1080": "12x6", "600x1024": "4x8", "1366x768": "8x4" };
const shots = [];
for (const size of Object.keys(SIZES)) {
  for (const theme of ["dark", "navy"]) for (const [state, what] of Object.entries(STATES)) shots.push({ name: `${size}-${theme}-${state}`, size, theme, ...what });
  // The rest looks the same in both themes, as far as sizes go.
  for (const text of ["small", "large"]) for (const layout of ["discord", "big", "readings"]) shots.push({ name: `${size}-text-${text}-${layout}`, size, given: { options: { text, layout } } });
  for (const layout of ["big", "readings"]) {
    shots.push({ name: `${size}-layout-${layout}`, size, given: { options: { layout } } });
    shots.push({ name: `${size}-layout-${layout}-no-discord`, size, given: { ...without("wrongApplication"), trial: false, options: { layout } } });
    shots.push({ name: `${size}-layout-${layout}-muted`, size, given: { friends: 8, me: { muted: true, speaking: false }, options: { layout } } });
  }
  for (const [name, given] of Object.entries(DISCORD)) shots.push({ name: `${size}-discord-${name}`, size, given });
  for (const [name, given] of Object.entries(VOICE)) shots.push({ name: `${size}-voice-${name}`, size, given, then: ["Voice"] });
  shots.push({ name: `${size}-voice-of-a-server`, size, given: { favourites: 6 }, then: ["Voice", ...(SIZES[size][0] < 960 && size !== "600x1024" ? ["Channels"] : []), "My server"] });
  shots.push({ name: `${size}-voice-the-messages`, size, given: { options: { messages: "full" } }, then: ["Voice", ...(SIZES[size][0] < 960 && size !== "600x1024" ? ["Messages"] : [])] });
  shots.push({ name: `${size}-news`, size, given: { news: true, trial: false, options: { messages: "full" } } }, { name: `${size}-news-while-muted`, size, given: { news: true, trial: false, me: { muted: true } }, then: ["Sensors"] });
  shots.push({ name: `${size}-discord-large-letters`, size, given: { friends: 8, me: { muted: true }, discord: { talking: true }, options: { text: "large" } } });
  for (const [why, given] of Object.entries({ needsApproval: {}, needsApprovalLarge: { options: { text: "large" } } })) {
    const unapproved = { withheld: "needsApproval", ...given };
    shots.push({ name: `${size}-heat-${why}`, size, given: unapproved }, { name: `${size}-heat-${why}-sensors`, size, given: unapproved, then: ["Sensors"] }, { name: `${size}-heat-${why}-settings`, size, given: unapproved, then: ["Settings"] });
    shots.push({ name: `${size}-heat-${why}-asking`, size, given: unapproved, then: ["Sensors", "Turn on all temperatures"] }, { name: `${size}-heat-${why}-asking-settings`, size, given: unapproved, then: ["Settings", "Turn on"] });
  }
  for (const [name, given] of Object.entries({
    "": {}, "-large": { own: MEDIA_LARGE }, "-large-letters": { options: { text: "large" } }, "-nothing": { song: null }, "-bare": { cover: false, song: { by: "", plays: false, can: { play: true, next: false, previous: false } } },
    "-long": { song: { title: "A song with a name that goes on for much longer than any card on any screen could ever show", by: "Somebody and everybody else who was there that day", plays: false } },
  })) {
    const { own = MEDIA, ...rest } = given;
    shots.push({ name: `${size}-media${name}`, size, given: { profiles: [profile(1, "Everyday", own)], ...rest } });
  }
  shots.push({ name: `${size}-media-finger-pauses`, size, given: { profiles: [profile(1, "Everyday", MEDIA)] }, then: ["Pause", "The next one", "Play", "Pause"], expect: `window.pressed.join() === "pause,next,play,pause" && !document.querySelector('[aria-label="Pause"]')` });
  // What is made by hand, and the making of it.
  shots.push({ name: `${size}-own`, size, given: { profiles: [profile(1, "Everyday", OWN)] } }, { name: `${size}-own-large`, size, given: { profiles: [profile(1, "Everyday", OWN)], options: { text: "large" } } });
  shots.push({ name: `${size}-pages`, size, given: { profiles: PAGES, trial: false } }, { name: `${size}-pages-second`, size, given: { profiles: PAGES, trial: false }, then: ["Numbers"] });
  shots.push({ name: `${size}-page-empty`, size, given: { profiles: [profile(1, "Everyday", { [GRID[size]]: [] })] } }, { name: `${size}-lost`, size, given: { lost: true, trial: false } });
  const edit = ["Settings", "Make your own"];
  shots.push({ name: `${size}-editor`, size, then: edit }, { name: `${size}-editor-gpu`, size, then: [...edit, "GPU, "] }, { name: `${size}-editor-cooling`, size, then: [...edit, GRID[size] === "6x3" ? "Memory, " : "Cooling, "] });
  shots.push({ name: `${size}-editor-graph`, size, then: [...edit, "Add Graph", "One more"] }, { name: `${size}-editor-graphs`, size, then: [...edit, "Add Graph", "One more", "Temperature", "One more", "Power"] });
  shots.push({ name: `${size}-editor-media`, size, then: [...edit, "Add Media", "Add Clock", "cyan"] });
  shots.push({ name: `${size}-editor-warn`, size, then: [...edit, "Add Number", "blue", "Above", "First: more"] }, { name: `${size}-editor-pages`, size, given: { profiles: PAGES }, then: [...edit, "Numbers"] });
  // It cannot be kept: nothing of it is lost, and it says why. Nor is there room for everything.
  shots.push({ name: `${size}-editor-refused`, size, given: { refuses: "A newer MYLE wrote the dashboard's settings. Update MYLE to change them." }, then: [...edit, "Add Number", "Done"], expect: `!!document.querySelector(".editor") && document.querySelector(".editor header p").textContent.includes("newer MYLE")` });
  const [columns, rows] = GRID[size].split("x").map(Number);
  // Cards as small as they can be, on every cell. On the two large grids there is always room for what one page may have.
  const full = [{ id: 1, kind: "voice", x: 0, y: 0, w: 4, h: 1 }, ...Array.from({ length: columns * rows / 2 - 2 }, (_, index) => ({ id: index + 2, kind: index ? "cpu" : "gpu", x: (index * 2 + 4) % columns, y: Math.floor((index * 2 + 4) / columns), w: 2, h: 1 }))];
  if (columns * rows < 48) shots.push({ name: `${size}-editor-full`, size, given: { profiles: [profile(1, "Everyday", { [GRID[size]]: full })] }, then: ["Settings", "Edit yours", "GPU, ", "L"], expect: `document.querySelector(".editor header p").textContent.includes("no room")` });
  shots.push({ name: `${size}-editor-dragging`, size, then: [...edit, { drag: "GPU, ", by: [0, -50], hold: true }] });
  // A whole layout with a finger alone, and what MYLE has of it in the end.
  const grid = GRID[size], made = (rest) => `(() => {
    const own = window.kept.profiles[0].pages[0].own[${JSON.stringify(grid)}] ?? [], [columns, rows] = ${JSON.stringify(grid)}.split("x").map(Number), cells = new Set();
    for (const { x, y, w, h } of own) for (let at = 0; at < w * h; at++) cells.add([x + (at % w), y + Math.floor(at / w)].join());
    const whole = cells.size === own.reduce((sum, { w, h }) => sum + w * h, 0) && own.every(({ x, y, w, h }) => x + w <= columns && y + h <= rows);
    return (whole && !document.querySelector(".editor") && (${rest})) || JSON.stringify(window.kept.profiles[0].pages);
  })()`;
  const before = grid === "6x3" ? ["gpu", "memory", "voice"] : ["cooling", "gpu", "memory", "voice"];
  shots.push({ name: `${size}-finger-makes-a-page`, size, then: [...edit, "Add Number", "Bar", "cyan", { drag: "The size of", cells: [1, 0] }, { drag: "CPU temperature, 2", cells: [1, 0] }, "Graph", "One more", "Power", "CPU, ", "Remove", "GPU, ", "Above", "Done"],
    expect: made(`own.map(({ kind }) => kind).sort().join() === ${JSON.stringify([...before, "reading"].sort().join())} && own.some(({ kind, w, look, colour, sensors }) => kind === "reading" && w === 2 && look === "graph" && colour === "cyan" && sensors.map(({ metric }) => metric).join() === "temperature,power") && own.some(({ kind, warn }) => kind === "gpu" && warn?.join() === "80,90")`) });
  shots.push({ name: `${size}-finger-changes-its-mind`, size, then: [...edit, "Add Graph", { drag: "GPU, ", cells: [0, -1] }, "Undo", "Undo", "Add Number", "Cancel"], expect: made("window.kept.version === 0 && !own.length") });
  // "Cancel" by mistake: what was made is there again, as it was, and can still be kept.
  shots.push({ name: `${size}-finger-slips`, size, then: [...edit, "Add Number", "Cancel", "Undo", "Done"], expect: made(`own.some(({ kind, look }) => kind === "reading" && look === "number") && own.length === ${grid === "6x3" ? 5 : 6}`) });
  shots.push({ name: `${size}-finger-takes-a-ready-one`, size, then: ["Settings", "Only readings"], expect: `window.kept.profiles[0].pages[0].ready === "readings"` }, { name: `${size}-finger-takes-it-back`, size, then: ["Settings", "Only readings", "Undo"], expect: `window.kept.version === 2 && window.kept.profiles[0].pages[0].ready === ""` });
  shots.push({ name: `${size}-finger-makes-a-second-page`, size, given: { trial: false }, then: [...edit, "Another page", "Add Memory", "Add Drives", "Done"], expect: `window.kept.profiles[0].pages.length === 2 && window.kept.profiles[0].pages[1].own[${JSON.stringify(grid)}].length === 2 && [...document.querySelectorAll("nav button")][1].ariaPressed === "true"` });
  shots.push({ name: `${size}-finger-makes-a-profile`, size, given: { game: { steam: 4, name: "Hades II" } }, then: ["Settings", "Everyday", "One for Hades II"], expect: `window.kept.profiles.length === 2 && window.kept.profiles[1].name === "Hades II" && window.kept.profiles[1].when[0].steam === 4` });
  shots.push({ name: `${size}-profiles`, size, given: { profiles: [...PAGES, profile(2, "Hades II", {}, { when: [{ steam: 1, name: "Hades II" }] }), profile(3, "W".repeat(24), {}, { when: [{ steam: 2, name: "x" }, { steam: 3, name: "y" }] })], game: { steam: 4, name: "Baldur's Gate 3" }, earlier: 10 }, then: ["Settings", "Everyday"] });
  shots.push({ name: `${size}-profiles-first`, size, then: ["Settings", "Everyday"] }, { name: `${size}-settings-own`, size, given: { profiles: [profile(1, "W".repeat(24), OWN)] }, then: ["Settings"] });
  const named = { 1: "Επεξεργαστής", 2: "W".repeat(24), 3: "Front, at the bottom", 4: "Front, at the bottom" };
  shots.push({ name: `${size}-fans-named-sensors`, size, given: { fans: named }, then: ["Sensors"] }, { name: `${size}-fans-named-large`, size, given: { fans: named, options: { layout: "readings", text: "large" } } });
  // The smallest screen has no room for that card.
  if (size !== "800x480") shots.push({ name: `${size}-fans-opened`, size, given: { options: { layout: "readings" } }, then: ["Cooling"] });
  for (const withheld of ["turnedOff", "driverMissing", "notSupported"]) shots.push({ name: `${size}-heat-${withheld}-settings`, size, given: { withheld }, then: ["Settings"] });
  for (const [view, press] of [["Sensors", "Turn on all temperatures"], ["Settings", "Turn on"]]) shots.push({ name: `${size}-heat-declined-${view.toLowerCase()}`, size, given: { withheld: "needsApproval", declined: true, trial: false }, then: [view, press] });
  shots.push({ name: `${size}-heat-turnedOff-sensors`, size, given: { withheld: "turnedOff" }, then: ["Sensors"] });
  shots.push({ name: `${size}-settings-discord`, size, given: without("wrongApplication"), then: ["Settings"] });
  for (const text of ["medium", "large"]) {
    const given = { options: { text } };
    shots.push({ name: `${size}-${text}-opened-cpu`, size, given, then: ["CPU"] }, { name: `${size}-${text}-opened-gpu`, size, given, then: ["GPU"] });
    shots.push({ name: `${size}-${text}-opened-friend`, size, given, then: ["How loud Anna is", "−10", "+10", "+10", "Mute"].slice(0, 4) });
    shots.push({ name: `${size}-${text}-sensors`, size, given, then: ["Mute", "Sensors"] }, { name: `${size}-${text}-settings`, size, given, then: ["Settings", "Big CPU and GPU"] }, { name: `${size}-${text}-trial`, size, given, then: ["Trial"] });
  }
}
const wanted = shots.filter(({ name }) => name.includes(only));

const edge = [process.env["ProgramFiles(x86)"], process.env.ProgramFiles].map((root) => root && join(root, "Microsoft/Edge/Application/msedge.exe")).find((path) => path && existsSync(path));
if (!edge) throw new Error("Edge is not installed.");
if (folder) mkdirSync(folder, { recursive: true });
const vite = await createServer({ configFile: resolve(import.meta.dirname, "../vite.config.ts"), logLevel: "error", server: { port: 0, strictPort: false, hmr: false, watch: null } });
await vite.listen();
const address = `${vite.resolvedUrls.local[0]}touch-dashboard.html`;
const queue = [...wanted];
let bad = 0, taken = 0;

/** Takes pictures with one Edge until there are none left, or until that Edge ends by itself, as some versions do after a few dozen. */
async function withEdge() {
  const profile = mkdtempSync(join(tmpdir(), "myle-pictures-"));
  const browser = spawn(edge, ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "--no-first-run", "--force-device-scale-factor=1",
    // Several pages at once, and each of them draws.
    "--disable-renderer-backgrounding", "--disable-backgrounding-occluded-windows", "--disable-background-timer-throttling", "about:blank"], { stdio: ["ignore", "ignore", "pipe"] });
  try {
    const debug = await new Promise((found, failed) => {
      let said = "";
      browser.stderr.on("data", (text) => { said += text; const at = /ws:\/\/[^\s]+/.exec(said); if (at) found(at[0]); });
      browser.on("exit", () => failed(new Error("Edge ended before it was ready.")));
    });
    const socket = new WebSocket(debug);
    await new Promise((open, failed) => { socket.onopen = open; socket.onerror = failed; });
    let last = 0, ended = false;
    const waiting = new Map(), loaded = new Map();
    /** What each page complained of. */
    const said = new Map(), complaints = {};
    socket.onmessage = ({ data }) => {
      const message = JSON.parse(data);
      if (message.method === "Page.loadEventFired") loaded.get(message.sessionId)?.();
      const { exceptionDetails, entry } = message.params ?? {};
      if (exceptionDetails || entry?.level === "error") said.get(message.sessionId)?.push(entry ? `${entry.text} ${entry.url ?? ""}` : exceptionDetails.exception?.description ?? exceptionDetails.text);
      waiting.get(message.id)?.(message);
      waiting.delete(message.id);
    };
    socket.onerror = null;
    socket.onclose = () => {
      ended = true;
      for (const done of loaded.values()) done();
      for (const answer of waiting.values()) answer({ error: { message: "Edge ended." } });
    };
    const send = (method, params = {}, sessionId) => new Promise((done, failed) => {
      if (ended) return failed(new Error("Edge ended."));
      waiting.set(++last, ({ result, error }) => (error ? failed(new Error(`${method}: ${error.message}`)) : done(result)));
      socket.send(JSON.stringify({ id: last, method, params, sessionId }));
    });
    /** A tab that knows nothing of the others. It is used again and again: a new one for each picture leaves more behind than Windows clears away meanwhile. */
    const open = async () => {
      const { browserContextId } = await send("Target.createBrowserContext");
      const { targetId } = await send("Target.createTarget", { url: "about:blank", browserContextId });
      const { sessionId } = await send("Target.attachToTarget", { targetId, flatten: true });
      for (const part of ["Page", "Runtime", "Log"]) await send(`${part}.enable`, {}, sessionId);
      return { sessionId, script: undefined, at: "" };
    };
    const take = async ({ name, size, theme = "dark", given = {}, then = [], expect }, tab) => {
      const { sessionId } = tab, page = (method, params) => send(method, params, sessionId);
      const evaluate = async (expression) => {
        const { result, exceptionDetails } = await page("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
        if (exceptionDetails) throw new Error(`${name}: ${exceptionDetails.exception?.description ?? exceptionDetails.text}`);
        return result.value;
      };
      const [width, height] = SIZES[size];
      said.set(sessionId, (complaints[name] = []));
      await page("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false });
      if (tab.script) await page("Page.removeScriptToEvaluateOnNewDocument", { identifier: tab.script });
      ({ identifier: tab.script } = await page("Page.addScriptToEvaluateOnNewDocument", { source: `localStorage.clear(); if (${theme === "navy"}) localStorage.setItem("myle.dark", "1"); (${pretend})(${JSON.stringify(given)});` }));
      const ready = new Promise((done) => loaded.set(sessionId, done));
      tab.at = "loading";
      await page("Page.navigate", { url: address });
      await ready;
      tab.at = "its first view";
      // Two frames later. A page that nobody looks at may have to wait for its next one, so not without an end.
      const settle = `new Promise((done) => setTimeout(() => { setTimeout(done, 1000); document.fonts.ready.then(() => requestAnimationFrame(() => requestAnimationFrame(done))); }, 120))`;
      await evaluate(`(async () => { while (!document.querySelector("footer") || !window.tell || !document.querySelector(".view > *")) await new Promise((next) => setTimeout(next, 20)); await ${settle}; })()`);
      if (given.trial !== false) await evaluate(`(async () => { while (!${"[...document.querySelectorAll(\"footer button\")].some((button) => button.textContent.trim() === \"Trial\")"}) await new Promise((next) => setTimeout(next, 20)); })()`);
      for (const step of then) {
        const { drag = step, cells, hold } = typeof step === "string" ? {} : step;
        tab.at = `touching "${drag}"`;
        const [x, y] = await evaluate(find(drag));
        // So many cells of the page that is being made.
        const by = step.by ?? (cells && await evaluate(`(() => { const paper = document.querySelector(".paper"), { width, height } = paper.getBoundingClientRect(), style = getComputedStyle(paper); return [${cells[0]} * width / style.getPropertyValue("--columns"), ${cells[1]} * height / style.getPropertyValue("--rows")]; })()`));
        await page("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y }] });
        for (let part = 1; by && part <= 8; part++) await page("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: [{ x: x + (by[0] * part) / 8, y: y + (by[1] * part) / 8 }] });
        if (!hold) await page("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
        await evaluate(settle);
      }
      // The pulse of a change is over.
      tab.at = "what moves";
      await evaluate(`(async () => { for (let more = 100; more && document.getAnimations().some(({ playState }) => playState === "running"); more--) await new Promise((next) => setTimeout(next, 20)); await ${settle}; })()`);
      tab.at = "the picture";
      const { data: picture } = await page("Page.captureScreenshot", { format: "png" });
      if (folder) writeFileSync(join(folder, `${name}.png`), Buffer.from(picture, "base64"));
      const problems = await evaluate(`(${look})("${picture}")`), got = expect ? await evaluate(expect) : true;
      if (got !== true) problems.push(`MYLE got something else: ${got}`);
      // A finger that is still down.
      if (then.some(({ hold }) => hold)) await page("Input.dispatchTouchEvent", { type: "touchCancel", touchPoints: [] });
      if (problems.length) {
        bad++;
        console.log(`${name}\n${problems.map((problem) => `    ${problem}`).join("\n")}`);
      }
    };
    const inTime = (shot, tab) => {
      let timer;
      const late = new Promise((_, failed) => { timer = setTimeout(() => failed(new Error([`${shot.name}: the page did not get ready. It was at ${tab.at}.`, ...(complaints[shot.name] ?? [])].join("\n    "))), PATIENCE + 1000 * (shot.then?.length ?? 0)); });
      return Promise.race([take(shot, tab), late]).finally(() => clearTimeout(timer));
    };
    const before = taken;
    await Promise.all(Array.from({ length: AT_ONCE }, async () => {
      const tab = await open();
      while (queue.length && !ended) {
        const shot = queue.shift();
        try {
          await inTime(shot, tab);
          taken++;
        } catch (error) {
          if (!ended) throw error;
          queue.push(shot);
        }
      }
    }));
    if (ended && taken === before) throw new Error("Edge ended before it took a picture.");
    await send("Browser.close").catch(() => {});
  } finally {
    browser.kill();
    // Edge lets go of its files a while after it has ended. What came out of the pictures does not depend on it.
    try {
      rmSync(profile, { recursive: true, force: true, maxRetries: 40, retryDelay: 250 });
    } catch {
      console.log(`Left behind, because Edge still held it: ${profile}`);
    }
  }
}
try {
  while (queue.length) await withEdge();
} catch (error) {
  console.log(error.message);
  bad++;
}
await vite.close();
console.log(bad ? `${bad} of ${wanted.length} are not right.` : `All ${wanted.length} are right.`);
process.exit(bad ? 1 : 0);
