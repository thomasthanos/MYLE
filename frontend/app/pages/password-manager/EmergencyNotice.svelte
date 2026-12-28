<script lang="ts">
  /* Somebody asks for the user's passwords: on the vault, and on its lock screen. */
  import Banner from "../../../lib/components/Banner.svelte";
  import { stateOf, whenText } from "./shared";
  import { passwords as p } from "./state.svelte";

  const first = $derived(p.requests.map((request) => request.opensAt).filter((at): at is string => !!at).sort()[0] ?? null);
  const open = $derived(stateOf({ state: "asked", opensAt: first }) === "open");
</script>

{#if p.requests.length}
  <Banner tone="bad" title="Your emergency contact asks for your passwords">
    {open ? "Nobody said no in time, so they can see them now. You can still close it." : `They can see them from ${whenText(first)}, unless you say no.`}{p.status === "unlocked" ? "" : " Unlock your vault to answer, or use the link in the email."}
    {#snippet actions()}{#if p.status === "unlocked"}<button class="btn small" onclick={() => p.show({ kind: "none" }, "emergency")}>Answer…</button>{/if}{/snippet}
  </Banner>
{/if}
