// The Touch Dashboard's screen, without a browser: the grids, the ready layouts, what each card says, and the graphs. How it looks is for scripts/picture-dashboard.mjs.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { registerHooks } from "node:module";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { compileModule } from "svelte/compiler";
import { ModuleKind, ScriptTarget, transpileModule } from "typescript";

const frontend = new URL("../../frontend/", import.meta.url), page = new URL("touch-dashboard/", frontend);
const asked = [];
/** What MYLE answers when it is asked for the five minutes before. */
let before = [];
/** What it answers to something else. */
const answers = {};
/** What MYLE says no with. */
let refuse = "";
const callbacks = [];
globalThis.window = {
  __TAURI_INTERNALS__: {
    transformCallback: (callback) => callbacks.push(callback),
    invoke: async (command, given) => {
      asked.push([command, given]);
      if (refuse) throw refuse;
      return answers[command]?.(given) ?? before;
    },
  },
};
const hooks = registerHooks({
  resolve(specifier, context, next) {
    const ours = context.parentURL?.startsWith(frontend.href) && specifier.startsWith(".") && !specifier.endsWith(".ts");
    return next(ours ? `${specifier}.ts` : specifier, context);
  },
  load(url, context, next) {
    if (!url.endsWith(".svelte.ts")) return next(url, context);
    const source = transpileModule(readFileSync(fileURLToPath(url), "utf8"), { compilerOptions: { target: ScriptTarget.ESNext, module: ModuleKind.ESNext } }).outputText;
    return { format: "module", source: compileModule(source, { filename: fileURLToPath(url), generate: "client" }).js.code, shortCircuit: true };
  },
});
const { BAR, GAP, GRIDS, LAYOUT_NAMES, LEAST_CELL, cell, enlarged, gridFor, ready, size } = await import(new URL("grid.ts", page));
const { BOX, SPAN, ago, ceiling, draw, extremes, nearest, recent, stretches } = await import(new URL("graph.ts", page));
const { card: cardOf, instead, readBy, whole } = await import(new URL("cards.ts", page));
const { level, rangeOf, watched, watches } = await import(new URL("alarm.ts", page));
const { say, scale: endOf } = await import(new URL("readings.ts", page));
const { DEFAULTS, textOf } = await import(new URL("options.ts", page));
const { Layouts, isOwn, readyOf, widgetsOn, withPage } = await import(new URL("layouts.svelte.ts", page));
const { History } = await import(new URL("history.svelte.ts", page));
const { IN_SHORT, hint, initial, louder, missing, standing } = await import(new URL("voice/model.ts", page));
const { Channels } = await import(new URL("voice/channels.svelte.ts", page));
const { Messages } = await import(new URL("voice/messages.svelte.ts", page));
const { LiveVoice } = await import(new URL("voice/live.svelte.ts", page));
const { Player } = await import(new URL("player.svelte.ts", page));
hooks.deregister();

test("every screen of the plan gets its grid, with cells that can be read", () => {
  const screens = { "1024x600": "8x4", "800x480": "6x3", "1280x800": "10x6", "1920x1080": "12x6", "600x1024": "4x8", "1366x768": "8x4", "3840x2160": "12x6" };
  for (const [screen, grid] of Object.entries(screens)) {
    const [width, height] = screen.split("x").map(Number);
    assert.equal(gridFor(width, height), grid, screen);
    const one = cell(grid, width, height);
    assert.ok(Math.min(one.width, one.height) >= LEAST_CELL, `${screen}: ${JSON.stringify(one)}`);
  }
  assert.deepEqual([gridFor(500, 300), gridFor(300, 700)], ["6x3", "4x8"], "the one with the fewest cells, where none fits");
  assert.equal(enlarged("8x4", 1024, 600), 1);
  assert.ok(enlarged("12x6", 1920, 1080) > 1.2, "on a large screen the letters grow with the cells");
  assert.equal(enlarged("6x3", 500, 300), 1, "and are never made smaller");
});
test("each ready layout fills each grid with whole cards", () => {
  for (const layout of LAYOUT_NAMES) for (const grid of GRIDS) {
    const { columns, rows } = size(grid), cards = ready(layout, grid), name = `${layout} on ${grid}`;
    const taken = new Set(cards.flatMap(({ x, y, w, h }) => Array.from({ length: w * h }, (_, index) => `${x + (index % w)},${y + Math.floor(index / w)}`)));
    // As many cells as there are, and none of them twice: so every card is a whole rectangle, and there is no hole.
    assert.equal(cards.reduce((sum, { w, h }) => sum + w * h, 0), columns * rows, name);
    assert.equal(taken.size, columns * rows, name);
    assert.ok(cards.every(({ x, y, w, h }) => x + w <= columns && y + h <= rows), name);
    assert.ok(cards.every(({ kind, w }) => w >= (kind === "voice" ? 4 : 2)), `${name}: a card that is too narrow`);
    assert.equal(cards.some(({ kind }) => kind === "voice"), layout !== "readings", name);
    for (const kind of ["cpu", "gpu", "memory"]) assert.ok(cards.some((one) => one.kind === kind), `${name} without ${kind}`);
  }
  assert.deepEqual(ready("discord", "4x8").find(({ kind }) => kind === "voice"), { id: 1, kind: "voice", x: 0, y: 0, w: 4, h: 5 }, "upright, Discord is above");
});
test("the grid counts with the sizes that the page has", () => {
  const css = readFileSync(new URL("scale.css", page), "utf8");
  assert.match(css, new RegExp(`--gap: ${GAP}px;`));
  assert.match(css, new RegExp(`--touch: ${BAR}px;`));
});
test("a choice that this version does not know is the first one", () => {
  assert.deepEqual([readyOf({ ready: "" }), textOf(DEFAULTS)], ["discord", "medium"]);
  assert.deepEqual([readyOf({ ready: "big" }), textOf({ text: "large" })], ["big", "large"]);
  assert.deepEqual([readyOf({ ready: "of tomorrow" }), textOf({ text: "" })], ["discord", "medium"]);
});

