<script lang="ts">
  /* A user name nobody would know the user by: random words, or an email address made for this website alone. */
  import AtSign from "@lucide/svelte/icons/at-sign";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Shuffle from "@lucide/svelte/icons/shuffle";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import Popover from "../../../lib/components/Popover.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { toast } from "../../../lib/toast.svelte";
  import { passwordsApi as api, type AliasInfo } from "./api";
  import { passwords as p } from "./state.svelte";

  /** `site`: the website it is for, to tell the addresses apart at the service. */
  let { site = "", onuse }: { site?: string; onuse: (name: string) => void } = $props();

  let open = $state(false);
  let working = $state(false);
  let info = $state<AliasInfo | null | undefined>(undefined);

  $effect(() => {
    if (open && info === undefined) void api.aliasInfo().then((had) => (info = had), () => (info = null));
  });

  async function use(make: () => Promise<string>) {
    if (working) return;
    working = true;
    try {
      onuse(await make());
      open = false;
    } catch (error) {
      toast.error(errorMessage(error));
    } finally {
      working = false;
    }
  }
</script>

<Popover align="end" bind:open>
  {#snippet trigger({ toggle })}
    <button type="button" class="btn small" title="Make a user name" aria-label="Make a user name" aria-haspopup="menu" aria-expanded={open} onclick={toggle}>{#if working}<LoaderCircle size={13} class="spin" />{:else}<Sparkles size={13} />{/if} <span class="label">Make one</span></button>
  {/snippet}
  {#snippet children({ close })}
    <div class="menu" role="menu" aria-label="A new user name">
      <button type="button" class="menu-item" role="menuitem" disabled={working} onclick={() => use(() => api.username())}><Shuffle size={15} /> A random user name</button>
      {#if info}
        <button type="button" class="menu-item" role="menuitem" disabled={working} onclick={() => use(() => api.aliasMake(site))}><AtSign size={15} /> A new email alias</button>
      {:else if info === null}
        <button type="button" class="menu-item" role="menuitem" onclick={() => (close(), p.show({ kind: "none" }, "aliases"))}><AtSign size={15} /> Set up email aliases…</button>
      {/if}
    </div>
  {/snippet}
</Popover>

<style>
  .menu { min-width: 220px; }
</style>
