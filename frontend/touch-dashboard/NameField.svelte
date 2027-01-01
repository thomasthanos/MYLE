<script lang="ts">
  /* A name that can be typed. On the touch screen the game waits meanwhile, and has the keyboard back with Enter, or as soon as something else is touched. */
  import { tick } from "svelte";
  import { MOST } from "./widgets";

  let { value, label, ontype, onname }: {
    value: string;
    label: string;
    /** Takes the keyboard, and gives it back. Without it, it is there all the time. */
    ontype?: (on: boolean) => Promise<boolean>;
    onname: (name: string) => void;
  } = $props();

  let field: HTMLInputElement;
  let typing = $state(false);

  async function type() {
    if (!ontype || typing || !(await ontype(true))) return;
    typing = true;
    await tick();
    field.focus();
    field.select();
  }
  function done() {
    const name = field.value.trim();
    if (name && name !== value) onname(name);
    else field.value = value;
    if (typing) void ontype?.(false);
    typing = false;
  }
</script>

<input bind:this={field} class="input" {value} maxlength={MOST.name} readonly={!!ontype && !typing} autocomplete="off" spellcheck="false" aria-label={label} onclick={type} onblur={done} onkeydown={(event) => { if (event.key === "Enter") field.blur(); }} />

<style>
  .input { width: 100%; min-width: 0; font-size: var(--fs-md); }
</style>
