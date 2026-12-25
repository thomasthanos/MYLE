<script lang="ts">
  import { untrack } from "svelte";
  import { nav } from "../../lib/nav.svelte";
  import { account } from "../account/account.svelte";
  import { canOpen } from "../../lib/sidebar";
  import { pages } from "../pages/registry";
  import type { PageModules } from "./page-modules.svelte";
  import PageBoundary from "../../lib/components/PageBoundary.svelte";
  import PageHeader from "../../lib/components/PageHeader.svelte";
  import PageLoading from "./PageLoading.svelte";
  import Toaster from "../../lib/components/Toaster.svelte";

  let { modules, launchKnown }: { modules: PageModules; launchKnown: boolean } = $props();

  // An unavailable page gives way to the first one. Keep owner destinations pending until account access is known.
  const asked = $derived(pages.find((p) => p.id === nav.current));
  const allowed = $derived(!!asked && canOpen(asked, account.accessKnown && account.owner));
  const waitingForAccess = $derived(!!asked?.ownerOnly && !account.accessKnown);
  const def = $derived(asked && (allowed || waitingForAccess) ? asked : pages[0]);
  $effect(() => {
    if (launchKnown && !allowed && !waitingForAccess) nav.go(pages[0].id);
  });
  const loadError = $derived(waitingForAccess ? undefined : modules.errors[def.id]);
  $effect(() => {
    const { id, load } = def;
    if (launchKnown && !waitingForAccess && load) untrack(() => void modules.load(id, load));
  });
  const Page = $derived(launchKnown && !waitingForAccess ? modules.loaded[def.id] : undefined);
  let scroller = $state<HTMLDivElement>();
  // Ignore the scroll events caused by swapping pages.
  let restoring = false;

  // Show the loading state from the top, then restore the page's own position.
  $effect(() => {
    const page = def.id;
    if (!scroller) return;
    restoring = true;
    scroller.scrollTop = Page ? nav.scrollOf(page) : 0;
    const frame = requestAnimationFrame(() => (restoring = false));
    return () => cancelAnimationFrame(frame);
  });

  function onScroll() {
    if (!restoring && scroller && Page) nav.rememberScroll(def.id, scroller.scrollTop);
  }
</script>

<main class="content glass">
  <div class="scroller" class:fill={def.fill} bind:this={scroller} onscroll={onScroll}>
    {#key def.id}
      <div class="page" class:fill={def.fill} class:ready={!!Page}>
        {#if Page}
          <PageBoundary><Page /></PageBoundary>
        {:else if loadError}
          <PageHeader title={def.label} />
          <div class="page-state surface">
            <div role="alert">
              <p>This page could not be loaded.</p>
              <p class="error-detail">{loadError}</p>
            </div>
            {#if def.load}<button class="btn small" onclick={() => modules.load(def.id, def.load!)}>Try again</button>{/if}
          </div>
        {:else}
          <PageLoading page={def} />
        {/if}
      </div>
    {/key}
  </div>
  <Toaster />
</main>

<style>
  .page-state {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 12px 20px;
    padding: 14px 16px;
    border-radius: var(--radius-md);
    color: var(--text-1);
    font-size: var(--fs-md);
  }

  .error-detail {
    margin-top: 3px;
    color: var(--text-3);
    overflow-wrap: anywhere;
  }

  @media (prefers-reduced-motion: no-preference) {
    .page.ready { animation: page-in 160ms var(--ease-out); }
  }

  @keyframes page-in {
    from { opacity: 0.7; }
  }

  .content {
    grid-area: main;
    min-width: 0;
    min-height: 0;
    position: relative;
    border-radius: var(--radius-lg);
  }

  /* Scrolling lives in a child so the glass rim is never clipped or scrolled. */
  .scroller {
    position: absolute;
    inset: 0;
    --pad: clamp(14px, 1.2vw, 20px);
    /* What is left at the right of a page: its own parts may reach into it, never past it. */
    --side-room: calc(var(--pad) - 10px);
    overflow: auto;
    /* The scrollbar's 10px always stand inside the right padding, so both sides match. */
    scrollbar-gutter: stable;
    padding: clamp(12px, 1.9vh, 20px) var(--side-room) clamp(12px, 1.9vh, 20px) var(--pad);
    border-radius: inherit;
    contain: strict;
    /* What 100cqh is for a page: the height it has without scrolling. */
    container: page / size;
  }

  /* A page that fills the height: its own parts scroll; the page scrolls only when the window is too short for them. */
  .page.fill {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 480px;
  }


  @media (max-height: 860px) {
    .scroller.fill {
      padding-block: 14px;
    }

    .page.fill > :global(header) {
      margin-bottom: 14px;
    }
  }

  /* Keep the scrollbar clear of the panel's rounded top and bottom edges. */
  .scroller::-webkit-scrollbar {
    width: 10px;
    height: 10px;
  }

  .scroller::-webkit-scrollbar-track {
    margin-block: 16px;
    background: transparent;
  }

  .scroller::-webkit-scrollbar-thumb {
    border: 3px solid transparent;
    border-radius: 999px;
    background: var(--scroll-thumb) padding-box;
  }

  .scroller::-webkit-scrollbar-thumb:hover {
    background-color: var(--scroll-thumb-hover);
  }
</style>
