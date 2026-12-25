<script lang="ts">
  /* A number, with keys of its own in place of Windows' little arrows. The arrow keys work as well; with Shift they go ten times as far. */
  import Minus from "@lucide/svelte/icons/minus";
  import Plus from "@lucide/svelte/icons/plus";

  interface Props {
    value: number;
    /** Read out, and shown by whoever draws a label for it. */
    label: string;
    id?: string;
    min?: number;
    max?: number;
    step?: number;
    unit?: string;
    disabled?: boolean;
    onchange?: (value: number) => void;
  }

  let { value = $bindable(), label, id, min = 0, max = Number.MAX_SAFE_INTEGER, step = 1, unit, disabled = false, onchange }: Props = $props();

  function put(next: number) {
    // 0.1 + 0.2 is 0.3 here.
    value = Number(Math.min(max, Math.max(min, next)).toFixed(4));
    onchange?.(value);
  }

  function typed(event: Event & { currentTarget: HTMLInputElement }) {
    const number = event.currentTarget.valueAsNumber;
    // Half-typed ("", "-") changes nothing yet.
    if (Number.isNaN(number)) return;
    value = number;
    onchange?.(number);
  }

  /** Left with something it cannot be: back to the nearest that it can. */
  function left(event: Event & { currentTarget: HTMLInputElement }) {
    if (event.currentTarget.value === "" || value < min || value > max) put(value);
    event.currentTarget.value = String(value);
  }

  function onkeydown(event: KeyboardEvent) {
    const way = event.key === "ArrowUp" ? 1 : event.key === "ArrowDown" ? -1 : 0;
    if (!way) return;
    event.preventDefault();
    put(value + way * step * (event.shiftKey ? 10 : 1));
  }
</script>

<div class="number" class:disabled>
  <button type="button" tabindex="-1" aria-label="{label}: less" disabled={disabled || value <= min} onclick={() => put(value - step)}><Minus size={14} /></button>
  <input {id} type="number" inputmode="decimal" aria-label={label} {min} {max} {step} {disabled} {value} oninput={typed} onchange={left} {onkeydown} />
  {#if unit}<span class="unit" aria-hidden="true">{unit}</span>{/if}
  <button type="button" tabindex="-1" aria-label="{label}: more" disabled={disabled || value >= max} onclick={() => put(value + step)}><Plus size={14} /></button>
</div>

<style>
  .number { display: flex; align-items: center; min-width: 0; height: var(--field-h); padding: 3px; border: 1px solid var(--btn-border); border-radius: var(--radius-sm); background: var(--input-fill); box-shadow: var(--sunk); transition: border-color var(--dur-fast), box-shadow var(--dur-fast); }

  .number:focus-within { border-color: rgb(var(--accent-rgb) / 0.8); box-shadow: 0 0 0 3px rgb(var(--accent-rgb) / 0.12); }

  .disabled { opacity: 0.55; }

  input { flex: 1; min-width: 0; width: 100%; height: 100%; padding: 0 4px; border: 0; outline: none; background: none; color: var(--text-1); font: inherit; font-size: var(--fs-md); font-variant-numeric: tabular-nums; text-align: center; appearance: textfield; }

  input::-webkit-outer-spin-button,
  input::-webkit-inner-spin-button { margin: 0; appearance: none; }

  .unit { flex: none; padding-right: 6px; color: var(--text-3); font-size: var(--fs-sm); }

  button { display: grid; flex: none; place-items: center; width: 26px; height: 100%; border-radius: var(--radius-xs); color: var(--text-3); }

  button:hover:not(:disabled) { background: var(--btn-fill); box-shadow: var(--btn-sheen); color: var(--text-1); }

  button:disabled { opacity: 0.4; }
</style>
