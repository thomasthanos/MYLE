<script lang="ts">
  import type { Snippet } from "svelte";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import ClipboardCopy from "@lucide/svelte/icons/clipboard-copy";
  import { toast } from "../toast.svelte";
  import Disclosure from "./Disclosure.svelte";
  import EmptyState from "./EmptyState.svelte";

  let { children }: { children: Snippet } = $props();

  const describe = (error: unknown) => (error instanceof Error ? error.message : typeof error === "string" ? error : "");

  function report(error: unknown) {
    console.error("A page failed:", error);
  }

  /** The whole failure, copied, so it can be pasted somewhere it is read. */
  async function copyDetails(error: unknown) {
    const text = error instanceof Error ? `${error.message}\n\n${error.stack ?? ""}`.trim() : describe(error);
    try {
      await navigator.clipboard.writeText(text);
      toast.success("The details are copied.");
    } catch {
      toast.error("Windows refused. Select the text and copy it by hand.");
    }
  }
</script>

<svelte:boundary onerror={report}>
  {@render children()}
  {#snippet failed(error, reset)}
    <section role="alert">
      <EmptyState icon={CircleAlert} title="This page could not open">
        Try again, or go to another page and come back.
        {#snippet actions()}<button class="btn primary" type="button" onclick={reset}>Try again</button>{/snippet}
      </EmptyState>
      {#if describe(error)}
        <Disclosure title="What went wrong">
          <pre class="selectable">{describe(error)}</pre>
          <button class="btn small" type="button" onclick={() => void copyDetails(error)}><ClipboardCopy size={13} /> Copy the details</button>
        </Disclosure>
      {/if}
    </section>
  {/snippet}
</svelte:boundary>

<style>
  section { width: min(560px, 100%); margin: auto; }

  pre { max-height: 180px; margin: 0 0 8px; padding: 12px 14px; overflow: auto; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); color: var(--text-2); font-family: var(--font-mono); font-size: var(--fs-sm); white-space: pre-wrap; overflow-wrap: anywhere; }
</style>