const scale = { low: 0, top: 100 };
test("where nothing was read, a graph has a gap", () => {
  const points = [[0, 10, 10], [1000, 20, 20], [9000, 30, 30]];
  assert.deepEqual(stretches(points, 3000).map((stretch) => stretch.length), [2, 1]);
  const { line, area, peaks } = draw(points, 9000, scale, 3000);
  assert.equal(line.match(/M/g).length, 2);
  assert.equal(area.match(/M/g).length, 2);
  assert.match(line, new RegExp(`M${BOX.width}\\.0 70\\.0h0$`), "one moment alone is a dot, the newest at the right edge");
  assert.equal(peaks, "", "nothing was higher than the mean");
  assert.deepEqual(draw([], 0, scale, 3000), { line: "", area: "", peaks: "" });
});
test("a graph keeps the highest moments, five minutes, and its box", () => {
  const now = SPAN + 5000;
  const { line, peaks } = draw([[0, 50, 50], [now - 1000, 40, 90], [now, 500, 500]], now, scale, 3000);
  assert.ok(!line.includes("50.0"), "what is older than five minutes");
  assert.match(peaks, /10\.0/, "the peak, at 90 of 100");
  assert.match(line, / 0\.0$/, "and not above the box");
  assert.deepEqual(extremes([[0, 5, 9], [1, 3, 4]]), { lowest: 3, highest: 9 });
  assert.equal(extremes([]), undefined);
});
test("a scale without an end of its own ends at a round number above", () => {
  assert.deepEqual([87, 155, 1002, 5190, 0.4].map((highest) => ceiling(highest)), [100, 200, 1500, 6000, 0.5]);
  assert.equal(ceiling(38.4e6, 1024), 50 * 1024 ** 2, "in the unit it is written in");
  assert.equal(ceiling(0), 1, "a rate that was always 0");
  for (let highest = 1; highest < 1e7; highest *= 1.37) assert.ok(ceiling(highest) >= highest && ceiling(highest) <= highest * 2.2, String(highest));
});
test("a finger reads the moment under it, and nothing in a gap", () => {
  const points = [[0, 1, 1], [1000, 2, 2], [60_000, 3, 3]];
  assert.equal(nearest(points, 900, 3000)[1], 2);
  assert.equal(nearest(points, 30_000, 3000), undefined);
  assert.equal(nearest([], 0, 3000), undefined);
  assert.deepEqual([0, 5000, 84_000, 300_000].map(ago), ["now", "0:05 ago", "1:24 ago", "5:00 ago"]);
});

const GB = 1024 ** 3, plain = { fahrenheit: false, bits: false, card: null };
const device = (kind, id, readings, more = {}) => ({ kind, id, name: id, main: true, ...more, readings: Object.fromEntries(Object.entries(readings).map(([name, value]) => [name, typeof value === "number" ? { value } : value])) });
const cpu = device("cpu", "cpu", { load: 53, clock: 4210, power: 87, temperature: { state: "needsApproval" } });
const gpu = device("gpu", "gpu:1.0", { load: 25, temperature: 71, power: 178, fan: 1002, used: 11.2 * GB, total: 15.9 * GB }, { limit: 89 });
const second = device("gpu", "gpu:0.2", { load: 2, used: 0.5 * GB, total: 15.9 * GB }, { main: false });
const said = ({ label, text, word }) => [label, text, word].filter(Boolean).join(" ");
const widget = (kind, more = {}) => ({ id: 1, kind, x: 0, y: 0, w: 2, h: 2, ...more });
const card = (kind, devices, choice, more) => cardOf(widget(kind, more), devices, choice);

