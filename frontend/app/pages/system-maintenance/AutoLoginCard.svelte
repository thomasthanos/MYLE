<script lang="ts">
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import LogIn from "@lucide/svelte/icons/log-in";
  import AdminShield from "./AdminShield.svelte";
  import { autoLoginState as autoLogin } from "./autologin.svelte";
  import Tile from "./Tile.svelte";
</script>

<Tile
  row
  title="Auto login"
  summary={autoLogin.status || "Windows signs in by itself"}
  description="Opens the Auto Login tool, where you turn signing in to Windows by itself on or off. With it on, anyone who starts this PC gets into your account."
  tone={autoLogin.stage ? "working" : "idle"}
>
  {#snippet icon()}<LogIn size={18} strokeWidth={1.7} />{/snippet}
  {#snippet actions()}
    <button class="btn" title="Asks for administrator approval" disabled={autoLogin.stage !== null} onclick={() => autoLogin.run()}>
      {#if autoLogin.stage}<LoaderCircle size={13} class="spin" />{:else}<AdminShield />{/if}
      Run
    </button>
  {/snippet}
</Tile>
