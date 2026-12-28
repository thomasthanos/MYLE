<script lang="ts">
  /* A Wi-Fi network's QR code: a phone's camera reads it and joins. */
  import Wifi from "@lucide/svelte/icons/wifi";
  import { onMount } from "svelte";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { passwordsApi as api, type DrawnQr } from "./api";

  let { id, title, onclose }: { id: string; title: string; onclose: () => void } = $props();

  let code = $state<DrawnQr | null>(null);
  let error = $state<string | null>(null);

  onMount(() => void api.wifiQr(id).then((drawn) => (code = drawn), (failure) => (error = errorMessage(failure))));
</script>

<Dialog title="Join {title}" icon={Wifi} width={380} {onclose}>
  {#if error}
    <Banner tone="bad">{error}</Banner>
  {:else}
    <div class="paper" data-sensitive>
      {#if code}<svg viewBox="0 0 {code.size} {code.size}" role="img" aria-label="QR code for the network" shape-rendering="crispEdges"><path d={code.path} fill="#000" /></svg>{/if}
    </div>
    <p>Point the phone's camera at it. Anyone who takes a picture of it can join too.</p>
  {/if}
</Dialog>

<style>
  /* Dark on light with a margin, whatever the theme: that is what cameras look for. */
  .paper { width: min(100%, 280px); margin: 0 auto; padding: 22px; border-radius: var(--radius-md); background: #fff; aspect-ratio: 1; }

  svg { display: block; width: 100%; height: 100%; }

  p { color: var(--text-2); font-size: var(--fs-sm); line-height: 1.5; text-align: center; }
</style>