test("the processor shows its power until its temperature is known", () => {
  const now = card("cpu", [cpu], plain);
  assert.deepEqual([now.big.text, now.beside.text, now.rows.map(({ text }) => text)], ["53%", "87 W", ["4.2 GHz"]]);
  assert.deepEqual(now.graphs.map(({ label }) => label), ["Load", "Power", "Speed"]);
  const warm = card("cpu", [device("cpu", "cpu", { load: 53, clock: 4210, power: 87, temperature: 92 }, { limit: 100 })], plain);
  assert.deepEqual([said(warm.beside), warm.rows.map(({ text }) => text)], ["Temperature 92° Hot", ["87 W", "4.2 GHz"]]);
});
test("a card without its number says why, and one that was not read yet says nothing", () => {
  const without = card("gpu", [device("gpu", "gpu:1.0", { load: { state: "driverMissing" }, temperature: { state: "driverMissing" } })], plain);
  assert.deepEqual([without.big.text, without.beside.text, without.beside.word, without.graphs], ["–", "", "Driver missing", []]);
  for (const part of ["cpu", "gpu", "memory", "drives", "network", "cooling"]) {
    const empty = card(part, [], plain);
    assert.ok([empty.big, empty.beside, ...empty.rows].every((one) => !one || /^–?$/.test(one.text) && !one.word), part);
  }
});
test("the graphics card that was chosen is the one that counts, while it is there", () => {
  assert.equal(card("gpu", [gpu, second], plain).big.text, "25%");
  assert.equal(card("gpu", [gpu, second], { ...plain, card: "gpu:0.2" }).big.text, "2%");
  assert.equal(card("gpu", [gpu], { ...plain, card: "gpu:0.2" }).big.text, "25%", "it was taken out");
  assert.equal(card("memory", [gpu, second], { ...plain, card: "gpu:0.2" }).rows[1].text, "512 MB / 15.9 GB", "its memory as well");
});
test("the lists name what people know, in the units they chose", () => {
  const ram = device("memory", "memory", { used: 18.6 * GB, total: 31.8 * GB });
  const [first, vram] = card("memory", [ram, gpu], plain).rows;
  assert.deepEqual([said(first), Math.round(first.level), said(vram)], ["RAM 18.6 / 31.8 GB", 58, "VRAM 11.2 / 15.9 GB"]);
  const drives = [
    device("disk", "a", { load: 0, temperature: 40 }, { name: "Samsung SSD 970 EVO Plus 250GB", limit: 85, main: false }),
    device("disk", "b", { load: 12, temperature: 48 }, { name: "Samsung SSD 990 EVO Plus 1TB", detail: "C:", limit: 81 }),
    device("disk", "c", { load: 31, temperature: { state: "needsApproval" } }, { name: "Samsung SSD 860 EVO 1TB", detail: "A: E:", main: false }),
  ];
  assert.deepEqual(card("drives", drives, plain).rows.map(said), ["C: 48° Cool", "A: E: – Needs approval", "970 EVO Plus 40° Cool"]);
  assert.deepEqual(card("cooling", [...drives, gpu], { ...plain, fahrenheit: true }).rows.map(said), ["SSD 118° Cool", "GPU fan 1002 rpm"]);
  const net = device("network", "net", { down: 3.66e7, up: 1.02e6 });
  assert.deepEqual(card("network", [net], plain).rows.map(said), ["Download 34.9 MB/s", "Upload 996 KB/s"]);
  assert.deepEqual(card("network", [net], { ...plain, bits: true }).rows.map(said), ["Download 293 Mbps", "Upload 8.2 Mbps"]);
});
test("the cooling card begins with the processor's fan, and calls each as the user does", () => {
  const board = device("board", "board", { "fan.1": 1180, "fan.3": 805, "fan.4": 0, "temperature.1": 52.5, "temperature.2": 38 });
  const drive = device("disk", "b", { temperature: 48 }, { limit: 81 }), ram = device("memory", "memory", { temperature: 41.25 }, { limit: 85 });
  const rows = (devices, fans) => card("cooling", devices, { ...plain, fans }).rows.map(said);
  assert.deepEqual(rows([board, drive, gpu, ram], { 3: "Front" }), ["CPU fan 1180 rpm", "SSD 48° Cool", "Front 805 rpm", "System fan 2 Off", "GPU fan 1002 rpm", "System 38°", "RAM 41° Cool"]);
  assert.deepEqual(rows([device("board", "board", { "fan.1": { state: "needsApproval" } }), drive, gpu]), ["SSD 48° Cool", "GPU fan 1002 rpm"], "without an approval it is as it was");
  assert.deepEqual(card("cooling", [board, drive, gpu], plain).graphs.map(({ label }) => label), ["CPU fan", "System fan 1", "SSD"]);
  assert.deepEqual(readBy([widget("cooling")]), ["board", "disk", "gpu", "memory"]);
});
test("a fan that the card has stopped is off, and no mistake", () => {
  const cool = device("gpu", "gpu:1.0", { load: 25, temperature: 46, power: 58, fan: 0 }, { limit: 89 });
  assert.deepEqual(card("cooling", [cool], plain).rows.map(said)[1], "GPU fan Off");
  assert.deepEqual(card("gpu", [cool], plain).rows.map(({ text }) => text), ["58 W"], "beside the power it would not say what is off");
});
test("what hardly moves looks like it", () => {
  const top = (name, highest, units = plain) => say(name, endOf(undefined, name, { lowest: 0, highest }, units).top, units);
  assert.deepEqual([top("fan", 0), top("fan", 1002), top("power", 12), top("clock", 5190)], ["1000 rpm", "1500 rpm", "50 W", "6.0 GHz"]);
  assert.deepEqual([top("down", 200), top("down", 200, { ...plain, bits: true }), top("down", 3.66e7)], ["1.0 MB/s", "10.0 Mbps", "50.0 MB/s"], "a quiet connection");
  assert.equal(endOf(gpu, "used", { lowest: 0, highest: 1 }, plain).top, 15.9 * GB, "memory: as much as there is");
});
test("only what a layout shows is read", () => {
  assert.deepEqual(readBy([widget("cpu"), widget("memory")]), ["cpu", "gpu", "memory"]);
  assert.deepEqual(readBy([widget("reading", { sensors: [{ kind: "volume", metric: "used" }, { kind: "board", metric: "fan.1" }] }), widget("reading")]), ["board", "volume"]);
  const home = readBy(ready("discord", "6x3"));
  assert.deepEqual(home, ["cpu", "gpu", "memory"], "no drive, no network, no space");
});
test("without Discord its place has graphs that no card beside it has", () => {
  const net = device("network", "net", { down: 1, up: 1 });
  assert.deepEqual(instead(ready("discord", "8x4"), [cpu, gpu, net], plain).map(({ label }) => label), ["CPU load", "GPU load"]);
  assert.deepEqual(instead(ready("big", "8x4"), [cpu, gpu, net], plain).map(({ label }) => label), ["GPU temperature", "Download"]);
  assert.deepEqual(instead(ready("big", "8x4"), [cpu], plain), []);
});

