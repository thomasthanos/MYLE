<script lang="ts">
  // The GitHub account (the GitHub CLI's sign-in, or a pasted token) and the AI providers: their keys (checked, then kept encrypted on this PC), order and models.
  import { onDestroy, onMount, untrack } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import GripVertical from "@lucide/svelte/icons/grip-vertical";
  import Download from "@lucide/svelte/icons/download";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import LogOut from "@lucide/svelte/icons/log-out";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import Badge from "../../../lib/components/Badge.svelte";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import Disclosure from "../../../lib/components/Disclosure.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  import Tabs from "../../../lib/components/Tabs.svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { confirm } from "../../../lib/confirm.svelte";
  import { toast } from "../../../lib/toast.svelte";
  import { githubReleasesApi as api, messageOf, problemOf, type AiView, type GhStatus, type ProviderId, type ProviderView } from "./api";
  import GithubMark from "./GithubMark.svelte";
  import { githubReleases as gr, installTool } from "./state.svelte";
  let { section, aiOnly = false, onAiChange, onclose }: {
    section: "account" | "ai";
    aiOnly?: boolean;
    onAiChange?: (view: AiView) => void;
    onclose: () => void;
  } = $props();
  let current = $state<"account" | "ai">(untrack(() => aiOnly ? "ai" : section));
  const account = $derived(gr.page?.account ?? null);
  let standaloneAi = $state<AiView | null>(null);
  let aiLoading = $state(false);
  let aiError = $state("");
  const ai = $derived(aiOnly ? standaloneAi : gr.page?.ai ?? null);
  // ─── Account ───
  let gh = $state<GhStatus | null>(null);
  let connecting = $state(false);
  let token = $state("");
  let waitingForLogin = $state(false);
  let poll: ReturnType<typeof setInterval> | undefined;
  onMount(() => {
    if (aiOnly) void loadAi();
    else void loadGh();
  });
  onDestroy(() => clearInterval(poll));
  async function loadGh() {
    try {
      gh = await api.ghStatus();
    } catch {
      gh = { installed: !!gr.page?.gh, signedIn: false };
    }
  }
  async function connectGh() {
    connecting = true;
    try {
      gr.setPage(await api.connectGh());
      toast.success(`Connected as ${gr.page?.account?.login}.`);
      void gr.refreshSelected(true);
    } catch (error) {
      gr.showProblem(problemOf(error));
    } finally {
      connecting = false;
    }
  }
  async function ghLogin() {
    try {
      await api.ghLogin();
      waitingForLogin = true;
      const started = Date.now();
      clearInterval(poll);
      // One check at a time: a slow answer must not let the next one connect a second time.
      let checking = false;
      poll = setInterval(async () => {
        if (checking) return;
        if (Date.now() - started > 5 * 60_000) {
          clearInterval(poll);
          waitingForLogin = false;
          return;
        }
        checking = true;
        const status = await api.ghStatus().catch(() => null);
        if (status?.signedIn && waitingForLogin) {
          clearInterval(poll);
          waitingForLogin = false;
          gh = status;
          await connectGh();
        }
        checking = false;
      }, 3000);
    } catch (error) {
      toast.error(messageOf(error));
    }
  }
  async function connectToken() {
    if (!token.trim()) return;
    connecting = true;
    try {
      gr.setPage(await api.connectToken(token));
      token = "";
      toast.success(`Connected as ${gr.page?.account?.login}.`);
      void gr.refreshSelected(true);
    } catch (error) {
      gr.showProblem(problemOf(error));
    } finally {
      connecting = false;
    }
  }
  async function disconnect() {
    const ok = await confirm({
      title: "Disconnect GitHub?",
      message: "MYLE forgets its copy of the token. Your GitHub CLI sign-in (if any) and git's own credentials stay.",
      confirmLabel: "Disconnect",
      danger: true,
    });
    if (!ok) return;
    try {
      gr.setPage(await api.disconnect());
    } catch (error) {
      toast.error(messageOf(error));
    }
  }
  const sections = [
    { id: "account", label: "GitHub account", icon: GithubMark },
    { id: "ai", label: "AI", icon: Sparkles },
  ] as const;
  const missingWorkflow = $derived(!!account && account.scopes.length > 0 && !account.scopes.includes("workflow"));
  // ─── AI ───
  let keys = $state<Partial<Record<ProviderId, string>>>({});
  let models = $state<Partial<Record<ProviderId, string>>>({});
  let saving = $state<ProviderId | null>(null);
  let testing = $state<ProviderId | null>(null);
  let ollamaModels = $state<string[] | null>(null);
  let ollamaUrl = $state(gr.page?.ai.ollamaUrl ?? "");
  $effect(() => {
    if (!ai) return;
    for (const p of ai.providers) {
      if (models[p.id] === undefined) models[p.id] = p.model === p.defaultModel ? "" : p.model;
    }
  });
  // Dragging a row by its handle previews the new order; it is saved on drop.
  let dragging = $state<ProviderId | null>(null);
  let preview = $state<ProviderId[] | null>(null);
  const ordered = $derived.by<ProviderView[]>(() => {
    if (!ai) return [];
    return (preview ?? ai.order).map((id) => ai.providers.find((p) => p.id === id)).filter((p): p is ProviderView => !!p);
  });
  /** The provider AI features use first: the first one set up. */
  const active = $derived(ordered.find((p) => p.ready)?.id ?? null);
  /** One row open at a time; with nothing set up, the first one. */
  let expanded = $state<ProviderId | null>(untrack(() => aiOnly ? null : firstUnconfigured(gr.page?.ai)));
  function firstUnconfigured(view: AiView | null | undefined): ProviderId | null {
    return view?.providers.some((p) => p.ready) ? null : (view?.order[0] ?? null);
  }
  function toggle(id: ProviderId) {
    expanded = expanded === id ? null : id;
  }
  type Status = { tone: "good" | "warn" | "plain"; text: string };
  function statusOf(p: ProviderView): Status {
    const limit = gr.aiLimits[p.id];
    if (limit && limit > now) {
      const seconds = Math.ceil((limit - now) / 1000);
      return { tone: "warn", text: seconds > 90 ? `Limit reached, about ${Math.ceil(seconds / 60)} min left` : "Limit reached" };
    }
    if (!p.needsKey) return ai?.ollamaEnabled ? { tone: p.ready ? "good" : "warn", text: p.ready ? "On" : "On, not running" } : { tone: "plain", text: "Off" };
    if (p.ready) return { tone: "good", text: p.keyHint ? `Key ${p.keyHint}` : "Ready" };
    return { tone: "plain", text: "Not set" };
  }
  let now = $state(Date.now());
  onMount(() => {
    const timer = setInterval(() => (now = Date.now()), 5000);
    return () => clearInterval(timer);
  });
  function startDrag(event: PointerEvent, id: ProviderId) {
    if (!ai || event.button !== 0) return;
    event.preventDefault();
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    dragging = id;
    preview = ai.order.slice();
  }
  function dragMove(event: PointerEvent) {
    if (!dragging || !preview) return;
    const row = document.elementFromPoint(event.clientX, event.clientY)?.closest<HTMLElement>("[data-provider]");
    const over = row?.dataset.provider as ProviderId | undefined;
    if (!over || over === dragging) return;
    const next = preview.slice();
    next.splice(next.indexOf(dragging), 1);
    next.splice(next.indexOf(over) + (preview.indexOf(over) > preview.indexOf(dragging) ? 1 : 0), 0, dragging);
    preview = next;
  }
  async function endDrag() {
    const order = preview;
    dragging = null;
    preview = null;
    if (!ai || !order || order.join() === ai.order.join()) return;
    ai.order = order;
    try {
      setAi(await api.aiSetSettings({ order }));
    } catch (error) {
      toast.error(messageOf(error));
    }
  }
  function handleKey(event: KeyboardEvent, id: ProviderId) {
    if (event.key === "ArrowUp" || event.key === "ArrowDown") {
      event.preventDefault();
      void move(id, event.key === "ArrowUp" ? -1 : 1);
    }
  }
  async function loadAi() {
    aiLoading = true;
    aiError = "";
    try {
      const settings = await api.aiGetSettings();
      ollamaUrl = settings.ollamaUrl ?? "";
      expanded = firstUnconfigured(settings);
      setAi(settings);
    } catch (error) {
      aiError = messageOf(error);
    } finally {
      aiLoading = false;
    }
  }
  function setAi(view: AiView) {
    if (aiOnly) standaloneAi = view;
    if (gr.page) gr.page.ai = view;
    onAiChange?.(view);
  }
  async function saveKey(p: ProviderView) {
    const key = keys[p.id]?.trim();
    if (!key) return;
    saving = p.id;
    try {
      setAi(await api.aiSetKey(p.id, key));
      keys[p.id] = "";
      toast.success(`${p.name} is ready.`);
    } catch (error) {
      toast.error(messageOf(error));
    } finally {
      saving = null;
    }
  }
  async function removeKey(p: ProviderView) {
    try {
      setAi(await api.aiRemoveKey(p.id));
    } catch (error) {
      toast.error(messageOf(error));
    }
  }
  async function move(id: ProviderId, by: number) {
    if (!ai) return;
    const order = ai.order.slice();
    const at = order.indexOf(id);
    const to = at + by;
    if (at < 0 || to < 0 || to >= order.length) return;
    [order[at], order[to]] = [order[to], order[at]];
    try {
      setAi(await api.aiSetSettings({ order }));
    } catch (error) {
      toast.error(messageOf(error));
    }
  }
  async function saveModel(p: ProviderView) {
    const all: Partial<Record<ProviderId, string>> = {};
    for (const [id, value] of Object.entries(models)) if (value?.trim()) all[id as ProviderId] = value.trim();
    try {
      setAi(await api.aiSetSettings({ models: all }));
    } catch (error) {
      toast.error(messageOf(error));
    }
    void p;
  }
  async function setOllama(enabled: boolean) {
    try {
      setAi(await api.aiSetSettings({ ollamaEnabled: enabled, ollamaUrl: ollamaUrl.trim() || null }));
      if (enabled) await listOllama();
    } catch (error) {
      toast.error(messageOf(error));
    }
  }
  async function saveOllamaUrl() {
    try {
      setAi(await api.aiSetSettings({ ollamaUrl: ollamaUrl.trim() || null }));
      await listOllama();
    } catch (error) {
      toast.error(messageOf(error));
    }
  }
  async function listOllama() {
    try {
      ollamaModels = await api.aiOllamaModels();
    } catch (error) {
      ollamaModels = null;
      toast.error(messageOf(error));
    }
  }
  async function test(p: ProviderView) {
    testing = p.id;
    try {
      const answer = await api.aiTest(p.id);
      toast.success(`${p.name} answered (${answer.model}).`);
    } catch (error) {
      toast.error(problemOf(error).message);
    } finally {
      testing = null;
    }
  }
