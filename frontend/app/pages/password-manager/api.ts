// Typed bridge to the Rust vault (backend/src/passwords in MYLE, backend/mobile in MYLE Passwords for phones: the same commands). The vault key never comes here; a password does only when the user reveals it.
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { errorMessage } from "../../../lib/errors";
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
  /** What is done with the entries here is written down. */
  keepActivity: boolean;
  /** Passwords are looked up in known leaks every week. */
  weeklyLeakCheck: boolean;
  /** What happened to a vault file that could not be read. */
  mishap: Mishap | null;
  /** Someone can ask for the passwords in an emergency. */
  hasContacts: boolean;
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
  /** null: a guarded entry has some, which `reveal` gives ("notes"). */
  notes: string | null;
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
  /** Its secrets ask that it is the user, each time. */
  guarded: boolean;
  /** The emergency contacts do not get it. */
  leftOut: boolean;
  /** What the security check no longer suggests for it: "2fa", "passkey". */
  settled: string[];
  files: FileInfo[];
  /** The shared vault it is in; null: the user's own. */
  vault: string | null;
  /** There: who changed it last, when that was not on this device. */
  changedBy: string | null;
}
export type SpaceRole = "owner" | "edit" | "view";
/** A vault shared with other people. */
export interface SpaceInfo {
  id: string;
  name: string;
  role: SpaceRole;
  members: { id: string; name: string; role: SpaceRole; since: number; you: boolean }[];
  entries: number;
  /** Changed here and not in the account yet. */
  waiting: number;
  /** The account does not give it any more: what is here can be looked at and copied. */
  gone: boolean;
  /** Why the last sync could not go through with it. */
  trouble: string | null;
}
export interface Purpose {
  kind: "space" | "emergency";
  id: string;
  name: string;
  role: string;
  days: number;
}
/** An invitation the user made. */
export interface Invitation {
  id: string;
  purpose: Purpose;
  code: string;
  until: number;
  /** Who answered, and the words their screen shows too. */
  answered: { name: string; words: string } | null;
}
/** What a code invites to, before saying yes. */
export interface Preview {
  purpose: Purpose;
  from: string;
}
/** An invitation the user said yes to, until the other side has compared the words. */
export interface Joining {
  id: string;
  purpose: Purpose;
  owner: { id: string; name: string };
  words: string;
  at: number;
}
export type News = { kind: "joined"; name: string } | { kind: "out"; name: string } | { kind: "contact"; name: string };
/** Someone who can ask for the user's passwords (`mine`), or whose the user can ask for. Times are ISO 8601. */
export interface EmergencyAccess {
  id: string;
  name: string;
  mine: boolean;
  days: number;
  state: "ready" | "asked" | "open";
  askedAt: string | null;
  opensAt: string | null;
  copyAt: string | null;
}
/** Somebody waits for the user's answer. */
export interface EmergencyRequest {
  id: string;
  opensAt: string | null;
}
/** Another person's passwords, under ids of their own. */
export interface Opened {
  madeAt: number;
  entries: Summary[];
}
/** A file on an entry. What is in it, and its key, stay in Rust. */
export interface FileInfo {
  id: string;
  name: string;
  size: number;
  addedAt: number;
}
/** Where a file is: one that is only here is lost with this device. */
export interface FilePlace {
  id: string;
  here: boolean;
  inAccount: boolean;
}
export interface Picture {
  name: string;
  /** A `data:` address. */
  source: string;
}
export interface SshAgentStatus {
  on: boolean;
  listening: boolean;
  /** Another program answers for SSH keys on this PC. */
  taken: boolean;
  /** It is Windows' own service. */
  windowsAgent: boolean;
  /** Windows' own ssh is on this PC. */
  windowsSsh: boolean;
  /** null: Git is not installed. */
  git: { ready: boolean; other: string | null } | null;
}
/** A backup that was saved, and how many files could not go in it. */
export interface SavedBackup {
  path: string;
  filesMissing: number;
}
/** Something done with an entry on this device. */
export interface ActivityEvent {
  at: number;
  what: "shown" | "copied" | "filled" | "signedIn" | "added" | "changed" | "deleted" | "restored" | "exported" | "sent" | "other";
  /** Empty for several at once. */
  id: string;
  title: string;
  /** "password", "totp", "notes", a kind's own field, or the user's name for theirs; empty for the entry itself. */
  field: string;
  /** The website or program it went to. */
  place: string;
}
/** What to send by a link: values of an entry, by field, and what the page that opens it calls them. */
export interface ShareOrder {
  id: string | null;
  title: string;
  parts: { field: string; name: string }[];
  text: string;
  /** 1 to 10. */
  opens: number;
  /** 1 to 168. */
  hours: number;
  /** "" for none. */
  password: string;
}
/** A link that was sent. Its key stays in Rust. */
export interface SentLink {
  id: string;
  title: string;
  password: boolean;
  opensLeft: number;
  opened: number;
  openedAt: string | null;
  /** Wrong passwords tried on it; the tenth closes it. */
  wrong: number;
  /** As the account writes a time: "2026-12-28T17:00:00+00:00". */
  createdAt: string;
  expiresAt: string;
}
export type AliasService = "addy" | "simplelogin";
/** The email alias service in use. Its key stays in Rust. */
export interface AliasInfo {
  service: AliasService;
  /** What new addresses are under, and what they could be (addy.io). */
  domain: string;
  domains: string[];
}
/** A device with this vault. */
export interface VaultDevice {
  id: string;
  name: string;
  system: string;
  version: string;
  seen: number;
  this: boolean;
  /** Since when it is to delete its copy; null: it is not. */
  removedAt: number | null;
}
/** What the last check for leaks found, by entry; `since`: since when it had that password. */
export interface LeakRecord {
  checkedAt: number;
  found: Record<string, { count: number; since: number }>;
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
/** Something waits for the master password (no Windows Hello here): a website's passkey, a guarded entry of this name, or a signature (then `site` says who wants to sign what). */
export interface VerifyRequest {
  id: number;
  site: string;
  what?: "passkey" | "entry" | "signature";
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
  /** null, or left out: the saved ones stay. */
  notes?: string | null;
  favorite: boolean;
  folder: string;
  /** The 2FA key or its otpauth:// link; leave out to keep it, "" removes it. */
  totp?: string;
  /** All it is to have; leave out to keep them as they are. */
  fields?: FieldInput[];
  tags?: string[];
  guarded?: boolean;
  leftOut?: boolean;
  /** The shared vault a new one goes in; one that is there stays where it is. */
  vault?: string | null;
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
  /** Looks every password up in known leaks, and keeps what it found. */
  checkLeaks(): Promise<LeakRecord>;
  /** What the last check found; null: there was none. */
  leaks(): Promise<LeakRecord | null>;
  setWeeklyLeakCheck(on: boolean): Promise<void>;
  /** The weekly check found leaks nobody knew of: how many. */
  onLeaksFound(handler: (count: number) => void): Promise<() => void>;
  /** The user confirms it is them, for a guarded entry: with Windows Hello (a face, a finger), or `master`. False: that cannot be asked here, so the master password is. */
  confirm(id: string, master?: string): Promise<boolean>;
  activity(): Promise<ActivityEvent[]>;
  /** Off, what there is goes too. */
  setActivity(on: boolean): Promise<void>;
  activityForget(): Promise<void>;
  /** null: nobody is signed in. */
  devices(): Promise<VaultDevice[] | null>;
  /** Has another device delete its copy of the vault the next time it is online. */
  deviceRemove(id: string): Promise<void>;
  /** This device was removed: its copy of the vault is gone, and it is signed out. */
  onRemoved(handler: () => void): Promise<() => void>;
  /** The security check stops suggesting `what` for a login, or starts again. */
  settle(id: string, what: "2fa" | "passkey", settled: boolean): Promise<void>;
  /** The website's own page for changing the password, if it has one. */
  changeAddress(url: string): Promise<string | null>;
  onLeaksProgress(handler: (done: number, total: number) => void): Promise<() => void>;
  /** Encrypts it, puts it in the account and copies the link. */
  shareSend(order: ShareOrder): Promise<SentLink>;
  /** null: nobody is signed in. */
  shares(): Promise<SentLink[] | null>;
  /** The link on the clipboard once more. */
  shareCopy(id: string): Promise<void>;
  /** From now on the link opens nothing. */
  shareEnd(id: string): Promise<void>;
  spaces(): Promise<SpaceInfo[]>;
  spaceMake(name: string): Promise<string>;
  spaceRename(id: string, name: string): Promise<void>;
  /** Its owner ends it for everyone. */
  spaceLeave(id: string): Promise<void>;
  memberOut(id: string, member: string): Promise<void>;
  memberRole(id: string, member: string, role: SpaceRole): Promise<void>;
  spaceInvite(id: string, role: SpaceRole): Promise<Invitation>;
  invitations(): Promise<Invitation[]>;
  /** `words`: the ones the user said are the same on both screens. */
  invitationConfirm(id: string, words: string): Promise<void>;
  invitationCancel(id: string): Promise<void>;
  invitationLook(code: string): Promise<Preview>;
  invitationAccept(code: string): Promise<Joining>;
  joinings(): Promise<Joining[]>;
  joiningForget(id: string): Promise<void>;
  /** Puts entries in a shared vault, or in the user's own for null. How many. */
  moveVault(ids: string[], to: string | null, copy: boolean): Promise<number>;
  onNews(handler: (news: News[]) => void): Promise<() => void>;
  /** null: nobody is signed in. */
  emergency(): Promise<EmergencyAccess[] | null>;
  /** Whether the account can write the emails a request needs. */
  emergencyReady(): Promise<boolean>;
  emergencyInvite(days: number): Promise<Invitation>;
  /** Asks for the master password: this contact may get to see everything. */
  emergencyConfirm(id: string, words: string, master: string): Promise<void>;
  emergencyDays(id: string, days: number): Promise<void>;
  /** A "no" also closes one that is open. */
  emergencyAnswer(id: string, yes: boolean): Promise<void>;
  emergencyEnd(id: string): Promise<void>;
  emergencyAsk(id: string): Promise<string>;
  emergencyOpen(id: string): Promise<Opened>;
  emergencyClose(): Promise<void>;
  emergencyValue(entry: string, field: string): Promise<string>;
  emergencyCode(entry: string): Promise<TotpCode>;
  emergencyCopy(entry: string, field: string): Promise<void>;
  /** What waits for the user, as the last sync found it: known also while the vault is locked. */
  emergencyRequests(): Promise<EmergencyRequest[]>;
  onEmergency(handler: (requests: EmergencyRequest[]) => void): Promise<() => void>;
  /** `data`: what is in the file, as base64. */
  fileAdd(id: string, name: string, data: string): Promise<FileInfo>;
  fileRemove(id: string, file: string): Promise<void>;
  filePlaces(id: string): Promise<FilePlace[]>;
  fileShow(id: string, file: string): Promise<Picture>;
  /** Where the user says (a phone: the share sheet); null when they changed their mind. */
  fileSave(id: string, file: string): Promise<string | null>;
  /** A new SSH key, as an entry: its id. */
  sshMake(title: string, comment: string): Promise<string>;
  /** One the user has. Rejects with `NEEDS_PASSPHRASE` until its passphrase is given. */
  sshImport(title: string, text: string, passphrase: string): Promise<string>;
  sshAgent(): Promise<SshAgentStatus>;
  sshAgentSet(on: boolean): Promise<SshAgentStatus>;
  /** Git uses Windows' ssh, which asks the agent, or its own again. */
  sshGit(on: boolean): Promise<SshAgentStatus>;
  /** Two random words and a number. */
  username(): Promise<string>;
  aliasInfo(): Promise<AliasInfo | null>;
  /** Checks the key with the service and keeps it in the vault. */
  aliasConnect(service: AliasService, key: string): Promise<AliasInfo>;
  aliasDomain(domain: string): Promise<AliasInfo>;
  aliasForget(): Promise<void>;
  /** A new address, for the website `site`. */
  aliasMake(site: string): Promise<string>;
  generate(options: GeneratorOptions): Promise<string>;
  /** How the user likes new passwords made, here and in the browser; null: never said. */
  generatorOptions(): Promise<GeneratorOptions | null>;
  keepGenerator(options: GeneratorOptions): Promise<void>;
  strength(password: string): Promise<Strength>;
  importPick(): Promise<ImportPreview | null>;
  importFile(path: string, backupPassword?: string): Promise<ImportResult>;
  /** Every entry, encrypted with `password`; the master password again first. */
  exportBackup(password: string, master: string, withFiles: boolean): Promise<SavedBackup | null>;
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
  leaks: () => invoke("passwords_leaks"),
  setWeeklyLeakCheck: (on) => invoke("passwords_set_weekly_leak_check", { on }),
  onLeaksFound: (handler) => listen<number>("passwords-leaks-found", (event) => handler(event.payload)),
  confirm: (id, master) => invoke("passwords_confirm", { id, master }),
  activity: () => invoke("passwords_activity"),
  setActivity: (on) => invoke("passwords_activity_set", { on }),
  activityForget: () => invoke("passwords_activity_forget"),
  devices: () => invoke("passwords_devices"),
  deviceRemove: (id) => invoke("passwords_device_remove", { id }),
  onRemoved: (handler) => listen("passwords-removed", () => handler()),
  settle: (id, what, settled) => invoke("passwords_settle", { id, what, settled }),
  changeAddress: (url) => invoke("passwords_change_address", { url }),
  onLeaksProgress: (handler) => listen<[number, number]>("passwords-leaks", (event) => handler(...event.payload)),
  shareSend: (order) => invoke("passwords_share_send", { order }),
  shares: () => invoke("passwords_shares"),
  shareCopy: (id) => invoke("passwords_share_copy", { id }),
  shareEnd: (id) => invoke("passwords_share_end", { id }),
  spaces: () => invoke("passwords_spaces"),
  spaceMake: (name) => invoke("passwords_space_make", { name }),
  spaceRename: (id, name) => invoke("passwords_space_rename", { id, name }),
  spaceLeave: (id) => invoke("passwords_space_leave", { id }),
  memberOut: (id, member) => invoke("passwords_member_out", { id, member }),
  memberRole: (id, member, role) => invoke("passwords_member_role", { id, member, role }),
  spaceInvite: (id, role) => invoke("passwords_space_invite", { id, role }),
  invitations: () => invoke("passwords_invitations"),
  invitationConfirm: (id, words) => invoke("passwords_invitation_confirm", { id, words }),
  invitationCancel: (id) => invoke("passwords_invitation_cancel", { id }),
  invitationLook: (code) => invoke("passwords_invitation_look", { code }),
  invitationAccept: (code) => invoke("passwords_invitation_accept", { code }),
  joinings: () => invoke("passwords_joinings"),
  joiningForget: (id) => invoke("passwords_joining_forget", { id }),
  moveVault: (ids, to, copy) => invoke("passwords_move_vault", { ids, to, copy }),
  emergency: () => invoke("passwords_emergency"),
  emergencyReady: () => invoke("passwords_emergency_ready"),
  emergencyInvite: (days) => invoke("passwords_emergency_invite", { days }),
  emergencyConfirm: (id, words, master) => invoke("passwords_emergency_confirm", { id, words, master }),
  emergencyDays: (id, days) => invoke("passwords_emergency_days", { id, days }),
  emergencyAnswer: (id, yes) => invoke("passwords_emergency_answer", { id, yes }),
  emergencyEnd: (id) => invoke("passwords_emergency_end", { id }),
  emergencyAsk: (id) => invoke("passwords_emergency_ask", { id }),
  emergencyOpen: (id) => invoke("passwords_emergency_open", { id }),
  emergencyClose: () => invoke("passwords_emergency_close"),
  emergencyValue: (entry, field) => invoke("passwords_emergency_value", { entry, field }),
  emergencyCode: (entry) => invoke("passwords_emergency_code", { entry }),
  emergencyCopy: (entry, field) => invoke("passwords_emergency_copy", { entry, field }),
  emergencyRequests: () => invoke("passwords_emergency_requests"),
  onEmergency: (handler) => listen<EmergencyRequest[]>("passwords-emergency", (event) => handler(event.payload)),
  onNews: (handler) => listen<News[]>("passwords-news", (event) => handler(event.payload)),
  fileAdd: (id, name, data) => invoke("passwords_file_add", { id, name, data }),
  fileRemove: (id, file) => invoke("passwords_file_remove", { id, file }),
  filePlaces: (id) => invoke("passwords_file_places", { id }),
  fileShow: (id, file) => invoke("passwords_file_show", { id, file }),
  fileSave: (id, file) => invoke("passwords_file_save", { id, file }),
  sshMake: (title, comment) => invoke("passwords_ssh_make", { title, comment }),
  sshImport: (title, text, passphrase) => invoke("passwords_ssh_import", { title, text, passphrase }),
  sshAgent: () => invoke("passwords_ssh_agent"),
  sshAgentSet: (on) => invoke("passwords_ssh_agent_set", { on }),
  sshGit: (on) => invoke("passwords_ssh_git", { on }),
  username: () => invoke("passwords_username"),
  aliasInfo: () => invoke("passwords_alias_info"),
  aliasConnect: (service, key) => invoke("passwords_alias_connect", { service, key }),
  aliasDomain: (domain) => invoke("passwords_alias_domain", { domain }),
  aliasForget: () => invoke("passwords_alias_forget"),
  aliasMake: (site) => invoke("passwords_alias_make", { site }),
  generate: (options) => invoke("passwords_generate", { options }),
  strength: (password) => invoke("passwords_strength", { password }),
  importPick: () => invoke("passwords_import_pick"),
  importFile: (path, backupPassword) => invoke("passwords_import", { path, backupPassword }),
  exportBackup: (password, master, withFiles) => invoke("passwords_export", { password, master, withFiles }),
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
/** What an SSH key locked with a passphrase answers with until it is given. */
export const NEEDS_PASSPHRASE = "needsPassphrase";
/** What a guarded entry's secret answers with until the user confirmed it is them. */
export const CONFIRM_FIRST = "confirmFirst";
/** What is thrown when they did not: their own choice, so nothing went wrong (`sayError`). */
export const NOT_CONFIRMED = "You did not confirm it is you.";
let confirmEntry: (id: string) => Promise<boolean> = async () => false;
/** Who asks the user (the page's state). */
export function onConfirmFirst(ask: (id: string) => Promise<boolean>) {
  confirmEntry = ask;
}
/* Everything that gives out a secret of an entry, or takes its guard off, has the user asked when the entry says so, and then goes on: what calls it need not know. */
function asking(api: PasswordsApi): PasswordsApi {
  const confirmed = async <T>(id: string | undefined, work: () => Promise<T>): Promise<T> => {
    try {
      return await work();
    } catch (error) {
      if (!id || errorMessage(error) !== CONFIRM_FIRST) throw error;
      if (!(await confirmEntry(id))) throw new Error(NOT_CONFIRMED);
      return work();
    }
  };
  return {
    ...api,
    reveal: (id, field) => confirmed(id, () => api.reveal(id, field)),
    history: (id) => confirmed(id, () => api.history(id)),
    copy: (id, field) => confirmed(id, () => api.copy(id, field)),
    wifiQr: (id) => confirmed(id, () => api.wifiQr(id)),
    save: (entry) => confirmed(entry.id, () => api.save(entry)),
    fileShow: (id, file) => confirmed(id, () => api.fileShow(id, file)),
    fileSave: (id, file) => confirmed(id, () => api.fileSave(id, file)),
    shareSend: (order) => confirmed(order.id ?? undefined, () => api.shareSend(order)),
    windowsFill: (id, field) => confirmed(id, () => api.windowsFill(id, field)),
  };
}
/* A plain browser (`npx vite`) gets a vault in memory with made-up logins, to work on the page. It never ships. */
export const passwordsApi: PasswordsApi = asking(
  import.meta.env.DEV && (!isTauri() || "myleSampleVault" in window) ? (await import("./preview-api")).previewApi() : tauriApi,
);
