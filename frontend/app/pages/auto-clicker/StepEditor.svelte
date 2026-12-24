<script lang="ts">
  import ArrowUp from "@lucide/svelte/icons/arrow-up";
  import ArrowDown from "@lucide/svelte/icons/arrow-down";
  import Crosshair from "@lucide/svelte/icons/crosshair";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Select from "../../../lib/components/Select.svelte";
  import type { Step } from "./api";

  const BUTTON_OPTIONS = [
    { value: "left", label: "Left" },
    { value: "right", label: "Right" },
    { value: "middle", label: "Middle" },
  ] as const;

  const CLICK_TYPE_OPTIONS = [
    { value: "single", label: "Single click" },
    { value: "double", label: "Double click" },
  ] as const;
  let { step, index, count, disabled, active = false, picking = false, onchange, onpick, onremove, onmove }: {
    step: Step; index: number; count: number; disabled: boolean; active?: boolean; picking?: boolean;
    onchange: (change: Partial<Step>) => void; onpick: () => void; onremove: () => void; onmove: (direction: number) => void;
  } = $props();
</script>

<article class="step" class:active class:picking>
  <header>
    <span class="order" aria-hidden="true">{index + 1}</span>
    <div class="heading"><h3>Point {index + 1}</h3><span>{step.x.toLocaleString()}, {step.y.toLocaleString()}</span></div>
    <button type="button" class="btn pick" {disabled} onclick={onpick}><Crosshair size={15} /> {picking ? "Picking…" : "Pick location"}</button>
    <div class="actions">
      <button type="button" class="icon-btn" disabled={disabled || index === 0} title="Move up" aria-label={`Move point ${index + 1} up`} onclick={() => onmove(-1)}><ArrowUp size={15} /></button>
      <button type="button" class="icon-btn" disabled={disabled || index === count - 1} title="Move down" aria-label={`Move point ${index + 1} down`} onclick={() => onmove(1)}><ArrowDown size={15} /></button>
      <button type="button" class="icon-btn remove" {disabled} title="Remove" aria-label={`Remove point ${index + 1}`} onclick={onremove}><Trash2 size={15} /></button>
    </div>
  </header>
  <fieldset {disabled} aria-label={`Point ${index + 1} settings`}>
    <label><span>X position</span><input class="input" type="number" step="1" value={step.x} oninput={e => onchange({ x: e.currentTarget.valueAsNumber })} /></label>
    <label><span>Y position</span><input class="input" type="number" step="1" value={step.y} oninput={e => onchange({ y: e.currentTarget.valueAsNumber })} /></label>
    <label><span>Clicks</span><input class="input" type="number" min="1" max="1000000" step="1" value={step.clicks} oninput={e => onchange({ clicks: e.currentTarget.valueAsNumber })} /></label>
    <label><span>Button</span><Select value={step.button} options={BUTTON_OPTIONS} {disabled} fullWidth={true} onchange={v => onchange({ button: v as Step["button"] })} ariaLabel="Mouse button" /></label>
    <label class="wide"><span>Click type</span><Select value={step.clickType} options={CLICK_TYPE_OPTIONS} {disabled} fullWidth={true} onchange={v => onchange({ clickType: v as Step["clickType"] })} ariaLabel="Click type" /></label>
    <label title="Time between the clicks on this point"><span>Interval <small>ms</small></span><input class="input" type="number" min="10" max="86400000" step="1" value={step.intervalMs} oninput={e => onchange({ intervalMs: e.currentTarget.valueAsNumber })} /></label>
    <label title="Pause before the next point"><span>Delay after <small>ms</small></span><input class="input" type="number" min="0" max="86400000" step="1" value={step.delayMs} oninput={e => onchange({ delayMs: e.currentTarget.valueAsNumber })} /></label>
  </fieldset>
</article>

<style>
  .step { container-type: inline-size; min-width: 0; padding: 14px 16px 16px; border: 1px solid var(--glass-border); border-radius: 14px; background: var(--surface-fill); box-shadow: var(--surface-depth); transition: border-color var(--dur-fast); }
  .step.active, .step.picking { border-color: var(--accent); box-shadow: inset 3px 0 var(--accent), var(--surface-depth); }

  header { display: flex; align-items: center; gap: 10px; margin-bottom: 12px; }
  .order { display: grid; place-items: center; flex: none; min-width: 32px; height: 32px; padding: 0 6px; border: 1px solid rgb(var(--accent-rgb) / 0.3); border-radius: 10px; background: linear-gradient(180deg, rgb(var(--accent-rgb) / 0.25), rgb(var(--accent-rgb) / 0.1)); color: rgb(var(--accent-soft-rgb)); font-size: 14px; font-weight: 700; }
  .heading { flex: 1; min-width: 0; }
  h3 { margin: 0; color: var(--text-1); font-size: 14px; font-weight: 700; line-height: 1.25; }
  .heading span { display: block; overflow: hidden; color: var(--text-3); font-size: 11.5px; font-variant-numeric: tabular-nums; text-overflow: ellipsis; white-space: nowrap; }

  .pick { flex: none; gap: 6px; height: 32px; padding: 0 12px; font-size: 12px; }
  .step.picking .pick { border-color: rgb(var(--accent-soft-rgb)); background: rgb(var(--accent-rgb) / 0.25); color: rgb(var(--accent-soft-rgb)); }
  .actions { display: flex; flex: none; gap: 2px; }
  .actions .icon-btn { width: 28px; height: 28px; border-radius: 6px; }
  .actions .remove:hover:not(:disabled) { color: var(--danger); }

  /* Two lines of fields: where and how much, then how. */
  fieldset { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 10px; min-width: 0; margin: 0; padding: 0; border: 0; }
  label { display: flex; flex-direction: column; gap: 5px; min-width: 0; color: var(--text-2); font-size: 12px; }
  label > span { white-space: nowrap; }
  .wide { grid-column: span 2; }
  small { color: var(--text-3); font-size: 11px; }
  .input { width: 100%; min-width: 0; height: 36px; appearance: textfield; font-variant-numeric: tabular-nums; }
  .input::-webkit-outer-spin-button, .input::-webkit-inner-spin-button { -webkit-appearance: none; margin: 0; }
  .step :global(.select) { width: 100%; min-width: 0; }
  .step :global(.select-btn) { height: 36px; border-radius: 9px; }

  @container (max-width: 400px) {
    header { flex-wrap: wrap; }
    .pick { order: 1; width: 100%; }
    fieldset { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  }
</style>
