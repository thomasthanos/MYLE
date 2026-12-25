<script lang="ts">
  interface Props {
    /** 0…1, or null while the total is not known: then the bar sweeps. */
    value: number | null;
    label?: string;
    done?: boolean;
    failed?: boolean;
    /** Under a line of text in a card. */
    thin?: boolean;
  }
  let { value, label, done = false, failed = false, thin = false }: Props = $props();
  const percent = $derived(value === null ? null : Math.round(Math.max(0, Math.min(1, value)) * 100));
</script>

<div
  class="track"
  class:done
  class:failed
  class:thin
  role="progressbar"
  aria-label={label}
  aria-valuemin={percent === null ? undefined : 0}
  aria-valuemax={percent === null ? undefined : 100}
  aria-valuenow={percent ?? undefined}
  aria-valuetext={percent === null ? "Working" : undefined}
>
  <span class="fill" class:sweep={percent === null} style:width={percent === null ? undefined : `${percent}%`}><span class="sheen" aria-hidden="true"></span></span>
</div>

<style>
  .track { position: relative; height: 8px; overflow: hidden; border-radius: 999px; background: var(--well); box-shadow: var(--sunk); }
  .thin { height: 5px; }
  /* min-width: early steps are a few percent, the sliver still reads as progress. */
  .fill { position: relative; display: block; height: 100%; min-width: 10px; border-radius: inherit; background: var(--accent-grad); transition: width 90ms linear; }
  /* A light running along the filled part, so a slow step still looks alive. */
  .sheen { position: absolute; inset: 0; border-radius: inherit; background: linear-gradient(90deg, transparent, var(--bar-sheen), transparent); animation: sheen 1.25s var(--ease-in-out) infinite; }
  .sweep { width: 34%; animation: sweep 1.3s var(--ease-in-out) infinite; }
  .done .fill { background: var(--ok); }
  .failed .fill { background: var(--danger); }
  :is(.done, .failed) .sheen { animation: none; opacity: 0; }

  @keyframes sheen { from { transform: translateX(-100%); } to { transform: translateX(100%); } }
  @keyframes sweep { from { transform: translateX(-110%); } to { transform: translateX(330%); } }
</style>
