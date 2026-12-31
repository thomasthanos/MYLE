<script lang="ts" generics="Value extends string | number | boolean | null">
  /* One of a few, all of them in sight. */
  let { label, value, options, onchoose }: {
    label: string;
    value: Value;
    options: { value: Value; label: string }[];
    onchoose: (value: Value) => void;
  } = $props();
</script>

<div class="choice" role="radiogroup" aria-label={label}>
  {#each options as option (option.value)}
    <button class="btn" class:primary={option.value === value} role="radio" aria-checked={option.value === value} onclick={() => { if (option.value !== value) onchoose(option.value); }}>{option.label}</button>
  {/each}
</div>

<style>
  .choice { display: flex; gap: 8px; min-width: 0; }

  .btn { flex: 1 1 0; min-width: 64px; overflow: hidden; padding: 0 12px; font-size: var(--fs-md); text-overflow: ellipsis; }
</style>
