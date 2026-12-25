<script lang="ts">
  import IconCanvas from "./IconCanvas.svelte";
  let { size = 20, strokeWidth = 1.75, class: cls = "" }: {
    size?: number;
    strokeWidth?: number;
    class?: string;
  } = $props();
</script>

<!-- A screen, what it plays, and the words under it. -->
<IconCanvas {size} {strokeWidth} class={cls} locked>
  <path d="M5 3.5h14A2.5 2.5 0 0 1 21.5 6v9.5A2.5 2.5 0 0 1 19 18H5a2.5 2.5 0 0 1-2.5-2.5V6A2.5 2.5 0 0 1 5 3.5Z" />
  <path d="M10.3 6.6v4.6l4-2.3-4-2.3Z" stroke-width="1.5" />
  <path d="M6 14.5h3.4M11.8 14.5h2" stroke-width="1.8" />
</IconCanvas>
