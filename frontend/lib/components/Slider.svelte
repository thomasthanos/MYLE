<script lang="ts">
  /* A number on a line. The label and what it is now stand above it. */
  interface Props {
    value: number;
    min: number;
    max: number;
    step?: number;
    label: string;
    /** What it shows for the number: "20 characters". */
    show?: (value: number) => string;
    oninput?: (value: number) => void;
  }

  let { value = $bindable(), min, max, step = 1, label, show = String, oninput }: Props = $props();
  const filled = $derived(((value - min) / (max - min)) * 100);
</script>

<label class="slider">
  <span class="label">{label}<strong>{show(value)}</strong></span>
  <input type="range" {min} {max} {step} bind:value aria-valuetext={show(value)} style:--filled="{filled}%" oninput={() => oninput?.(value)} />
</label>

<style>
  .slider { display: grid; gap: 8px; cursor: pointer; }

  .label { display: flex; justify-content: space-between; gap: 12px; color: var(--text-2); font-size: var(--fs-sm); }

  strong { color: var(--text-1); font-variant-numeric: tabular-nums; }

  input { appearance: none; width: 100%; height: 18px; margin: 0; background: none; }

  input::-webkit-slider-runnable-track { height: 6px; border-radius: 999px; background: linear-gradient(90deg, var(--btn-primary) var(--filled), transparent var(--filled)), var(--well); box-shadow: var(--sunk); }

  input::-webkit-slider-thumb { appearance: none; width: 18px; height: 18px; margin-top: -6px; border: 1px solid rgb(0 0 0 / 0.35); border-radius: 50%; background: linear-gradient(180deg, #fff, #d9d9dd); box-shadow: 0 1px 3px rgb(0 0 0 / 0.5); transition: scale var(--dur-fast) var(--ease-out); }

  input:hover::-webkit-slider-thumb { scale: 1.08; }

  input:active::-webkit-slider-thumb { scale: 0.96; }

  input:focus-visible { outline: none; }

  input:focus-visible::-webkit-slider-thumb { outline: 2px solid var(--accent); outline-offset: 2px; }
</style>