const C = device("disk", "disk:a", { load: 12, temperature: 48, read: 2.2e6 }, { detail: "C:", limit: 81 }), D = device("disk", "disk:b", { temperature: 67 }, { detail: "D:", limit: 75, main: false });
const ram = device("memory", "memory", { used: 24 * GB, total: 32 * GB, temperature: 41.25, "temperature.2": 41.25 }, { limit: 85 });
test("a reading stands alone under a name that says what it is", () => {
  const board = device("board", "board", { "fan.3": 805, "temperature.3": 61 });
  const alone = (sensor, devices = [cpu, gpu, second, C, D, ram, board]) => said(card("reading", devices, { ...plain, fans: { 3: "Front" } }, { sensors: [sensor] }).big);
  assert.deepEqual([
    { kind: "cpu", metric: "load" }, { kind: "gpu", metric: "temperature" }, { kind: "gpu", device: "gpu:0.2", metric: "load" }, { kind: "gpu", metric: "used" }, { kind: "memory", metric: "used" }, { kind: "memory", metric: "temperature.2" },
    { kind: "disk", metric: "load" }, { kind: "disk", device: "disk:b", metric: "temperature" }, { kind: "board", metric: "fan.3" }, { kind: "board", metric: "temperature.3" },
  ].map((sensor) => alone(sensor)), [
    "CPU load 53%", "GPU temperature 71° Warm", "gpu:0.2 load 2%", "VRAM 11.2 GB of 15.9 GB", "RAM 24.0 GB of 32.0 GB", "RAM A2 41°",
    "C: busy 12%", "D: temperature 67° Hot", "Front 805 rpm", "VRM 61°",
  ]);
  assert.equal(alone({ kind: "disk", device: "disk:gone", metric: "load" }), "Reading – Disconnected");
  assert.equal(alone({ kind: "disk", device: "disk:gone", metric: "load" }, []), "–", "nothing was read yet, so nothing is claimed");
  assert.equal(card("reading", [cpu], plain).big, undefined, "one that nobody has picked");
  const three = card("reading", [cpu, gpu], plain, { sensors: [{ kind: "cpu", metric: "load" }, { kind: "cpu", metric: "temperature" }, { kind: "gpu", metric: "power" }] });
  assert.deepEqual([three.rows.map(({ label }) => label), three.graphs.map(({ label }) => label)], [["CPU load", "CPU temperature", "GPU power"], ["CPU load", "GPU power"]], "one that is not known has no graph, and is named");
});
test("a card says what is wanted of it, and of which device", () => {
  const hidden = [{ kind: "disk", metric: "temperature" }], drives = [C, D];
  assert.deepEqual(card("drives", drives, plain, { hidden }).rows.map(({ label }) => label), ["D:"]);
  assert.equal(whole(widget("drives", { hidden }), drives, plain).rows.length, 2, "the editor shows them all");
  const other = card("gpu", [gpu, second], plain, { sensors: [{ kind: "gpu", device: "gpu:0.2", metric: "load" }] });
  assert.deepEqual([other.title, other.big.text], ["gpu:0.2", "2%"]);
});
test("the user's own limits say what is warm, and a fan is watched for being slow", () => {
  assert.deepEqual([[79, 0], [80, 0], [89, 1], [90, 1], [87, 2], [86, 2], [78, 1], [76, 1], [undefined, 2]].map(([value, before]) => level(value, [80, 90], before)), [0, 1, 1, 2, 2, 1, 1, 0, 0], "it comes back a little before the colour goes");
  assert.deepEqual([[700, 0], [600, 0], [620, 1], [630, 1], [300, 1], [310, 2], [320, 2]].map(([value, before]) => level(value, [600, 300], before)), [0, 1, 1, 0, 2, 2, 1], "too little");
  const all = [cpu, gpu, second, C, D, ram], of = (kind, more) => watched(widget(kind, more), all, plain);
  assert.deepEqual([of("gpu"), of("cpu"), of("drives"), of("memory"), of("network"), of("voice"), of("cooling")], [71, undefined, 67, 75, undefined, undefined, undefined], "the hottest drive, and the percent of the memory");
  assert.deepEqual([of("gpu", { sensors: [{ kind: "gpu", device: "gpu:0.2", metric: "load" }] }), of("reading", { sensors: [{ kind: "gpu", metric: "power" }] })], [undefined, 178]);
  assert.deepEqual(["fan.1", "clock", "read", "used"].map((metric) => watches(widget("reading", { sensors: [{ kind: "board", metric }] }))), ["fan", undefined, undefined, "used"]);
  for (const kind of ["cpu", "gpu", "drives", "memory"]) { const { least, most, step, usual } = rangeOf(widget(kind)); assert.ok(usual.every((value) => value >= least && value <= most && value % step === 0), kind); }
  const warn = [60, 70], now = (level) => cardOf(widget("gpu", { warn }), all, plain, level).beside.word;
  assert.deepEqual([now(0), now(1), now(2), card("gpu", all, plain).beside.word], ["Cool", "Warm", "Hot", "Warm"]);
  assert.equal(cardOf(widget("memory", { warn: [50, 60] }), all, plain, 2).rows[0].word, "", "a percent is not hot");
});
test("a graph can go back one minute only", () => {
  const points = [[0, 1, 1], [50_000, 90, 95], [100_000, 5, 5]];
  assert.deepEqual([recent(points, 100_000, 60_000).length, recent(points, 100_000, SPAN)], [2, points]);
  assert.match(draw(points, 100_000, scale, 99_000, 60_000).line, /^M50\.0 10\.0L300\.0 95\.0$/);
});
test("a page is as it was made, on the screen it was made for and on another", () => {
  const made = { id: 1, name: "Home", ready: "big", own: {} }, own = [widget("cpu"), widget("reading", { id: 2, x: 2 })];
  assert.deepEqual([widgetsOn(made, "8x4"), isOwn(made)], [ready("big", "8x4"), false]);
  const mine = { ...made, own: { "8x4": own, "of tomorrow": own } };
  assert.deepEqual([widgetsOn(mine, "8x4"), isOwn(mine)], [own, true]);
  assert.deepEqual(widgetsOn(mine, "12x6").map(({ kind, x, y, w, h }) => [kind, x, y, w, h]), [["cpu", 0, 0, 3, 3], ["reading", 3, 0, 3, 3]]);
  assert.deepEqual(widgetsOn({ ...made, own: { "4x8": [] } }, "8x4"), [], "emptied by hand is empty everywhere");
  assert.deepEqual(widgetsOn({ ...made, own: { "of tomorrow": own } }, "8x4"), ready("big", "8x4"));
  const profile = { id: 1, name: "x", when: [], pages: [made, { ...made, id: 2 }] };
  assert.deepEqual(withPage(profile, { ...made, id: 2, name: "Second" }).pages.map(({ name }) => name), ["Home", "Second"]);
});
test("the profiles are asked for anew when MYLE says that they have changed", async () => {
  const given = { profiles: [{ id: 1, name: "Everyday", when: [], pages: [] }, { id: 2, name: "Hades", when: [], pages: [] }], profile: 1, version: 3 };
  let problem = "";
  const layouts = new Layouts((text) => { problem = text; }), calls = () => asked.filter(([command]) => command.startsWith("touch_dashboard_") && command !== "touch_dashboard_history").splice(0).map(([command]) => command.slice(16));
  asked.length = 0;
  layouts.heard(1, 3);
  assert.deepEqual(calls(), [], "before there is anything to compare with");
  answers.touch_dashboard_layouts = () => structuredClone(given);
  await layouts.look();
  assert.equal(layouts.profile.name, "Everyday");
  layouts.heard(1, 3);
  assert.deepEqual(calls(), ["layouts"]);
  given.profile = 2;
  layouts.heard(2, 3);
  await new Promise((done) => setTimeout(done));
  assert.deepEqual([layouts.profile.name, calls()], ["Hades", ["layouts", "layouts"]], "a game has begun");
  refuse = "A newer MYLE wrote the dashboard's settings. Update MYLE to change them.";
  assert.equal(await layouts.save(given.profiles[0]), false);
  assert.match(problem, /newer MYLE/);
  refuse = "";
  assert.equal(await layouts.save(given.profiles[0]), true);
  assert.equal(problem, "", "what went wrong before is not said any more");
  problem = "Something else";
  await layouts.look();
  assert.equal(problem, "Something else", "and what others have said stays");
  delete answers.touch_dashboard_layouts;
});
test("muted and deafened are said in words, and deafened first", () => {
  const say = (me, talking = false) => standing({ voice: { me: { muted: false, deafened: false, byServer: false, ...me } }, talking });
  assert.equal(say({}).words, "");
  assert.equal(standing({ voice: null, talking: false }).words, "", "without Discord nothing is claimed");
  assert.deepEqual([say({ muted: true }).colour, say({ muted: true }).words], ["muted", "YOU ARE MUTED"]);
  assert.equal(say({ muted: true, deafened: true }).colour, "deafened");
  assert.equal(say({ muted: true, byServer: true }).words, "Muted by the server");
  assert.equal(say({ muted: true }, true).words, "You're talking, but muted");
  assert.deepEqual([initial("Θωμάς"), initial("  "), initial("🐸 frog")], ["Θ", "?", "🐸"]);
});
test("what Discord is missing is said in words, with a button for whatever the user can do", () => {
  for (const standing of Object.keys(IN_SHORT)) {
    const { words, button } = missing({ standing, old: false });
    assert.equal(!words, standing === "on", standing);
    assert.equal(!button, ["on", "connecting", "asking"].includes(standing), standing);
    assert.ok(IN_SHORT[standing].length <= 20, "it has to fit beside a button");
  }
  assert.match(missing({ standing: "off", old: true }).note, /old Touch/);
  assert.deepEqual([louder(100, 10), louder(97, -10), louder(4, -10), louder(196, 10)], [110, 90, 0, 200]);
});
const place = (id, more = {}) => ({ id, name: `channel ${id}`, server: "My server", favourite: false, who: [], count: 0, limit: 0, gone: false, ...more });
test("a channel says what a tap on it does, and who is there", () => {
  const free = { channel: null, channelId: null, going: null, stuck: null }, there = { ...free, channel: "General", channelId: "10" };
  const busy = { who: ["Alex", "Maria"], count: 5 };
  assert.equal(hint(place("11"), free), "My server");
  assert.equal(hint(place("11", busy), free), "Alex, Maria +3");
  assert.equal(hint(place("11", busy), there), "Move here · Alex, Maria +3", "it takes you out of another one, so that is said");
  assert.equal(hint(place("11"), there), "Move here");
  assert.equal(hint(place("10", busy), there), "You are here");
  assert.equal(hint(place("11"), { ...there, going: "11" }), "Joining…");
  assert.equal(hint(place("11"), { ...there, stuck: { channel: "11", why: "notIn" } }), "No way in. Is it full?");
  assert.equal(hint(place("12"), { ...there, stuck: { channel: "11", why: "notIn" } }), "Move here", "only the one that was tapped says so");
  assert.equal(hint(place("11", { gone: true }), free), "Not there");
  assert.equal(hint(place("11"), null), "My server");
});
test("the channels are looked at while they are in sight, and a star shows at once", async () => {
  const problems = [], channels = new Channels((text) => problems.push(text));
  globalThis.document = { visibilityState: "visible" };
  answers.touch_dashboard_channels = () => ({ favourites: [place("10", { favourite: true })], servers: [{ id: "7", name: "My server" }] });
  answers.touch_dashboard_server = ({ server }) => [place("10", { favourite: true }), place(`${server}1`)];
  const settled = () => new Promise((done) => setTimeout(done, 5));
  const stop = channels.watch();
  await settled();
  assert.deepEqual([channels.favourites.map(({ id }) => id), channels.servers.length, channels.places], [["10"], 1, null]);
  await channels.open(channels.servers[0]);
  assert.deepEqual(channels.places.map(({ id }) => id), ["10", "71"]);
  // One that was left again before its answer came.
  const late = channels.open({ id: "8", name: "Another" });
  void channels.open(null);
  await late;
  assert.equal(channels.places, null);
  await channels.open(channels.servers[0]);
  void channels.star(channels.places[0], false);
  assert.deepEqual([channels.places[0].favourite, channels.favourites.length], [false, 0], "before MYLE has answered");
  await settled();
  refuse = "Discord does not answer.";
  await channels.look();
  assert.deepEqual([channels.servers.length, problems.at(-1)], [1, ""], "a look that comes to nothing changes nothing");
  await channels.join(channels.places[1], true);
  assert.equal(problems.at(-1), "Discord does not answer.");
  refuse = "";
  assert.deepEqual(asked.at(-1), ["touch_dashboard_join", { channel: "71", moves: true }]);
  stop();
  delete globalThis.document;
  asked.length = 0;
});
test("a new message is news for eight seconds, and one from before is not", async () => {
  const messages = new Messages(() => {}), at = Date.now();
  const message = (id, more = {}) => ({ id, title: "Maria (#general)", words: null, picture: null, at, ...more });
  let index = 0;
  messages.start();
  const tell = (list, standing = "on") => callbacks.at(-1)({ index: index++, message: { standing, list } });
  tell([message("1", { at: at - 60_000 })]);
  assert.equal(messages.fresh, null, "it came while nobody looked");
  tell([message("2"), message("1", { at: at - 60_000 })]);
  assert.equal(messages.fresh.id, "2");
  tell([message("2", { words: "hello" }), message("1", { at: at - 60_000 })]);
  assert.equal(messages.fresh.words, "hello", "the same one, with more of it to be seen");
  tell([message("3", { at: Date.now() - 7_980 }), message("2")]);
  assert.equal(messages.fresh.id, "3");
  await new Promise((done) => setTimeout(done, 60));
  assert.deepEqual([messages.fresh, messages.inbox.list.length], [null, 2]);
  tell([message("4"), message("3")]);
  tell([], "off");
  assert.equal(messages.fresh, null, "nothing of it stays when it is turned off");
  asked.length = 0;
});
test("a volume shows under the finger at once, and Discord gets the first and the last of many", async () => {
  const friend = (volume, more = {}) => ({ id: "2", name: "Alex", volume, failed: false, ...more });
  const shows = (...people) => ({ standing: "on", voice: { me: {}, people } });
  const problems = [], voice = new LiveVoice((text) => problems.push(text));
  const volume = () => voice.shown.voice.people[0].volume;
  const sent = () => asked.filter(([command]) => command === "touch_dashboard_volume").map(([, { percent }]) => percent);
  let index = 0;
  voice.start();
  const tell = (shown) => callbacks.at(-1)({ index: index++, message: shown });
  tell(shows(friend(70)));
  voice.volume("2", 70);
  assert.deepEqual(sent(), [], "a finger that only rests");
  for (let percent = 71; percent <= 90; percent++) voice.volume("2", percent);
  assert.deepEqual([volume(), sent()], [90, [71]]);
  tell(shows(friend(71)));
  assert.equal(volume(), 90, "what Discord says about the first one does not pull it back");
  await new Promise((done) => setTimeout(done, 100));
  assert.deepEqual(sent(), [71, 90]);
  tell(shows(friend(90)));
  tell(shows(friend(40)));
  assert.equal(volume(), 40, "and then a change in Discord counts again");
  voice.volume("2", 50);
  tell(shows(friend(40, { failed: true })));
  assert.equal(volume(), 40, "Discord did not take it");
  await new Promise((done) => setTimeout(done, 60));
  voice.volume("2", 41);
  voice.volume("2", 40);
  tell(shows(friend(40)));
  await new Promise((done) => setTimeout(done, 110));
  assert.deepEqual(sent().slice(-2), [41, 40], "back where it was, before MYLE had heard of any change");
  refuse = "Discord is not connected right now.";
  voice.volume("2", 60);
  await new Promise((done) => setTimeout(done, 5));
  refuse = "";
  assert.deepEqual([volume(), problems], [40, ["Discord is not connected right now."]]);
  tell(shows(friend(40)));
  assert.equal(problems.at(-1), "", "and that is over, too");
  asked.length = 0;
});

