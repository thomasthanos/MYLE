// The Password Manager page's state. It lives outside the page component so switching pages keeps the open entry and the search.
import { confirm } from "../../../lib/confirm.svelte";
import { ANDROID, DEVICE, MOBILE, QUICK_UNLOCK } from "../../../lib/platform";
import { readFlag, readJson, writeFlag, writeJson } from "../../../lib/storage";
import { toast } from "../../../lib/toast.svelte";
import {
  NOT_CONFIRMED,
  onConfirmFirst,
  passwordsApi as api,
  type AppLink,
  type DeletedEntry,
  type EmergencyRequest,
  type EntryInput,
  type FieldInput,
  type Joining,
  type LeakRecord,
  type Mishap,
  type News,
  type SpaceInfo,
  type Summary,
  type SyncResult,
  type VaultStatus,
} from "./api";
import { errorMessage as message } from "../../../lib/errors";
import { isLogin, kindOf, labelOf } from "./kinds";
export type Filter = "all" | "favorites" | "totp";
/** What fills the page while the vault is open. */
export type Screen = "logins" | "settings" | "check" | "deleted" | "import" | "activity" | "devices" | "sent" | "aliases" | "ssh" | "shared" | "emergency";
/** A login being written, as the app keeps it until it is saved. */
export interface Draft {
  id: string | null;
  kind: string;
  title: string;
  username: string;
  /** null: not touched. */
  password: string | null;
  urls: string[];
  apps: AppLink[];
  /** null: the saved ones, which a guarded entry gives only once asked for. */
  notes: string | null;
  folder: string;
  favorite: boolean;
  totp: string;
  totpRemoved: boolean;
  fields: FieldInput[];
  tags: string[];
  guarded: boolean;
  leftOut?: boolean;
}
/** Says what went wrong; that the user chose not to confirm it is them is only said, not an error. */
export function sayError(error: unknown) {
  const text = message(error);
  if (text === NOT_CONFIRMED) toast.info(text);
  else toast.error(text);
}
/** A guarded entry that asks for the master password. */
export interface ConfirmRequest {
  id: string;
  title: string;
  answer: (confirmed: boolean) => void;
}
/** A password this old is worth a thought. */
const OLD_AFTER = 2 * 365 * 86_400;
/** How long after the last key a login being written is kept. */
const DRAFT_AFTER = 600;
/** The page tells the app the user is there at most this often. */
const TOUCH_EVERY = 5000;
/** An address whose sign-in anyone on the network can read; not a device at home. */
export function isPlainHttp(url: string): boolean {
  if (!/^http:\/\//i.test(url.trim())) return false;
  const host = iconHost(url) ?? "";
  return !/^(localhost|127\.|10\.|192\.168\.|172\.(1[6-9]|2\d|3[01])\.|169\.254\.)/.test(host) && host.includes(".") && !/\.(local|lan|home|internal|test)$/.test(host);
}
/** "30 seconds", "2 minutes". */
export function spanOf(seconds: number): string {
  const [count, unit] = seconds >= 60 ? [Math.round(seconds / 60), "minute"] : [seconds, "second"];
  return `${count} ${unit}${count === 1 ? "" : "s"}`;
}
/** The list's order: by name, or the most recently changed first. */
export type Sort = "name" | "recent";
const SORT_KEY = "myle.passwords.sort";
/** How long a Copy button shows that it worked. */
const COPIED_FOR = 1600;
/** Missing icons are tried again while the vault stays open. */
const ICON_RETRY_AFTER = 5 * 60_000;
/** The words of a search, lowercased: every one has to match somewhere. */
function searchWords(query: string): string[] {
  return query.trim().toLowerCase().split(/\s+/).filter(Boolean);
}
/** Each login's searchable text, made once per login object: a refresh brings new objects, so an edited login is searched afresh. */
const haystacks = new WeakMap<Summary, string>();
function haystackOf(entry: Summary): string {
  let haystack = haystacks.get(entry);
  if (haystack === undefined) {
    haystack = [
      entry.title,
      entry.username,
      entry.folder,
      entry.notes ?? "",
      ...entry.urls,
      ...entry.apps.flatMap((a) => [a.name, a.exe]),
      ...entry.passkeys.flatMap((k) => [k.rpId, k.userName]),
      ...entry.tags,
      ...entry.files.map((file) => file.name),
      ...entry.fields.flatMap((field) => [field.name, field.value ?? ""]),
      ...(isLogin(entry) ? [] : [kindOf(entry.kind).one, entry.card?.brand ?? "", entry.card?.last4 ?? ""]),
    ]
      .join("\n")
      .toLowerCase();
    haystacks.set(entry, haystack);
  }
  return haystack;
}
/** Whether `entry` has every word of the search in one of its fields. */
export function matches(entry: Summary, words: string[]): boolean {
  if (!words.length) return true;
  const haystack = haystackOf(entry);
  return words.every((word) => haystack.includes(word));
}
/* One collator for every comparison: `localeCompare` with options makes a new one each call. */
const titles = new Intl.Collator(undefined, { sensitivity: "base", numeric: true });
const usernames = new Intl.Collator(undefined, { sensitivity: "base" });
const byName = (a: Summary, b: Summary) => titles.compare(a.title, b.title) || usernames.compare(a.username, b.username);
/** Phones: Face ID / fingerprint was offered after an unlock. */
const QUICK_UNLOCK_OFFERED_KEY = "myle.passwords.quickUnlockOffered";
/** How the vault stands with the account, for the sync indicator. */
type SyncView =
  | { kind: "idle" }
  | { kind: "syncing" }
  | { kind: "synced"; at: number; pending: number }
  | { kind: "signedOut" }
  | { kind: "otherVault" }
  | { kind: "error"; message: string };
/** Where the right-hand panel is. */
type Panel =
  | { kind: "none" }
  | { kind: "view"; id: string }
  /** `of`: what a new one is (a login, unless it says). `program`: a new login, linked to the Windows program it is for. */
  | { kind: "edit"; id: string | null; of?: string; program?: AppLink };
/* The host an entry's address is known by, written the way the app writes it (lowercase, no `www.`): the key of its website icon. */
export function iconHost(url: string): string | null {
  try {
    const parsed = new URL(url.includes("://") ? url : `https://${url}`);
    if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return null;
    return parsed.hostname.replace(/\.$/, "").replace(/^(?:www\.)+/, "") || null;
  } catch {
    return null;
  }
}
export interface WindowsTarget {
  exe: string;
  path: string;
  /** It runs as administrator: MYLE cannot type into it. */
  elevated: boolean;
}
class PasswordsState {
  status = $state<VaultStatus | null>(null);
  autoLockMinutes = $state(5);
  entries = $state<Summary[]>([]);
  query = $state("");
  filter = $state<Filter>("all");
  sort = $state<Sort>(readJson<Sort>(SORT_KEY, "name", (v) => v === "name" || v === "recent"));
  /** The Copy button that just worked ("id:field"), for its tick. */
  copied = $state<string | null>(null);
  #copiedTimer: ReturnType<typeof setTimeout> | undefined;
  /** When each shown password hides itself again, by entry id. */
  #revealTimers = new Map<string, ReturnType<typeof setTimeout>>();
  panel = $state<Panel>({ kind: "none" });
  screen = $state<Screen>("logins");
  /** Only this folder's logins; "" those in none, null every one. */
  folder = $state<string | null>(null);
  /** Only what is of this kind (`kinds.ts`), or has this tag; null: whatever it is. */
  kind = $state<string | null>(null);
  tag = $state<string | null>(null);
  /** Only what is in this shared vault; "": the user's own, null: wherever it is. */
  vault = $state<string | null>(null);
  /** The shared vaults the user is in, and the invitations they said yes to and wait on. */
  spaces = $state<SpaceInfo[]>([]);
  joinings = $state<Joining[]>([]);
  /** Somebody asks for the user's passwords: said also while the vault is locked. */
  requests = $state<EmergencyRequest[]>([]);
  /** Someone can ask for them: then an entry can be left out. */
  hasContacts = $state(false);
  /** Choosing several logins, and which. */
  selecting = $state(false);
  selected = $state<string[]>([]);
  /** What was deleted lately, once asked for. */
  deleted = $state<DeletedEntry[] | null>(null);
  /** Leaked passwords by login id, and the password each was found with. */
  leaks = $state<Record<string, { count: number; since: number }>>({});
  leaksCheckedAt = $state<number | null>(null);
  leaksProgress = $state<{ done: number; total: number } | null>(null);
  leaksError = $state<string | null>(null);
  /** MYLE looks for leaks by itself every week. */
  weeklyLeakCheck = $state(false);
  /** What is done with the entries here is written down. */
  keepActivity = $state(true);
  /** The Activity screen shows this entry's alone; null: everything's. */
  activityFor = $state<string | null>(null);
  /** A guarded entry waits for the master password: there is no Windows Hello here (ConfirmEntry.svelte). */
  confirming = $state<ConfirmRequest | null>(null);
  /** This device was taken off the vault from another one. */
  removed = $state(false);
  /** When the vault locks itself unless the user does something (ms); null: not soon. */
  lockingAt = $state<number | null>(null);
  mishap = $state<Mishap | null>(null);
  clipboardSeconds = $state(30);
  backupReminderDays = $state(90);
  lastBackupAt = $state(0);
  /** The login being written, for the editor that comes back to it. */
  #draft: Draft | null = null;
  #draftTimer: ReturnType<typeof setTimeout> | undefined;
  #touchedAt = 0;
  windowsTarget = $state<WindowsTarget | null>(null);
  /** Passwords the user chose to show, by entry id; an entry's fields by "id:field". Forgotten on lock. */
  revealed = $state<Record<string, string>>({});
  busy = $state(false);
  error = $state<string | null>(null);
  sync = $state<SyncView>({ kind: "idle" });
  /** A new vault waits for the account check: it may already have one. */
  checkedAccount = $state(false);
  /** Entries that did not open with the vault key (damaged or changed). */
  damaged = $state(0);
  /** Windows Hello on this PC: set up at all, and opening this vault. */
  hello = $state({ available: false, enabled: false });
  /** Website icons (`data:` URLs) by host, while the vault is open. */
  icons = $state<Record<string, string>>({});
  websiteIcons = $state(true);
  /* Until when opening the page asks Windows Hello by itself: only just after the user came to the page, never when the vault locks while they are on it (by hand, or after a while away). */
  #helloOnOpenUntil = 0;
  /* A website's sign-in waits for the vault (the browser extension asked): the lock screen says so and asks Windows Hello by itself, once. */
  siteWaiting = $state(false);
  helloForSite = $state(false);
  /** Hosts already asked about since the vault opened. */
  #askedIcons = new Map<string, number>();
  #iconRetryTimer: ReturnType<typeof setTimeout> | undefined;
  #iconEpoch = 0;
  #unlistenIcon: (() => void) | null = null;
  #unlisten: (() => void) | null = null;
  #unlistenSync: (() => void) | null = null;
  #unlistenChanged: (() => void) | null = null;
  #unlistenLocking: (() => void) | null = null;
  #unlistenLeaks: (() => void) | null = null;
  #unlistenRemoved: (() => void) | null = null;
  #unlistenNews: (() => void) | null = null;
  #unlistenEmergency: (() => void) | null = null;
  #syncTimer: ReturnType<typeof setTimeout> | undefined;
  #dataEpoch = 0;
  /** Decrypted replies belong to the unlock that requested them. */
  #vaultEpoch = 0;
  #listSequence = 0;
  #loading: { epoch: number; promise: Promise<void> } | null = null;
  /* Sorted once per change of the list or the order, not on every key typed in the search. */
  readonly #sorted = $derived(
    [...this.entries].sort((a, b) =>
      this.sort === "recent"
        ? b.updatedAt - a.updatedAt || byName(a, b)
        : Number(b.favorite) - Number(a.favorite) || byName(a, b),
    ),
  );
  readonly visible = $derived.by(() => {
    const words = searchWords(this.query);
    return this.#sorted.filter((e) => {
      if (this.filter === "favorites" && !e.favorite) return false;
      if (this.filter === "totp" && !e.hasTotp) return false;
      if (this.folder !== null && e.folder !== this.folder) return false;
      if (this.kind !== null && e.kind !== this.kind) return false;
      if (this.vault !== null && (e.vault ?? "") !== this.vault) return false;
      if (this.tag !== null && !e.tags.some((tag) => tag.toLowerCase() === this.tag!.toLowerCase())) return false;
      return matches(e, words);
    });
  });
  readonly counts = $derived({
    all: this.entries.length,
    favorites: this.entries.filter((e) => e.favorite).length,
    totp: this.entries.filter((e) => e.hasTotp).length,
    passkeys: this.entries.reduce((sum, e) => sum + e.passkeys.length, 0),
  });
  /** What the security check has to say, from the list alone (leaks once asked for). */
  readonly findings = $derived.by(() => {
    const now = Date.now() / 1000;
    const leaked = this.entries.filter((e) => this.leakOf(e) > 0);
    const weak = this.entries.filter((e) => e.strength === "weak");
    const reused = this.entries.filter((e) => e.reused);
    return {
      leaked,
      weak,
      reused,
      old: this.entries.filter((e) => e.hasPassword && e.passwordSince > 0 && now - e.passwordSince > OLD_AFTER),
      insecure: this.entries.filter((e) => isLogin(e) && e.urls.some(isPlainHttp)),
      /** Logins with something to change, each once. */
      urgent: new Set([...leaked, ...weak, ...reused].map((e) => e.id)).size,
    };
  });
  /** Days since the last backup when it is time for a new one; Infinity when there never was one. */
  readonly backupDue = $derived.by(() => {
    if (MOBILE || !this.backupReminderDays || !this.entries.length) return null;
    const days = this.lastBackupAt ? Math.floor((Date.now() / 1000 - this.lastBackupAt) / 86_400) : Infinity;
    return days >= this.backupReminderDays ? days : null;
  });
  /** How often this login's password was seen in leaks; 0 for one changed since it was checked. */
  leakOf(entry: Summary): number {
    const leak = this.leaks[entry.id];
    return leak && leak.since === entry.passwordSince ? leak.count : 0;
  }
  setSort(sort: Sort) {
    this.sort = sort;
    writeJson(SORT_KEY, sort);
  }
  /** Back to every login: no search, no filter. */
  clearSearch() {
    this.query = "";
    this.filter = "all";
    this.folder = null;
    this.kind = null;
    this.tag = null;
    this.vault = null;
  }
  spaceOf(entry: { vault: string | null }): SpaceInfo | null {
    return this.spaces.find((space) => space.id === entry.vault) ?? null;
  }
  /** Whether the user may change it: in a shared vault, not everyone may. */
  mayChange(entry: { vault: string | null }): boolean {
    return !entry.vault || (this.spaceOf(entry)?.role ?? "view") !== "view";
  }
  /** The shared vaults the user can put something in. */
  readonly open = $derived(this.spaces.filter((space) => space.role !== "view" && !space.gone));
  /** Reads who shares what, from this device alone. */
  async loadShared() {
    const epoch = this.#vaultEpoch;
    try {
      const [spaces, joinings] = await Promise.all([api.spaces(), api.joinings()]);
      if (epoch !== this.#vaultEpoch) return;
      [this.spaces, this.joinings] = [spaces, joinings];
      if (this.vault && !spaces.some((space) => space.id === this.vault)) this.vault = null;
    } catch {
      // Locked meanwhile: read again when it opens.
    }
  }
  #onNews(news: News[]) {
    for (const item of news) {
      if (item.kind === "joined") toast.success({ title: `“${item.name}” is here now`, detail: "Its entries are in your list, with a mark of their own." });
      else if (item.kind === "contact") toast.success({ title: `You are ${item.name}'s emergency contact now`, detail: "If something happens to them, you can ask for their passwords." });
      else toast.info({ title: `You are no longer in “${item.name}”`, detail: `Its owner took you out, so its copy on this ${DEVICE} is gone.` });
    }
  }
  /** Puts entries in a shared vault, or in the user's own for null. How many went; 0 when the user did not confirm a guarded one. */
  async moveVault(ids: string[], to: string | null, copy: boolean): Promise<number> {
    const guarded = ids.filter((id) => this.entry(id)?.guarded && (this.entry(id)?.vault ?? null) !== to);
    for (const id of guarded) if (!(await this.confirmIt(id))) return 0;
    const count = await api.moveVault(ids, to, copy);
    if (this.panel.kind !== "none" && this.panel.id && !copy && ids.includes(this.panel.id)) this.panel = { kind: "none" };
    this.stopSelecting();
    await this.refresh();
    this.#syncSoon();
    return count;
  }
  readonly folders = $derived([...new Set(this.entries.map((e) => e.folder).filter(Boolean))].sort(titles.compare));
  /** Every tag once, whatever its letters' case. */
  readonly tags = $derived([...new Map(this.entries.flatMap((e) => e.tags ?? []).map((tag) => [tag.toLowerCase(), tag])).values()].sort(titles.compare));
  /** Which kinds the vault holds, and how many of each. */
  readonly kinds = $derived.by(() => {
    const counts = new Map<string, number>();
    for (const entry of this.entries) counts.set(entry.kind, (counts.get(entry.kind) ?? 0) + 1);
    return counts;
  });
  /** What the vault holds, in a word: "logins", until there is anything else in it. */
  readonly things = $derived(this.entries.every(isLogin) ? "logins" : "items");
  /** "1 login", "3 cards", "4 items": what these are. */
  countOf(entries: { kind: string }[]): string {
    const one = entries.every((entry) => entry.kind === entries[0]?.kind) && entries.length ? kindOf(entries[0].kind) : kindOf("");
    return `${entries.length} ${entries.length === 1 ? one.one : one.many}`;
  }
  /** Shows something else, after asking about changes that are not saved. Whether it did. */
  async show(panel: Panel, screen: Screen = "logins"): Promise<boolean> {
    if (!(await this.mayLeave())) return false;
    this.panel = panel;
    this.screen = screen;
    return true;
  }
  /** The entry the browser's popup asked for, until the page has it. */
  #asked: string | null = null;
  /** Shows entry `id` ("Show in MYLE", from the browser): now, or as soon as the vault is read. */
  async showEntry(id: string) {
    this.#asked = this.entries.some((entry) => entry.id === id) ? null : id;
    if (!this.#asked) await this.show({ kind: "view", id });
  }
  /** Whether the open editor can go: nothing in it is unsaved, or the user lets it go. */
  async mayLeave(): Promise<boolean> {
    if (this.panel.kind !== "edit" || !this.#draft) return true;
    const known = this.#draft.id !== null;
    const leave = await confirm({
      title: "Discard your changes?",
      message: known ? "It stays as it was saved." : "It is not added to your vault.",
      confirmLabel: "Discard",
      cancelLabel: "Keep editing",
      danger: true,
    });
    if (leave) this.keepDraft(null);
    return leave;
  }
  /** Keeps what the editor holds, a moment after the last key; null once it is saved or thrown away. */
  keepDraft(draft: Draft | null) {
    if (!draft && !this.#draft) return;
    this.#draft = draft;
    clearTimeout(this.#draftTimer);
    const keep = () => void api.draftKeep(draft && JSON.stringify(draft)).catch(() => {});
    if (draft) this.#draftTimer = setTimeout(keep, DRAFT_AFTER);
    else keep();
  }
  /** What was being written in this login (null: a new one), if anything. */
  draftOf(id: string | null): Draft | null {
    return this.#draft && this.#draft.id === id ? this.#draft : null;
  }
  /** What is read once the vault is open and its list is here. */
  async #opened() {
    this.removed = false;
    await this.#readLeaks();
    await this.#pickUpDraft();
  }
  /** After the vault opens: the login it was locked, or MYLE closed, in the middle of. */
  async #pickUpDraft() {
    const epoch = this.#vaultEpoch;
    const text = await api.draft().catch(() => null);
    if (!text || epoch !== this.#vaultEpoch || this.#draft) return;
    try {
      // One written before there was anything but logins says nothing of a kind.
      const draft: Draft = { ...{ kind: "login", fields: [], tags: [], guarded: false }, ...(JSON.parse(text) as Draft) };
      // Deleted meanwhile: what was written is a new login.
      const id = draft.id && this.entry(draft.id) ? draft.id : null;
      this.#draft = { ...draft, id };
      this.panel = { kind: "edit", id, of: draft.kind };
      this.screen = "logins";
      toast.info({ title: isLogin(draft) ? "You were in the middle of a login" : "You were in the middle of writing", detail: "It is still here, not saved yet." });
    } catch {
      this.keepDraft(null);
    }
  }
  /** The mouse or a key on the vault's page. */
  used = (event: Event) => {
    if (!event.isTrusted || this.status !== "unlocked") return;
    if (Date.now() - this.#touchedAt > TOUCH_EVERY) this.stay();
  };
  /** The vault stays open: the time to lock starts over. */
  stay = () => {
    this.#touchedAt = Date.now();
    this.lockingAt = null;
    void api.touch().catch(() => {});
  };
  entry(id: string) {
    return this.entries.find((e) => e.id === id) ?? null;
  }
  async load(): Promise<void> {
    const epoch = this.#dataEpoch;
    if (this.#loading) {
      const loading = this.#loading;
      await loading.promise;
      // A new account cannot reuse the status check that was invalidated by local reset.
      if (epoch === this.#dataEpoch && loading.epoch !== epoch) await this.load();
      return;
    }
    const promise = this.#load();
    this.#loading = { epoch, promise };
    try {
      await promise;
    } finally {
      if (this.#loading?.promise === promise) this.#loading = null;
    }
  }
  async #load() {
    const epoch = this.#dataEpoch;
    this.#unlisten ??= await api.onLocked(() => this.#onLocked(true)).catch(() => null);
    this.#unlistenLocking ??= await api
      .onLocking((seconds) => (this.lockingAt = seconds ? Date.now() + seconds * 1000 : null))
      .catch(() => null);
    this.#unlistenSync ??= await api.onSynced((result) => {
      if (this.checkedAccount || this.status !== "new") void this.#afterSync(result);
    }).catch(() => null);
    this.#unlistenIcon ??= await api
      .onIcon(({ host, icon }) => {
        if (this.status === "unlocked" && this.websiteIcons) this.icons[host] = icon;
      })
      .catch(() => null);
    // Saved from the browser: show it, and send it up.
    this.#unlistenChanged ??= await api
      .onChanged(() => {
        if (this.status === "unlocked") void this.refresh();
        this.#syncSoon();
      })
      .catch(() => null);
    this.#unlistenLeaks ??= await api.onLeaksFound((count) => void this.#leaksFound(count)).catch(() => null);
    this.#unlistenNews ??= await api.onNews((news) => this.#onNews(news)).catch(() => null);
    this.#unlistenEmergency ??= await api.onEmergency((requests) => (this.requests = requests)).catch(() => null);
    this.requests = await api.emergencyRequests().catch(() => []);
    this.#unlistenRemoved ??= await api.onRemoved(() => this.#onRemoved()).catch(() => null);
    if (epoch !== this.#dataEpoch) return;
    await this.#readStatus();
    if (epoch !== this.#dataEpoch) return;
    await this.syncNow();
    if (epoch === this.#dataEpoch) this.checkedAccount = true;
  }
  async #readStatus() {
    const epoch = this.#dataEpoch;
    await this.#readHello();
    if (epoch !== this.#dataEpoch) return;
    try {
      const info = await api.status();
      if (epoch !== this.#dataEpoch) return;
      this.autoLockMinutes = info.autoLockMinutes;
      this.damaged = info.damaged;
      this.websiteIcons = info.websiteIcons;
      this.clipboardSeconds = info.clipboardSeconds;
      this.backupReminderDays = info.backupReminderDays;
      this.lastBackupAt = info.lastBackupAt;
      this.keepActivity = info.keepActivity;
      this.weeklyLeakCheck = info.weeklyLeakCheck;
      this.mishap = info.mishap;
      this.hasContacts = info.hasContacts;
      if (info.status !== "unlocked" && this.status === "unlocked") this.#onLocked(false);
      const opened = info.status === "unlocked" && this.status !== "unlocked";
      this.status = info.status;
      if (info.status === "unlocked") await this.refresh();
      if (opened) {
        await this.#opened();
      }
    } catch (error) {
      if (epoch === this.#dataEpoch) this.error = message(error);
    }
  }
  async #readHello() {
    const epoch = this.#dataEpoch;
    try {
      const hello = await api.helloStatus();
      if (epoch === this.#dataEpoch) this.hello = hello;
    } catch {
      if (epoch === this.#dataEpoch) this.hello = { available: false, enabled: false };
    }
  }
  /** The browser extension wants the vault for a sign-in. */
  async wantUnlock() {
    // Asked as the app starts: the vault's state may not be read yet.
    const info = await api.status().catch(() => null);
    if (info?.status !== "locked") return;
    if (!this.hello.enabled) await this.#readHello();
    this.siteWaiting = true;
    this.helloForSite = true;
  }
  /** The user came to the page. */
  pageOpened() {
    this.#helloOnOpenUntil = Date.now() + 4000;
    void this.#loadIcons();
  }
  /* Whether the lock screen should ask Windows Hello by itself: once, just after the page was opened, with the window in front. */
  takeHelloOnOpen() {
    if (MOBILE) {
      return this.hello.enabled && document.visibilityState === "visible";
    }
    const due = Date.now() < this.#helloOnOpenUntil;
    this.#helloOnOpenUntil = 0;
    return due && this.hello.enabled && document.visibilityState === "visible" && document.hasFocus();
  }
  /* Opens the vault with Windows Hello (PIN, fingerprint or face). `quiet`: asked by itself, so a cancelled prompt leaves no error behind. */
  async unlockWithHello(quiet = false) {
    const ok = await this.#run(() => api.helloUnlock().then(() => true));
    if (!ok && quiet) this.error = null;
    if (ok) {
      this.siteWaiting = false;
      this.status = "unlocked";
      await this.refresh();
      await this.#opened();
      this.#syncSoon();
    } else {
      // Reset in Windows, or another vault: it may be off now.
      await this.#readHello();
    }
    return !!ok;
  }
  async setHello(enabled: boolean) {
    try {
      if (enabled) await api.helloEnable();
      else await api.helloDisable();
      toast.success(enabled ? `${QUICK_UNLOCK} opens your vault on this ${DEVICE} now.` : `${QUICK_UNLOCK} no longer opens your vault.`);
    } catch (error) {
      toast.error(message(error));
    }
    await this.#readHello();
  }
  /** Syncs with the account now. Quiet: the indicator shows how it went. */
  async syncNow() {
    clearTimeout(this.#syncTimer);
    if (this.sync.kind === "syncing") return;
    this.sync = { kind: "syncing" };
    const epoch = this.#dataEpoch;
    try {
      const result = await api.sync();
      if (epoch === this.#dataEpoch) await this.#afterSync(result);
    } catch (error) {
      if (epoch === this.#dataEpoch) this.sync = { kind: "error", message: message(error) };
    }
  }
  /** Soon after a change, so a burst of edits goes up together. */
  #syncSoon() {
    clearTimeout(this.#syncTimer);
    this.#syncTimer = setTimeout(() => void this.syncNow(), 1500);
  }
  async #afterSync(result: SyncResult) {
    switch (result.state) {
      case "signedOut":
        this.sync = { kind: "signedOut" };
        return;
      case "nothing":
        this.sync = { kind: "idle" };
        return;
      case "otherVault":
        this.sync = { kind: "otherVault" };
        return;
      case "adopted":
        this.sync = { kind: "synced", at: Date.now(), pending: 0 };
        await this.#readStatus();
        toast.info(`Your vault from your account is on this ${DEVICE} now. Open it with its master password.`);
        return;
      case "synced":
        this.sync = { kind: "synced", at: Date.now(), pending: result.pending };
        if (result.rejected) {
          toast.error(
            `${result.rejected} ${result.rejected === 1 ? "entry" : "entries"} from your account did not open with your vault's key and were left out.`,
          );
        }
        if (this.status === "unlocked") await this.refresh();
    }
  }
  /** Replaces this PC's vault with the account's, after asking. */
  async useAccountVault() {
    const ok = await confirm({
      title: "Use the vault from your account?",
      message:
        `This ${DEVICE}'s vault is replaced by the one in your account, which opens with its own master password. ` +
        `Entries only on this ${DEVICE} are lost` +
        (DEVICE === "PC" ? ": export a backup first if you want to keep them." : "."),
      confirmLabel: `Replace this ${DEVICE}'s vault`,
      danger: true,
    });
    if (!ok) return;
    try {
      await api.useAccountVault();
      this.#onLocked(false);
      await this.#readStatus();
      this.sync = { kind: "synced", at: Date.now(), pending: 0 };
    } catch (error) {
      toast.error(message(error));
    }
  }
  async refresh() {
    if (this.status !== "unlocked") return;
    const epoch = this.#vaultEpoch;
    const sequence = ++this.#listSequence;
    try {
      const entries = await api.list();
      if (epoch !== this.#vaultEpoch || sequence !== this.#listSequence) return;
      this.entries = entries;
      await this.loadShared();
      if (epoch !== this.#vaultEpoch || sequence !== this.#listSequence) return;
      if (this.#asked) void this.showEntry(this.#asked);
    } catch (error) {
      if (epoch !== this.#vaultEpoch || sequence !== this.#listSequence) return;
      if (message(error).includes("locked")) this.#onLocked(false);
      else toast.error(message(error));
      return;
    }
    void this.#loadIcons();
  }
  /* Asks for the icons of websites new to the page; the app fetches the missing ones in the background and sends each as it arrives. */
  async #loadIcons() {
    if (!this.websiteIcons || this.status !== "unlocked") return;
    const hosts = [...new Set(this.entries.flatMap((e) => e.urls.map(iconHost)).filter((h): h is string => !!h))];
    const now = Date.now();
    const wanted = hosts.filter((host) => !this.icons[host] &&
      (!this.#askedIcons.has(host) || now - this.#askedIcons.get(host)! >= ICON_RETRY_AFTER));
    if (!wanted.length) return;
    for (const host of wanted) this.#askedIcons.set(host, now);
    const epoch = this.#iconEpoch;
    let retryAfter = ICON_RETRY_AFTER;
    try {
      const known = await api.icons(Object.keys(this.icons));
      if (epoch !== this.#iconEpoch) return;
      if (this.status === "unlocked" && this.websiteIcons) Object.assign(this.icons, known);
    } catch {
      if (epoch !== this.#iconEpoch) return;
      // A failed IPC call must not mark these sites as permanently requested.
      for (const host of wanted) this.#askedIcons.delete(host);
      retryAfter = 20_000;
    }
    if (epoch === this.#iconEpoch && this.status === "unlocked" && this.websiteIcons) {
      clearTimeout(this.#iconRetryTimer);
      if (hosts.some((host) => !this.icons[host])) {
        this.#iconRetryTimer = setTimeout(() => void this.#loadIcons(), retryAfter);
      }
    }
  }
  async setWebsiteIcons(on: boolean) {
    try {
      await api.setWebsiteIcons(on);
      this.websiteIcons = on;
      this.#iconEpoch++;
      clearTimeout(this.#iconRetryTimer);
      this.icons = {};
      this.#askedIcons.clear();
      if (on) await this.#loadIcons();
    } catch (error) {
      toast.error(message(error));
    }
  }
  /** The icon for an entry's addresses, if one was found. */
  iconFor(urls: string[]) {
    for (const url of urls) {
      const host = iconHost(url);
      if (host && this.icons[host]) return this.icons[host];
    }
    return null;
  }
  /** Runs `work` with the page marked busy; the error goes to `this.error`. */
  async #run<T>(work: () => Promise<T>): Promise<T | null> {
    const epoch = this.#dataEpoch;
    const vaultEpoch = this.#vaultEpoch;
    this.busy = true;
    this.error = null;
    try {
      const result = await work();
      return epoch === this.#dataEpoch && vaultEpoch === this.#vaultEpoch ? result : null;
    } catch (error) {
      if (epoch === this.#dataEpoch && vaultEpoch === this.#vaultEpoch) this.error = message(error);
      return null;
    } finally {
      if (epoch === this.#dataEpoch && vaultEpoch === this.#vaultEpoch) this.busy = false;
    }
  }
  /** Returns the recovery code to show once. */
  async create(master: string) {
    return this.#run(() => api.create(master));
  }
  /** After the recovery code was saved; with Windows Hello if asked. */
  async finishSetup(useHello = false) {
    this.status = "unlocked";
    await this.refresh();
    this.#syncSoon();
    if (useHello) await this.setHello(true);
  }
  async unlock(master: string) {
    const ok = await this.#run(() => api.unlock(master).then(() => true));
    if (ok) {
      this.status = "unlocked";
      await this.refresh();
      await this.#opened();
      // Merges what changed elsewhere while this PC was locked.
      this.#syncSoon();
      // Offered once: the menu (⋯) turns it on later.
      if (MOBILE && this.hello.available && !this.hello.enabled && !readFlag(QUICK_UNLOCK_OFFERED_KEY, false)) {
        writeFlag(QUICK_UNLOCK_OFFERED_KEY, true);
        void confirm({
          title: `Enable ${QUICK_UNLOCK}?`,
          message: `Open your vault with ${QUICK_UNLOCK} next time instead of typing your master password.`,
          confirmLabel: `Enable ${QUICK_UNLOCK}`,
        }).then((enable) => {
          if (enable) void this.setHello(true);
        });
      }
    }
    return !!ok;
  }
  async recover(code: string, master: string) {
    const ok = await this.#run(() => api.recover(code, master).then(() => true));
    if (ok) {
      this.status = "unlocked";
      toast.success("Your new master password is set.");
      await this.refresh();
      await this.#opened();
      this.#syncSoon();
    }
    return !!ok;
  }
  async changeMaster(current: string, master: string) {
    const ok = await this.#run(() => api.changeMaster(current, master).then(() => true));
    if (ok) {
      toast.success("Master password changed.");
      this.#syncSoon();
    }
    return !!ok;
  }
  async lock() {
    await api.lock().catch(() => {});
    this.#onLocked(false);
  }
  /** After the phone removed its local files: forget all in-memory UI data. */
  resetLocal() {
    this.#dataEpoch++;
    this.#vaultEpoch++;
    this.#iconEpoch++;
    this.#hideAll();
    clearTimeout(this.#copiedTimer);
    clearTimeout(this.#syncTimer);
    clearTimeout(this.#iconRetryTimer);
    clearTimeout(this.#draftTimer);
    this.#askedIcons.clear();
    this.#helloOnOpenUntil = 0;
    this.status = "new";
    this.#forgetOpen();
    this.mishap = null;
    this.clipboardSeconds = 30;
    this.entries = [];
    this.requests = [];
    this.icons = {};
    this.panel = { kind: "none" };
    this.query = "";
    this.filter = "all";
    this.sort = "name";
    this.copied = null;
    this.windowsTarget = null;
    this.busy = false;
    this.error = null;
    this.damaged = 0;
    this.autoLockMinutes = 5;
    this.hello = { available: false, enabled: false };
    this.websiteIcons = true;
    this.siteWaiting = false;
    this.helloForSite = false;
    this.checkedAccount = false;
    this.sync = { kind: "signedOut" };
  }
  /** What the page knows only while the vault is open. */
  #forgetOpen() {
    this.#draft = null;
    this.#asked = null;
    this.screen = "logins";
    this.folder = null;
    this.kind = null;
    this.tag = null;
    [this.spaces, this.joinings, this.vault] = [[], [], null];
    this.selecting = false;
    this.selected = [];
    this.deleted = null;
    this.leaks = {};
    this.leaksCheckedAt = null;
    this.leaksProgress = null;
    this.leaksError = null;
    this.lockingAt = null;
    this.activityFor = null;
    this.confirming?.answer(false);
  }
  #onLocked(automatic: boolean) {
    this.#vaultEpoch++;
    this.busy = false;
    if (this.status !== "unlocked") return;
    const unsaved = !!this.#draft;
    this.#forgetOpen();
    this.status = "locked";
    this.entries = [];
    this.#hideAll();
    this.icons = {};
    this.#iconEpoch++;
    clearTimeout(this.#iconRetryTimer);
    this.#askedIcons.clear();
    this.panel = { kind: "none" };
    if (automatic) {
      toast.info(
        unsaved
          ? { title: "The password vault locked itself", detail: "What you were writing is kept: it is there when you unlock." }
          : "The password vault locked itself.",
      );
    }
  }
  async setClipboardSeconds(seconds: number) {
    this.clipboardSeconds = seconds;
    await api.setClipboardSeconds(seconds).catch((error) => toast.error(message(error)));
  }
  async setBackupReminder(days: number) {
    this.backupReminderDays = days;
    await api.setBackupReminder(days).catch((error) => toast.error(message(error)));
  }
  async setAutoLock(minutes: number) {
    this.autoLockMinutes = minutes;
    await api.setAutoLock(minutes).catch((error) => toast.error(message(error)));
  }
  /** Hides a shown password or field (and forgets its timer). */
  hide(key: string) {
    clearTimeout(this.#revealTimers.get(key));
    this.#revealTimers.delete(key);
    if (this.revealed[key] === undefined) return;
    const { [key]: _hidden, ...rest } = this.revealed;
    this.revealed = rest;
  }
  /** Everything shown of an entry. */
  #hideEntry(id: string) {
    for (const key of Object.keys(this.revealed)) if (key === id || key.startsWith(`${id}:`)) this.hide(key);
  }
  #hideAll() {
    for (const timer of this.#revealTimers.values()) clearTimeout(timer);
    this.#revealTimers.clear();
    this.revealed = {};
  }
  /** Shows the password, or the field `field`; hides it when it is shown. */
  async toggleReveal(id: string, field?: string) {
    const key = field ? `${id}:${field}` : id;
    if (this.revealed[key] !== undefined) {
      this.hide(key);
      return;
    }
    const epoch = this.#vaultEpoch;
    try {
      const value = await api.reveal(id, field);
      if (epoch !== this.#vaultEpoch || this.status !== "unlocked") return;
      this.revealed = { ...this.revealed, [key]: value };
      // Hidden again after a while: a shown password is not left on screen. Its own timer, so one shown, hidden and shown again gets the full time.
      clearTimeout(this.#revealTimers.get(key));
      this.#revealTimers.set(
        key,
        setTimeout(() => this.hide(key), 30_000),
      );
    } catch (error) {
      if (epoch === this.#vaultEpoch) sayError(error);
    }
  }
  /** Marks a Copy button as done for a moment. */
  #markCopied(key: string) {
    clearTimeout(this.#copiedTimer);
    this.copied = key;
    this.#copiedTimer = setTimeout(() => {
      if (this.copied === key) this.copied = null;
    }, COPIED_FOR);
  }
  /** Copies "password", "username", "totp", or one of its fields by id. */
  async copy(id: string, field: string) {
    try {
      await api.copy(id, field);
      this.#markCopied(`${id}:${field}`);
      const own = this.entry(id)?.fields?.find((f) => f.id === field);
      const what = field === "password" ? "Password" : field === "totp" ? "2FA code" : own ? labelOf(own) : "User name";
      toast.success(field === "username" ? "User name copied." : `${what} copied. The clipboard clears in ${spanOf(this.clipboardSeconds)}.`);
    } catch (error) {
      sayError(error);
    }
  }
  async copyText(text: string) {
    try {
      await api.copyText(text);
      this.#markCopied("text");
      toast.success(`Copied. The clipboard clears in ${spanOf(this.clipboardSeconds)}.`);
    } catch (error) {
      toast.error(message(error));
    }
  }
  async save(entry: EntryInput) {
    const epoch = this.#vaultEpoch;
    try {
      const id = await api.save(entry);
      if (epoch !== this.#vaultEpoch) return false;
      this.#hideEntry(id);
      await this.refresh();
      if (epoch !== this.#vaultEpoch) return false;
      this.#syncSoon();
      this.keepDraft(null);
      this.panel = { kind: "view", id };
      toast.success(entry.id ? "Saved." : "Added to your vault.");
      return true;
    } catch (error) {
      sayError(error);
      return false;
    }
  }
  async toggleFavorite(id: string) {
    const e = this.entry(id);
    if (!e) return;
    try {
      await api.save({ ...e, favorite: !e.favorite });
      await this.refresh();
      this.#syncSoon();
    } catch (error) {
      toast.error(message(error));
    }
  }
  async removePasskey(id: string, credentialId: string) {
    const key = this.entry(id)?.passkeys.find((k) => k.credentialId === credentialId);
    if (!key) return;
    const ok = await confirm({
      title: `Delete the passkey for ${key.rpId}?`,
      message: `${key.userName || "This account"} can no longer sign in to ${key.rpId} with it, on any device your account syncs with. Remove it on the site too.`,
      confirmLabel: "Delete passkey",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.passkeyDelete(id, credentialId);
      await this.refresh();
      this.#syncSoon();
    } catch (error) {
      toast.error(message(error));
    }
  }
  /** Empties the vault, then syncs so the account and other devices follow. */
  async deleteAll(master: string, withPasskeys: boolean) {
    this.error = null;
    try {
      const r = await api.deleteAll(master, withPasskeys);
      this.keepDraft(null);
      this.panel = { kind: "none" };
      await this.refresh();
      await this.syncNow();
      const parts = [`${r.deleted} ${r.deleted === 1 ? "entry" : "entries"} deleted`];
      if (r.stripped) parts.push(`${r.stripped} kept for their passkeys, password removed`);
      if (r.damaged) parts.push(`${r.damaged} damaged left as they were`);
      const synced = this.sync.kind === "error" ? ` Sync failed: ${this.sync.message}. It is sent next time the account is reached.` : "";
      (synced ? toast.error : toast.success)(`${parts.join(" · ")}.${synced}`);
      return r;
    } catch (e) {
      this.error = message(e);
      return null;
    }
  }
  /** Deletes logins, with a way back: they are kept for 30 days. */
  async remove(ids: string[]) {
    let going = ids.map((id) => this.entry(id)).filter((e): e is Summary => !!e);
    if (ANDROID && going.some((e) => e.passkeys.length)) {
      going = going.filter((e) => !e.passkeys.length);
      toast.info("A login with a passkey managed on your PC stays. Delete it from MYLE on your PC.");
    }
    if (!going.length) return;
    const gone = going.map((e) => e.id);
    try {
      await api.removeMany(gone);
      if (this.panel.kind !== "none" && this.panel.id && gone.includes(this.panel.id)) this.panel = { kind: "none" };
      this.stopSelecting();
      this.deleted = null;
      await this.refresh();
      this.#syncSoon();
      toast.success(
        { title: gone.length === 1 ? `Deleted “${going[0].title}”` : `Deleted ${this.countOf(going)}`, detail: "Kept for 30 days in Recently deleted." },
        { label: "Undo", run: () => void this.restore(gone) },
      );
    } catch (error) {
      toast.error(message(error));
    }
  }
  async loadDeleted() {
    const epoch = this.#vaultEpoch;
    try {
      const deleted = await api.deleted();
      if (epoch === this.#vaultEpoch) this.deleted = deleted;
    } catch (error) {
      if (epoch === this.#vaultEpoch) toast.error(message(error));
    }
  }
  /** Brings deleted logins back, here and on every device. */
  async restore(ids: string[]) {
    try {
      const count = await api.deletedRestore(ids);
      await Promise.all([this.refresh(), this.deleted ? this.loadDeleted() : null]);
      this.#syncSoon();
      if (count) toast.success(count === 1 ? "It is back in your vault." : `${count} ${this.things} are back in your vault.`);
    } catch (error) {
      toast.error(message(error));
    }
  }
  /** Deletes these for good before their time; null: all of them. */
  async forgetDeleted(ids: string[] | null) {
    const one = ids?.length === 1 ? this.deleted?.find((e) => e.id === ids[0]) : null;
    const ok = await confirm({
      title: one ? `Delete “${one.title}” for good?` : "Delete all of them for good?",
      message: `They cannot be brought back on this ${DEVICE} afterwards.`.replace("They", one ? "It" : "They"),
      confirmLabel: "Delete for good",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.deletedForget(ids);
      await this.loadDeleted();
    } catch (error) {
      toast.error(message(error));
    }
  }
  toggleSelected(id: string) {
    this.selecting = true;
    this.selected = this.selected.includes(id) ? this.selected.filter((other) => other !== id) : [...this.selected, id];
  }
  stopSelecting() {
    this.selecting = false;
    this.selected = [];
  }
  /** Puts logins in a folder ("" for none). */
  async move(ids: string[], folder: string) {
    try {
      await api.move(ids, folder);
      this.stopSelecting();
      await this.refresh();
      this.#syncSoon();
      const moved = this.entries.filter((entry) => ids.includes(entry.id));
      const what = moved.length === 1 ? `“${moved[0].title}” is` : `${this.countOf(moved)} are`;
      toast.success(folder ? `${what} in “${folder}” now.` : `${what} in no folder now.`);
    } catch (error) {
      toast.error(message(error));
    }
  }
  /** Asks about leaked passwords: only when the user says so. */
  async checkLeaks() {
    if (this.leaksProgress) return;
    const epoch = this.#vaultEpoch;
    this.leaksError = null;
    this.leaksProgress = { done: 0, total: 0 };
    const stop = await api.onLeaksProgress((done, total) => {
      if (epoch === this.#vaultEpoch) this.leaksProgress = { done, total };
    }).catch(() => () => {});
    try {
      const record = await api.checkLeaks();
      if (epoch !== this.#vaultEpoch) return;
      this.#takeLeaks(record);
    } catch (error) {
      if (epoch === this.#vaultEpoch) this.leaksError = message(error);
    } finally {
      stop();
      if (epoch === this.#vaultEpoch) this.leaksProgress = null;
    }
  }
  #takeLeaks(record: LeakRecord | null) {
    this.leaks = record?.found ?? {};
    this.leaksCheckedAt = record?.checkedAt ?? null;
  }
  /** What the last check found, whenever that was. */
  async #readLeaks() {
    const epoch = this.#vaultEpoch;
    const record = await api.leaks().catch(() => null);
    if (epoch === this.#vaultEpoch && this.status === "unlocked") this.#takeLeaks(record);
  }
  /** The weekly check, which runs by itself, is done. */
  async #leaksFound(count: number) {
    await this.#readLeaks();
    if (!count || this.status !== "unlocked") return;
    toast.error(
      { title: count === 1 ? "One of your passwords is in a new leak" : `${count} of your passwords are in new leaks`, detail: "The weekly check found it. Change it before someone tries it." },
      { label: "Show", run: () => void this.show({ kind: "none" }, "check") },
    );
  }
  async setWeeklyLeakCheck(on: boolean) {
    this.weeklyLeakCheck = on;
    await api.setWeeklyLeakCheck(on).catch((error) => toast.error(message(error)));
  }
  async setKeepActivity(on: boolean) {
    this.keepActivity = on;
    await api.setActivity(on).catch((error) => toast.error(message(error)));
  }
  async settle(id: string, what: "2fa" | "passkey", settled: boolean) {
    try {
      await api.settle(id, what, settled);
      await this.refresh();
      this.#syncSoon();
    } catch (error) {
      toast.error(message(error));
    }
  }
  /* The user confirms it is them, for a guarded entry: with Windows Hello, a face or a finger, else with the master password in a dialog. Whether they did. */
  confirmIt = async (id: string): Promise<boolean> => {
    if (await api.confirm(id)) return true;
    this.confirming?.answer(false);
    return new Promise((resolve) => {
      this.confirming = {
        id,
        title: this.entry(id)?.title ?? "",
        answer: (confirmed) => {
          this.confirming = null;
          resolve(confirmed);
        },
      };
    });
  };
  #onRemoved() {
    this.resetLocal();
    this.removed = true;
    this.checkedAccount = true;
    // A phone goes back to its welcome, where the page's own notice is not seen.
    if (MOBILE) toast.error({ title: `This ${DEVICE} was removed from your vault`, detail: "It was taken off the list on another device, so MYLE deleted the copy here. Sign in again to have your vault here." });
  }
  /** A backup was saved now. */
  backedUp() {
    this.lastBackupAt = Math.floor(Date.now() / 1000);
  }
}
export const passwords = new PasswordsState();
onConfirmFirst(passwords.confirmIt);
