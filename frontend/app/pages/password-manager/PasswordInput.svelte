<script lang="ts">
  /* A field for a password: it can be shown, and says so when Caps Lock is on. */
  import Eye from "@lucide/svelte/icons/eye";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import type { HTMLInputAttributes } from "svelte/elements";

  interface Props extends Omit<HTMLInputAttributes, "type" | "value"> {
    value: string;
    label: string;
    /** Its name only inside the empty field: for a field that stands alone. */
    alone?: boolean;
    /** Shown as typed. Bound: two fields of one password show together. */
    visible?: boolean;
    input?: HTMLInputElement;
    bad?: boolean;
    /** Only the field, without the button that shows it. */
    plain?: boolean;
  }

  let { value = $bindable(""), label, alone = false, visible = $bindable(false), input = $bindable(), bad = false, plain = false, ...rest }: Props = $props();
  const uid = $props.id();
  let capsLock = $state(false);

  const readCaps = (event: KeyboardEvent) => (capsLock = event.getModifierState?.("CapsLock") ?? false);
</script>

<div class="password-input">
  {#if !alone}<label for={uid}>{label}</label>{/if}
  <div class="field">
    <input
      id={uid}
      class="input"
      class:bad
      class:plain
      type={visible ? "text" : "password"}
      aria-label={alone ? label : undefined}
      placeholder={alone ? label : undefined}
      autocapitalize="none"
      spellcheck="false"
      bind:value
      bind:this={input}
      onkeydown={readCaps}
      onkeyup={readCaps}
      onblur={() => (capsLock = false)}
      {...rest}
    />
    {#if !plain}
      <button type="button" class="icon-btn" title={visible ? "Hide" : "Show"} aria-label="{visible ? 'Hide' : 'Show'} the password" aria-pressed={visible} onclick={() => (visible = !visible)}>
        {#if visible}<EyeOff size={15} />{:else}<Eye size={15} />{/if}
      </button>
    {/if}
  </div>
  {#if capsLock}<small role="status">Caps Lock is on</small>{/if}
</div>

<style>
  .password-input { display: grid; gap: 5px; min-width: 0; }

  label { width: fit-content; font-size: var(--fs-sm); font-weight: 600; }

  .field { position: relative; }

  .input { width: 100%; height: var(--field-h); padding-right: 42px; }

  .input.plain { padding-right: 12px; }

  /* Shown, it reads like a password: no letter looks like another. */
  .input[type="text"] { font-family: var(--font-mono); }

  .input.bad { border-color: color-mix(in srgb, var(--danger) 60%, transparent); }

  .icon-btn { position: absolute; top: 50%; right: 3px; translate: 0 -50%; }

  .icon-btn:active:where(:not(:disabled)) { translate: 0 calc(-50% + 1px); }

  small { color: var(--warn); font-size: var(--fs-sm); }

  :global(html.mobile) .input { height: 50px; font-size: 16px; }

  :global(html.mobile) .icon-btn { width: 44px; height: 44px; }
</style>
