<script lang="ts">
  /* A password as it should be read: digits and symbols in colours of their own, so 0 and O, 1 and l are told apart. */
  let { text }: { text: string } = $props();

  const kindOf = (char: string) => (/\p{N}/u.test(char) ? "digit" : /\p{L}/u.test(char) ? "letter" : "symbol");
  /** Runs of one kind: copying it gives the text and nothing else. */
  const runs = $derived.by(() => {
    const out: { kind: string; text: string }[] = [];
    for (const char of text) {
      const kind = kindOf(char);
      if (out.at(-1)?.kind === kind) out[out.length - 1].text += char;
      else out.push({ kind, text: char });
    }
    return out;
  });
</script>

<span class="secret">{#each runs as run, i (i)}<span class={run.kind}>{run.text}</span>{/each}</span>

<style>
  .secret { font-family: var(--font-mono); white-space: pre-wrap; overflow-wrap: anywhere; }

  .digit { color: var(--info); }

  .symbol { color: var(--warn); }
</style>
