<script lang="ts">
  import face from "../assets/logo-small.png";
  import whole from "../assets/logo.png";

  let { size = 24 }: { size?: number } = $props();
</script>

<!-- Under 48 px the letters cannot be read: only the figure is drawn, as in Windows' own icon (scripts/make-icons.mjs). -->
<img src={size < 48 ? face : whole} width={size} height={size} alt="" draggable="false" />

<style>
  img { display: block; flex: none; }
</style>
