<script lang="ts">
  /* A new password that has to be right the first time: typed twice, rated, and shown on request. For the master password and for a backup's. */
  import { errorMessage } from "../../../lib/errors";
  import { passwordsApi as api, type Strength } from "./api";
  import PasswordInput from "./PasswordInput.svelte";
  import StrengthMeter from "./StrengthMeter.svelte";

  interface Props {
    value: string;
    /** Long and strong enough, and the same twice. */
    ready: boolean;
    /** "New master password", "Backup password". */
    label?: string;
    hint?: string;
    autofocus?: boolean;
    disabled?: boolean;
    input?: HTMLInputElement;
  }

  let {
    value = $bindable(""),
    ready = $bindable(false),
    label = "Master password",
    hint = "A few words that have nothing to do with each other are strong and easy to remember.",
    autofocus = false,
    disabled = false,
    input = $bindable(),
  }: Props = $props();

  /** What the vault accepts (`check_master` in the app). */
  const SHORTEST = 10;
  const uid = $props.id();
  let again = $state("");
  let visible = $state(false);
  let left = $state(false);
  let strength = $state<Strength>("none");
  let error = $state<string | null>(null);

  const long = $derived([...value].length >= SHORTEST);
  const differs = $derived(again.length > 0 && again !== value && (left || again.length >= value.length));
  const advice = $derived(
    !value ? hint
    : !long ? `${SHORTEST - [...value].length} more ${SHORTEST - [...value].length === 1 ? "character" : "characters"}.`
    : strength === "weak" ? "Too easy to guess: common words, names and dates are tried first."
    : strength === "fair" ? "Good enough. One more word makes it much stronger."
    : "Very hard to guess.",
  );

  $effect(() => {
    const typed = value;
    void api
      .strength(typed)
      .then((rated) => {
        if (typed === value) [strength, error] = [rated, null];
      })
      .catch((failure) => (error = errorMessage(failure)));
  });
  $effect(() => {
    ready = long && strength !== "weak" && strength !== "none" && again === value;
  });
  // Emptied from outside, once it was used.
  $effect(() => {
    if (!value) [again, left, visible] = ["", false, false];
  });
</script>

<div class="new-password">
  <PasswordInput {label} autocomplete="new-password" aria-describedby="{uid}-advice" data-autofocus={autofocus || undefined} {disabled} bind:value bind:visible bind:input />
  <div class="rating">
    {#if value}<StrengthMeter {strength} />{/if}
    <small id="{uid}-advice" class:bad={!!error}>{error ?? advice}</small>
  </div>
  <PasswordInput
    label="Type it again"
    autocomplete="new-password"
    plain
    bad={differs}
    aria-invalid={differs}
    aria-describedby={differs ? `${uid}-differs` : undefined}
    {disabled}
    bind:value={again}
    bind:visible
    onfocusout={() => (left = true)}
  />
  {#if differs}<small id="{uid}-differs" class="bad" role="alert">The two are not the same.</small>{/if}
</div>

<style>
  .new-password { display: grid; gap: 9px; min-width: 0; }

  .rating { display: flex; align-items: baseline; gap: 14px; min-height: 18px; }

  small { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.4; }

  .bad { color: var(--danger); }
</style>
