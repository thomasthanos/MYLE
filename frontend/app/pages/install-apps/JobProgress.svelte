<script lang="ts">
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
  const elapsedText = $derived(`${Math.floor(elapsed / 60)}:${String(elapsed % 60).padStart(2, "0")}`);
  const currentSpeed = $derived(
    job.bytesPerSecond !== undefined && job.progressUpdatedAt !== undefined && now - job.progressUpdatedAt <= 5000
      ? job.bytesPerSecond
      : null,
  );
  const transferText = $derived.by(() => {
    if (job.downloaded === undefined || job.total === undefined) return null;
    const parts = [`${formatBytes(job.downloaded)} / ${formatBytes(job.total)}`];
    if (currentSpeed !== null && currentSpeed > 0) {
      parts.push(`${formatBytes(currentSpeed)}/s`);
      const remaining = Math.ceil(Math.max(0, job.total - job.downloaded) / currentSpeed);
      if (remaining > 0) parts.push(`~${formatDuration(remaining)} left`);
    }
    return parts.join(" · ");
  });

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

  function formatBytes(bytes: number) {
    const units = ["B", "KB", "MB", "GB", "TB"];
    let value = bytes;
    let unit = 0;
    while (value >= 1024 && unit < units.length - 1) {
      value /= 1024;
      unit += 1;
    }
    return `${value.toFixed(unit === 0 ? 0 : 1)} ${units[unit]}`;
  }

  function formatDuration(seconds: number) {
    if (seconds < 60) return `${seconds}s`;
    const minutes = Math.floor(seconds / 60);
    const rest = seconds % 60;
    if (minutes < 60) return rest ? `${minutes}m ${rest}s` : `${minutes}m`;
    const hours = Math.floor(minutes / 60);
    const remainingMinutes = minutes % 60;
    return remainingMinutes ? `${hours}h ${remainingMinutes}m` : `${hours}h`;
  }
</script>

<div class="job">
  <div class="readout">
    <span class="text" title={job.note}>{text}</span>
    {#if showElapsed}<span class="elapsed">{elapsedText} elapsed</span>{/if}
  </div>
  {#if transferText}
    <span class="details">{transferText}</span>
  {:else if showElapsed && percent === null}
    <span class="details">Installer progress is not reported.</span>
  {/if}
  <div
    class="bar"
    class:indeterminate={percent === null}
    class:queued={job.phase === "queued"}
    role={job.phase === "queued" ? undefined : "progressbar"}
    aria-label={job.phase === "queued" ? undefined : phaseLabel[job.phase]}
    aria-valuenow={percent ?? undefined}
  >
    <div class="fill" style:transform={job.progress === null ? undefined : `scaleX(${job.progress})`}></div>
  </div>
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
    font-size: 11.5px;
    white-space: nowrap;
    text-overflow: ellipsis;
    font-variant-numeric: tabular-nums;
  }

  .elapsed {
    flex: none;
    color: var(--text-3);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .details {
    color: var(--text-3);
    font-size: 10px;
    font-variant-numeric: tabular-nums;
    overflow-wrap: anywhere;
  }

  .bar {
    position: relative;
    height: 4px;
    overflow: hidden;
    border-radius: 999px;
    background: rgb(255 255 255 / 0.08);
  }

  .fill {
    position: absolute;
    inset: 0;
    border-radius: inherit;
    background: var(--accent-grad);
    transform-origin: left center;
    transform: scaleX(0);
    transition: transform 160ms linear;
  }

  .indeterminate .fill {
    width: 35%;
    transition: none;
    animation: sweep 1.2s var(--ease-in-out) infinite;
  }

  .queued .fill {
    opacity: 0;
  }

  @keyframes sweep {
    from {
      transform: translateX(-100%);
    }
    to {
      transform: translateX(290%);
    }
  }
</style>
