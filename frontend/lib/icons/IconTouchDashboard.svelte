<script lang="ts">
  import IconCanvas from "./IconCanvas.svelte";
  let { size = 20, strokeWidth = 1.75, class: cls = "" }: {
    size?: number;
    strokeWidth?: number;
    class?: string;
  } = $props();
</script>

<!-- A small screen, its readings, and a touch. -->
<IconCanvas {size} {strokeWidth} class={cls} locked>
  <path d="M4.5 4.5h15A2.5 2.5 0 0 1 22 7v8a2.5 2.5 0 0 1-2.5 2.5h-15A2.5 2.5 0 0 1 2 15V7a2.5 2.5 0 0 1 2.5-2.5Z" />
  <path d="M6 13.5v-2.6M9.2 13.5V8.4M12.4 13.5v-3.8" stroke-width="1.8" />
  <circle cx="17.2" cy="9.4" r="1.9" stroke-width="1.5" />
</IconCanvas>
