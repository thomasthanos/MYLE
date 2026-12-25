<script lang="ts">
  /* A card of the Settings page: what it is about, and what is set in it. */
  import type { Component, Snippet } from "svelte";

  interface Props {
    icon?: Component<{ size?: number }>;
    /** In the icon's place: a picture, say. */
    lead?: Snippet;
    title: string;
    detail?: string;
    /** The detail says what is wrong. */
    problem?: boolean;
    /** Its place on the board (Settings.svelte). */
    area: string;
    /** The search is after something else: the card steps back. */
    away?: boolean;
    /** At the right of its title. */
    aside?: Snippet;
    children: Snippet;
  }

  let { icon: Icon, lead, title, detail, problem = false, area, away = false, aside, children }: Props = $props();
  const id = $props.id();
</script>

<section class="surface panel" class:away style:grid-area={area} aria-labelledby={id}>
  <header>
    {#if lead}{@render lead()}{:else if Icon}<span class="tile" aria-hidden="true"><Icon size={17} /></span>{/if}
    <div class="words">
      <h2 {id}>{title}</h2>
      {#if detail}<p class:problem>{detail}</p>{/if}
    </div>
    {@render aside?.()}
  </header>
  {@render children()}
</section>

<style>
  .panel { display: flex; flex-direction: column; gap: 12px; min-width: 0; padding: 14px; transition: opacity var(--dur-med); }

  .away { opacity: 0.3; }

  header { display: flex; align-items: center; gap: 12px; min-width: 0; }

  .tile { display: grid; flex: none; place-items: center; width: 36px; height: 36px; border-radius: var(--tile-radius); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--tile-ink); }

  .words { flex: 1; min-width: 0; }

  h2 { font-size: var(--fs-lg); font-weight: 700; line-height: 1.3; }

  p { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.35; }

  .problem { color: var(--warn); }
</style>
