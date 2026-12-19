<script lang="ts">
  import IconCanvas from "./IconCanvas.svelte";
  let { size = 20, strokeWidth = 1.75, class: cls = "" }: { size?: number; strokeWidth?: number; class?: string } = $props();
</script>

<IconCanvas {size} {strokeWidth} class={cls}>
  <path d="M3.5 9.5h17V12h-17zM5 12v7.5a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1V12" />
  <path d="M12 9.5v11" />
  <path d="M12 9.5C10.6 6 6.6 6.3 7.4 9.1M12 9.5c1.4-3.5 5.4-3.2 4.6-.4" />
  <path d="M18.5 3.2v2.6M17.2 4.5h2.6" />
</IconCanvas>
