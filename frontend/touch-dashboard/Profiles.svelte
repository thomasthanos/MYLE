<script lang="ts">
  /* Which profile is shown, one more for the game that runs, and the layouts as they were before. Names, other games and files need a keyboard: they are on MYLE's page. */
  import Trash from "@lucide/svelte/icons/trash-2";
  import { errorMessage } from "../lib/errors";
  import { dashboard, type Earlier } from "./api";
  import type { Grid } from "./grid";
  import { widgetsOn, type Layouts } from "./layouts.svelte";
  import Thumb from "./Thumb.svelte";
  import Hold from "./voice/Hold.svelte";
  import { inWords, nextId, type Game } from "./widgets";

  let { layouts, grid, onclose }: { layouts: Layouts; grid: Grid; onclose: () => void } = $props();

  let earlier = $state.raw<Earlier[]>();
  let problem = $state("");
  const game = $derived(layouts.given?.game);
  const shown = $derived(layouts.profile);
  const when = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });

  // Every change leaves one more.
  $effect(() => {
    void layouts.given?.version;
    dashboard.earlier().then((found) => { earlier = found; }, (error) => { problem = errorMessage(error); });
  });
  /** It begins as the one that is shown. */
  async function another(game?: Game) {
    if (!shown) return;
    const id = nextId(layouts.profiles);
    if (await layouts.save({ ...shown, id, name: game?.name ?? `Profile ${id}`, when: game ? [game] : [] }) && !game) await layouts.choose(id);
  }
</script>

<section aria-label="Profiles">
  <div class="glass part">
    <header><h2>Profiles</h2><button class="btn" onclick={onclose}>Back</button></header>
    <div class="list" data-scrolls>
      {#each layouts.profiles as { id, name, when } (id)}
        <button class="btn one" class:primary={id === shown?.id} aria-pressed={id === shown?.id} onclick={() => void layouts.choose(id)}><b>{name}</b> <small>{inWords(when)}</small></button>
      {/each}
      {#if game}<button class="btn one" onclick={() => void another(game)}><b>One for {game.name}</b> <small>It runs now</small></button>{/if}
      <button class="btn one" onclick={() => void another()}><b>One more</b> <small>It begins as this one</small></button>
    </div>
    {#if shown && layouts.profiles.length > 1}<Hold label={`Hold to delete ${shown.name}`} icon={Trash} onhold={() => void layouts.remove(shown.id)} />{/if}
  </div>
  <div class="glass part">
    <header><h2>Earlier layouts</h2></header>
    {#if problem}<p role="alert">{problem}</p>
    {:else if earlier && !earlier.length}<p>Here are the last ten, once you have changed something.</p>{/if}
    <div class="list" data-scrolls>
      {#each earlier ?? [] as { at, profiles } (at)}
        {@const page = profiles[0]?.pages[0]}
        <button class="btn one before" onclick={() => void layouts.restore(at)}>{#if page}<span class="thumb"><Thumb widgets={widgetsOn(page, grid)} {grid} /></span>{/if}<b>{when.format(at)}</b> <small>{profiles.length === 1 ? "1 profile" : `${profiles.length} profiles`}</small></button>
      {/each}
    </div>
  </div>
</section>

<style>
  section { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--gap); height: 100%; }

  .part { display: flex; flex-direction: column; gap: 10px; min-height: 0; padding: 12px 16px; font-size: var(--fs-md); }

  header { display: flex; align-items: center; justify-content: space-between; min-height: var(--touch); }

  h2 { font-size: var(--fs-xl); }

  .list { display: grid; flex: 1; grid-auto-rows: max-content; gap: 10px; min-height: 0; overflow-y: auto; overscroll-behavior: contain; }

  .one { justify-content: space-between; gap: 12px; min-width: 0; font-size: var(--fs-md); }

  .one b { overflow: hidden; text-overflow: ellipsis; }

  small { flex: none; font-size: var(--fs-sm); font-weight: 400; }

  .before { height: 72px; }

  .thumb { display: flex; flex: 0 0 96px; height: 52px; }

  .before b { flex: 1; text-align: start; }

  p { color: var(--text-2); line-height: 1.35; }

  @media (width < 760px) {
    section { grid-template-rows: repeat(2, minmax(0, 1fr)); grid-template-columns: minmax(0, 1fr); }
  }
</style>
