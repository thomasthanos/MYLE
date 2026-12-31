// A Discord that is made up, for trials of the Touch Dashboard: voice channels with friends who talk, and somebody who writes, on
// the same kind of pipe.
//
//   node scripts/pretend-discord.mjs [friends] [number of the pipe] [port]
//
// A debug build of MYLE that was started with MYLE_COPY=<any name> and MYLE_DISCORD=pretend-discord,http://127.0.0.1:6464/
// talks to it, and never to the real one. Over that port it also gives the keys, and can be told what to do:
//   GET /asked              what it was asked, and when
//   POST /say               { "event": …, "data": … }: tells it to everybody who has asked for that
//   POST /set               { "refuse": { "<command>": times }, "late": { "<command>": ms }, "channel": … , "talk": false }
//   POST /write             { "who": …, "words": … }: a message, if MYLE may read them
import { createServer as createWebsite } from "node:http";
import { createServer as createPipe } from "node:net";

const [friends = 4, number = 0, port = 6464] = process.argv.slice(2).map(Number);
const HANDSHAKE = 0, FRAME = 1, CLOSE = 2, PING = 3, PONG = 4;
const NAMES = ["Alex", "Maria", "Nikos", "Eleni", "George", "Sofia", "Christos", "Katerina", "Petros", "Anna", "Dimitris", "Ioanna"];

const user = (id, name) => ({ id: String(id), username: name.toLowerCase(), global_name: name, discriminator: "0", avatar: null, bot: false });
const person = (id, name, volume = 100) => ({ nick: name, volume, mute: false, pan: { left: 1, right: 1 }, voice_state: { mute: false, deaf: false, self_mute: false, self_deaf: false, suppress: false }, user: user(id, name) });
const me = user(1, "Me");
const servers = [{ id: "7", name: "My server" }, { id: "8", name: "Another server" }];
const voice = (id, name, server, people, limit = 0, more = {}) => ({ id, name, type: 2, guild_id: server, position: Number(id), bitrate: 64000, user_limit: limit, voice_states: people, ...more });
const channels = [
  voice("10", "General", "7", [person(1, "Me"), ...NAMES.slice(0, friends).map((name, index) => person(index + 2, name))]),
  voice("11", "Gaming", "7", [person(20, "Stelios"), person(21, "Vasiliki")]),
  voice("12", "Full house", "7", [person(22, "Thanasis"), person(23, "Zoe")], 2),
  voice("13", "Only for others", "7", [], 0, { closed: true }),
  { id: "14", name: "chat", type: 0, guild_id: "7" },
  voice("30", "Lounge", "8", []),
];
const now = {
  channel: channels[0],
  own: { mute: false, deaf: false },
  refuse: {}, late: {}, talk: true, scopes: ["rpc", "identify"],
};
const find = ({ channel_id: id }) => channels.find((channel) => channel.id === id) ?? refuse(4005);
const refuse = (code) => { throw code; };
/** As Discord does it: not out of another channel without `force`, and into a full one it says yes, and nothing happens. */
function select({ channel_id: id, force }) {
  const to = id === null ? null : find({ channel_id: id });
  if (to && now.channel && now.channel !== to && !force) refuse(5003);
  if (to?.closed) refuse(4006);
  if (to?.type === 0) refuse(4005);
  if (to?.user_limit && to.voice_states.length >= to.user_limit) return to;
  if (now.channel) now.channel.voice_states = now.channel.voice_states.filter(({ user }) => user.id !== me.id);
  to?.voice_states.unshift(person(1, "Me"));
  now.channel = to;
  setTimeout(() => tell("VOICE_CHANNEL_SELECT", { channel_id: to?.id ?? null, guild_id: to?.guild_id ?? null }), 150);
  return to;
}
const asked = [], links = new Set();
const answers = {
  AUTHORIZE: ({ scopes }) => { now.scopes = scopes; return { code: "yes" }; },
  AUTHENTICATE: () => ({ user: me, scopes: now.scopes, expires: "2100-01-01T00:00:00.000Z", application: { id: "1", name: "pretend" } }),
  GET_VOICE_SETTINGS: () => ({ ...now.own, input: { device_id: "default" }, output: { device_id: "default" } }),
  GET_SELECTED_VOICE_CHANNEL: () => now.channel,
  GET_GUILD: ({ guild_id: id }) => servers.find((server) => server.id === id) ?? refuse(4003),
  GET_GUILDS: () => ({ guilds: servers }),
  GET_CHANNELS: ({ guild_id: server }) => ({ channels: channels.filter(({ guild_id: id }) => id === server).map(({ id, name, type }) => ({ id, name, type })) }),
  GET_CHANNEL: find,
  SELECT_VOICE_CHANNEL: select,
  SET_VOICE_SETTINGS: (given) => Object.assign(now.own, given),
  SET_USER_VOICE_SETTINGS: ({ user_id: id, ...given }) => {
    Object.assign(now.channel?.voice_states.find(({ user }) => user.id === id) ?? {}, given);
    return { user_id: id, ...given };
  },
};

