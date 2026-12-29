<script lang="ts">
  /* What seldom changes, folded away under the page. */
  import BookUser from "@lucide/svelte/icons/book-user";
  import Disclosure from "../../../lib/components/Disclosure.svelte";
  import NumberField from "../../../lib/components/NumberField.svelte";
  import Select, { type SelectOption } from "../../../lib/components/Select.svelte";
  import { dollars, plural, type Kept, type PassUsage, type Track } from "./model";

  let { kept = $bindable(), tracks, track, folder, locked, spent, usage, hasGroq, named, ontrack, onnames }: {
    kept: Kept; tracks: Track[]; track: number | null;
    /** Several videos: some choices are only about them. */
    folder: boolean; locked: boolean; spent: number; usage: PassUsage[]; hasGroq: boolean;
    /** Something is open whose series can have names. */
    named: boolean;
    ontrack: (track: number) => void; onnames: () => void;
  } = $props();

  function trackName(item: Track) {
    const name = item.title || (item.language ? item.language.toUpperCase() : `Track ${item.index}`);
    return `${name}${item.file ? "" : ` (${item.codec.toUpperCase()})`}${item.forced ? ", forced" : ""}${item.format ? "" : ", unsupported"}`;
  }
  const trackOptions = $derived<SelectOption<string>[]>(tracks.map((item) => ({ value: String(item.index), label: trackName(item), disabled: !item.format })));
  const qualities: SelectOption<Kept["quality"]>[] = [
    { value: "small", label: "Smaller file" },
    { value: "good", label: "Good" },
    { value: "best", label: "Best, a large file" },
  ];
  const minutes = $derived(Math.floor(kept.card.at / 60));
</script>

<Disclosure title="More settings" note={spent > 0 ? `Spent on this one: ${dollars(spent)}` : undefined}>
  <div class="grid">
    <section aria-label="Translation">
      {#if tracks.length > 1}
        <div class="field"><strong id="subtitle-track">Subtitles to translate</strong>
          <Select value={track === null ? "" : String(track)} options={trackOptions} disabled={locked} fullWidth ariaLabel="Subtitles to translate" onchange={(next) => ontrack(Number(next))} /></div>
      {/if}
      <label class="option">
        <span><strong>Use Groq first</strong><small>{hasGroq ? "It is free, for about a film a day. DeepSeek does the rest." : "It is free, for about a film a day. Add a Groq key under API keys."}</small></span>
        <input type="checkbox" class="switch" bind:checked={kept.groqFirst} disabled={locked} />
      </label>
      <div class="option">
        <label for="subtitle-budget"><strong>Most to spend on a video</strong><small>It stops there, and keeps the lines it has.</small></label>
        <span class="number"><NumberField id="subtitle-budget" label="Most to spend on a video, in dollars" bind:value={() => kept.budgetCents / 100, (value) => (kept.budgetCents = Math.round(value * 100))} min={0} max={100} step={0.05} unit="$" disabled={locked} /></span>
      </div>
      <label class="option">
        <span><strong>Look over every line twice</strong><small>A second pass for mistakes. It takes longer and costs about as much again.</small></span>
        <input type="checkbox" class="switch" bind:checked={kept.doubleCheck} disabled={locked} />
      </label>
      <label class="option">
        <span><strong>Wait for the cheaper hours</strong><small>Of DeepSeek. Lines translated before are used at any time.</small></span>
        <input type="checkbox" class="switch" bind:checked={kept.offPeakOnly} disabled={locked} />
      </label>
      {#if folder}
        <label class="option">
          <span><strong>Use Russian when English is missing</strong></span>
          <input type="checkbox" class="switch" bind:checked={kept.russianFallback} disabled={locked} />
        </label>
        <label class="option">
          <span><strong>Listen when there are no subtitles</strong><small>MYLE writes down what is said, on this PC, and translates that.</small></span>
          <input type="checkbox" class="switch" bind:checked={kept.listen} disabled={locked} />
        </label>
      {/if}
      <div><button type="button" class="btn small" disabled={!named} aria-haspopup="dialog" onclick={onnames}><BookUser size={14} /> Names of this series</button></div>
    </section>
    <section aria-label="Video">
      <div class="option">
        <span><strong>Quality of a burned video</strong><small>For “Burned in”. The other results leave the picture as it is.</small></span>
        <Select bind:value={kept.quality} options={qualities} disabled={locked} ariaLabel="Quality of a burned video" align="end" />
      </div>
      <label class="option">
        <span><strong>Use the graphics card</strong><small>To burn them in, when it can. Much faster.</small></span>
        <input type="checkbox" class="switch" bind:checked={kept.gpu} disabled={locked} />
      </label>
      <label class="option">
        <span><strong>Show who made it</strong><small>A line of yours at the top of the picture, for a few seconds.</small></span>
        <input type="checkbox" class="switch" bind:checked={kept.card.on} disabled={locked} />
      </label>
      {#if kept.card.on}
        <input class="input" bind:value={kept.card.text} maxlength="80" placeholder="Μετάφραση: το όνομά σου" aria-label="What it says" disabled={locked} />
        <div class="when">
          <span>From</span>
          <span class="number"><NumberField label="Minutes" bind:value={() => minutes, (value) => (kept.card.at = value * 60 + (kept.card.at % 60))} min={0} max={600} unit="min" disabled={locked} /></span>
          <span class="number"><NumberField label="Seconds" bind:value={() => kept.card.at % 60, (value) => (kept.card.at = minutes * 60 + value)} min={0} max={59} step={5} unit="s" disabled={locked} /></span>
          <span>for</span>
          <span class="number"><NumberField label="How long, in seconds" bind:value={kept.card.seconds} min={1} max={60} unit="s" disabled={locked} /></span>
        </div>
      {/if}
      {#each usage as pass (pass.recheck)}
        <p class="usage"><strong>{pass.recheck ? "Last look over" : "Last translation"}</strong> {plural(pass.requests, "request")}{pass.free ? `, ${plural(pass.free, "line")} free with Groq` : ""}{pass.cached ? `, ${plural(pass.cached, "line")} from before` : ""}: {dollars(pass.costUsd)}</p>
      {/each}
    </section>
  </div>
</Disclosure>

<style>
  .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(300px, 100%), 1fr)); gap: 16px 32px; padding: 8px 10px 10px; }

  section { display: grid; align-content: start; gap: 15px; min-width: 0; }

  .field { display: grid; gap: 7px; }

  .option { display: flex; align-items: center; justify-content: space-between; gap: 14px; }

  strong { color: var(--text-1); font-size: var(--fs-md); }

  .option strong,
  small { display: block; }

  small { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.4; }

  .number { flex: none; width: 118px; }

  .when { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; color: var(--text-3); font-size: var(--fs-sm); }

  .usage { color: var(--text-3); font-size: var(--fs-sm); }

  .usage strong { font-size: inherit; }
</style>
