<script lang="ts">
  /* Two screens take touches: each shows its number, and the one that is touched gets the dashboard. */
  import { errorMessage } from "../lib/errors";
  import { choose } from "./api";

  let { number }: { number: string } = $props();
  let busy = $state(false);
  let problem = $state("");

  async function answer(accept: boolean) {
    if (busy) return;
    busy = true;
    try {
      await choose(accept);
    } catch (error) {
      problem = errorMessage(error);
      busy = false;
    }
  }
</script>

<main>
  <button class="glass" disabled={busy} onclick={() => answer(true)}>
    <strong>{number}</strong>
    Put the dashboard here
  </button>
  {#if problem}<p role="alert">{problem}</p>{/if}
  <button class="btn" disabled={busy} onclick={() => answer(false)}>Cancel</button>
</main>

<style>
  main { display: grid; grid-template-rows: 1fr auto; gap: var(--gap); height: 100%; padding: var(--gap); background: var(--shell-fill); }

  .glass { display: grid; align-content: center; justify-items: center; color: var(--text-1); font-size: var(--fs-2xl); font-weight: 700; }

  strong { font-size: min(44vh, 34vw); line-height: 1; }

  .btn { justify-self: center; min-width: 200px; }

  p { color: var(--danger); font-size: var(--fs-md); text-align: center; }
</style>
