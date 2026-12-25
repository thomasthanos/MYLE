<script lang="ts">
  // The notes of each version an update brought, newest first; or, before one goes in, what it changes and when it should (lib/whats-new.svelte.ts).
  import CircleArrowUp from "@lucide/svelte/icons/circle-arrow-up";
  import Download from "@lucide/svelte/icons/download";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { errorMessage } from "../errors";
  import { formatBytes } from "../format";
  import { toast } from "../toast.svelte";
  import { detail, fraction, headline, isWorking } from "../update-text";
  import { updater } from "../updater.svelte";
  import { whatsNew } from "../whats-new.svelte";
  import Banner from "./Banner.svelte";
  import Dialog from "./Dialog.svelte";
  import Markdown from "./Markdown.svelte";
  import Skeleton from "./Skeleton.svelte";
  import UpdateProgress from "./UpdateProgress.svelte";

  const open = $derived(whatsNew.open);
  const notes = $derived(whatsNew.notes);
  const update = $derived(updater.state);
  /** This dialog is about the version the updater has. */
  const upcoming = $derived(!!open?.upcoming && update.release?.version === open.version);
  const working = $derived(upcoming && isWorking(update.step));

  function visit(url: string) {
    void openUrl(url).catch((error) => toast.error(`Could not open the link: ${errorMessage(error)}`));
  }

  function day(date: string | null): string {
    const parsed = date ? new Date(date) : null;
    return parsed && !Number.isNaN(parsed.getTime()) ? parsed.toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" }) : "";
  }

  function later() {
    void updater.later();
    whatsNew.close();
  }
</script>

{#if open}
  <Dialog
    title={upcoming ? headline(update) : `What's new in MYLE ${open.version}`}
    icon={upcoming ? CircleArrowUp : Sparkles}
    width={640}
    busy={working}
    onclose={whatsNew.close}
  >
    {#if upcoming}
      {#if update.problem && update.problem.during !== "check"}
        <Banner tone="bad" title={update.step === "installed" ? "The new version did not open" : update.problem.during === "install" ? "It was not installed" : "It was not downloaded"}>{update.problem.text}</Banner>
      {:else if update.step === "downloading" || working}
        <UpdateProgress value={update.step === "downloading" ? fraction(updater.progress) : null} label={headline(update)} note={detail(update, updater.progress)} />
      {:else}
        <p class="lead">{detail(update)}</p>
      {/if}
    {:else if notes?.previous}
      <p class="lead">{notes.versions.length > 1 ? `${notes.versions.length} versions since ${notes.previous}` : `Updated from ${notes.previous}`}</p>
    {/if}
    {#if notes?.offline}<p class="lead">GitHub could not be reached: these are the notes kept on this PC.</p>{/if}

    {#if whatsNew.problem}
      <Banner tone="warn" title="The notes could not be loaded">{whatsNew.problem}</Banner>
    {:else if !notes}
      <Skeleton shape="text" count={7} label="Loading the notes" />
    {:else}
      {#each notes.versions as version (version.version)}
        <section>
          {#if notes.versions.length > 1}<h3>{version.version}{#if day(version.date)}<span>{day(version.date)}</span>{/if}</h3>{/if}
          {#if version.notes}
            <Markdown source={version.notes} />
          {:else}
            <p class="lead">Its notes could not be loaded right now.</p>
          {/if}
          <button class="link" onclick={() => visit(version.url)}><ExternalLink size={12} /> {version.version} on GitHub</button>
        </section>
      {/each}
    {/if}

    {#snippet actions()}
      {#if !upcoming}
        <button class="btn primary" data-autofocus onclick={whatsNew.close}>Done</button>
      {:else if update.waitingFor.length}
        <button class="btn" onclick={later}>At next start</button>
      {:else if update.step === "ready" || update.step === "installed"}
        <button class="btn" onclick={later}>At next start</button>
        <button class="btn primary" data-autofocus onclick={updater.install}>{update.problem ? "Try again" : "Restart now"}</button>
      {:else if update.step === "available"}
        <button class="btn" onclick={later}>Not now</button>
        <button class="btn primary" data-autofocus onclick={updater.retry}>
          <Download size={14} /> {update.problem ? "Try again" : `Download (${formatBytes(update.release?.size ?? 0)})`}
        </button>
      {:else if update.step === "downloading"}
        <button class="btn" onclick={updater.cancel}>Cancel</button>
      {/if}
    {/snippet}
  </Dialog>
{/if}

<style>
  .lead { color: var(--text-2); font-size: var(--fs-md); line-height: 1.5; }

  section + section { margin-top: 8px; padding-top: 18px; border-top: 1px solid var(--line); }

  h3 { display: flex; align-items: baseline; gap: 8px; margin: 0 0 8px; font-size: var(--fs-lg); }

  h3 span { color: var(--text-3); font-size: var(--fs-sm); font-weight: 400; }

  .link { display: inline-flex; align-items: center; gap: 5px; margin-top: 10px; color: var(--text-3); font-size: var(--fs-sm); }

  .link:hover { color: var(--text-1); text-decoration: underline; }
</style>
