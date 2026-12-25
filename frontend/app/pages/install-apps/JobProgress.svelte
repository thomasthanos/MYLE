<script lang="ts">
  import ProgressBar from "../../../lib/components/ProgressBar.svelte";
  import { formatAmount, formatClock, formatRemaining } from "../../../lib/format";
  import type { Job } from "./state.svelte";

  let { job }: { job: Job } = $props();

  const phaseLabel = {
    queued: "Queued",
    starting: "Starting…",
    resolving: "Finding the latest version…",
    downloading: "Downloading",
    verifying: "Verifying",
    extracting: "Unpacking",
    installing: "Installing",
  };
  const percent = $derived(job.progress === null ? null : Math.round(job.progress * 100));
  const showElapsed = $derived(job.phase === "installing" && job.installStartedAt !== undefined);
  const hasTransfer = $derived(job.downloaded !== undefined && job.total !== undefined);
  let elapsed = $state(0);
  let now = $state(Date.now());
  const elapsedText = $derived(formatClock(elapsed));
  const currentSpeed = $derived(
    job.bytesPerSecond !== undefined && job.progressUpdatedAt !== undefined && now - job.progressUpdatedAt <= 5000
      ? job.bytesPerSecond
      : null,
  );
  const transfer = $derived(
    job.downloaded === undefined || job.total === undefined
      ? null
      : { downloaded: job.downloaded, total: job.total, perSecond: currentSpeed },
  );
  const transferText = $derived(transfer && formatAmount(transfer));
  const remaining = $derived(transfer ? formatRemaining(transfer) : "");

  const text = $derived.by(() => {
    const label = phaseLabel[job.phase];
    if (percent !== null) return `${label} ${percent}%`;
    if (job.note && job.phase !== "downloading") return job.note;
    return job.phase === "installing" ? `${label}…` : label;
  });

  $effect(() => {
    const startedAt = showElapsed ? job.installStartedAt : undefined;
    if (startedAt === undefined && !hasTransfer) return;
    const tick = () => {
      now = Date.now();
      if (startedAt !== undefined) elapsed = Math.max(0, Math.floor((now - startedAt) / 1000));
    };
    tick();
    const timer = setInterval(tick, 1000);
    return () => clearInterval(timer);
  });
</script>

<div class="job">
  <div class="readout">
    <span class="text" title={job.note}>{text}</span>
    {#if showElapsed}<span class="elapsed">{elapsedText} elapsed</span>{:else if remaining}<span class="elapsed">{remaining}</span>{/if}
  </div>
  {#if transferText}
    <span class="details">{transferText}</span>
  {:else if showElapsed && percent === null}
    <span class="details">Installer progress is not reported.</span>
  {/if}
  {#if job.phase !== "queued"}<ProgressBar thin value={job.progress} label={phaseLabel[job.phase]} />{/if}
</div>

<style>
  .job {
    display: grid;
    gap: 5px;
    min-width: 0;
  }

  .readout {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 6px;
  }

  .text {
    overflow: hidden;
    color: var(--text-2);
    font-size: var(--fs-sm);
    white-space: nowrap;
    text-overflow: ellipsis;
    font-variant-numeric: tabular-nums;
  }

  .elapsed {
    flex: none;
    color: var(--text-3);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .details {
    color: var(--text-3);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
    overflow-wrap: anywhere;
  }

</style>
