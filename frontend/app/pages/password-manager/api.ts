// Typed bridge to the Rust vault (backend/src/passwords in MYLE, backend/mobile in MYLE Passwords for phones: the same commands). The vault key never comes here; a password does only when the user reveals it.
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
export type VaultStatus = "new" | "locked" | "unlocked";
export type Strength = "none" | "weak" | "fair" | "strong";
interface StatusInfo {
  status: VaultStatus;
  autoLockMinutes: number;
  /** Entries that did not open with the vault key (damaged or changed). */
  damaged: number;
  /** The list shows each website's icon. */
  websiteIcons: boolean;
  /** A copied password leaves the clipboard after this long. */
  clipboardSeconds: number;
  /** Days after the last backup when a new one is suggested; 0 never. */
  backupReminderDays: number;
  /** Seconds since 1970; 0 when no backup was ever saved. */
  lastBackupAt: number;
  /** What happened to a vault file that could not be read. */
  mishap: Mishap | null;
}
/** `restored`: an earlier copy, saved `at`, took its place. `lost`: there was none, and this device has no vault. */
export type Mishap = { kind: "restored"; at: number } | { kind: "lost" };
/** A deleted login that can still be brought back. */
export interface DeletedEntry {
  id: string;
  /** What it is (`kinds.ts`). */
  kind: string;
  title: string;
  username: string;
  urls: string[];
  deletedAt: number;
  /** When it goes for good. */
  goneAt: number;
}
/** A website's icon, fetched in the background. */
interface WebsiteIcon {
  host: string;
  /** A `data:` URL. */
  icon: string;
}
export interface AppLink {
  /** Full executable path; older links may contain only the file name. */
  exe: string;
  name: string;
}
/** A field of an entry: its kind's own (`card.number`, `kinds.ts`) or the user's. */
export interface FieldInfo {
  id: string;
  /** The user's name for it; empty for the kind's own. */
  name: string;
  /** null: a secret one, which `reveal` gives. */
  value: string | null;
  hidden: boolean;
}
/** The same, to save. `value` null keeps the saved one; `id` empty: a new one of the user's. */
export type FieldInput = FieldInfo;
/** What a card's number says about it. */
interface CardInfo {
  /** `visa`, `mastercard`…; empty when unknown. */
  brand: string;
  last4: string;
}
/** A QR code to draw: an SVG path in a `size` by `size` box. */
export interface DrawnQr {
  size: number;
  path: string;
}
export interface Summary {
  id: string;
  /** `login`, `card`, `note`… (`kinds.ts`). */
  kind: string;
  title: string;
  username: string;
  urls: string[];
  apps: AppLink[];
  notes: string;
  favorite: boolean;
  folder: string;
  updatedAt: number;
  hasPassword: boolean;
  strength: Strength;
  reused: boolean;
  historyCount: number;
  /** Since when it has this password (seconds since 1970). */
  passwordSince: number;
  /** It has a 2FA key: its codes can be shown. */
  hasTotp: boolean;
  /** Its passkeys (never their keys). */
  passkeys: PasskeyInfo[];
  fields: FieldInfo[];
  tags: string[];
  card: CardInfo | null;
}
/** A passkey a login holds, as the page sees it. */
interface PasskeyInfo {
  credentialId: string;
  /** The site it signs in to. */
  rpId: string;
  userName: string;
  userDisplayName: string;
  createdAt: number;
}
/** A login linked to the program the hotkey was pressed in. */
export interface WindowsMatch {
  id: string;
  /** Linked by the program's path; else by file name only (not enough to fill). */
  exact: boolean;
}
/** A passkey's site asks for the master password (no Windows Hello here). */
export interface VerifyRequest {
  id: number;
  site: string;
}
/** A 2FA code, and how long it still holds. */
export interface TotpCode {
  code: string;
  period: number;
  /** Seconds until the next code. */
  remaining: number;
}
/** What a 2FA key says about itself (never the key). */
export interface TotpInfo {
  issuer: string;
  account: string;
  digits: number;
  period: number;
  algorithm: string;
}
export interface OldPassword {
  password: string;
  changedAt: number;
}
export interface EntryInput {
  id?: string;
  /** What a new one is; one that is there stays what it is. */
  kind?: string;
  title: string;
  username: string;
  /** Leave out to keep the saved one. */
  password?: string;
  urls: string[];
  apps: AppLink[];
  notes: string;
  favorite: boolean;
  folder: string;
  /** The 2FA key or its otpauth:// link; leave out to keep it, "" removes it. */
  totp?: string;
  /** All it is to have; leave out to keep them as they are. */
  fields?: FieldInput[];
  tags?: string[];
}
export interface GeneratorOptions {
  /** Random characters, or random words (older apps know only the first). */
  kind?: "password" | "passphrase";
  length: number;
  lower: boolean;
  upper: boolean;
  digits: boolean;
  symbols: boolean;
  avoidAmbiguous: boolean;
  /** Passphrases: 3 to 12 words. */
  words?: number;
  /** Passphrases: up to 3 characters between the words. */
  separator?: string;
  /** Passphrases: every word starts with a capital. */
  capitalize?: boolean;
  /** Passphrases: one word gets a digit after it. */
  number?: boolean;
}
/** What a sync with the account did. */
export type SyncResult =
  | { state: "signedOut" }
  | { state: "nothing" }
  | { state: "synced"; sent: number; pending: number; rejected: number }
  /** This PC took the account's vault: it opens with that vault's master password. */
  | { state: "adopted" }
  /** The account holds another vault than this PC. */
  | { state: "otherVault" };
