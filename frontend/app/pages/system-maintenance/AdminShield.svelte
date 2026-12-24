<!-- Windows' own sign for "this asks for administrator approval", on the button that does. -->
<script lang="ts">
  import Shield from "@lucide/svelte/icons/shield";
</script>

<span class="shield" aria-hidden="true"><Shield size={13} strokeWidth={2.2} /></span>

<style>
  .shield { display: inline-grid; color: rgb(var(--accent-soft-rgb)); }
</style>
