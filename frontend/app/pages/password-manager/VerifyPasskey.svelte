<script lang="ts">
  // A site asks to confirm it is the user before a passkey is used, and this PC has no Windows Hello: the master password stands in. The app waits for the answer (two minutes at most) and brought this page forward for it.
  import { onMount } from "svelte";
  import UserKey from "@lucide/svelte/icons/user-key";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import { passwordsApi as api, type VerifyRequest } from "./api";
  import PasswordInput from "./PasswordInput.svelte";
  import { errorMessage } from "../../../lib/errors";

  let request = $state<VerifyRequest | null>(null);
  let master = $state("");
  let error = $state<string | null>(null);
  let busy = $state(false);

  function show(next: VerifyRequest) {
    request = next;
    master = "";
    error = null;
    busy = false;
  }

  onMount(() => {
    let alive = true;
    let revision = 0;
    const stops: (() => void)[] = [];
    void (async () => {
      for (const subscribe of [
        () => api.onVerify((next) => { revision++; show(next); }),
        () => api.onVerifyCancelled((id) => {
          revision++;
          if (request?.id !== id) return;
          request = null;
          master = "";
          error = null;
          busy = false;
        }),
      ]) {
        const stop = await subscribe();
        if (!alive) { stop(); return; }
        stops.push(stop);
      }
      const before = revision;
      const pending = await api.verifyPending();
      if (alive && before === revision) {
        if (pending) show(pending);
        else { request = null; master = ""; }
      }
    })().catch(() => {});
    return () => { alive = false; for (const stop of stops) stop(); };
  });

  async function answer(confirmed: boolean) {
    if (!request || busy) return;
    const id = request.id;
    busy = true;
    try {
      await api.verifyAnswer(id, confirmed ? master : null);
      if (request?.id === id) request = null;
    } catch (failure) {
      if (request?.id === id) error = errorMessage(failure);
    } finally {
      if (!request || request.id === id) {
        master = "";
        busy = false;
      }
    }
  }
</script>

{#if request}
  {#key request.id}
    <Dialog title="Confirm it is you" icon={UserKey} width={420} {busy} onclose={() => void answer(false)} onsubmit={() => void answer(true)}>
      {#if request.what === "signature"}
        <p><strong>{request.site}</strong>. If that was not you, cancel. This PC has no Windows Hello, so type your master password.</p>
      {:else if request.what === "entry"}
        <p>“{request.site}” asks that it is you before a website gets anything of it. This PC has no Windows Hello, so type your master password, then fill it in again.</p>
      {:else}
        <p><strong>{request.site}</strong> asks that it is really you, before your passkey signs you in. This PC has no Windows Hello, so type your master password.</p>
      {/if}
      <PasswordInput bind:value={master} label="Master password" alone data-autofocus autocomplete="current-password" disabled={busy} />
      {#if error}<Banner tone="bad">{error}</Banner>{/if}
      {#snippet actions()}
        <button type="button" class="btn" disabled={busy} onclick={() => void answer(false)}>Cancel</button>
        <button type="submit" class="btn primary" disabled={busy || !master}>Confirm</button>
      {/snippet}
    </Dialog>
  {/key}
{/if}
