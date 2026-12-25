<script lang="ts">
  /* Which MYLE this is, whether there is a newer one, and what to do about it. The state is the updater's own (lib/updater.svelte.ts), so leaving the page changes nothing. */
  import { openUrl } from "@tauri-apps/plugin-opener";
  import CloudDownload from "@lucide/svelte/icons/cloud-download";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import X from "@lucide/svelte/icons/x";
  import figure from "../../../lib/assets/figure.png";
  import UpdateProgress from "../../../lib/components/UpdateProgress.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { toast } from "../../../lib/toast.svelte";
  import { detail, fraction, headline, isWorking } from "../../../lib/update-text";
  import { updater } from "../../../lib/updater.svelte";
  import { whatsNew } from "../../../lib/whats-new.svelte";
  import SettingRow from "./SettingRow.svelte";

  let { away = false }: { away?: boolean } = $props();

  const REPO_URL = "https://github.com/thomasthanos/MYLE";
  const update = $derived(updater.state);
  const moving = $derived(update.step === "downloading" || isWorking(update.step));
  const waits = $derived(update.step === "ready" || update.step === "installed");
  const note = $derived(update.problem?.text ?? detail(update));
  /** The light beside the state: fine, something to do, or something wrong. */
  const tone = $derived(update.problem ? "bad" : update.checking || update.step !== "none" ? "info" : update.checkedAt ? "good" : "idle");

  function open(url: string) {
    void openUrl(url).catch((error) => toast.error(`Could not open the link: ${errorMessage(error)}`));
  }
</script>

<section class="surface myle" class:away style:grid-area="myle" aria-label="MYLE and its updates">
  <div class="stage">
    <img class="figure" src={figure} alt="" draggable="false" />
    <div class="words">
      <h2>MYLE <span>{update.current}</span></h2>
      <p class="state" role="status"><i class={tone} class:busy={update.checking || isWorking(update.step)} aria-hidden="true"></i> {headline(update)}</p>
      {#if moving}
        <div class="moving">
          <div><UpdateProgress value={update.step === "downloading" ? fraction(updater.progress) : null} label={headline(update)} note={detail(update, updater.progress)} /></div>
          {#if update.step === "downloading"}<button class="icon-btn" title="Cancel" aria-label="Cancel the download" onclick={updater.cancel}><X size={15} /></button>{/if}
        </div>
      {:else}
        {#if note}<small class:problem={!!update.problem}>{note}</small>{/if}
        <div class="actions">
          {#if update.waitingFor.length}
            <button class="btn small" onclick={updater.later}>At next start</button>
          {:else if waits}
            <button class="btn small primary" onclick={updater.install}>{update.problem ? "Try again" : "Restart now"}</button>
          {:else if update.step === "available"}
            <button class="btn small primary" onclick={updater.retry}>{update.problem ? "Try again" : "Download"}</button>
          {:else}
            <button class="btn small" disabled={update.checking} onclick={updater.look}>{update.problem ? "Try again" : "Check now"}</button>
          {/if}
          <button class="btn small" onclick={() => (update.release ? whatsNew.showUpcoming() : whatsNew.showCurrent(update.current))}><Sparkles size={13} /> {update.release ? "What changes" : "What's new"}</button>
        </div>
      {/if}
    </div>
  </div>

  <SettingRow icon={CloudDownload} title="Download updates by itself" detail="Never on a metered connection." checked={update.automatic} onchange={(on) => void updater.setAutomatic(on)} />

  <footer>
    <button class="link" onclick={() => open(REPO_URL)}>GitHub <ExternalLink size={11} /></button>
    <button class="link" onclick={() => open(`${REPO_URL}/releases`)}>Releases <ExternalLink size={11} /></button>
    <span>© 2026 ThomasThanos</span>
  </footer>
</section>

<style>
  .myle { display: flex; flex-direction: column; gap: 10px; min-width: 0; padding: 14px; transition: opacity var(--dur-med); container: myle / inline-size; }

  .away { opacity: 0.3; }

  /* The figure stands behind the sill of a lit niche. It is larger where the window has height to spare, and the card width. */
  .stage { --figure: clamp(108px, min(100cqh - 650px, 42cqi), 208px); position: relative; display: flex; align-items: center; min-height: max(130px, var(--figure)); margin: -14px -14px 0; padding: 14px 14px 14px calc(var(--figure) + 6px); overflow: hidden; border-radius: calc(var(--radius-md) - 1px) calc(var(--radius-md) - 1px) 0 0; background: radial-gradient(calc(var(--figure) * 1.5) var(--figure) at calc(var(--figure) / 2) 36%, color-mix(in srgb, var(--text-1) 15%, transparent), transparent 72%), var(--well); box-shadow: var(--sunk); }

  .figure { position: absolute; bottom: calc(var(--figure) * -0.065); left: 2px; width: var(--figure); height: var(--figure); transform-origin: 50% 100%; transition: transform 420ms var(--ease-out); }

  .myle:hover .figure { transform: translateY(-3px) rotate(-2.5deg); }

  .words { display: grid; flex: 1; justify-items: start; min-width: 0; }

  h2 { font-family: var(--font-handwritten); font-size: var(--fs-2xl); line-height: 1.25; }

  h2 span { color: var(--text-2); font-size: var(--fs-xl); }

  .state { display: flex; align-items: center; gap: 8px; font-size: var(--fs-md); font-weight: 700; }

  i { flex: none; width: 8px; height: 8px; border-radius: 50%; }

  .good { background: var(--ok); }

  .info { background: var(--info); }

  .bad { background: var(--danger); }

  .idle { background: var(--idle); }

  small { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.35; text-wrap: pretty; }

  .problem { color: var(--warn); }

  .actions { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 9px; }

  /* As high as the text and the buttons it stands for: the page does not move under it. */
  .moving { display: flex; gap: 8px; width: 100%; min-height: 53px; margin-top: 4px; }

  .moving > div { flex: 1; min-width: 0; padding-top: 10px; }

  .moving :global(.note) { text-wrap: balance; }

  .moving .icon-btn { width: 26px; height: 26px; }

  @media (min-height: 900px) { h2 { font-size: var(--fs-3xl); } }

  footer { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 14px; margin-top: auto; padding-top: 10px; border-top: 1px solid var(--line); color: var(--text-3); font-size: var(--fs-sm); }

  footer .link { color: var(--text-2); text-decoration: none; }

  footer .link:hover { color: var(--text-1); text-decoration: underline; }

  footer span { margin-left: auto; }

  @media (prefers-reduced-motion: no-preference) {
    .busy { animation: wait 900ms var(--ease-in-out) infinite alternate; }
  }

  @media (prefers-reduced-motion: reduce) {
    .figure { transition: none; }

    .myle:hover .figure { transform: none; }
  }

  @keyframes wait { to { opacity: 0.25; } }
</style>
