<script lang="ts">
  /* A password character by character, big and numbered: for typing it on a TV or reading it to someone. */
  import Dialog from "../../../lib/components/Dialog.svelte";

  let { title, text, onclose }: { title: string; text: string; onclose: () => void } = $props();

  const kindOf = (char: string) => (/\p{N}/u.test(char) ? "digit" : /\p{L}/u.test(char) ? "letter" : "symbol");
</script>

<Dialog {title} width={720} {onclose}>
  <ol class="characters" data-sensitive aria-label="The password, character by character">
    {#each [...text] as char, i (i)}
      <li class={kindOf(char)}><b>{char === " " ? "␣" : char}</b><small>{i + 1}</small></li>
    {/each}
  </ol>
  <p class="legend"><span>Letters</span><span class="digit">Digits</span><span class="symbol">Symbols</span></p>
</Dialog>

<style>
  .characters { display: flex; flex-wrap: wrap; gap: 6px; margin: 0; padding: 4px 0; list-style: none; user-select: none; }

  li { display: grid; justify-items: center; gap: 2px; min-width: 44px; padding: 8px 6px 5px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); }

  b { font: 600 28px/1.15 var(--font-mono); }

  small { color: var(--text-3); font-size: var(--fs-xs); font-variant-numeric: tabular-nums; }

  .digit b, .legend .digit { color: var(--info); }

  .symbol b, .legend .symbol { color: var(--warn); }

  .legend { display: flex; gap: 14px; font-size: var(--fs-sm) !important; }
</style>
