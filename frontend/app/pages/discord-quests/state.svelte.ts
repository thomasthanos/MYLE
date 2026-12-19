// One page's worth of state, kept in a singleton so it survives navigating away
// (the page component is destroyed each time) and so the live session can be
// picked up again where it was.
import { isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { confirm } from "../../../lib/confirm.svelte";
import { errorMessage as message } from "../../../lib/errors";
import { toast } from "../../../lib/toast.svelte";
import {
  QUESTS_EVENTS,
  discordQuestsApi,
  type AccountInfo,
  type ClaimOutcome,
  type DbSettings,
  type LogLine,
  type Presence,
  type ProgressEvent,
  type Quest,
  type QuestAccess,
  type SessionSnapshot,
  type Status,
} from "./api";
import {
  actionLabel,
  artworkOf,
  countByStatus,
  primaryAction,
  settledCount,
  visibleQuests,
  isAutomatable,
  unsupportedCount,
  withoutSettled,
  type QuestAction,
  type StatusTab,
  type TypeTab,
} from "./model";

/** A revisit within this window reuses what was already fetched. */
const FRESH_MS = 5 * 60_000;
/** How long after a session change the list is fetched again. */
const REFRESH_DELAY_MS = 900;

class DiscordQuests {
  status = $state<Status | null>(null);
  quests = $state<Quest[]>([]);
  /** What Discord said about this account's own access, with the list. */
  access = $state<QuestAccess | null>(null);
  logs = $state<LogLine[]>([]);
  session = $state<SessionSnapshot | null>(null);
  loading = $state(false);
  refreshing = $state(false);
  error = $state<string | null>(null);
  /** The quest a button was just pressed on, so only it shows a spinner. */
  busyQuest = $state<string | null>(null);
  tab = $state<StatusTab>("all");
  type = $state<TypeTab>("all");
  search = $state("");
  /** Claimed and expired quests are hidden unless this is on. */
  showSettled = $state(false);
  /** Quests only Discord can finish are hidden unless this is on. */
  showUnsupported = $state(false);
  authOpen = $state(false);
  authBusy = $state(false);
  authError = $state<string | null>(null);
  activityOpen = $state(false);
  settingsBusy = $state(false);
  /** When Discord last reported this session's progress, for the smooth bar. */
  lastProgressAt = $state(0);
  /** A quest to point at once Discord is open, so the right card pulses. */
  highlightId = $state<string | null>(null);
  /** Quests Discord wanted a captcha for: the card offers Claim in Discord. */
  captcha = $state<Record<string, boolean>>({});
  /** Set when the list could not be refreshed, so the page can offer Retry. */
  listFailed = $state(false);

  #unlisten: UnlistenFn[] = [];
  #attached = false;
  #loadedAt = 0;
  #refreshTimer: ReturnType<typeof setTimeout> | null = null;
  #loadPromise: Promise<void> | null = null;
  #loadSignal: AbortSignal | undefined;
  #credentialVersion = 0;

  /** Every quest worth a card: the claimed and the expired only if asked for. */
  readonly base = $derived(
    (this.showSettled ? this.quests : withoutSettled(this.quests)).filter(
      (quest) => this.showUnsupported || isAutomatable(quest),
    ),
  );
  readonly counts = $derived(countByStatus(this.base));
  readonly visible = $derived(visibleQuests(this.base, this.tab, this.type, this.search));
  /** How many the page is holding back, so it can say so. */
  readonly hidden = $derived(settledCount(this.quests));
  /** How many only Discord can finish, so the page can offer to show them. */
  readonly unsupported = $derived(unsupportedCount(this.quests));
  readonly hasToken = $derived(this.status?.hasToken ?? false);
  /** Only a new sign-in helps: asking Discord again does not. */
  readonly tokenRefused = $derived(this.hasToken && (this.status?.tokenRefused ?? false));
  readonly account = $derived<AccountInfo | null>(this.status?.account ?? null);
  readonly presence = $derived<Presence | null>(this.status?.presence ?? null);
  readonly settings = $derived<DbSettings | null>(this.status?.settings ?? null);
  readonly running = $derived(this.session?.state === "running" || this.session?.state === "paused");
  readonly activeQuest = $derived<Quest | null>(this.session?.quest ?? null);
  readonly autoPilot = $derived(this.session?.autoPilot ?? false);
  readonly hasFilter = $derived(this.tab !== "all" || this.type !== "all" || this.search.trim().length > 0);

  actionFor(quest: Quest): QuestAction {
    return primaryAction(quest, this.session);
  }

  labelFor(quest: Quest): string {
    return actionLabel(this.actionFor(quest));
  }

  async attach() {
    if (this.#attached || !isTauri()) {
      this.#attached = true;
      return;
    }
    this.#attached = true;
    this.#unlisten.push(
      await listen<SessionSnapshot>(QUESTS_EVENTS.status, (event) => this.onStatus(event.payload)),
    );
    this.#unlisten.push(
      await listen<ProgressEvent>(QUESTS_EVENTS.progress, (event) => this.onProgress(event.payload)),
    );
    this.#unlisten.push(await listen<LogLine>(QUESTS_EVENTS.log, (event) => this.appendLog(event.payload)));
  }

  detach() {
    for (const off of this.#unlisten) off();
    this.#unlisten = [];
    this.#attached = false;
    if (this.#refreshTimer) {
      clearTimeout(this.#refreshTimer);
      this.#refreshTimer = null;
    }
  }

  /** Everything the page needs: the token, the account, the client, the session. */
  async load(force = false, signal?: AbortSignal) {
    if (signal?.aborted) return;
    if (!isTauri()) {
      this.error = "This page works in the app; it has no Discord access in a browser preview.";
      return;
    }
    if (this.#loadPromise) {
      const pendingSignal = this.#loadSignal;
      await this.#loadPromise;
      if (pendingSignal?.aborted && !signal?.aborted) {
        await this.load(force, signal);
      } else if (pendingSignal && !signal && this.hasToken && !this.account) {
        void this.checkAccount();
      }
      return;
    }
    if (!force && this.status && !this.error && Date.now() - this.#loadedAt < FRESH_MS) {
      if (!signal) {
        void this.syncSession();
        if (this.hasToken && !this.account) void this.checkAccount();
      }
      return;
    }
    const cold = !this.status || this.quests.length === 0;
    if (cold) this.loading = true;
    const version = this.#credentialVersion;
    this.#loadSignal = signal;
    const task = (async () => {
      try {
        const status = await discordQuestsApi.status();
        if (signal?.aborted || version !== this.#credentialVersion) return;
        this.status = status;
        this.session = status.session;
        this.error = null;
        const logs = await discordQuestsApi.logs().catch(() => []);
        if (signal?.aborted || version !== this.#credentialVersion) return;
        this.logs = logs;
        if (!signal && status.hasToken && !status.account) {
          void this.checkAccount();
        }
        if (status.hasToken) {
          await this.refreshQuests(signal);
        }
        if (!signal?.aborted && version === this.#credentialVersion) this.#loadedAt = Date.now();
      } catch (error) {
        if (!signal?.aborted && version === this.#credentialVersion) this.error = message(error);
      } finally {
        this.loading = false;
        this.#loadPromise = null;
        this.#loadSignal = undefined;
      }
    })();
    this.#loadPromise = task;
    await task;
  }

  /** Preloads Discord Quests data in the background and returns artwork URLs to warm-decode. */
  async preload(signal: AbortSignal): Promise<string[]> {
    await this.load(false, signal);
    if (signal.aborted || this.error) return [];
    const urls: (string | null | undefined)[] = [this.account?.avatarUrl];
    for (const quest of this.visible.slice(0, 4)) {
      urls.push(artworkOf(quest), quest.iconUrl);
    }
    return urls.filter((url): url is string => !!url);
  }

  async syncSession() {
    if (!isTauri()) return;
    try {
      const next = await discordQuestsApi.session();
      this.session = next;
      this.status = this.status ? { ...this.status, session: next } : this.status;
      if (next.quest) {
        this.lastProgressAt = Date.now();
        const at = this.quests.findIndex((quest) => quest.id === next.quest!.id);
        if (at >= 0) {
          this.quests[at] = {
            ...this.quests[at],
            progressSeconds: next.progressSeconds,
            targetSeconds: next.targetSeconds || this.quests[at].targetSeconds,
            progressRatio: next.fraction,
          };
        }
      }
    } catch {
      // A status that cannot be read is not worth a message: the next load retries.
    }
  }

  async refreshPresence() {
    if (!isTauri()) return;
    try {
      const presence = await discordQuestsApi.presence();
      if (this.status) this.status = { ...this.status, presence };
    } catch {
      // The pill keeps what it had.
    }
  }

  async checkAccount() {
    if (!isTauri() || !this.hasToken) return;
    const version = this.#credentialVersion;
    try {
      const account = await discordQuestsApi.account();
      if (version !== this.#credentialVersion) return;
      if (this.status) this.status = { ...this.status, account };
    } catch (error) {
      if (version !== this.#credentialVersion) return;
      if (this.status) this.status = { ...this.status, account: null };
      await this.#askWhy(version);
      // The page says so itself when the sign-in is over.
      if (!this.tokenRefused) toast.error(`Discord did not say who this account is: ${message(error)}`);
    }
  }

  /** After a failed call: whether the sign-in itself is over, or only that call failed. */
  async #askWhy(version: number) {
    const status = await discordQuestsApi.status().catch(() => null);
    if (status && version === this.#credentialVersion) this.status = status;
  }

  async refreshQuests(signal?: AbortSignal) {
    if (signal?.aborted || !isTauri() || !this.hasToken || this.refreshing) return;
    const version = this.#credentialVersion;
    this.refreshing = true;
    try {
      const page = await discordQuestsApi.quests();
      if (signal?.aborted || version !== this.#credentialVersion) return;
      this.quests = page.quests;
      this.access = page.access;
      this.listFailed = false;
      this.error = null;
    } catch (error) {
      if (signal?.aborted || version !== this.#credentialVersion) return;
      this.listFailed = true;
      this.error = message(error);
      await this.#askWhy(version);
    } finally {
      if (version === this.#credentialVersion) this.refreshing = false;
    }
  }

  async saveToken(token: string): Promise<boolean> {
    if (!isTauri() || this.authBusy) return false;
    this.authBusy = true;
    this.authError = null;
    try {
      const account = await discordQuestsApi.setToken(token);
      this.resetAccountData();
      this.authOpen = false;
      toast.success(`Signed in as ${account.displayName}.`);
      if (this.status) {
        this.status = { ...this.status, hasToken: true, tokenRefused: false, account };
        await this.refreshQuests();
      } else {
        await this.#loadPromise;
        await this.load(true);
      }
      return true;
    } catch (error) {
      this.authError = message(error);
      return false;
    } finally {
      this.authBusy = false;
    }
  }

  async forgetToken() {
    const ok = await confirm({
      title: "Forget the Discord token?",
      message:
        "The token is deleted from this PC and from your MYLE account, and MYLE stops using the Discord account. Quests already accepted stay accepted in Discord.",
      confirmLabel: "Forget token",
      danger: true,
    });
    if (!ok || this.authBusy) return;
    this.authBusy = true;
    try {
      await discordQuestsApi.clearToken();
      this.resetAccountData();
      if (this.status) this.status = { ...this.status, hasToken: false, tokenRefused: false, account: null };
      this.session = null;
      this.logs = [];
      toast.info("The Discord token was removed from this PC.");
    } catch (error) {
      toast.error(message(error));
    } finally {
      this.authBusy = false;
    }
  }

  private resetAccountData() {
    this.#credentialVersion += 1;
    this.quests = [];
    this.access = null;
    this.captcha = {};
    this.refreshing = false;
    this.listFailed = false;
    this.error = null;
  }

  async enroll(quest: Quest) {
    this.busyQuest = quest.id;
    try {
      await discordQuestsApi.enroll(quest.id);
      toast.success(`“${quest.gameName}” accepted. You can start it now.`);
      await this.refreshQuests();
    } catch (error) {
      toast.error(`Could not accept “${quest.gameName}”: ${message(error)}`);
    } finally {
      this.busyQuest = null;
    }
  }

  async start(quest: Quest) {
    if (!this.hasToken) {
      this.authOpen = true;
      return;
    }
    this.busyQuest = quest.id;
    try {
      await discordQuestsApi.start(quest.id, this.autoPilot);
      toast.info(`Starting “${quest.gameName}”.`);
      await this.syncSession();
    } catch (error) {
      toast.error(message(error));
    } finally {
      this.busyQuest = null;
    }
  }

  async pause(paused: boolean) {
    try {
      await discordQuestsApi.pause(paused);
      await this.syncSession();
    } catch (error) {
      toast.error(message(error));
    }
  }

  async stop() {
    try {
      await discordQuestsApi.stop();
    } catch (error) {
      toast.error(message(error));
    }
  }

  /**
   * Tries a reward. When Discord answers that it wants a captcha, the card stops
   * offering this button at all: only a person can answer one, so the page sends
   * the user to Discord's own Quests page instead of pretending.
   */
  async claim(quest: Quest): Promise<boolean> {
    this.busyQuest = quest.id;
    try {
      const outcome: ClaimOutcome = await discordQuestsApi.claim(quest.id);
      if (outcome.claimed) {
        toast.success(outcome.message);
        this.captcha = { ...this.captcha, [quest.id]: false };
        void this.refreshQuests();
        return true;
      }
      if (outcome.needsCaptcha) {
        this.captcha = { ...this.captcha, [quest.id]: true };
      }
      toast.info(outcome.message);
      return false;
    } catch (error) {
      this.captcha = { ...this.captcha, [quest.id]: true };
      toast.error(`Could not claim “${quest.gameName}”: ${message(error)}`);
      return false;
    } finally {
      this.busyQuest = null;
    }
  }

  async runAction(quest: Quest) {
    const action = this.actionFor(quest);
    if (action === "enroll") await this.enroll(quest);
    else if (action === "start") await this.start(quest);
    else if (action === "claim") await this.claim(quest);
  }

  async setAutoPilot(on: boolean) {
    if (!isTauri() || this.settingsBusy) return;
    this.settingsBusy = true;
    try {
      await discordQuestsApi.autoPilot(on);
      if (this.status) {
        this.status = { ...this.status, settings: { ...(this.settings ?? ({} as DbSettings)), autoPilot: on } };
      }
      await this.syncSession();
    } catch (error) {
      toast.error(`Auto-Pilot could not be ${on ? "started" : "stopped"}: ${message(error)}`);
    } finally {
      this.settingsBusy = false;
    }
  }

  async patchSettings(partial: Partial<DbSettings>) {
    const current = this.settings;
    if (!isTauri() || !current || this.settingsBusy) return;
    this.settingsBusy = true;
    try {
      const saved = await discordQuestsApi.setSettings({ ...current, ...partial });
      if (this.status) this.status = { ...this.status, settings: saved };
    } catch (error) {
      toast.error(`The setting was not saved: ${message(error)}`);
    } finally {
      this.settingsBusy = false;
    }
  }

  async clearLogs() {
    try {
      await discordQuestsApi.clearLogs();
      this.logs = [];
    } catch (error) {
      toast.error(message(error));
    }
  }

  async clearCache() {
    const ok = await confirm({
      title: "Clear cached game files?",
      message: "MYLE will download Discord's game list again and remove old cached game executables that are not in use.",
      confirmLabel: "Clear cache",
    });
    if (!ok) return;
    try {
      const removed = await discordQuestsApi.clearCache();
      toast.success(removed === 0 ? "Nothing was cached." : `${removed} cached file(s) removed.`);
    } catch (error) {
      toast.error(message(error));
    }
  }

  /**
   * Opens Discord at its own Quests page, which is the only place an activity is
   * launched and a captcha answered, and points at the quest by name: Discord's
   * page has no per-quest link, so the card pulses when the user comes back.
   */
  async openDiscord(quest: Quest | null = null) {
    if (!isTauri()) return;
    try {
      if (quest) {
        this.highlightId = quest.id;
        window.setTimeout(() => {
          if (this.highlightId === quest.id) this.highlightId = null;
        }, 20_000);
      }
      const inApp = await discordQuestsApi.openDiscord();
      const named = quest ? `“${quest.questName || quest.gameName}” is the one` : "the quest is there";
      toast.info(
        inApp
          ? `Discord is open at its Quests page — ${named}.`
          : `Discord's Quests page is open in your browser — ${named}.`,
      );
    } catch (error) {
      toast.error(message(error));
    }
  }

  async openUrl(url: string) {
    try {
      const { openUrl } = await import("@tauri-apps/plugin-opener");
      await openUrl(url);
    } catch {
      window.open(url, "_blank", "noopener");
    }
  }

  private onStatus(next: SessionSnapshot) {
    const previous = this.session;
    this.session = next;
    if (this.status) this.status = { ...this.status, session: next };
    const active = next.quest;
    if (active) {
      this.lastProgressAt = Date.now();
      const at = this.quests.findIndex((quest) => quest.id === active.id);
      if (at >= 0) this.quests[at] = active;
    }
    // A new sign-in, or one brought by the MYLE account, while this page was open.
    if (this.tokenRefused || !this.hasToken) {
      void this.#askWhy(this.#credentialVersion).then(() => {
        if (this.hasToken && !this.tokenRefused) return this.refreshQuests();
      });
    }
    const ended = previous && previous.state !== null && next.state === null;
    if (ended) {
      // A refusal is an error; a stop says why; anything else finished.
      if (next.lastError) toast.error(next.lastError);
      else if (next.stoppedReason) toast.info(next.stoppedReason);
      else if (next.completed > 1) toast.success(`${next.completed} quests finished — their rewards are ready to claim.`);
      else toast.success("Quest finished — its reward is ready to claim.");
      this.scheduleRefresh();
    } else if (previous?.quest?.id !== next.quest?.id || previous?.state !== next.state) {
      this.scheduleRefresh();
    }
  }

  private onProgress(event: ProgressEvent) {
    this.lastProgressAt = Date.now();
    const session = this.session;
    if (session) {
      this.session = {
        ...session,
        progressSeconds: event.progressSeconds,
        targetSeconds: event.targetSeconds || session.targetSeconds,
        fraction: event.fraction,
        etaSeconds: event.etaSeconds,
      };
    }
    const at = this.quests.findIndex((quest) => quest.id === event.questId);
    if (at >= 0) {
      this.quests[at] = {
        ...this.quests[at],
        progressSeconds: event.progressSeconds,
        targetSeconds: event.targetSeconds || this.quests[at].targetSeconds,
        progressRatio: event.fraction,
      };
    }
  }

  private appendLog(line: LogLine) {
    const next = [...this.logs, line];
    this.logs = next.length > 500 ? next.slice(next.length - 500) : next;
  }

  private scheduleRefresh() {
    if (this.#refreshTimer) clearTimeout(this.#refreshTimer);
    this.#refreshTimer = setTimeout(() => {
      this.#refreshTimer = null;
      void this.refreshQuests();
    }, REFRESH_DELAY_MS);
  }
}

export const discordQuests = new DiscordQuests();
