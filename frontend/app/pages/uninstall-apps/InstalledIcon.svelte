<script module lang="ts">
  const waiting = new WeakMap<Element, () => void>();
  let observer: IntersectionObserver | undefined;
</script>

<script lang="ts">
  import AppWindow from "@lucide/svelte/icons/app-window";
  import { api, type InstalledApp } from "./api";
  import { installedAppIcon } from "./icons";

  let { app }: { app: InstalledApp } = $props();
  let icon = $state<string | null>(null);
  let bundledIconFailed = $state(false);
  const bundledIcon = $derived(bundledIconFailed ? undefined : installedAppIcon(app));

  function observe(node: HTMLElement, available: boolean) {
    if (!available) return;
    let mounted = true;
    const load = () => {
      void api.icon(app.id).then(url => {
        if (mounted) icon = url;
      }).catch(() => {});
    };
    if (typeof IntersectionObserver === "undefined") {
      load();
    } else {
      observer ??= new IntersectionObserver((entries, current) => {
        for (const entry of entries) {
          if (!entry.isIntersecting) continue;
          current.unobserve(entry.target);
          waiting.get(entry.target)?.();
          waiting.delete(entry.target);
        }
      }, { rootMargin: "140px" });
      waiting.set(node, load);
      observer.observe(node);
    }
    return {
      destroy() {
        mounted = false;
        observer?.unobserve(node);
        waiting.delete(node);
      },
    };
  }
</script>

{#key bundledIcon ?? app.hasIcon}
  <span class="app-icon" use:observe={app.hasIcon && !bundledIcon} aria-hidden="true">
    {#if bundledIcon}<img src={bundledIcon} alt="" loading="lazy" onerror={() => bundledIconFailed = true} />
    {:else if app.hasIcon && icon}<img src={icon} alt="" onerror={() => icon = null} />
    {:else}<AppWindow size={18} strokeWidth={1.6} />{/if}
  </span>
{/key}

<style>
  .app-icon {
    width: 36px;
    height: 36px;
    display: grid;
    place-items: center;
    flex: none;
    border-radius: 9px;
    background: color-mix(in srgb, var(--accent, #8b83ff) 9%, transparent);
    color: var(--muted, #a4a5ba);
  }
  img { width: 26px; height: 26px; object-fit: contain; }
</style>
