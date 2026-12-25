<script lang="ts">
  /* A page while its code loads: its own title and the outline of what is coming, so nothing jumps when it is there. */
  import PageHeader from "../../lib/components/PageHeader.svelte";
  import Skeleton from "../../lib/components/Skeleton.svelte";
  import type { PageDef } from "../pages/registry";

  let { page }: { page: PageDef } = $props();
</script>

<PageHeader title={page.label} subtitle={page.description} />
<Skeleton shape={page.outline} label="Loading {page.label}" />
