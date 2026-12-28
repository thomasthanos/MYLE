<script lang="ts">
  /* The fields of an entry: those its kind comes with (a card's number), and the user's own, which can be added to anything. */
  import Eye from "@lucide/svelte/icons/eye";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import LockKeyhole from "@lucide/svelte/icons/lock-keyhole";
  import Plus from "@lucide/svelte/icons/plus";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import X from "@lucide/svelte/icons/x";
  import { tick } from "svelte";
  import Select from "../../../lib/components/Select.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { toast } from "../../../lib/toast.svelte";
  import { passwordsApi as api } from "./api";
  import { labelOf, specOf, type EditField } from "./kinds";

  let { id, fields = $bindable(), loaded = $bindable(), saved, part }: {
    /** The entry they are saved in; null: a new one. */
    id: string | null;
    fields: EditField[];
    /** Saved secret values the user had shown, by field: the same value again is no change. */
    loaded: Record<string, string>;
    /** The secret ones the vault has a value for: it does not come here unasked. */
    saved: Set<string>;
    /** The kind's own, or the user's. */
    part: "own" | "more";
  } = $props();

  let shown = $state<Record<string, boolean>>({});
  let box = $state<HTMLElement>();
  const own = (field: EditField) => !!specOf(field.id);
  const listed = $derived(fields.filter((field) => own(field) === (part === "own")));

  function set(field: EditField, change: Partial<EditField>) {
    fields = fields.map((other) => (other.id === field.id ? { ...other, ...change } : other));
  }
  /** A saved secret, emptied again before it was ever shown, is the saved one still. */
  function type(field: EditField, text: string) {
    const untouched = text === "" && loaded[field.id] === undefined && saved.has(field.id);
    set(field, { value: untouched ? null : text });
  }

  async function toggle(field: EditField) {
    if (!shown[field.id] && field.value === null && id) {
      try {
        const value = await api.reveal(id, field.id);
        loaded = { ...loaded, [field.id]: value };
        set(field, { value });
      } catch (error) {
        toast.error(errorMessage(error));
        return;
      }
    }
    shown = { ...shown, [field.id]: !shown[field.id] };
  }

  async function add(hidden: boolean) {
    const fresh: EditField = { id: crypto.randomUUID(), name: "", value: "", hidden, fresh: true };
    fields = [...fields, fresh];
    await tick();
    box?.querySelector<HTMLInputElement>(`[data-field="${fresh.id}"] .named`)?.focus();
  }
</script>

{#snippet value(field: EditField)}
  {@const spec = specOf(field.id)}
  <div class="row">
    {#if spec?.options}
      <Select ariaLabel={spec.label} fullWidth options={spec.options} value={field.value || spec.options[0].value} onchange={(chosen) => set(field, { value: chosen })} />
    {:else}
      <input
        class="input"
        class:mono={field.hidden}
        aria-label={part === "own" ? undefined : `Value of ${labelOf(field)}`}
        type={field.hidden && !shown[field.id] ? "password" : spec?.input === "date" ? "date" : "text"}
        inputmode={spec?.input === "tel" ? "tel" : spec?.input === "email" ? "email" : undefined}
        value={field.value ?? ""}
        placeholder={field.value === null ? "Saved. Type to replace it" : (spec?.placeholder ?? (part === "more" ? "Value" : ""))}
        autocomplete={field.hidden ? "new-password" : "off"}
        spellcheck="false"
        oninput={(event) => type(field, event.currentTarget.value)}
        onblur={() => field.value && spec?.tidy && set(field, { value: spec.tidy(field.value) })}
      />
      {#if field.hidden}
        <button type="button" class="icon-btn" title={shown[field.id] ? "Hide" : "Show"} aria-label="{shown[field.id] ? 'Hide' : 'Show'} {labelOf(field)}" disabled={!field.value && field.value !== null} onclick={() => toggle(field)}>
          {#if shown[field.id]}<EyeOff size={15} />{:else}<Eye size={15} />{/if}
        </button>
      {/if}
    {/if}
  </div>
{/snippet}

{#if part === "own"}
  {#each listed as field (field.id)}
    {@const spec = specOf(field.id)}
    {@const problem = field.value ? spec?.problem?.(field.value) : null}
    <!-- svelte-ignore a11y_label_has_associated_control -->
    <label class="field" class:wide={spec?.wide} data-field={field.id}>
      <span>{labelOf(field)}</span>
      {@render value(field)}
      {#if problem}<small class="problem"><TriangleAlert size={12} /> {problem}</small>{/if}
    </label>
  {/each}
{:else}
  <div class="field wide more" bind:this={box}>
    {#if listed.length}<span>More fields</span>{/if}
    {#each listed as field (field.id)}
      <div class="custom" data-field={field.id}>
        {#if field.id.includes(".")}
          <span class="named fixed">{labelOf(field)}</span>
        {:else}
          <input class="input named" placeholder="Name, like PIN" aria-label="Name of the field" value={field.name} spellcheck="false" oninput={(event) => set(field, { name: event.currentTarget.value })} />
        {/if}
        {@render value(field)}
        <button type="button" class="icon-btn" title="Remove this field" aria-label="Remove {labelOf(field)}" onclick={() => (fields = fields.filter((other) => other.id !== field.id))}><X size={14} /></button>
      </div>
    {/each}
    <div class="adding">
      <button type="button" class="add" onclick={() => add(false)}><Plus size={13} /> Add a field</button>
      <button type="button" class="add" title="Its value stays hidden until you show it" onclick={() => add(true)}><LockKeyhole size={13} /> Add a secret field</button>
    </div>
  </div>
{/if}

<style>
  .field { display: grid; grid-template-columns: minmax(0, 1fr); gap: 6px; min-width: 0; }

  .field > span { color: var(--text-2); font-size: var(--fs-sm); font-weight: 600; }

  .wide { grid-column: 1 / -1; }

  .row { display: flex; align-items: center; gap: 6px; min-width: 0; }

  .row .input { flex: 1; min-width: 0; }

  .row :global(.popover) { flex: 1; min-width: 0; }

  .mono { font-family: var(--font-mono); }

  .mono::placeholder { font-family: var(--font-sans); }

  .problem { display: flex; align-items: center; gap: 5px; color: var(--warn); font-size: var(--fs-sm); }

  .custom { display: grid; grid-template-columns: minmax(90px, 0.6fr) minmax(0, 1fr) auto; align-items: center; gap: 6px; }

  .fixed { overflow: hidden; color: var(--text-2); font-size: var(--fs-md); text-overflow: ellipsis; white-space: nowrap; }

  .named { min-width: 0; }

  .adding { display: flex; flex-wrap: wrap; gap: 6px 16px; }

  .add { display: inline-flex; align-items: center; gap: 5px; color: var(--text-3); font-size: var(--fs-sm); }

  .add:hover { color: var(--text-1); }

  :global(html.mobile) .custom { grid-template-columns: minmax(0, 1fr) auto; }

  :global(html.mobile) .custom .named { grid-column: 1 / -1; }

  :global(html.mobile) .input { font-size: 16px; }
</style>
