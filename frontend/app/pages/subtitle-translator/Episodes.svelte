<script lang="ts">
  /* The episodes of a folder: a picture of each, how it stands, and which are meant. */
  import { invoke } from "@tauri-apps/api/core";
  import type { Attachment } from "svelte/attachments";
  import Check from "@lucide/svelte/icons/check";
  import Film from "@lucide/svelte/icons/film";
  import Play from "@lucide/svelte/icons/play";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import Badge from "../../../lib/components/Badge.svelte";
  import { formatClock } from "../../../lib/format";
  import { plural, type Episode, type Folder } from "./model";
  import type { Watch } from "./watched";

  let { folder, watches, included = $bindable(), locked, running, pending, enhanceLabel, onpick, onplay, onenhance, onrename }: {
    folder: Folder; watches: Watch[]; included: Set<number>; locked: boolean; running: boolean; pending: boolean; enhanceLabel: string;
    onpick: (index: number) => void; onplay: (index: number) => void; onenhance: () => void; onrename: () => void;
  } = $props();

  let renaming = $state(false);
  const count = (stage: Episode["stage"]) => folder.episodes.filter((episode) => episode.stage === stage).length;
  const enhanced = $derived(folder.episodes.filter((episode) => episode.enhanced).length);
  const watched = $derived(watches.filter((watch) => watch.watched).length);
  const renames = $derived(folder.episodes.filter((episode) => episode.shortName).length);
  const summary = $derived([`${count("done")} of ${folder.episodes.length} in Greek`, watched ? `${watched} watched` : "", enhanced ? `${enhanced} enhanced` : ""].filter(Boolean).join(", "));
  $effect(() => { if (!renames) renaming = false; });

  /* A picture of each, made when its row comes into sight, one after the other. */
  let frames = $state<Record<string, string>>({});
  const waiting: number[] = [];
  let asking = false;
  async function next() {
    if (asking) return;
    asking = true;
    while (waiting.length) {
      const index = waiting.pop()!, key = keyOf(index);
      if (!key || key in frames) continue;
      frames[key] = "";
      try { frames[key] = await invoke<string>("subtitle_translator_frame", { index }); } catch { /* The row does without. */ }
    }
    asking = false;
  }
  const keyOf = (index: number) => (folder.episodes[index] ? `${folder.path}|${folder.episodes[index].name}` : "");
  const inSight = (index: number): Attachment => (row) => {
    const seen = new IntersectionObserver(([entry]) => {
      if (!entry.isIntersecting) return;
      seen.disconnect();
      waiting.push(index);
      void next();
    }, { rootMargin: "200px" });
    seen.observe(row);
    return () => seen.disconnect();
  };

  function choose(index: number, on: boolean) {
    const updated = new Set(included);
    if (on) updated.add(index);
    else updated.delete(index);
    included = updated;
  }

  function stageOf(episode: Episode): { text: string; tone: "plain" | "good" | "warn" | "bad" | "info" } {
    switch (episode.stage) {
      case "running": return { text: "Working", tone: "info" };
      case "done": return { text: "In Greek", tone: "good" };
      case "skipped": return { text: "Skipped", tone: "warn" };
      case "failed": return { text: "Failed", tone: "bad" };
      default: return { text: running && included.size ? "Waiting" : "Not yet", tone: "plain" };
    }
  }
</script>

