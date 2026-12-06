<script lang="ts">
  import type { Snippet } from "svelte";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import ClipboardCopy from "@lucide/svelte/icons/clipboard-copy";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import { toast } from "../toast.svelte";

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
      toast.error("The clipboard refused; select the text and copy it by hand.");
    }
  }
</script>

<svelte:boundary onerror={report}>
  {@render children()}
  {#snippet failed(error, reset)}
    <section class="failed surface" role="alert">
      <div class="message">
        <span class="icon" aria-hidden="true"><CircleAlert size={20} /></span>
        <div>
          <h2>This page couldn't load</h2>
          <p>Something went wrong while opening this page. Try again, or choose another page from the sidebar.</p>
        </div>
      </div>
      <div class="actions">
        <button class="btn small" type="button" onclick={reset}><RefreshCw size={13} /> Try again</button>
      </div>
      {#if describe(error)}
        <details class="diagnostics">
          <summary>Show technical details</summary>
          <pre>{describe(error)}</pre>
          <button class="btn small" type="button" onclick={() => void copyDetails(error)}>
            <ClipboardCopy size={12} />Copy details
          </button>
        </details>
      {/if}
    </section>
  {/snippet}
</svelte:boundary>

<style>
  .failed {
    display: grid;
    gap: 16px;
    max-width: 560px;
    margin: clamp(32px, 8vh, 72px) auto;
    padding: 20px;
    color: var(--text-2);
  }

  .message {
    display: flex;
    align-items: flex-start;
    gap: 13px;
  }

  .icon {
    display: grid;
    flex: none;
    place-items: center;
    width: 38px;
    height: 38px;
    border: 1px solid color-mix(in srgb, var(--warn) 25%, transparent);
    border-radius: 11px;
    background: color-mix(in srgb, var(--warn) 10%, transparent);
    color: var(--warn);
  }

  h2 {
    margin: 1px 0 5px;
    color: var(--text-1);
    font-size: 16px;
    font-weight: 700;
  }

  p {
    margin: 0;
    color: var(--text-3);
    font-size: 13px;
    line-height: 1.5;
  }

  .actions {
    display: flex;
    padding-left: 51px;
  }

  .diagnostics {
    margin-left: 51px;
    border-top: 1px solid var(--glass-border);
    padding-top: 12px;
    color: var(--text-3);
    font-size: 12px;
  }

  summary {
    width: fit-content;
    cursor: pointer;
  }

  summary:hover {
    color: var(--text-2);
  }

  pre {
    max-height: 160px;
    overflow: auto;
    margin: 10px 0 0;
    border-radius: var(--radius-sm);
    padding: 10px;
    background: var(--input-fill);
    color: var(--text-2);
    font-family: var(--font-mono);
    font-size: 11px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  @media (max-width: 560px) {
    .failed { margin: 24px auto; padding: 16px; }
    .actions, .diagnostics { margin-left: 0; padding-left: 0; }
  }
</style>
