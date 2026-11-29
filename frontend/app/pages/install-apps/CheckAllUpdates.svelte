<script lang="ts">
  import CheckCheck from "@lucide/svelte/icons/check-check";
  import { appsState } from "./state.svelte";
</script>

<button
  type="button"
  class="btn small check-all"
  disabled={appsState.externallyLocked}
  onclick={() => appsState.checkAll()}
>
  <CheckCheck size={13} aria-hidden="true" />
  Check all updates
</button>

<style>
  .check-all {
    gap: 5px;
    border-color: var(--glass-border);
    background: var(--bar-fill);
    color: var(--text-2);
    box-shadow: none;
  }
  .check-all:hover:not(:disabled) {
    background: var(--hover);
    color: var(--text-1);
    box-shadow: none;
  }
  .check-all:active:not(:disabled) {
    background: var(--press);
  }
</style>