test("what plays is paused under the finger at once, and is as Windows says after that", async () => {
  const song = (plays, more = {}) => ({ title: "A song", by: "Somebody", from: "Spotify", plays, can: { play: true, next: true, previous: true }, ...more });
  const problems = [], player = new Player((text) => problems.push(text)), sent = () => asked.filter(([command]) => command === "touch_dashboard_press").map(([, { what }]) => what);
  let index = 0;
  asked.length = 0;
  refuse = "It could not begin.";
  await player.start();
  refuse = "";
  assert.deepEqual([player.playing, problems.splice(0)], [undefined, ["It could not begin."]], "nothing is claimed before MYLE has said something");
  await player.start();
  await player.start();
  assert.deepEqual([asked.length, problems.splice(0)], [2, [""]], "once it has begun it is not asked for again");
  const tell = (playing, picture) => callbacks.at(-1)({ index: index++, message: { playing, ...(picture === undefined ? {} : { picture }) } });
  tell(null, null);
  assert.deepEqual([player.playing, player.picture], [null, null]);
  tell(song(true), "data:1");
  tell(song(true, { title: "The same, with its whole name" }));
  assert.deepEqual([player.playing.plays, player.picture], [true, "data:1"], "the picture stays until there is another one");

  const pressed = player.press("pause");
  assert.equal(player.playing.plays, false, "under the finger");
  tell(song(true));
  assert.equal(player.playing.plays, false, "a word from before the finger");
  await pressed;
  tell(song(false));
  tell(song(true));
  assert.equal(player.playing.plays, true, "somebody pressed play on the keyboard");
  await player.press("next");
  assert.equal(player.playing.plays, true);
  tell(song(true), null);
  assert.equal(player.picture, null);

  refuse = "Spotify did not take that.";
  await player.press("pause");
  refuse = "";
  assert.deepEqual([player.playing.plays, problems.splice(0)], [true, ["Spotify did not take that."]]);
  await player.press("previous");
  assert.deepEqual([problems, sent()], [[""], ["pause", "next", "pause", "previous"]]);
  asked.length = 0;
});
test("the page keeps five minutes, and asks once for what was before it", async () => {
  const history = new History(), series = { device: gpu, metric: "load" };
  history.add([gpu, device("cpu", "cpu", { load: 1, "load.3": 9 })], 10_000);
  before = [[4, 11, 12], [3, 12, 12], [2.9, 13, 40]];
  assert.equal(history.of(series).length, 1);
  history.of(series);
  await new Promise((done) => setTimeout(done));
  assert.deepEqual(asked, [["touch_dashboard_history", { kind: "gpu", device: "gpu:1.0", metric: "load" }]]);
  assert.deepEqual(history.of(series).map(([, mean, peak]) => [mean, peak]).slice(0, 3), [[11, 12], [12, 12], [13, 40]]);
  assert.deepEqual(history.of({ device: cpu, metric: "load.3" }), [], "a core has no graph");
});
test("a message between two readings, or an old one, is no point of a graph", async () => {
  before = [];
  const history = new History(), one = (value) => [device("disk", "a", { load: value })], series = { device: one(0)[0], metric: "load" };
  for (const [at, value] of [[1000, 1], [1300, 1], [2000, 2], [3000, { value: 3, state: "stale" }], [4000, { state: "failed" }], [5000, 5]]) history.add(one(value), at);
  assert.deepEqual(history.of(series).map(([at]) => at), [1000, 2000, 5000]);
  await new Promise((done) => setTimeout(done));
  assert.equal(history.of(series).length, 3, "nothing was before");
  for (let at = 6000; at <= 400_000; at += 1000) history.add(one(6), at);
  assert.ok(history.of(series)[0][0] >= 400_000 - SPAN - 3000 && history.of(series).length <= 304, "five minutes and no more");
});
