// A vault in memory with made-up logins, for working on the page in a plain browser (`npx vite`). Loaded only by a development build (api.ts).
import type { ActivityEvent, AliasInfo, DeletedEntry, SshAgentStatus, EmergencyAccess, EmergencyRequest, Invitation, Joining, News, SpaceInfo, FieldInfo, LeakRecord, PasswordsApi, SentLink, VaultDevice, VaultStatus, Summary, Strength } from "./api";
export function previewApi(): PasswordsApi {
  let status: VaultStatus = new URLSearchParams(location.search).has("new-vault") ? "new" : "locked";
  let websiteIcons = true;
  let browserFilling = true;
  // Stand-ins for fetched icons: a coloured mark per site.
  const mark = (color: string, text: string) =>
    `data:image/svg+xml;base64,${btoa(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect width="32" height="32" rx="7" fill="${color}"/><text x="16" y="22" font-family="Segoe UI,sans-serif" font-size="16" font-weight="700" fill="#fff" text-anchor="middle">${text}</text></svg>`)}`;
  const previewIcons: Record<string, string> = {
    "github.com": mark("#1f2328", "Gh"),
    "account.riotgames.com": mark("#eb0029", "R"),
    "store.steampowered.com": mark("#1b2838", "S"),
    "netflix.com": mark("#e50914", "N"),
    "discord.com": mark("#5865f2", "D"),
    "accounts.google.com": mark("#4285f4", "G"),
    "spotify.com": mark("#1db954", "S"),
  };
  const now = Math.floor(Date.now() / 1000);
  const passwords = new Map<string, string>([
    ["1", "k8#Vq2!zLp9wRt"],
    ["2", "hunter2"],
    ["3", "hunter2"],
    ["4", "Correct-Horse-Battery-Staple-42"],
    ["5", "Netflix-and-2024"],
    ["6", "q7!Lm2#Vx9@Rt4$w"],
    ["7", "Gz8#nQ2!pW5&kR9m"],
    ["8", "spotify-music-1"],
    ["9", "admin"],
    ["10", "hunter2"],
  ]);
  type Bare = Omit<Summary, "passwordSince" | "kind" | "fields" | "tags" | "card" | "guarded" | "settled" | "files" | "vault" | "changedBy" | "leftOut">;
  const made: Bare[] = [
    { id: "1", title: "GitHub", username: "thomas@example.com", urls: ["https://github.com/login"], apps: [], notes: "", favorite: true, folder: "Work", updatedAt: now - 3600, hasPassword: true, strength: "strong", reused: false, historyCount: 2, hasTotp: true, passkeys: [{ credentialId: "pk1", rpId: "github.com", userName: "thomas", userDisplayName: "Thomas", createdAt: now - 86400 * 4 }] },
    { id: "2", title: "Old forum", username: "tommy", urls: ["https://forum.example.org"], apps: [], notes: "", favorite: false, folder: "", updatedAt: now - 86400 * 40, hasPassword: true, strength: "weak", reused: true, historyCount: 0, hasTotp: false, passkeys: [] },
    { id: "3", title: "Riot Games", username: "tommy_gg", urls: ["https://account.riotgames.com"], apps: [{ exe: "riotclientux.exe", name: "Riot Client" }], notes: "", favorite: true, folder: "Games", updatedAt: now - 86400 * 3, hasPassword: true, strength: "weak", reused: true, historyCount: 1, hasTotp: false, passkeys: [] },
    { id: "4", title: "Steam", username: "thomas_steam", urls: ["https://store.steampowered.com"], apps: [{ exe: "steam.exe", name: "Steam" }], notes: "Steam Guard on phone", favorite: false, folder: "Games", updatedAt: now - 86400 * 10, hasPassword: true, strength: "strong", reused: false, historyCount: 0, hasTotp: false, passkeys: [] },
    { id: "5", title: "netflix.com", username: "family@example.com", urls: ["https://www.netflix.com/login"], apps: [], notes: "", favorite: false, folder: "", updatedAt: now - 86400 * 2, hasPassword: true, strength: "fair", reused: false, historyCount: 0, hasTotp: false, passkeys: [] },
    { id: "6", title: "Discord", username: "thomas#0001", urls: ["https://discord.com/login"], apps: [], notes: "", favorite: false, folder: "", updatedAt: now - 86400 * 5, hasPassword: true, strength: "strong", reused: false, historyCount: 0, hasTotp: false, passkeys: [] },
    { id: "7", title: "Google", username: "thomas@gmail.example", urls: ["https://accounts.google.com"], apps: [], notes: "", favorite: false, folder: "", updatedAt: now - 86400 * 8, hasPassword: true, strength: "strong", reused: false, historyCount: 0, hasTotp: false, passkeys: [] },
    { id: "8", title: "Spotify", username: "thomas", urls: ["https://spotify.com"], apps: [], notes: "", favorite: false, folder: "", updatedAt: now - 86400 * 20, hasPassword: true, strength: "fair", reused: false, historyCount: 0, hasTotp: false, passkeys: [] },
    { id: "9", title: "192.168.1.1", username: "admin", urls: ["http://192.168.1.1"], apps: [], notes: "", favorite: false, folder: "", updatedAt: now - 86400 * 60, hasPassword: true, strength: "weak", reused: false, historyCount: 0, hasTotp: false, passkeys: [] },
    { id: "10", title: "account.cosmote.gr", username: "6900000000", urls: ["https://account.cosmote.gr"], apps: [], notes: "", favorite: false, folder: "", updatedAt: now - 86400 * 12, hasPassword: true, strength: "fair", reused: true, historyCount: 0, hasTotp: false, passkeys: [] },
  ];
  /** The secret fields' values, by "id:field": as in the app, the list never has them. */
  const secrets = new Map<string, string>();
  const field = (id: string, value: string, name = ""): FieldInfo => ({ id, name, value, hidden: false });
  const secret = (id: string, name = ""): FieldInfo => ({ id, name, value: null, hidden: true });
  let items: Summary[] = made.map((item, i) => ({
    ...item, kind: "login", card: null, guarded: i === 6, settled: [], files: [], vault: null, changedBy: null, leftOut: false, tags: i === 0 ? ["dev", "2FA on phone"] : i < 4 ? ["games"] : [],
    fields: i === 0 ? [field("f1", "thomas-dev", "Organization"), secret("f2", "Recovery phrase")] : [],
    passwordSince: now - 86400 * [90, 1500, 1500, 30, 200, 5, 60, 400, 900, 1500][i],
  }));
  secrets.set("1:f2", "apple river stone");
  const other = (id: string, kind: string, title: string, fields: FieldInfo[], more: Partial<Summary> = {}): Summary => ({
    id, kind, title, username: "", urls: [], apps: [], notes: "", favorite: false, folder: "", updatedAt: now - 86400 * 6, hasPassword: false, strength: "none",
    reused: false, historyCount: 0, passwordSince: 0, hasTotp: false, passkeys: [], fields, tags: [], card: null, guarded: false, settled: [], files: [], vault: null, changedBy: null, leftOut: false, ...more,
  });
  const month = (ahead: number) => { const at = new Date(); at.setMonth(at.getMonth() + ahead, 1); return `${String(at.getMonth() + 1).padStart(2, "0")}/${at.getFullYear()}`; };
  const cardFields = (holder: string, expiry: string) => [field("card.holder", holder), secret("card.number"), field("card.expiry", expiry), secret("card.cvv")];
  items.push(
    other("20", "card", "Everyday card", cardFields("THOMAS T", month(30)), { card: { brand: "visa", last4: "1111" }, tags: ["bank"], favorite: true, guarded: true }),
    other("21", "card", "Old Mastercard", cardFields("THOMAS T", month(-2)), { card: { brand: "mastercard", last4: "4444" }, tags: ["bank"] }),
    other("22", "note", "Alarm codes", [], { notes: "Front door: 1 2 3 4\nGarage: ask Maria\n\nThe panel locks after three tries.", folder: "Home" }),
    other("23", "identity", "Home", [field("identity.firstName", "Thomas"), field("identity.lastName", "Example"), field("identity.email", "thomas@example.com"), field("identity.street", "Odos 1"), field("identity.city", "Athens"), secret("identity.passport")], { files: [{ id: "file1", name: "passport.png", size: 1_840_000, addedAt: now - 86400 }, { id: "file2", name: "Birth certificate.pdf", size: 412_000, addedAt: now - 86400 * 9 }, { id: "file3", name: "old photo.jpg", size: 96_000, addedAt: now - 86400 * 30 }] }),
    other("27", "wifi", "Flat Wi-Fi", [field("wifi.name", "Flat 3B"), secret("wifi.password")], { vault: "flat", changedBy: "Maria", updatedAt: now - 86400 * 2 }),
    other("28", "note", "Alarm of the building", [], { vault: "flat", notes: "4 7 1 1, then the key", tags: ["home"] }),
    other("29", "login", "Streaming", [], { vault: "team", changedBy: "Nikos", username: "team@example.com", hasPassword: true, strength: "strong", urls: ["https://video.example"], passwordSince: now - 86400 * 40 }),
    other("26", "sshKey", "GitHub key", [field("sshKey.public", "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJ0nOtARealKeyJustAnExampleOfHowLongOneIs thomas@example.com"), field("sshKey.fingerprint", "SHA256:0k7sExampleOfAFingerprintThatIsNotReal00000"), secret("sshKey.private")], { guarded: true, tags: ["dev"] }),
    other("24", "wifi", "Home Wi-Fi", [field("wifi.name", "MYLE-5G"), secret("wifi.password"), field("wifi.security", "WPA")], { folder: "Home" }),
    other("25", "license", "WinRAR", [secret("license.key"), field("license.version", "7.x"), field("license.email", "thomas@example.com"), field("license.bought", "2024-03-05")], { urls: ["https://www.win-rar.com"] }),
  );
  for (const [key, value] of [["20:card.number", "4111111111111111"], ["20:card.cvv", "123"], ["21:card.number", "5555555555554444"], ["21:card.cvv", "321"], ["23:identity.passport", "AB1234567"], ["24:wifi.password", "maple-river-42"], ["25:license.key", "ABCDE-12345-FGHIJ-67890"]]) secrets.set(key, value);
  let trash: { entry: Summary; at: number }[] = [];
  let kept: string | null = null;
  let clipboardSeconds = 30;
  let backupReminderDays = 90;
  let lastBackupAt = 0;
  let autoLockMinutes = 5;
  let neverSites = ["shop.example", "news.example.org"];
  const query = new URLSearchParams(location.search);
  // ?logins=3000: a long list.
  for (let i = 0; i < Number(query.get("logins") ?? 0); i++) {
    items.push({ ...items[i % 10], id: `many-${i}`, title: `Site ${i + 1}`, username: `user${i}@example.com`, favorite: false, folder: ["", "Work", "Games"][i % 3], strength: "strong", reused: false });
  }
  let keepActivity = true;
  let weeklyLeakCheck = false;
  let leakRecord: LeakRecord | null = null;
  /** Guarded entries confirmed just now, and until when. */
  const confirmed = new Map<string, number>();
  const guard = (id: string) => {
    if (items.find((i) => i.id === id)?.guarded && (confirmed.get(id) ?? 0) < Date.now()) throw new Error("confirmFirst");
  };
  const secretNotes = new Map<string, string>();
  let done: ActivityEvent[] = [
    { at: now - 1800, what: "filled", id: "1", title: "GitHub", field: "password", place: "github.com" },
    { at: now - 1795, what: "filled", id: "1", title: "GitHub", field: "totp", place: "github.com" },
    { at: now - 5400, what: "copied", id: "20", title: "Everyday card", field: "card.number", place: "" },
    { at: now - 90_000, what: "filled", id: "3", title: "Riot Games", field: "password", place: "RiotClientUx" },
    { at: now - 91_000, what: "signedIn", id: "1", title: "GitHub", field: "", place: "github.com" },
    { at: now - 86400 * 4, what: "deleted", id: "gone", title: "Old shop", field: "", place: "" },
    { at: now - 86400 * 4 - 60, what: "exported", id: "", title: "An encrypted backup", field: "", place: "" },
  ];
  const note = (what: ActivityEvent["what"], id: string, field = "") => {
    const entry = items.find((i) => i.id === id);
    if (keepActivity && entry) done = [{ at: Math.floor(Date.now() / 1000), what, id, title: entry.title, field: entry.fields.find((f) => f.id === field)?.name || field, place: "" }, ...done];
  };
  let devices: VaultDevice[] = [
    { id: "d1", name: "THOMAS-PC", system: "Windows", version: "13.3.0", seen: now, this: true, removedAt: null },
    { id: "d2", name: "iPhone", system: "iPhone", version: "13.3.0", seen: now - 7200, this: false, removedAt: null },
    { id: "d3", name: "OLD-LAPTOP", system: "Windows", version: "13.3.0", seen: now - 86400 * 50, this: false, removedAt: now - 86400 * 2 },
  ];
  const iso = (seconds: number) => new Date((now + seconds) * 1000).toISOString();
  let links: SentLink[] = [
    { id: "l1", title: "Netflix", password: false, opensLeft: 2, opened: 1, openedAt: iso(-1800), wrong: 0, createdAt: iso(-7200), expiresAt: iso(79_200) },
    { id: "l2", title: "Alarm code", password: true, opensLeft: 1, opened: 0, openedAt: null, wrong: 2, createdAt: iso(-90_000), expiresAt: iso(400_000) },
    { id: "l3", title: "Home Wi-Fi", password: false, opensLeft: 0, opened: 1, openedAt: iso(-170_000), wrong: 0, createdAt: iso(-172_800), expiresAt: iso(-86_400) },
  ];
  let aliasService: AliasInfo | null = null;
  // Shared vaults: one of the user's own, one they may only look at; an invitation answers by itself after a few seconds.
  const WORDS = "copper lantern orbit maple tunnel frost";
  const person = (id: string, name: string, role: "owner" | "edit" | "view", days: number) => ({ id, name, role, since: now - 86400 * days, you: id === "me" });
  let spaces: SpaceInfo[] = query.has("no-shared") ? [] : [
    { id: "flat", name: "Flat 3B", role: "owner", members: [person("me", "Thomas", "owner", 40), person("m", "Maria", "edit", 39), person("k", "Kostas", "view", 3)], entries: 0, waiting: 0, gone: false, trouble: null },
    { id: "team", name: "Football team", role: "view", members: [person("n", "Nikos", "owner", 200), person("me", "Thomas", "view", 12)], entries: 0, waiting: 0, gone: query.has("shared-gone"), trouble: null },
  ];
  let invited: Invitation[] = [];
  let joining: Joining[] = [];
  // Emergency access: one contact who asked (`?asked`) or not, one the user may ask (open with `?opened`).
  const inDays = (days: number) => new Date(Date.now() + days * 86_400_000).toISOString();
  let access: EmergencyAccess[] = query.has("no-contacts") ? [] : [
    { id: "a1", name: "Maria", mine: true, days: 7, state: query.has("asked") ? "asked" : "ready", askedAt: query.has("asked") ? inDays(-1) : null, opensAt: query.has("asked") ? inDays(6) : null, copyAt: inDays(-0.1) },
    { id: "a2", name: "Dad", mine: false, days: 14, state: query.has("opened") ? "open" : "ready", askedAt: null, opensAt: query.has("opened") ? inDays(-1) : null, copyAt: inDays(-1) },
  ];
  const waitingFor = (): EmergencyRequest[] => access.filter((each) => each.mine && each.state === "asked").map(({ id, opensAt }) => ({ id, opensAt }));
  let requestsHeard: ((requests: EmergencyRequest[]) => void) | null = null;
  let newsHeard: ((news: News[]) => void) | null = null;
  let ssh: SshAgentStatus = { on: false, listening: false, taken: false, windowsAgent: false, windowsSsh: true, git: { ready: false, other: null } };
  let progress: ((done: number, total: number) => void) | null = null;
  const wait = (ms = 250) => new Promise((resolve) => setTimeout(resolve, ms));
  const rate = (p: string): Strength => (!p ? "none" : p.length < 10 ? "weak" : p.length < 16 ? "fair" : "strong");
  return {
    async status() {
      const mishap = query.has("restored") ? ({ kind: "restored", at: now - 7200 } as const) : query.has("lost") ? ({ kind: "lost" } as const) : null;
      return { status, autoLockMinutes, damaged: 0, websiteIcons, clipboardSeconds, backupReminderDays, lastBackupAt, keepActivity, weeklyLeakCheck, mishap, hasContacts: access.some((each) => each.mine) };
    },
    async create() {
      await wait(600);
      status = "unlocked";
      return "7Q2M-9KXA-4TZB-EH3R-W8NP-6DFC-JY1V-5SGK-0MQT-2BXW-HR7E-9PZC-4A";
    },
    async unlock(master) {
      await wait(500);
      if (master !== "preview") throw new Error("Wrong master password. (Type “preview” here.)");
      status = "unlocked";
    },
    async recover() {
      await wait(500);
      status = "unlocked";
    },
    async changeMaster() {
      await wait(500);
    },
    async lock() {
      status = "locked";
    },
    async touch() {},
    async setAutoLock(minutes) {
      autoLockMinutes = minutes;
    },
    async setClipboardSeconds(seconds) {
      clipboardSeconds = seconds;
    },
    async setBackupReminder(days) {
      backupReminderDays = days;
    },
    async recoveryNew(master) {
      await wait(500);
      if (master !== "preview") throw new Error("Wrong master password. (Type “preview” here.)");
      return "3KTM-9KXA-4TZB-EH3R-W8NP-6DFC-JY1V-5SGK-0MQT-2BXW-HR7E-9PZC-7Q";
    },
    async recoveryUse() {},
    async recoverySave() {
      return true;
    },
    async draftKeep(draft) {
      kept = draft;
    },
    async draft() {
      return kept;
    },
    async icons(skip) {
      await wait(300);
      return websiteIcons ? Object.fromEntries(Object.entries(previewIcons).filter(([host]) => !skip.includes(host))) : {};
    },
    async setWebsiteIcons(on) {
      websiteIcons = on;
    },
    async onIcon() {
      return () => {};
    },
    async list() {
      return items.map((i) => ({ ...i }));
    },
    async reveal(id, field) {
      guard(id);
      note("shown", id, field ?? "password");
      if (field === "notes") return secretNotes.get(id) ?? "";
      return (field ? secrets.get(`${id}:${field}`) : passwords.get(id)) ?? "";
    },
    async wifiQr() {
      // Not a real code: squares that look like one.
      const size = 29;
      const eye = (x: number, y: number) => `M${x} ${y}h7v7h-7zM${x + 1} ${y + 1}v5h5v-5zM${x + 2} ${y + 2}h3v3h-3z`;
      let path = eye(0, 0) + eye(22, 0) + eye(0, 22);
      for (let y = 0; y < size; y++) for (let x = 0; x < size; x++) if ((x > 7 || (y > 7 && y < 21)) && (x < 21 || y > 7) && (x * 7 + y * 13 + x * y) % 5 < 2) path += `M${x} ${y}h1v1h-1z`;
      return { size, path };
    },
    async history(id) {
      guard(id);
      return id === "1" ? [{ password: "old-github-pass", changedAt: now - 86400 * 90 }] : [];
    },
    async copy(id, field) {
      guard(id);
      if (field !== "username") note("copied", id, field);
    },
    async totp(id) {
      guard(id);
      // A stand-in that changes like a real one.
      const now = Math.floor(Date.now() / 1000);
      const step = Math.floor(now / 30);
      return { code: String((step * 7919) % 1_000_000).padStart(6, "0"), period: 30, remaining: 30 - (now % 30) };
    },
    async totpCheck(text) {
      if (!/^otpauth:\/\/totp\//i.test(text.trim()) && !/^[a-z2-7\s=-]{16,}$/i.test(text.trim())) {
        throw new Error("That is not a 2FA key: use the key the site shows (letters A–Z and digits 2–7) or its otpauth:// link.");
      }
      return { issuer: "", account: "", digits: 6, period: 30, algorithm: "SHA1" };
    },
    async totpScanClipboard() {
      await wait(300);
      return "otpauth://totp/GitHub:thomas?secret=HXDMVJECJJWSRB3HWIZR4IFUGFTMXBOZ&issuer=GitHub";
    },
    async totpScanFile() {
      return null;
    },
    async passkeyDelete(id, credentialId) {
      items = items.map((i) => (i.id === id ? { ...i, passkeys: i.passkeys.filter((k) => k.credentialId !== credentialId) } : i));
    },
    async verifyPending() {
      return new URLSearchParams(location.search).has("verify") ? { id: 1, site: "github.com" } : null;
    },
    async verifyAnswer(_id, master) {
      await wait(300);
      if (master !== null && master !== "preview") throw new Error("Wrong master password. (Type “preview” here.)");
    },
    async onVerify() {
      return () => {};
    },
    async onVerifyCancelled() {
      return () => {};
    },
    async copyText() {},
    async save(entry) {
      const id = entry.id ?? String(Date.now());
      if (entry.id && entry.guarded === false) guard(id);
      if (entry.password !== undefined) passwords.set(id, entry.password);
      const password = passwords.get(id) ?? "";
      const { totp, fields: sent, tags, notes, guarded, ...rest } = entry;
      const before = items.find((i) => i.id === id);
      const fields = sent?.map((input): FieldInfo => {
        const own = { ...input, id: input.id || crypto.randomUUID() };
        if (own.hidden && own.value !== null) secrets.set(`${id}:${own.id}`, own.value);
        return own.hidden ? { ...own, value: null } : own;
      });
      const number = secrets.get(`${id}:card.number`) ?? "";
      const kind = before?.kind ?? entry.kind ?? "login";
      const asks = guarded ?? before?.guarded ?? false;
      const text = notes ?? before?.notes ?? secretNotes.get(id) ?? "";
      secretNotes.set(id, text);
      const summary: Summary = {
        ...rest,
        id,
        kind,
        guarded: asks,
        settled: before?.settled ?? [],
        files: before?.files ?? [],
        vault: before ? before.vault : (entry.vault ?? null),
        changedBy: null,
        leftOut: entry.leftOut ?? before?.leftOut ?? false,
        notes: asks && text ? null : text,
        // As in the app, an SSH key's own are never edited.
        fields: [...(kind === "sshKey" ? (before?.fields ?? []).filter((had) => had.id.startsWith("sshKey.")) : []), ...(fields ?? before?.fields ?? [])],
        tags: tags ?? before?.tags ?? [],
        card: kind === "card" ? { brand: { 3: "amex", 4: "visa", 5: "mastercard" }[number[0]] ?? "", last4: number.slice(-4) } : null,
        updatedAt: Math.floor(Date.now() / 1000),
        hasPassword: !!password,
        strength: rate(password),
        reused: false,
        historyCount: 0,
        passwordSince: entry.password === undefined && before ? before.passwordSince : Math.floor(Date.now() / 1000),
        hasTotp: totp === undefined ? !!before?.hasTotp : !!totp,
        passkeys: before?.passkeys ?? [],
      };
      items = entry.id ? items.map((i) => (i.id === id ? summary : i)) : [...items, summary];
      note(entry.id ? "changed" : "added", id, entry.password === undefined ? "" : "password");
      return id;
    },
    async removeMany(ids) {
      trash = [...items.filter((i) => ids.includes(i.id)).map((entry) => ({ entry, at: Math.floor(Date.now() / 1000) })), ...trash];
      items = items.filter((i) => !ids.includes(i.id));
      return ids.length;
    },
    async move(ids, folder) {
      items = items.map((i) => (ids.includes(i.id) ? { ...i, folder } : i));
      return ids.length;
    },
    async deleted() {
      return trash.map(({ entry, at }): DeletedEntry => ({ id: entry.id, kind: entry.kind, title: entry.title, username: entry.username, urls: entry.urls, deletedAt: at, goneAt: at + 30 * 86400 }));
    },
    async deletedRestore(ids) {
      items = [...items, ...trash.filter((t) => ids.includes(t.entry.id)).map((t) => t.entry)];
      trash = trash.filter((t) => !ids.includes(t.entry.id));
      return ids.length;
    },
    async deletedForget(ids) {
      const before = trash.length;
      trash = ids ? trash.filter((t) => !ids.includes(t.entry.id)) : [];
      return before - trash.length;
    },
    async shared() {
      return [["2", "3", "10"]];
    },
    async checkLeaks() {
      for (let done = 0; done <= 8; done++) {
        progress?.(done, 8);
        await wait(180);
      }
      const seen = { "2": 17043, "3": 17043, "10": 17043, "9": 42_000_000 };
      leakRecord = { checkedAt: Math.floor(Date.now() / 1000), found: Object.fromEntries(Object.entries(seen).map(([id, count]) => [id, { count, since: items.find((i) => i.id === id)?.passwordSince ?? 0 }])) };
      return leakRecord;
    },
    async leaks() {
      return leakRecord;
    },
    async setWeeklyLeakCheck(on) {
      weeklyLeakCheck = on;
    },
    async onLeaksFound() {
      return () => {};
    },
    async confirm(id, master) {
      // ?no-hello: a PC without Windows Hello.
      if (master === undefined && query.has("no-hello")) return false;
      await wait(400);
      if (master !== undefined && master !== "preview") throw new Error("Wrong master password. (Type “preview” here.)");
      confirmed.set(id, Date.now() + 60_000);
      return true;
    },
    async activity() {
      return [...done];
    },
    async setActivity(on) {
      keepActivity = on;
      if (!on) done = [];
    },
    async activityForget() {
      done = [];
    },
    async devices() {
      await wait(300);
      if (query.has("no-devices")) throw new Error("The list of devices is not set up in the account's database yet.");
      return query.has("signed-out") ? null : devices;
    },
    async deviceRemove(id) {
      devices = devices.map((d) => (d.id === id ? { ...d, removedAt: Math.floor(Date.now() / 1000) } : d));
    },
    async onRemoved() {
      return () => {};
    },
    async shareSend(order) {
      if (order.id) guard(order.id);
      await wait(600);
      if (query.has("no-shares")) throw new Error("Sending by link is not set up in the account's database yet.");
      const link: SentLink = { id: crypto.randomUUID(), title: order.title, password: !!order.password, opensLeft: order.opens, opened: 0, openedAt: null, wrong: 0, createdAt: new Date().toISOString(), expiresAt: new Date(Date.now() + order.hours * 3_600_000).toISOString() };
      links = [link, ...links];
      return link;
    },
    async shares() {
      await wait(300);
      if (query.has("no-shares")) throw new Error("Sending by link is not set up in the account's database yet.");
      return query.has("signed-out") ? null : links;
    },
    async shareCopy() {
      await wait(200);
    },
    async shareEnd(id) {
      links = links.filter((link) => link.id !== id);
    },
    async spaces() {
      return spaces.map((space) => ({ ...space, entries: items.filter((item) => item.vault === space.id).length }));
    },
    async spaceMake(name) {
      await wait(400);
      const id = crypto.randomUUID();
      spaces = [...spaces, { id, name, role: "owner", members: [person("me", "Thomas", "owner", 0)], entries: 0, waiting: 0, gone: false, trouble: null }];
      return id;
    },
    async spaceRename(id, name) {
      await wait(300);
      spaces = spaces.map((space) => (space.id === id ? { ...space, name } : space));
    },
    async spaceLeave(id) {
      await wait(300);
      spaces = spaces.filter((space) => space.id !== id);
      items = items.filter((item) => item.vault !== id);
    },
    async memberOut(id, member) {
      await wait(500);
      spaces = spaces.map((space) => (space.id === id ? { ...space, members: space.members.filter((had) => had.id !== member) } : space));
    },
    async memberRole(id, member, role) {
      await wait(400);
      spaces = spaces.map((space) => (space.id === id ? { ...space, members: space.members.map((had) => (had.id === member ? { ...had, role } : had)) } : space));
    },
    async spaceInvite(id, role) {
      await wait(400);
      const made: Invitation = { id: crypto.randomUUID(), purpose: { kind: "space", id, name: spaces.find((space) => space.id === id)?.name ?? "", role, days: 0 }, code: "MYLE-7K2M9QXTD-4RB8ZWNHC-1VYJ5GPA6", until: now + 172800, answered: null };
      invited = [made, ...invited];
      setTimeout(() => (invited = invited.map((had) => (had.id === made.id ? { ...had, answered: { name: "Eleni", words: WORDS } } : had))), 4000);
      return made;
    },
    async invitations() {
      await wait(150);
      return invited;
    },
    async invitationConfirm(id) {
      await wait(600);
      const done = invited.find((had) => had.id === id);
      invited = invited.filter((had) => had.id !== id);
      if (done) spaces = spaces.map((space) => (space.id === done.purpose.id ? { ...space, members: [...space.members, person(id, "Eleni", done.purpose.role as "edit", 0)] } : space));
    },
    async invitationCancel(id) {
      invited = invited.filter((had) => had.id !== id);
    },
    async invitationLook(code) {
      await wait(400);
      if (!/^MYLE-/i.test(code)) throw new Error("That is not an invitation code. Copy all of it, from MYLE- to its end.");
      return { from: "Eleni", purpose: { kind: "space", id: "eleni", name: "Holiday house", role: "edit", days: 0 } };
    },
    async invitationAccept() {
      await wait(600);
      const waits: Joining = { id: "j1", purpose: { kind: "space", id: "eleni", name: "Holiday house", role: "edit", days: 0 }, owner: { id: "e", name: "Eleni" }, words: WORDS, at: now };
      joining = [waits];
      setTimeout(() => {
        if (!joining.length) return;
        joining = [];
        spaces = [...spaces, { id: "eleni", name: "Holiday house", role: "edit", members: [person("e", "Eleni", "owner", 9), person("me", "Thomas", "edit", 0)], entries: 0, waiting: 0, gone: false, trouble: null }];
        newsHeard?.([{ kind: "joined", name: "Holiday house" }]);
      }, 9000);
      return waits;
    },
    async joinings() {
      return joining;
    },
    async joiningForget(id) {
      joining = joining.filter((had) => had.id !== id);
    },
    async moveVault(ids, to, copy) {
      await wait(400);
      const moved = items.filter((item) => ids.includes(item.id) && item.vault !== to).map((item) => ({ ...item, id: crypto.randomUUID(), vault: to, changedBy: null }));
      items = [...items.filter((item) => copy || !ids.includes(item.id) || item.vault === to), ...moved];
      return moved.length;
    },
    async emergency() {
      await wait(200);
      return access;
    },
    async emergencyReady() {
      return !query.has("no-mail");
    },
    async emergencyInvite(days) {
      await wait(400);
      const made: Invitation = { id: crypto.randomUUID(), purpose: { kind: "emergency", id: crypto.randomUUID(), name: "", role: "", days }, code: "MYLE-3QW8RTY5U-1P0ASDF6G-HJK4ZXCV2", until: now + 172800, answered: null };
      invited = [made, ...invited];
      setTimeout(() => (invited = invited.map((had) => (had.id === made.id ? { ...had, answered: { name: "Eleni", words: WORDS } } : had))), 4000);
      return made;
    },
    async emergencyConfirm(id, _words, master) {
      await wait(500);
      if (master !== "preview") throw new Error("Wrong master password. (Type “preview” here.)");
      const done = invited.find((had) => had.id === id);
      invited = invited.filter((had) => had.id !== id);
      if (done) access = [...access, { id: done.purpose.id, name: "Eleni", mine: true, days: done.purpose.days, state: "ready", askedAt: null, opensAt: null, copyAt: inDays(0) }];
    },
    async emergencyDays(id, days) {
      access = access.map((each) => (each.id === id ? { ...each, days } : each));
    },
    async emergencyAnswer(id, yes) {
      await wait(300);
      access = access.map((each) => (each.id === id ? { ...each, state: yes ? "open" : "ready", opensAt: yes ? inDays(0) : null, askedAt: null } : each));
      requestsHeard?.(waitingFor());
    },
    async emergencyEnd(id) {
      access = access.filter((each) => each.id !== id);
      requestsHeard?.(waitingFor());
    },
    async emergencyAsk(id) {
      await wait(500);
      const opensAt = inDays(access.find((each) => each.id === id)?.days ?? 7);
      access = access.map((each) => (each.id === id ? { ...each, state: "asked", askedAt: inDays(0), opensAt } : each));
      return opensAt;
    },
    async emergencyOpen() {
      await wait(500);
      return { madeAt: now - 30_000, entries: items.filter((item) => !item.vault && item.kind !== "sshKey").slice(0, 9).map((item, i) => ({ ...item, id: String(i), passkeys: [], files: [], guarded: false })) };
    },
    async emergencyClose() {},
    async emergencyValue() {
      return "made-up value 42";
    },
    async emergencyCode() {
      return { code: "492118", period: 30, remaining: 30 - (Math.floor(Date.now() / 1000) % 30) };
    },
    async emergencyCopy() {},
    async emergencyRequests() {
      return waitingFor();
    },
    async onEmergency(handler) {
      requestsHeard = handler;
      return () => (requestsHeard = null);
    },
    async onNews(handler) {
      newsHeard = handler;
      return () => (newsHeard = null);
    },
    async fileAdd(id, name, data) {
      await wait(400);
      const file = { id: crypto.randomUUID(), name, size: Math.floor(data.length * 0.75), addedAt: Math.floor(Date.now() / 1000) };
      items = items.map((i) => (i.id === id ? { ...i, files: [...i.files, file] } : i));
      return file;
    },
    async fileRemove(id, file) {
      items = items.map((i) => (i.id === id ? { ...i, files: i.files.filter((had) => had.id !== file) } : i));
    },
    async filePlaces(id) {
      return (items.find((i) => i.id === id)?.files ?? []).map((file) => ({ id: file.id, here: file.id !== "file3", inAccount: file.id !== "file2" }));
    },
    async fileShow(id, file) {
      guard(id);
      await wait(300);
      return { name: items.find((i) => i.id === id)?.files.find((f) => f.id === file)?.name ?? "", source: mark("#4a6fa5", "ID") };
    },
    async fileSave(id) {
      guard(id);
      await wait(300);
      return "C:\\Users\\You\\Downloads\\passport.png";
    },
    async sshMake(title, comment) {
      await wait(300);
      const id = crypto.randomUUID();
      items = [...items, other(id, "sshKey", title.trim(), [field("sshKey.public", `ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIMadeUpForThePreviewOfThePageOnly0000000000 ${comment || title}`), field("sshKey.fingerprint", "SHA256:madeUpForThePreviewOfThePageOnly0000000000"), secret("sshKey.private")], { guarded: true })];
      secrets.set(`${id}:sshKey.private`, "-----BEGIN OPENSSH PRIVATE KEY-----\nmade up for the preview\n-----END OPENSSH PRIVATE KEY-----");
      return id;
    },
    async sshImport(title, text, passphrase) {
      if (!text.includes("OPENSSH PRIVATE KEY")) throw new Error("This is not an SSH private key.");
      if (text.includes("locked") && !passphrase) throw new Error("needsPassphrase");
      return this.sshMake(title, "");
    },
    async sshAgent() {
      await wait(200);
      return ssh;
    },
    async sshAgentSet(on) {
      await wait(300);
      const taken = query.has("agent-taken");
      return (ssh = { ...ssh, on, listening: on && !taken, taken: on && taken, windowsAgent: taken });
    },
    async sshGit(on) {
      await wait(300);
      return (ssh = { ...ssh, git: { ready: on, other: null } });
    },
    async username() {
      const words = ["olive", "canyon", "silver", "maple", "rocket", "harbor", "pixel", "meadow"];
      const pick = () => words[Math.floor(Math.random() * words.length)];
      return `${pick()}${pick()}${10 + Math.floor(Math.random() * 90)}`;
    },
    async aliasInfo() {
      return aliasService;
    },
    async aliasConnect(service, key) {
      await wait(700);
      if (key.trim() === "wrong") throw new Error(`${service === "addy" ? "addy.io" : "SimpleLogin"} does not take that API key. Make a new one there and paste it here.`);
      return (aliasService = service === "addy" ? { service, domain: "ana.anonaddy.com", domains: ["ana.anonaddy.com", "anonaddy.me"] } : { service, domain: "", domains: [] });
    },
    async aliasDomain(domain) {
      return (aliasService = { ...aliasService!, domain });
    },
    async aliasForget() {
      aliasService = null;
    },
    async aliasMake(site) {
      await wait(600);
      return `${(site || "new").split(".")[0]}.${Math.random().toString(36).slice(2, 7)}@${aliasService?.domain || "slmail.me"}`;
    },
    async settle(id, what, settled) {
      items = items.map((i) => (i.id === id ? { ...i, settled: settled ? [...i.settled, what] : i.settled.filter((had) => had !== what) } : i));
    },
    async changeAddress(url) {
      await wait(500);
      return url.includes("github.com") ? "https://github.com/.well-known/change-password" : null;
    },
    async onLeaksProgress(handler) {
      progress = handler;
      return () => (progress = null);
    },
    async generate(o) {
      if (o.kind === "passphrase") {
        const sample = ["river", "copper", "lantern", "orbit", "maple", "quartz", "harbor", "velvet", "summit", "pebble", "meadow", "falcon"];
        const pick = () => sample[crypto.getRandomValues(new Uint32Array(1))[0] % sample.length];
        const count = Math.min(12, Math.max(3, o.words ?? 5));
        const digitAt = o.number ? crypto.getRandomValues(new Uint32Array(1))[0] % count : -1;
        return Array.from({ length: count }, (_, i) => {
          const word = pick();
          const shown = o.capitalize ? word[0].toUpperCase() + word.slice(1) : word;
          return i === digitAt ? `${shown}${crypto.getRandomValues(new Uint32Array(1))[0] % 10}` : shown;
        }).join(o.separator ?? "-");
      }
      const sets = [o.lower && "abcdefghjkmnpqrstuvwxyz", o.upper && "ABCDEFGHJKLMNPQRSTUVWXYZ", o.digits && "23456789", o.symbols && "!@#$%^&*-_=+?"].filter(Boolean).join("");
      return Array.from(crypto.getRandomValues(new Uint32Array(o.length)), (n) => sets[n % sets.length]).join("");
    },
    async strength(password) {
      return rate(password);
    },
    async importPick() {
      return { path: "C:\\Users\\You\\Downloads\\Chrome Passwords.csv", backup: false, count: 42, logins: 38, sample: [["reddit.com", "me"], ["Netflix", "me@example.com"]], withTotp: 6, withPasskeys: 2, withHistory: 11, leftOut: ["1 SSH key"] };
    },
    async importFile() {
      await wait(400);
      return { added: 30, completed: 6, same: 6 };
    },
    async deleteAll(_master, withPasskeys) {
      const keep = withPasskeys ? [] : items.filter((i) => i.passkeys.length);
      const deleted = items.length - keep.length;
      items = keep.map((i) => ({ ...i, hasPassword: false }));
      return { deleted, stripped: keep.length, keptWithPasskeys: keep.length, damaged: 0 };
    },
    async exportApple() {
      return true;
    },
    async exportCsv(master) {
      await wait(400);
      if (master !== "preview") throw new Error("Wrong master password. (Type “preview” here.)");
      return "C:\\Users\\You\\Documents\\passwords.csv";
    },
    async exportCsvDelete() {},
    async exportBackup(_password, _master, withFiles) {
      await wait(400);
      lastBackupAt = Math.floor(Date.now() / 1000);
      return { path: "C:\\Users\\You\\Documents\\passwords.myle-vault", filesMissing: withFiles && query.has("files-away") ? 1 : 0 };
    },
    async sync() {
      await wait(300);
      return { state: "signedOut" };
    },
    async useAccountVault() {},
    async helloStatus() {
      return { available: true, enabled: status === "locked" };
    },
    async helloEnable() {
      await wait(500);
    },
    async helloDisable() {},
    async helloUnlock() {
      await wait(700);
      status = "unlocked";
    },
    async browserGet() {
      const seconds = Math.floor(Date.now() / 1000);
      const connected = new URLSearchParams(location.search).has("browser-connected");
      return {
        enabled: browserFilling,
        extensionDir: "C:\\Users\\You\\AppData\\Local\\ThomasThanos\\MakeYourLifeEasier\\extension",
        registrationError: null,
        lastContact: connected
          ? { browser: "Edge", at: seconds - 95, copy: new URLSearchParams(location.search).has("folder-copy") ? "folder" : "store" }
          : null,
        installedBrowsers: [
          { name: "Chrome", family: "chromium", extensionInstalled: connected, contact: connected ? { browser: "Chrome", at: seconds - 7200, copy: "folder", version: "11.1.1" } : null },
          { name: "Edge", family: "chromium", extensionInstalled: connected, contact: connected ? { browser: "Edge", at: seconds - 95, copy: "store", version: "12.0.0" } : null },
          { name: "Brave", family: "chromium", extensionInstalled: false, contact: null },
          { name: "Firefox", family: "firefox", extensionInstalled: connected, contact: null },
        ],
        lastRefusal: null,
        vault: status,
        now: seconds,
        bundledVersion: "12.0.0",
        serverListening: !new URLSearchParams(location.search).has("not-listening"),
        serverError: new URLSearchParams(location.search).has("not-listening") ? "Access is denied. (os error 5)" : null,
        lastServedAt: connected ? Date.now() - 95_000 : null,
        elevated: new URLSearchParams(location.search).has("elevated"),
      };
    },
    async browserSet(enabled) {
      browserFilling = enabled;
    },
    async browserRepair() {
      await wait(400);
    },
    async openExtensionDir() {},
    async browserOpenStore() {},
    async never() {
      if (status !== "unlocked") throw new Error("The vault is locked.");
      return [...neverSites];
    },
    async neverRemove(site) {
      neverSites = neverSites.filter((had) => had !== site);
    },
    async generatorOptions() {
      return null;
    },
    async keepGenerator() {},
    async onBrowserContact() {
      return () => {};
    },
    async windowsHotkey() {
      return "Ctrl+Shift+L";
    },
    async windowsFill() {
      await wait(300);
    },
    async windowsMatches() {
      return new URLSearchParams(location.search).has("windows-linked") ? [{ id: "3", exact: true }, { id: "4", exact: false }] : [];
    },
    async windowsLink() {},
    async pickProgram() {
      return "C:\\Riot Games\\Riot Client\\RiotClientServices.exe";
    },
    async onChanged() {
      return () => {};
    },
    async onLocked() {
      return () => {};
    },
    async onLocking(handler) {
      // ?locking: the notice, a moment after the page opens.
      if (query.has("locking")) setTimeout(() => handler(30), 3000);
      return () => {};
    },
    async onSynced() {
      return () => {};
    },
    async appHidden() {
      return false;
    },
    async updateCheck() {
      return new URLSearchParams(location.search).has("update")
        ? { version: "1.1.0", notes: "https://github.com/thomasthanos/MYLE/releases", url: "https://downloads.thomast.uk/MYLE-Passwords.apk" }
        : null;
    },
    async updateDownload() {
      await wait(900);
      return "/cache/updates/MYLE-Passwords-9.9.9.apk";
    },
    async updateInstall() {},
    async onUpdateProgress() {
      return () => {};
    },
  };
}
