<script lang="ts">
  /* The last who wrote to you, and how much of it shows. To be read here, and answered in Discord. */
  import Choice from "../Choice.svelte";
  import { SHOWS, type Shows } from "../options";
  import Face from "./Face.svelte";
  import type { Inbox } from "./model";

  let { inbox, shows, onshow, onask }: { inbox: Inbox; shows: Shows; onshow: (shows: Shows) => void; onask: () => void } = $props();

  const clock = new Intl.DateTimeFormat("en-GB", { hour: "2-digit", minute: "2-digit" });
</script>

<section class="glass" aria-label="Messages">
  <h2>Messages</h2>
  <div class="list" data-scrolls>
    {#if inbox.standing === "off"}
      <p>Who writes to you does not show.</p>
    {:else if inbox.standing === "needsOk" || inbox.standing === "denied"}
      <p>{inbox.standing === "denied" ? "Discord did not get your OK for this." : "See here who writes to you. It takes an OK of its own, in Discord's window."}</p>
      <button class="btn primary" onclick={onask}>{inbox.standing === "denied" ? "Ask me again" : "Turn on"}</button>
    {:else if inbox.standing === "asking"}
      <p>Discord asks for your OK, in its own window.</p>
    {:else}
      {#each inbox.list as { id, title, words, picture, at } (id)}
        <article>
          <Face name={title} {picture} />
          <div>
            <b>{title}</b> <time>{clock.format(at)}</time>
            {#if words}<span>{words}</span>{/if}
          </div>
        </article>
      {:else}
        <p>Nobody has written to you since MYLE started.</p>
      {/each}
    {/if}
  </div>
  <Choice label="What shows of a message" value={shows} options={SHOWS} onchoose={onshow} />
</section>

<style>
  section { display: grid; grid-template-rows: auto minmax(0, 1fr) auto; gap: 8px; min-width: 0; min-height: 0; padding: 12px; }

  h2 { padding: 4px 6px 0; color: var(--text-2); font-size: var(--fs-md); }

  .list { display: grid; align-content: start; gap: 12px; min-height: 0; overflow-y: auto; overscroll-behavior: contain; padding: 4px 6px; }

  p { color: var(--text-2); font-size: var(--fs-md); line-height: 1.35; }

  article { --face: 40px; display: flex; align-items: flex-start; gap: 10px; min-width: 0; }

  article div { display: grid; flex: 1; grid-template-columns: minmax(0, 1fr) auto; gap: 0 8px; min-width: 0; min-height: var(--face); align-content: center; font-size: var(--fs-md); line-height: 1.25; }

  b { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  time { color: var(--text-2); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; }

  article span { display: -webkit-box; grid-column: 1 / -1; overflow: hidden; -webkit-box-orient: vertical; -webkit-line-clamp: 3; line-clamp: 3; overflow-wrap: anywhere; color: var(--text-2); }

  section > :global(.choice .btn) { min-width: 0; padding: 0 6px; }
</style>