/** Windows Hello on this PC. */
interface HelloStatus {
  /** A PIN, fingerprint or face is set up in Windows. */
  available: boolean;
  /** It opens this vault here. */
  enabled: boolean;
}
/** A browser's request through the extension (no address, only which browser). */
interface BrowserContact {
  browser: string;
  /** Seconds since 1970. */
  at: number;
  /** Which copy of the extension: the store's, one loaded from a folder, or Firefox's. */
  copy: "store" | "folder" | "firefox" | "";
  /** The extension's version, when it says (1.5.1 and later). */
  version?: string;
}
export interface InstalledBrowser {
  name: string;
  family: "chromium" | "firefox";
  extensionInstalled: boolean;
  /** When its extension last asked for something; null: never. */
  contact: BrowserContact | null;
}
export interface BrowserSetup {
  enabled: boolean;
  /** The extension's folder, for "Load unpacked". */
  extensionDir: string | null;
  /** Why a browser would not find MYLE, if one would not. */
  registrationError: string | null;
  lastContact: BrowserContact | null;
  installedBrowsers?: InstalledBrowser[];
  /** The last start MYLE turned away: another browser, say. */
  lastRefusal: { program: string; reason: string; at: number } | null;
  vault: VaultStatus;
  /** Seconds since 1970, as the app counts them. */
  now: number;
  bundledVersion: string | null;
  /* MYLE's end of the bridge waits for the browsers; what went wrong last; when a browser was last answered (Unix ms). */
  serverListening?: boolean;
  serverError?: string | null;
  lastServedAt?: number | null;
  /** MYLE runs as administrator: the browsers cannot reach it. */
  elevated?: boolean;
}
/** A newer MYLE Passwords for Android. */
export interface MobileUpdate {
  version: string;
  /** The release's page. */
  notes: string;
  /** The APK URL. */
  url: string;
  size?: number;
  sha256?: string;
}
export interface UpdateProgress {
  downloaded: number;
  total: number;
}
export interface ImportPreview {
  path: string;
  /** The app's own backup: needs its password first. */
  backup: boolean;
  count: number;
  /** How many of them are logins; the rest are cards, notes and identities. */
  logins: number;
  sample: [string, string][];
  /** Logins that bring a 2FA key, passkeys or earlier passwords along. */
  withTotp: number;
  withPasskeys: number;
  withHistory: number;
  /** What the vault has no place for: "3 SSH keys". */
  leftOut: string[];
}
interface ImportResult {
  added: number;
  /** Logins that were there and got something from the file. */
  completed: number;
  /** Logins that were there already, whole. */
  same: number;
}
interface DeleteAllResult {
  deleted: number;
  stripped: number;
  keptWithPasskeys: number;
  damaged: number;
}
export interface PasswordsApi {
  status(): Promise<StatusInfo>;
  create(master: string): Promise<string>;
  unlock(master: string): Promise<void>;
  recover(code: string, master: string): Promise<void>;
  changeMaster(current: string, master: string): Promise<void>;
  lock(): Promise<void>;
  /** The user is at the vault's page: it stays open longer. */
  touch(): Promise<void>;
  setAutoLock(minutes: number): Promise<void>;
  setClipboardSeconds(seconds: number): Promise<void>;
  setBackupReminder(days: number): Promise<void>;
  /** A new recovery code, to show. The old one stays in use until `recoveryUse`. */
  recoveryNew(master: string): Promise<string>;
  recoveryUse(): Promise<void>;
  /** Saves the code in a file the user picks (a phone: shares it). True once saved. */
  recoverySave(code: string): Promise<boolean>;
  /** The login being written, kept sealed until it is saved or thrown away (null). */
  draftKeep(draft: string | null): Promise<void>;
  draft(): Promise<string | null>;
  /** The icons known for the vault's websites, but those in `skip`, by host. */
  icons(skip: string[]): Promise<Record<string, string>>;
  setWebsiteIcons(on: boolean): Promise<void>;
  onIcon(handler: (icon: WebsiteIcon) => void): Promise<() => void>;
  list(): Promise<Summary[]>;
  /** The password, or the value of one of its fields. */
  reveal(id: string, field?: string): Promise<string>;
  history(id: string): Promise<OldPassword[]>;
  /** "password", "username", "totp", or one of its fields by id. */
  copy(id: string, field: string): Promise<void>;
  /** The QR code a phone joins the entry's Wi-Fi network with. */
  wifiQr(id: string): Promise<DrawnQr>;
  totp(id: string): Promise<TotpCode>;
  totpCheck(text: string): Promise<TotpInfo>;
  /** The otpauth:// link in a QR code on the clipboard. */
  totpScanClipboard(): Promise<string>;
  /** The same from a picture the user picks; null when they cancel. */
  totpScanFile(): Promise<string | null>;
  passkeyDelete(id: string, credentialId: string): Promise<void>;
  /** A passkey waiting for the master password, if any. */
  verifyPending(): Promise<VerifyRequest | null>;
  /** The master password for it, or null to refuse. */
  verifyAnswer(id: number, master: string | null): Promise<void>;
  onVerify(handler: (request: VerifyRequest) => void): Promise<() => void>;
  onVerifyCancelled(handler: (id: number) => void): Promise<() => void>;
  copyText(text: string): Promise<void>;
  save(entry: EntryInput): Promise<string>;
  /** Deletes these; how many. They can be brought back for 30 days. */
  removeMany(ids: string[]): Promise<number>;
  /** Puts these in a folder; "" for none. */
  move(ids: string[], folder: string): Promise<number>;
  deleted(): Promise<DeletedEntry[]>;
  deletedRestore(ids: string[]): Promise<number>;
  /** Deletes these for good; null: all of them. */
  deletedForget(ids: string[] | null): Promise<number>;
  /** The logins that share a password, one list for each such password. */
  shared(): Promise<string[][]>;
  /** Which logins' passwords are in known leaks, and how often each was seen. */
  checkLeaks(): Promise<Record<string, number>>;
  onLeaksProgress(handler: (done: number, total: number) => void): Promise<() => void>;
  generate(options: GeneratorOptions): Promise<string>;
  /** How the user likes new passwords made, here and in the browser; null: never said. */
  generatorOptions(): Promise<GeneratorOptions | null>;
  keepGenerator(options: GeneratorOptions): Promise<void>;
  strength(password: string): Promise<Strength>;
  importPick(): Promise<ImportPreview | null>;
  importFile(path: string, backupPassword?: string): Promise<ImportResult>;
  /** Every entry, encrypted with `password`; the master password again first. */
  exportBackup(password: string, master: string): Promise<string | null>;
  /** Every login in a CSV anyone can read; its path. The master password first. */
  exportCsv(master: string): Promise<string | null>;
  /** Deletes the CSV just exported. */
  exportCsvDelete(): Promise<void>;
  /** Empties the vault (the master password again); passkeys stay unless asked. */
  deleteAll(master: string, withPasskeys: boolean): Promise<DeleteAllResult>;
  /** iPhone: a CSV for Apple Passwords through the share sheet. True when shared. */
  exportApple(master: string): Promise<boolean>;
  sync(): Promise<SyncResult>;
  helloStatus(): Promise<HelloStatus>;
  helloEnable(): Promise<void>;
  helloDisable(): Promise<void>;
  helloUnlock(): Promise<void>;
  browserGet(): Promise<BrowserSetup>;
  browserSet(enabled: boolean): Promise<void>;
  /** Points the browsers at MYLE again, changing no setting. */
  browserRepair(): Promise<void>;
  openExtensionDir(): Promise<void>;
  /** Copies the bundled extension into the folder copy; its path. */
  /** The extension's page in `browser`'s own store, opened in that browser. */
  browserOpenStore(browser: string, url: string): Promise<void>;
  /** The websites the extension never offers to save logins on. */
  never(): Promise<string[]>;
  neverRemove(site: string): Promise<void>;
  onBrowserContact(handler: (contact: BrowserContact) => void): Promise<() => void>;
  /** The hotkey for filling Windows programs ("Ctrl+Shift+L"), or null when taken. */
  windowsHotkey(): Promise<string | null>;
  windowsFill(id: string, field: "username" | "password" | "both"): Promise<void>;
  windowsMatches(): Promise<WindowsMatch[]>;
  /** Links a login to the program the hotkey was pressed in. */
  windowsLink(id: string): Promise<void>;
  /** A program's .exe, picked in a dialog; null when cancelled. */
  pickProgram(): Promise<string | null>;
  onChanged(handler: () => void): Promise<() => void>;
  useAccountVault(): Promise<void>;
  onLocked(handler: () => void): Promise<() => void>;
  /** The vault locks itself in this many seconds; 0: not any more. */
  onLocking(handler: (seconds: number) => void): Promise<() => void>;
  onSynced(handler: (result: SyncResult) => void): Promise<() => void>;
  /* Phones: the app went out of sight, or came back; true when the vault was locked on the way back (away a while). */
  appHidden(hidden: boolean): Promise<boolean>;
  /** Phones (Android): a newer version, if there is one. */
  updateCheck(): Promise<MobileUpdate | null>;
  /* Phones (Android): downloads the update into the app's own folder and checks it; its path. One already downloaded is reused. */
  updateDownload(update: MobileUpdate): Promise<string>;
  /* Phones (Android): Android's installer over it. Rejects with "allow-installs" when Android's setting for it opened instead. */
  updateInstall(path: string): Promise<void>;
  /** Phones (Android): download progress listener. */
  onUpdateProgress(handler: (progress: UpdateProgress) => void): Promise<() => void>;
}
const tauriApi: PasswordsApi = {
  status: () => invoke("passwords_status"),
  create: (master) => invoke("passwords_create", { master }),
  unlock: (master) => invoke("passwords_unlock", { master }),
  recover: (code, master) => invoke("passwords_recover", { code, master }),
  changeMaster: (current, master) => invoke("passwords_change_master", { current, master }),
  lock: () => invoke("passwords_lock"),
  touch: () => invoke("passwords_touch"),
  setClipboardSeconds: (seconds) => invoke("passwords_set_clipboard_seconds", { seconds }),
  setBackupReminder: (days) => invoke("passwords_set_backup_reminder", { days }),
  recoveryNew: (master) => invoke("passwords_recovery_new", { master }),
  recoveryUse: () => invoke("passwords_recovery_use"),
  recoverySave: (code) => invoke("passwords_recovery_save", { code }),
  draftKeep: (draft) => invoke("passwords_draft_keep", { draft }),
  draft: () => invoke("passwords_draft"),
  setAutoLock: (minutes) => invoke("passwords_set_auto_lock", { minutes }),
  icons: (skip) => invoke("passwords_icons", { skip }),
  setWebsiteIcons: (on) => invoke("passwords_set_website_icons", { on }),
  onIcon: (handler) => listen<WebsiteIcon>("passwords-icon", (event) => handler(event.payload)),
  list: () => invoke("passwords_list"),
  reveal: (id, field) => invoke("passwords_reveal", { id, field }),
  history: (id) => invoke("passwords_history", { id }),
  copy: (id, field) => invoke("passwords_copy", { id, field }),
  wifiQr: (id) => invoke("passwords_wifi_qr", { id }),
  totp: (id) => invoke("passwords_totp", { id }),
  totpCheck: (text) => invoke("passwords_totp_check", { text }),
  totpScanClipboard: () => invoke("passwords_totp_scan_clipboard"),
  totpScanFile: () => invoke("passwords_totp_scan_file"),
  passkeyDelete: (id, credentialId) => invoke("passwords_passkey_delete", { id, credentialId }),
  verifyPending: () => invoke("passwords_verify_pending"),
  verifyAnswer: (id, master) => invoke("passwords_verify_answer", { id, master }),
  onVerify: (handler) => listen<VerifyRequest>("passwords-verify", (event) => handler(event.payload)),
  onVerifyCancelled: (handler) => listen<number>("passwords-verify-cancelled", (event) => handler(event.payload)),
  copyText: (text) => invoke("passwords_copy_text", { text }),
  save: (entry) => invoke("passwords_save", { entry }),
  removeMany: (ids) => invoke("passwords_delete_many", { ids }),
  move: (ids, folder) => invoke("passwords_move", { ids, folder }),
  deleted: () => invoke("passwords_deleted"),
  deletedRestore: (ids) => invoke("passwords_deleted_restore", { ids }),
  deletedForget: (ids) => invoke("passwords_deleted_forget", { ids }),
  shared: () => invoke("passwords_shared"),
  checkLeaks: () => invoke("passwords_check_leaks"),
  onLeaksProgress: (handler) => listen<[number, number]>("passwords-leaks", (event) => handler(...event.payload)),
  generate: (options) => invoke("passwords_generate", { options }),
  strength: (password) => invoke("passwords_strength", { password }),
  importPick: () => invoke("passwords_import_pick"),
  importFile: (path, backupPassword) => invoke("passwords_import", { path, backupPassword }),
  exportBackup: (password, master) => invoke("passwords_export", { password, master }),
  exportCsv: (master) => invoke("passwords_export_csv", { master }),
  exportCsvDelete: () => invoke("passwords_export_csv_delete"),
  deleteAll: (master, withPasskeys) => invoke("passwords_delete_all", { master, withPasskeys }),
  exportApple: (master) => invoke("passwords_export_apple", { master }),
  sync: () => invoke("passwords_sync"),
  helloStatus: () => invoke("passwords_hello_status"),
  helloEnable: () => invoke("passwords_hello_enable"),
  helloDisable: () => invoke("passwords_hello_disable"),
  helloUnlock: () => invoke("passwords_hello_unlock"),
  browserGet: () => invoke("passwords_browser_get"),
  browserSet: (enabled) => invoke("passwords_browser_set", { enabled }),
  browserRepair: () => invoke("passwords_browser_repair"),
  openExtensionDir: () => invoke("passwords_open_extension_dir"),
  browserOpenStore: (browser, url) => invoke("passwords_browser_open_store", { browser, url }),
  never: () => invoke("passwords_never"),
  neverRemove: (site) => invoke("passwords_never_remove", { site }),
  generatorOptions: () => invoke("passwords_generator"),
  keepGenerator: (options) => invoke("passwords_generator_keep", { options }),
  onBrowserContact: (handler) =>
    listen<BrowserContact>("passwords-browser-contact", (event) => handler(event.payload)),
  windowsHotkey: () => invoke("passwords_windows_hotkey_status"),
  windowsFill: (id, field) => invoke("passwords_windows_fill", { id, field }),
  windowsMatches: () => invoke("passwords_windows_matches"),
  windowsLink: (id) => invoke("passwords_windows_link", { id }),
  pickProgram: () => invoke("passwords_pick_program"),
  onChanged: (handler) => listen("passwords-changed", handler),
  useAccountVault: () => invoke("passwords_use_account_vault"),
  onLocked: (handler) => listen("passwords-locked", handler),
  onLocking: (handler) => listen<number>("passwords-locking", (event) => handler(event.payload)),
  onSynced: (handler) => listen<SyncResult>("passwords-synced", (event) => handler(event.payload)),
  appHidden: (hidden) => invoke("passwords_app_hidden", { hidden }),
  updateCheck: () => invoke("mobile_update_check"),
  updateDownload: (update) => invoke("mobile_update_download", { update }),
  updateInstall: (path) => invoke("mobile_update_install", { path }),
  onUpdateProgress: (handler) => listen<UpdateProgress>("mobile://update-progress", (event) => handler(event.payload)),
};
/* A plain browser (`npx vite`) gets a vault in memory with made-up logins, to work on the page. It never ships. */
export const passwordsApi: PasswordsApi =
  import.meta.env.DEV && (!isTauri() || "myleSampleVault" in window) ? (await import("./preview-api")).previewApi() : tauriApi;
