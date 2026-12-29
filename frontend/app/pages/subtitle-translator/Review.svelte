<script lang="ts">
  /* The lines of a translation: which may be wrong, another try for some, and any of them written by hand. */
  import Pencil from "@lucide/svelte/icons/pencil";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import { tick } from "svelte";
  import Badge from "../../../lib/components/Badge.svelte";
  import SearchField from "../../../lib/components/SearchField.svelte";
  import { plural, type Cue, type Output } from "./model";

  let { cues, language, locked, onagain, onedit }: {
    cues: Cue[]; language: Output["sourceLanguage"]; locked: boolean;
    onagain: (ids: number[]) => void;
    /** An empty text goes back to what was translated. True when it was taken. */
    onedit: (id: number, text: string) => Promise<boolean>;
  } = $props();

  let chosen = $state(new Set<number>());
  let onlyFlagged = $state(false);
  let wanted = $state("");
  let open = $state<number | null>(null);
  let text = $state("");
  let saving = $state(false);

  const flagged = $derived(cues.filter((cue) => cue.flag));
  const visible = $derived.by(() => {
    const words = wanted.trim().toLocaleLowerCase();
    return (onlyFlagged ? flagged : cues).filter((cue) => !words || cue.source.toLocaleLowerCase().includes(words) || cue.greek.toLocaleLowerCase().includes(words));
  });
  // With other lines, those that may be wrong are picked first.
  let seen: Cue[] | null = null;
  $effect.pre(() => {
    if (seen && seen.length === cues.length) return;
    seen = cues;
    chosen = new Set(flagged.map((cue) => cue.id));
    onlyFlagged = flagged.length > 0;
  });

  function pick(id: number, on: boolean) {
    const next = new Set(chosen);
    if (on) next.add(id);
    else next.delete(id);
    chosen = next;
  }

  async function write(cue: Cue) {
    open = cue.id;
    text = cue.greek;
    await tick();
    document.querySelector<HTMLTextAreaElement>(".writing textarea")?.select();
  }

  async function save(id: number, words: string) {
    saving = true;
    if (await onedit(id, words)) open = null;
    saving = false;
  }

  function onkeydown(event: KeyboardEvent, id: number) {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      open = null;
    } else if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      void save(id, text);
    }
  }
</script>

<div class="review">
  <div class="head">
    <h3 class="section-title">Review <small>{flagged.length ? `${flagged.length} of ${cues.length} may be wrong` : `${plural(cues.length, "line")}, none looks wrong`}</small></h3>
    <span class="search"><SearchField bind:value={wanted} placeholder="Find a line" label="Find a line" /></span>
  </div>
  <div class="head">
    <label class="opt"><input type="checkbox" class="check" bind:checked={onlyFlagged} disabled={!flagged.length} /> Only those that may be wrong</label>
    <button type="button" class="btn small" disabled={locked || !chosen.size} title="Asks for a better translation of the picked lines" onclick={() => onagain([...chosen])}>Translate {plural(chosen.size, "line")} again</button>
  </div>
  <div class="cues">
    {#each visible as cue (cue.id)}
      <div class="cue">
        <input type="checkbox" class="check" aria-label={"Pick the line at " + cue.time} checked={chosen.has(cue.id)} disabled={locked} onchange={(event) => pick(cue.id, event.currentTarget.checked)} />
        <div class="lines">
          <span class="when">{cue.time}{#if cue.flag}<em>{cue.flag}</em>{/if}{#if cue.edited}<Badge tone="info">Yours</Badge>{/if}</span>
          <span class="from" lang={{ english: "en", russian: "ru", japanese: "ja" }[language]}>{cue.source}</span>
          {#if open === cue.id}
            <div class="writing">
              <textarea class="input" lang="el" rows="2" bind:value={text} disabled={saving} aria-label="The line in Greek" onkeydown={(event) => onkeydown(event, cue.id)}></textarea>
              <button type="button" class="btn small primary" disabled={saving || !text.trim()} onclick={() => save(cue.id, text)}>Save</button>
              <button type="button" class="btn small" disabled={saving} onclick={() => (open = null)}>Cancel</button>
            </div>
          {:else}
            <span class="greek" lang="el">{cue.greek}</span>
          {/if}
        </div>
        {#if open !== cue.id}
          <span class="keys">
            {#if cue.edited}<button type="button" class="icon-btn" title="Back to what was translated" aria-label="Back to what was translated" disabled={locked || saving} onclick={() => save(cue.id, "")}><Undo2 size={14} /></button>{/if}
            <button type="button" class="icon-btn" title="Write it yourself" aria-label="Write this line yourself" disabled={locked || saving} onclick={() => write(cue)}><Pencil size={14} /></button>
          </span>
        {/if}
      </div>
    {:else}
      <p>{wanted.trim() ? "No line has these words." : "No line looks wrong. Untick the filter to see all of them."}</p>
    {/each}
  </div>
</div>

<style>
  .review { display: grid; gap: 12px; padding-top: 16px; border-top: 1px solid var(--line); }

  .head { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px 14px; }

  .section-title { margin: 0; }

  .search { width: min(260px, 100%); }

  .opt { display: flex; align-items: center; gap: 10px; font-size: var(--fs-md); }

  .cues { max-height: max(380px, 100vh - 420px); padding: 6px; overflow: auto; border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); }

  p { padding: 14px; color: var(--text-3); font-size: var(--fs-md); }

  .cue { display: flex; align-items: flex-start; gap: 12px; padding: 9px 10px; border-radius: var(--radius-sm); content-visibility: auto; contain-intrinsic-size: auto 78px; }

  .cue:hover { background: var(--hover); }

  .cue > input { margin-top: 2px; }

  .lines { display: grid; flex: 1; gap: 2px; min-width: 0; font-size: var(--fs-md); overflow-wrap: anywhere; user-select: text; }

  .when { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 12px; color: var(--text-3); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; }

  em { color: var(--warn); font-style: normal; }

  .from { color: var(--text-2); }

  .greek { white-space: pre-line; }

  .writing { display: grid; grid-template-columns: minmax(0, 1fr) auto auto; align-items: start; gap: 8px; padding-top: 4px; }

  textarea { min-height: 52px; resize: vertical; }

  .keys { display: flex; opacity: 0; transition: opacity var(--dur-fast); }

  .cue:hover .keys,
  .cue:focus-within .keys { opacity: 1; }

  @media (max-width: 640px) {
    .writing { grid-template-columns: auto auto 1fr; }
    textarea { grid-column: 1 / -1; }
    .keys { opacity: 1; }
  }
</style>
