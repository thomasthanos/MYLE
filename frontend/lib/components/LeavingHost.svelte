<script lang="ts">
  import { onMount } from "svelte";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import { leaving } from "../leaving.svelte";
  import Dialog from "./Dialog.svelte";

  const asked = $derived(leaving.question);
  $effect(() => {
    if (asked) leaving.shown();
  });
  onMount(() => leaving.start());
</script>

{#if asked}
  <Dialog title="MYLE is still working" icon={LoaderCircle} width={430} onclose={() => leaving.answer("stay")}>
    <p>{asked.why === "update" ? "The update waits until this is done:" : "This stops if you close MYLE now:"}</p>
    <ul>
      {#each asked.work as work (work)}<li>{work}</li>{/each}
    </ul>
    {#snippet actions()}
      {#if asked.why === "update"}
        <button class="btn" onclick={() => leaving.answer("stay")}>Not now</button>
        <button class="btn primary" data-autofocus onclick={() => leaving.answer("whenDone")}>Restart when it's done</button>
      {:else}
        <button class="btn danger" onclick={() => leaving.answer("now")}>Stop and close</button>
        <button class="btn primary" data-autofocus title="MYLE goes next to the clock and closes when it is done" onclick={() => leaving.answer("whenDone")}>Finish next to the clock</button>
      {/if}
    {/snippet}
  </Dialog>
{/if}

<style>
  p { color: var(--text-2); font-size: var(--fs-md); }

  ul { display: grid; gap: 6px; margin: 0; padding: 12px 14px; border-radius: var(--radius-sm); background: var(--well); list-style: none; }

  li { overflow-wrap: anywhere; font-weight: 600; }
</style>
