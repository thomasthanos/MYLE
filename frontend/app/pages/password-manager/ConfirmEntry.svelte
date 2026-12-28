<script lang="ts">
  /* A guarded entry asks that it is the user, where Windows Hello (a face, a finger) cannot: the master password stands in. */
  import ShieldQuestionMark from "@lucide/svelte/icons/shield-question-mark";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { passwordsApi as api } from "./api";
  import PasswordInput from "./PasswordInput.svelte";
  import type { ConfirmRequest } from "./state.svelte";

  let { request }: { request: ConfirmRequest } = $props();

  let master = $state("");
  let error = $state<string | null>(null);
  let busy = $state(false);

  async function submit() {
    if (busy || !master) return;
    busy = true;
    error = null;
    try {
      await api.confirm(request.id, master);
      request.answer(true);
    } catch (failure) {
      error = errorMessage(failure);
    } finally {
      master = "";
      busy = false;
    }
  }
</script>

<Dialog title="Confirm it is you" icon={ShieldQuestionMark} width={420} {busy} onclose={() => request.answer(false)} onsubmit={submit}>
  <p>“{request.title}” asks for your master password before it shows, copies or fills anything.</p>
  <PasswordInput bind:value={master} label="Master password" alone data-autofocus autocomplete="current-password" disabled={busy} />
  {#if error}<Banner tone="bad">{error}</Banner>{/if}
  {#snippet actions()}
    <button type="button" class="btn" disabled={busy} onclick={() => request.answer(false)}>Cancel</button>
    <button type="submit" class="btn primary" disabled={busy || !master}>Confirm</button>
  {/snippet}
</Dialog>
