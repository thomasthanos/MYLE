<script lang="ts">
  /* The SSH agent: whether ssh and Git on this PC may ask for the vault's keys, and what of Windows' own is in the way. */
  import { onDestroy, onMount } from "svelte";
  import GitBranch from "@lucide/svelte/icons/git-branch";
  import SquareTerminal from "@lucide/svelte/icons/square-terminal";
  import Banner from "../../../lib/components/Banner.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { toast } from "../../../lib/toast.svelte";
  import { passwordsApi as api, type SshAgentStatus } from "./api";
  import { passwords as p } from "./state.svelte";
  import SubScreen from "./SubScreen.svelte";

  const STOP = "Stop-Service ssh-agent; Set-Service ssh-agent -StartupType Disabled";
  let status = $state<SshAgentStatus | null>(null);
  let error = $state<string | null>(null);
  let working = $state(false);
  const keys = $derived(p.entries.filter((entry) => entry.kind === "sshKey").length);

  async function take(work: () => Promise<SshAgentStatus>) {
    if (working) return;
    working = true;
    try {
      status = await work();
      error = null;
    } catch (failure) {
      if (status) toast.error(errorMessage(failure));
      else error = errorMessage(failure);
    } finally {
      working = false;
    }
  }
  // Windows' own agent may be stopped meanwhile: looked at again while this is open.
  let timer: ReturnType<typeof setInterval> | undefined;
  onMount(() => {
    void take(api.sshAgent);
    timer = setInterval(() => document.visibilityState === "visible" && status?.on && !status.listening && void take(api.sshAgent), 5000);
  });
  onDestroy(() => clearInterval(timer));
</script>

<SubScreen title="SSH agent" subtitle="ssh and Git ask MYLE for your keys, and you say yes each time. The keys never leave your vault.">
  {#if error}
    <Banner tone="warn" title="MYLE could not look">{error}</Banner>
  {:else if !status}
    <Skeleton shape="list" label="Looking at this PC" />
  {:else}
    <section class="glass">
      <label class="row">
        <span class="tile" aria-hidden="true"><SquareTerminal size={17} strokeWidth={1.9} /></span>
        <span class="text">
          <strong>Offer my SSH keys on this PC</strong>
          <small>{#if !status.on}Off.{" "}{:else if status.listening}On, with {keys === 1 ? "1 key" : `${keys} keys`}.{" "}{/if}For each connection and each signed commit, Windows Hello asks that it is you and says which program wants it.</small>
        </span>
        <input type="checkbox" class="switch" role="switch" aria-label="Offer my SSH keys on this PC" checked={status.on} disabled={working} onchange={(event) => { const on = event.currentTarget.checked; void take(() => api.sshAgentSet(on)); }} />
      </label>
      {#if status.git}
        <div class="row">
          <span class="tile" aria-hidden="true"><GitBranch size={17} strokeWidth={1.9} /></span>
          <span class="text">
            <strong>Git</strong>
            <small>{#if status.git.ready}Uses Windows' ssh, so it asks MYLE.{:else if status.git.other}Is set to use <code>{status.git.other}</code>. With the button it uses Windows' ssh instead, which asks MYLE.{:else}Brings an ssh of its own that does not ask MYLE. With the button it uses Windows' instead (<code>core.sshCommand</code> in your Git settings).{/if}</small>
          </span>
          <button class="btn" disabled={working || !status.windowsSsh} onclick={() => { const on = !status!.git!.ready; void take(() => api.sshGit(on)); }}>{status.git.ready ? "Use its own again" : "Use Windows' ssh"}</button>
        </div>
      {/if}
    </section>

    {#if status.on && status.taken}
      <Banner tone="warn" title={status.windowsAgent ? "Windows' own SSH agent is in the way" : "Another SSH agent is in the way"}>
        {#if status.windowsAgent}
          Only one can answer at a time. To let MYLE do it, run this in a terminal opened as administrator; MYLE takes over by itself a few seconds later.
          <code class="command selectable">{STOP}</code>
        {:else}
          Another program answers for SSH keys on this PC (1Password, Bitwarden or KeePassXC, say). Turn its SSH agent off, and MYLE takes over by itself.
        {/if}
        {#snippet actions()}{#if status?.windowsAgent}<button class="btn small" onclick={() => p.copyText(STOP)}>Copy it</button>{/if}{/snippet}
      </Banner>
    {/if}
    {#if !status.windowsSsh}
      <Banner tone="info" title="Windows' ssh is not on this PC">Add “OpenSSH Client” in Settings → System → Optional features. Programs that bring their own ssh do not ask MYLE.</Banner>
    {/if}
    {#if status.on && !keys}
      <p class="hint">There is no SSH key in your vault yet. Make one with New → SSH key.</p>
    {:else if status.listening}
      <p class="hint">To see that it works, run <code>ssh-add -l</code> in a terminal: it lists your keys.</p>
    {/if}
  {/if}
</SubScreen>

<style>
  section { display: grid; padding: 4px; }

  .row { display: flex; flex-wrap: wrap; align-items: center; gap: 13px; min-width: 0; padding: 11px 12px 11px 10px; }

  .row + .row { border-top: 1px solid var(--line); }

  label.row { cursor: pointer; }

  .tile { display: grid; place-items: center; flex: none; width: 34px; height: 34px; border-radius: var(--radius-sm); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--tile-ink); }

  .text { display: grid; flex: 1 1 260px; gap: 1px; min-width: 0; }

  small,
  .hint { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.45; overflow-wrap: anywhere; }

  code { font-family: var(--font-mono); font-size: 0.95em; }

  .command { display: block; margin-top: 8px; padding: 8px 10px; border-radius: var(--radius-xs); background: var(--well); color: var(--text-1); }
</style>
