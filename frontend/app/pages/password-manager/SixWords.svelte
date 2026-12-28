<script lang="ts">
  /* The six words both people's screens show, easy to read out. */
  let { words }: { words: string } = $props();
</script>

<ol aria-label="The six words">
  {#each words.split(" ") as word, i (i)}<li>{word}</li>{/each}
</ol>

<style>
  ol { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 6px; margin: 0; padding: 0; counter-reset: word; list-style: none; }

  li { display: flex; align-items: baseline; gap: 8px; min-width: 0; padding: 8px 12px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); color: var(--text-1); font-size: var(--fs-lg); font-weight: 600; counter-increment: word; user-select: text; overflow-wrap: anywhere; }

  li::before { flex: none; color: var(--text-3); font-size: var(--fs-xs); font-weight: 500; content: counter(word); }

  @media (max-width: 520px) {
    ol { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  }
</style>
