// A made-up player for trials of the Touch Dashboard: a page in an Edge of its own that plays silence and tells Windows
// what it plays, as every browser does. It takes play, pause, next and previous, and says here what it got.
//
//   node scripts/pretend-player.mjs [seconds]
//   MYLE_COPY=trial MYLE_MEDIA=MSEdge MYLE.exe     a debug copy that sees this one, and nobody else's player
//
// Ends by itself after that time (two minutes), or with Ctrl+C.
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const seconds = Number(process.argv[2] ?? 120);
const EDGE = ["C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe", "C:/Program Files/Microsoft/Edge/Application/msedge.exe"].find(existsSync);
if (!EDGE) throw new Error("Edge was not found.");
const folder = mkdtempSync(join(tmpdir(), "myle-player-")), RATE = 8000, LONG = 90;

/** Every sample in the middle: nobody hears anything. */
function silence() {
  const head = Buffer.alloc(44), size = LONG * RATE;
  head.write("RIFF", 0);
  head.writeUInt32LE(36 + size, 4);
  head.write("WAVEfmt ", 8);
  for (const [value, at, wide] of [[16, 16, 4], [1, 20, 2], [1, 22, 2], [RATE, 24, 4], [RATE, 28, 4], [1, 32, 2], [8, 34, 2], [size, 40, 4]]) wide === 4 ? head.writeUInt32LE(value, at) : head.writeUInt16LE(value, at);
  head.write("data", 36);
  return Buffer.concat([head, Buffer.alloc(size, 128)]);
}
/** Runs in the page. */
function player() {
  const SONGS = [["A trial song", "Nobody"], ["Another trial song with a name that is much longer than any card", "Nobody and the others"], ["Τρίτο δοκιμαστικό", "Κανένας"]];
  const audio = document.querySelector("audio");
  let at = 0;
  window.pressed = [];
  const cover = (hue) => {
    const canvas = Object.assign(document.createElement("canvas"), { width: 256, height: 256 }), brush = canvas.getContext("2d");
    brush.fillStyle = `hsl(${hue} 70% 45%)`;
    brush.fillRect(0, 0, 256, 256);
    brush.fillStyle = "#fff";
    brush.beginPath();
    brush.arc(128, 128, 60, 0, 7);
    brush.fill();
    return canvas.toDataURL("image/png");
  };
  const song = (step) => {
    at = (at + step + SONGS.length) % SONGS.length;
    const [title, artist] = SONGS[at];
    navigator.mediaSession.metadata = new MediaMetadata({ title, artist, album: "Trials", artwork: [{ src: cover(at * 120 + 20), sizes: "256x256", type: "image/png" }] });
  };
  const on = (what, work) => navigator.mediaSession.setActionHandler(what, () => { window.pressed.push(what); work(); });
  on("play", () => audio.play());
  on("pause", () => audio.pause());
  on("nexttrack", () => song(1));
  on("previoustrack", () => song(-1));
  window.begin = async () => { await audio.play(); song(0); };
}

writeFileSync(join(folder, "silence.wav"), silence());
writeFileSync(join(folder, "player.html"), `<!doctype html><title>player</title><audio loop src="silence.wav"></audio><script>(${player})()</script>`);
const until = Date.now() + seconds * 1000, wait = (ms) => new Promise((done) => setTimeout(done, ms));
let edge, times = 0;
function end() {
  edge.kill();
  try { rmSync(folder, { recursive: true, force: true, maxRetries: 40, retryDelay: 250 }); } catch { console.log(`Left behind, because Edge still held it: ${folder}`); }
  process.exit(0);
}
process.on("SIGINT", end);
/** Until the time is up, or Edge ends by itself, which it sometimes does. */
async function play() {
  // The second line: after a quarter of an hour without a window in front, Edge takes a page for forgotten, and it does not play again.
  edge = spawn(EDGE, ["--headless=new", "--mute-audio", "--autoplay-policy=no-user-gesture-required", "--no-first-run", "--remote-debugging-port=0", "--remote-allow-origins=*",
    "--disable-renderer-backgrounding", "--disable-backgrounding-occluded-windows", "--disable-background-timer-throttling", "--disable-features=CalculateNativeWinOcclusion",
    `--user-data-dir=${join(folder, `edge-${++times}`)}`, pathToFileURL(join(folder, "player.html")).href], { stdio: ["ignore", "ignore", "pipe"] });
  const gone = new Promise((done) => edge.on("exit", () => done()));
  const port = await Promise.race([gone, new Promise((found) => { let said = ""; edge.stderr.on("data", (text) => { const at = /ws:\/\/[^:]+:(\d+)/.exec((said += text)); if (at) found(at[1]); }); })]);
  let page;
  while (!page && edge.exitCode === null) { page = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(({ url }) => url.endsWith("player.html")); await wait(100); }
  const socket = new WebSocket(page.webSocketDebuggerUrl), waiting = new Map();
  await new Promise((open) => { socket.onopen = open; });
  let last = 0;
  socket.onmessage = ({ data }) => { const { id, result } = JSON.parse(data); waiting.get(id)?.(result?.result?.value); waiting.delete(id); };
  const send = (method, params) => Promise.race([gone, new Promise((done) => { waiting.set(++last, done); socket.send(JSON.stringify({ id: last, method, params })); })]);
  const run = (expression) => send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true, userGesture: true });
  await send("Emulation.setFocusEmulationEnabled", { enabled: true });
  await run("window.begin()");
  console.log("It plays. Windows calls it MSEdge.");
  for (let said = 0; Date.now() < until;) {
    await wait(100);
    const pressed = await run("window.pressed");
    if (!pressed) return void edge.kill();
    for (const what of pressed.slice(said)) console.log(what);
    said = pressed.length;
  }
}
while (Date.now() < until) await play().catch(({ message }) => { console.log(message); edge.kill(); return wait(1000); });
end();