</script>
<Dialog title={aiOnly ? "AI providers" : "GitHub Releases settings"} width={600} busy={connecting} {onclose}>
  {#if !aiOnly}<Tabs group="gr-settings" label="Settings" tabs={sections} value={current} onchange={(id) => (current = id)} />{/if}
  <div class="part" id={aiOnly ? undefined : `gr-settings-${current}-panel`} role={aiOnly ? undefined : "tabpanel"} aria-labelledby={aiOnly ? undefined : `gr-settings-${current}-tab`}>
    {#if current === "account"}
      {#if account}
        <div class="well who">
          {#if account.avatarUrl}<img src={account.avatarUrl} alt="" width="44" height="44" />{:else}<GithubMark size={30} />{/if}
          <div class="who-text">
            <strong>{account.name ?? account.login}</strong>
            <span>@{account.login}</span>
          </div>
          <Badge tone="good">Connected</Badge>
          <button class="btn small" onclick={() => void disconnect()}><LogOut size={13} /> Disconnect</button>
        </div>
        {#if missingWorkflow}
          <Banner tone="warn">This token can't change workflow files (no <code>workflow</code> scope). Sign in again with the GitHub CLI to add it.</Banner>
        {/if}
        <dl class="well">
          <div><dt>Signed in with</dt><dd>{account.source === "gh" ? "The GitHub CLI" : "A personal access token"}</dd></div>
          {#if account.scopes.length}
            <div><dt>It may use</dt><dd class="scopes">{#each account.scopes as scope, i (i)}<Badge mono>{scope}</Badge>{/each}</dd></div>
          {/if}
          <div><dt>The token</dt><dd>Kept encrypted for your Windows account. Git gets it only for a push or a pull.</dd></div>
        </dl>
      {:else}
        {@const installed = !!gh?.installed}
        {@const signedIn = !!gh?.signedIn}
        <ol class="well steps">
          <li class:done={installed}>
            <span class="num" aria-hidden="true">{#if installed}<Check size={14} />{:else}1{/if}</span>
            <div><strong>GitHub CLI</strong><span>{!gh ? "Checking…" : installed ? "Installed" : "GitHub's own tool. It signs you in through the browser."}</span></div>
            {#if !gh}
              <LoaderCircle size={15} class="spin" />
            {:else if !installed}
              <button class="btn small" onclick={() => void loadGh()}>Check again</button>
              <button class="btn small primary" onclick={() => void installTool("gh").then(() => setTimeout(loadGh, 15_000))}><Download size={13} /> Install</button>
            {/if}
          </li>
          <li class:done={signedIn} class:off={!installed}>
            <span class="num" aria-hidden="true">{#if signedIn}<Check size={14} />{:else}2{/if}</span>
            <div><strong>Sign in</strong><span>{signedIn ? "The GitHub CLI is signed in" : "A window shows a code and opens github.com."}</span></div>
            {#if installed && !signedIn}
              <button class="btn small primary" disabled={waitingForLogin} onclick={() => void ghLogin()}>{#if waitingForLogin}<LoaderCircle size={13} class="spin" /> Waiting…{:else}Sign in{/if}</button>
            {/if}
          </li>
          <li class:off={!signedIn}>
            <span class="num" aria-hidden="true">3</span>
            <div><strong>Connect</strong><span>Use that account here.</span></div>
            <button class="btn small" class:primary={signedIn} disabled={!signedIn || connecting} onclick={() => void connectGh()}>{#if connecting}<LoaderCircle size={13} class="spin" />{/if} Connect</button>
          </li>
        </ol>
        <Disclosure title="Or paste a personal access token">
          <div class="token">
            <p>A classic token with <code>repo</code> and <code>workflow</code>, or a fine-grained one with access to Contents, Workflows and Actions (with write access to Actions, Stop can also cancel the run on GitHub).</p>
            <div class="row">
              <input class="input" type="password" autocomplete="off" bind:value={token} placeholder="ghp_… or github_pat_…" aria-label="Personal access token" onkeydown={(e) => e.key === "Enter" && void connectToken()} />
              <button class="btn" class:primary={!!token.trim()} disabled={connecting || !token.trim()} onclick={() => void connectToken()}>Connect</button>
            </div>
            <button class="link" onclick={() => void openUrl("https://github.com/settings/tokens/new?scopes=repo,workflow&description=MYLE%20GitHub%20Releases")}>Create a token on GitHub <ExternalLink size={12} /></button>
          </div>
        </Disclosure>
        <p class="note"><ShieldCheck size={14} /> The token is kept encrypted for your Windows account, never on a command line or in .git/config.</p>
      {/if}
    {:else if ai}
      <p>
        {#if aiOnly}Subtitle Translator uses DeepSeek Flash. The order and the models below are for GitHub Releases.
        {:else}The first one is used. If it fails or reaches its limit, MYLE offers the next one; it never switches by itself.{/if}
      </p>
      <ol class="well providers" class:dragging={!!dragging}>
        {#each ordered as p, i (p.id)}
          {@const st = statusOf(p)}
          {@const open = expanded === p.id}
          <li data-provider={p.id} class:open class:is-dragging={dragging === p.id}>
            <div class="p-row">
              <button
                class="grip"
                aria-label="Move {p.name} (arrow keys)"
                title="Drag to change the order, or use the arrow keys"
                onpointerdown={(e) => startDrag(e, p.id)}
                onpointermove={dragMove}
                onpointerup={() => void endDrag()}
                onpointercancel={() => void endDrag()}
                onkeydown={(e) => handleKey(e, p.id)}
              >
                <GripVertical size={15} />
              </button>
              <span class="rank">{i + 1}</span>
              <button class="p-main" aria-expanded={open} onclick={() => toggle(p.id)}>
                <span class="p-text">
                  <strong>{p.name}{#if active === p.id}<small>{" · used first"}</small>{/if}</strong>
                  <small>{p.free}</small>
                </span>
                <Badge tone={st.tone}>{st.text}</Badge>
                <ChevronDown size={15} />
              </button>
            </div>
            {#if open}
              <div class="p-edit">
                {#if p.needsKey}
                  <div class="row">
                    <input
                      class="input"
                      type="password"
                      autocomplete="off"
                      bind:value={keys[p.id]}
                      placeholder={p.ready ? "Paste a new key to replace it" : `Paste your ${p.name} API key`}
                      aria-label="{p.name} API key"
                      onkeydown={(e) => e.key === "Enter" && void saveKey(p)}
                    />
                    <button class="btn" class:primary={!!keys[p.id]?.trim()} disabled={saving === p.id || !keys[p.id]?.trim()} title="MYLE asks the provider if the key works, then keeps it" onclick={() => void saveKey(p)}>
                      {#if saving === p.id}<LoaderCircle size={14} class="spin" />{:else}<KeyRound size={14} />{/if} Save
                    </button>
                  </div>
                  <div class="links">
                    <button class="link" onclick={() => void openUrl(p.keyUrl)}>Get a {p.id === "deepseek" ? "" : "free "}key <ExternalLink size={12} /></button>
                    {#if p.ready}<button class="link danger" onclick={() => void removeKey(p)}>Remove the key</button>{/if}
                  </div>
                  {#if p.keyNote}<p class="hint">{p.keyNote}</p>{/if}
                {:else}
                  <label class="row">
                    <input type="checkbox" class="switch" checked={ai.ollamaEnabled} onchange={(e) => void setOllama((e.currentTarget as HTMLInputElement).checked)} />
                    <span>Use Ollama on this PC</span>
                  </label>
                  {#if ai.ollamaEnabled}
                    <div class="row">
                      <input class="input mono" bind:value={ollamaUrl} placeholder="http://localhost:11434" aria-label="Ollama address" onblur={() => void saveOllamaUrl()} />
                      <button class="btn" onclick={() => void listOllama()}>Show models</button>
                    </div>
                    {#if ollamaModels}
                      <div class="models">
                        {#each ollamaModels as m, i (i)}
                          <button class="chip" class:active={(models.ollama || p.defaultModel) === m} onclick={() => ((models.ollama = m), void saveModel(p))}>{m}</button>
                        {:else}
                          <span class="hint">No models yet: run <code>ollama pull llama3.2</code>.</span>
                        {/each}
                      </div>
                    {/if}
                  {:else}
                    <div class="links"><button class="link" onclick={() => void openUrl(p.keyUrl)}>Get Ollama <ExternalLink size={12} /></button></div>
                  {/if}
                {/if}
                {#if p.ready}
                  <div class="row">
                    <label for="gr-model-{p.id}">Model</label>
                    <input id="gr-model-{p.id}" class="input mono" bind:value={models[p.id]} placeholder={p.defaultModel} onblur={() => void saveModel(p)} spellcheck="false" />
                    <button class="btn" disabled={testing === p.id} title="Ask it something small" onclick={() => void test(p)}>{#if testing === p.id}<LoaderCircle size={14} class="spin" />{/if} Try it</button>
                  </div>
                {/if}
                <p class="hint">{p.privacy}</p>
              </div>
            {/if}
          </li>
        {/each}
      </ol>
      <p class="note"><ShieldCheck size={14} /> Keys stay encrypted on this PC. Your account gets them sealed with your vault, and only while the Password Manager is unlocked.{aiOnly ? "" : " Your changes go only to the provider that writes."}</p>
    {:else if aiLoading}
      <Skeleton shape="list" count={4} label="Loading the AI providers" />
    {:else if aiError}
      <Banner tone="bad">{aiError}{#snippet actions()}<button type="button" class="btn small" onclick={() => void loadAi()}>Try again</button>{/snippet}</Banner>
    {/if}
  </div>
</Dialog>

<style>
  .part { display: grid; gap: 14px; }

  .part p { color: var(--text-2); font-size: var(--fs-md); line-height: 1.5; }

  .well { margin: 0; padding: 0; border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); list-style: none; }

  /* Account */
  .who { display: flex; align-items: center; gap: 13px; padding: 12px 14px; }

  .who img { border-radius: 50%; }

  .who-text { display: grid; flex: 1; min-width: 0; }

  .who-text strong { font-size: var(--fs-lg); }

  .who-text span { color: var(--text-3); font-size: var(--fs-sm); }

  dl > div { display: grid; grid-template-columns: 112px minmax(0, 1fr); gap: 12px; padding: 10px 14px; font-size: var(--fs-md); }

  .well > * + * { border-top: 1px solid var(--line); }

  .who > * + * { border: 0; }

  dt { color: var(--text-3); }

  dd { margin: 0; }

  .scopes { display: flex; flex-wrap: wrap; gap: 5px; }

  .steps li { display: flex; align-items: center; gap: 10px; min-height: 56px; padding: 8px 12px; }

  .steps li.off { opacity: 0.55; }

  .num { display: grid; flex: none; place-items: center; width: 26px; height: 26px; border: 1px solid var(--btn-border); border-radius: 50%; color: var(--text-2); font-size: var(--fs-sm); font-weight: 700; }

  .done .num { border-color: transparent; background: color-mix(in srgb, var(--ok) 16%, transparent); color: var(--ok); }

  .steps li > div { display: grid; flex: 1; min-width: 0; }

  .steps strong { font-size: var(--fs-md); }

  .steps li > div span { color: var(--text-3); font-size: var(--fs-sm); }

  .token { display: grid; justify-items: start; gap: 10px; padding: 0 6px 4px 29px; }

  .part .token p,
  .part p.hint { color: var(--text-3); font-size: var(--fs-sm); }

  .part p.note { display: flex; gap: 8px; color: var(--text-3); font-size: var(--fs-sm); }

  .note > :global(svg) { flex: none; margin-top: 2px; }

  .row { display: flex; align-items: center; gap: 9px; width: 100%; color: var(--text-2); font-size: var(--fs-md); }

  .row .input { flex: 1; min-width: 0; }

  /* AI */
  .providers.dragging { cursor: grabbing; user-select: none; }

  .providers li.is-dragging { background: var(--selected); }

  .p-row { display: flex; align-items: center; gap: 4px; min-height: 54px; padding: 4px 6px; }

  .grip { display: grid; flex: none; place-items: center; width: 24px; height: 34px; border-radius: var(--radius-xs); color: var(--text-3); cursor: grab; touch-action: none; }

  .grip:hover,
  .grip:focus-visible { background: var(--hover); color: var(--text-1); }

  .rank { flex: none; width: 16px; color: var(--text-3); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; text-align: center; }

  .p-main { display: flex; flex: 1; align-items: center; gap: 11px; min-width: 0; padding: 5px 8px; border-radius: var(--radius-sm); text-align: left; }

  .p-main:hover { background: var(--hover); }

  .p-main > :global(svg) { flex: none; color: var(--text-3); transition: rotate var(--dur-med) var(--ease-out); }

  .open .p-main > :global(svg) { rotate: 180deg; }

  .p-text { display: grid; flex: 1; min-width: 0; }

  .p-text strong { font-size: var(--fs-md); }

  .p-text small { overflow: hidden; color: var(--text-3); font-size: var(--fs-sm); font-weight: 400; text-overflow: ellipsis; white-space: nowrap; }

  .p-edit { display: grid; gap: 10px; padding: 2px 14px 16px 56px; }

  .links { display: flex; gap: 18px; font-size: var(--fs-sm); }

  .mono { font-family: var(--font-mono); font-size: var(--fs-sm); }

  .models { display: flex; flex-wrap: wrap; gap: 6px; }

  code { font-family: var(--font-mono); font-size: var(--fs-sm); }
</style>
