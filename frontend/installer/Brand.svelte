<script lang="ts">
  import Logo from "../lib/components/Logo.svelte";

  let { version, note }: { version: string; note: string } = $props();
</script>

<!-- The left panel: the app's icon, name and version. -->
<aside class="brand">
  <div class="scene"><Logo size={118} /></div>
  <h1>MYLE</h1>
  <span class="version">Version {version}</span>
  <p class="note">{note}</p>
  <p class="copyright">© 2026 ThomasThanos</p>
</aside>

<style>
  .brand { position: relative; display: flex; flex: none; flex-direction: column; align-items: center; width: 216px; padding: 34px 18px 18px; overflow: hidden; background: radial-gradient(90% 60% at 50% 20%, rgb(126 126 128 / 0.16), transparent 70%); box-shadow: inset -1px 0 0 var(--line); text-align: center; }

  .scene { position: relative; filter: drop-shadow(0 16px 26px rgb(0 0 0 / 0.55)); }

  h1 { margin-top: 18px; font-size: var(--fs-xl); }

  .version { margin-top: 2px; color: var(--text-2); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; }

  .note { margin-top: 14px; color: var(--text-3); font-size: var(--fs-sm); line-height: 1.5; }

  .copyright { margin-top: auto; color: var(--text-3); font-size: var(--fs-xs); opacity: 0.6; }
</style>