function frame(kind, what) {
  const body = Buffer.from(typeof what === "string" ? what : JSON.stringify(what)), head = Buffer.alloc(8);
  head.writeUInt32LE(kind, 0);
  head.writeUInt32LE(body.length, 4);
  return Buffer.concat([head, body]);
}
function tell(event, data) {
  for (const link of links) if (link.wants.has(event)) link.pipe.write(frame(FRAME, { cmd: "DISPATCH", evt: event, data }));
}
async function hear(link, kind, text) {
  if (kind === PING) return link.pipe.write(frame(PONG, text));
  if (kind === CLOSE) return link.pipe.end();
  const question = JSON.parse(text);
  if (kind === HANDSHAKE) {
    asked.push({ at: Date.now(), cmd: "HANDSHAKE" });
    return link.pipe.write(frame(FRAME, { cmd: "DISPATCH", evt: "READY", data: { v: 1, config: {}, user: me } }));
  }
  const { cmd, nonce, args = {}, evt } = question;
  // Never the key itself.
  asked.push({ at: Date.now(), cmd, evt, args: cmd === "AUTHENTICATE" ? undefined : args });
  if (now.late[cmd]) await new Promise((later) => setTimeout(later, now.late[cmd]));
  if (now.refuse[cmd] > 0) {
    now.refuse[cmd]--;
    return link.pipe.write(frame(FRAME, { cmd, nonce, evt: "ERROR", data: { code: 4006, message: "Not permitted" } }));
  }
  let data;
  try {
    if (evt === "NOTIFICATION_CREATE" && !now.scopes.includes("rpc.notifications.read")) refuse(4006);
    data = cmd in answers ? answers[cmd](args) : { evt };
  } catch (code) {
    return link.pipe.write(frame(FRAME, { cmd, nonce, evt: "ERROR", data: { code, message: "No" } }));
  }
  if (cmd === "SUBSCRIBE") link.wants.add(evt);
  if (cmd === "UNSUBSCRIBE") link.wants.delete(evt);
  link.pipe.write(frame(FRAME, { cmd, nonce, evt: null, data }));
  if (cmd === "SET_VOICE_SETTINGS") tell("VOICE_SETTINGS_UPDATE", answers.GET_VOICE_SETTINGS());
}
createPipe((pipe) => {
  const link = { pipe, wants: new Set() };
  links.add(link);
  let rest = Buffer.alloc(0);
  pipe.on("data", (bytes) => {
    rest = Buffer.concat([rest, bytes]);
    while (rest.length >= 8 && rest.length >= 8 + rest.readUInt32LE(4)) {
      const end = 8 + rest.readUInt32LE(4), kind = rest.readUInt32LE(0), text = rest.toString("utf8", 8, end);
      rest = rest.subarray(end);
      void hear(link, kind, text);
    }
  });
  pipe.on("error", () => {});
  pipe.on("close", () => links.delete(link));
}).listen(`\\\\.\\pipe\\pretend-discord-${number}`, () => console.log(`A Discord with ${friends} friends listens on pretend-discord-${number}, and on port ${port}.`));

/** People talk for a second or two, and are quiet for as long. */
function chat({ user: { id } }) {
  const next = (speaks) => setTimeout(() => {
    if (now.talk && now.channel?.voice_states.some(({ user }) => user.id === id)) tell(speaks ? "SPEAKING_START" : "SPEAKING_STOP", { channel_id: now.channel.id, user_id: id });
    next(!speaks);
  }, 300 + Math.random() * 2000);
  next(true);
}
channels.flatMap(({ voice_states: all }) => all ?? []).filter(({ user }) => user.id !== me.id).forEach(chat);
setInterval(() => tell("VOICE_CONNECTION_STATUS", { state: "VOICE_CONNECTED", hostname: "", pings: [], average_ping: 24, last_ping: 20 + Math.round(Math.random() * 9) }), 5000);

createWebsite(async (request, response) => {
  let body = "";
  for await (const part of request) body += part;
  const say = (what) => response.writeHead(200, { "Content-Type": "application/json" }).end(JSON.stringify(what));
  if (request.url === "/asked") return say(asked);
  if (request.url === "/say") {
    const { event, data } = JSON.parse(body);
    const at = Date.now();
    tell(event, data);
    return say({ at });
  }
  if (request.url === "/write") {
    const { who = "Maria", words = "έρχεσαι;" } = JSON.parse(body || "{}");
    const at = Date.now();
    tell("NOTIFICATION_CREATE", { channel_id: "14", title: `${who} (#chat)`, body: words, icon_url: "", message: { id: String(at), content: words, author: user(3, who) } });
    return say({ at });
  }
  if (request.url === "/set") {
    const given = JSON.parse(body);
    Object.assign(now, given);
    if ("channel" in given) tell("VOICE_CHANNEL_SELECT", { channel_id: now.channel?.id ?? null, guild_id: now.channel?.guild_id ?? null });
    return say({});
  }
  asked.push({ at: Date.now(), cmd: "TOKEN", kind: new URLSearchParams(body).get("grant_type") });
  say({ access_token: "made-up-access", refresh_token: "made-up-refresh", expires_in: 604_800, scope: now.scopes.join(" "), token_type: "Bearer" });
}).listen(port, "127.0.0.1");