<section class="card surface" aria-labelledby="subtitle-episodes">
  <div class="head">
    <h2 class="section-title" id="subtitle-episodes">Episodes <small>{summary}</small></h2>
    <button type="button" class="btn small" disabled={locked || !included.size} aria-haspopup="dialog" onclick={onenhance}><Sparkles size={13} /> {enhanceLabel}</button>
    <button type="button" class="btn small" aria-expanded={renaming} disabled={locked || (!renames && !renaming)} title={renames ? "See shorter names for the files" : "The names are short already"} onclick={() => (renaming = !renaming)}>{renaming ? "Keep the names" : "Shorter names"}</button>
    {#if renaming && renames}<button type="button" class="btn small primary" disabled={locked} onclick={onrename}>Rename {plural(renames, "episode")}</button>{/if}
  </div>
  <label class="all">
    <input type="checkbox" class="check" checked={included.size === folder.episodes.length} indeterminate={included.size > 0 && included.size < folder.episodes.length}
      disabled={locked} aria-label="Check every episode" onchange={(event) => (included = new Set(event.currentTarget.checked ? folder.episodes.map((_, index) => index) : []))} />
    {included.size} of {folder.episodes.length} checked
  </label>
  <ol>
    {#each folder.episodes as episode, index (index)}
      {@const watch = watches[index]}
      {@const stage = stageOf(episode)}
      {@const frame = frames[keyOf(index)]}
      <li class:current={folder.selected === index} {@attach inSight(index)}>
        <input type="checkbox" class="check" aria-label={"Include " + episode.name} checked={included.has(index)} disabled={locked} onchange={(event) => choose(index, event.currentTarget.checked)} />
        <button type="button" class="episode" aria-pressed={folder.selected === index} disabled={locked} title={episode.name} onclick={() => onpick(index)}>
          <span class="frame" aria-hidden="true">{#if frame}<img src={frame} alt="" draggable="false" />{:else}<Film size={16} strokeWidth={1.6} />{/if}
            {#if watch?.resume && watch.duration}<i style:width="{Math.min(100, (100 * watch.resume) / watch.duration)}%"></i>{/if}</span>
          <span class="about">
            <span class="name">{episode.name}</span>
            {#if renaming && episode.shortName}<span class="new-name">{episode.shortName}</span>{/if}
            {#if watch?.watched || watch?.resume}
              <small>{#if watch.watched}<Check size={12} strokeWidth={2.6} aria-hidden="true" /> Watched{/if}{watch.watched && watch.resume ? ", left at " : watch.resume ? "Left at " : ""}{watch.resume ? formatClock(watch.resume / 1000) + (watch.duration ? " of " + formatClock(watch.duration / 1000) : "") : ""}</small>
            {/if}
            {#if episode.detail}<small>{episode.detail}</small>{/if}
            {#if episode.renameError}<small class="wrong">{episode.renameError}</small>{/if}
            {#if episode.enhancementStatus}<small>{episode.enhancementStatus}</small>{/if}
          </span>
          <Badge tone={stage.tone}>{stage.text}</Badge>
        </button>
        <button type="button" class="btn small" disabled={pending} aria-haspopup="dialog" aria-label={(episode.enhanced ? "Play the enhanced version of " : "Play ") + episode.name} onclick={() => onplay(index)}>
          {#if episode.enhanced}<Sparkles size={13} aria-hidden="true" /> Enhanced{:else}<Play size={13} aria-hidden="true" /> Play{/if}
        </button>
      </li>
    {/each}
  </ol>
</section>

<style>
  .card { display: grid; gap: 14px; min-width: 0; padding: 16px; }

  .head { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }

  .section-title { flex: 1; margin: 0; }

  .all { display: flex; align-items: center; gap: 10px; padding-left: 12px; color: var(--text-3); font-size: var(--fs-sm); }

  ol { display: grid; gap: 1px; margin: 0; padding: 6px; border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); list-style: none; }

  li { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; gap: 6px; padding: 0 6px; border-radius: var(--radius-sm); }

  li:hover { background: var(--hover); }

  li.current { background: var(--selected); }

  .episode { display: flex; align-items: center; gap: 12px; min-width: 0; min-height: 56px; padding: 5px 8px; border-radius: var(--radius-sm); font-size: var(--fs-md); text-align: left; }

  .frame { position: relative; display: grid; flex: none; place-items: center; width: 82px; aspect-ratio: 16 / 9; overflow: hidden; border-radius: 7px; background: var(--hover); color: var(--text-3); }

  .frame img { width: 100%; height: 100%; object-fit: cover; }

  .frame i { position: absolute; bottom: 0; left: 0; height: 3px; background: var(--accent); }

  .about { display: grid; flex: 1; min-width: 0; }

  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  small { display: flex; flex-wrap: wrap; align-items: center; gap: 4px; color: var(--text-3); font-size: var(--fs-sm); }

  small :global(svg) { color: var(--ok); }

  .new-name { color: var(--ok); font-size: var(--fs-sm); }

  .wrong { color: var(--danger); }

  @media (max-width: 640px) {
    .frame { display: none; }
  }
</style>
