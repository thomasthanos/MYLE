<script module lang="ts">
  const waiting = new WeakMap<Element, () => void>();
  let observer: IntersectionObserver | undefined;
  /** Icons read from their programs already: a row that comes back (a search, the other category) shows its own at once. The id changes with the app's version. */
  const read = new Map<string, string | null>();
  const reading = new Map<string, Promise<string | null>>();
  const limit = 2000;

  function readIcon(id: string): Promise<string | null> {
    if (read.has(id)) return Promise.resolve(read.get(id) ?? null);
    let request = reading.get(id);
    if (!request) {
      request = api.icon(id).then((url) => {
        if (read.size >= limit) read.clear();
        read.set(id, url);
        return url;
      }).finally(() => reading.delete(id));
      reading.set(id, request);
    }
    return request;
  }
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import AppWindow from "@lucide/svelte/icons/app-window";
  import { api, type InstalledApp } from "./api";
  import { installedAppIcon } from "./icons";
  import { bundledIconUrl } from "../install-apps/icons";

  let { app }: { app: InstalledApp } = $props();
  let icon = $state<string | null>(untrack(() => read.get(app.id) ?? null));
  let bundledIconFailed = $state(false);
  const bundledIcon = $derived(bundledIconFailed ? undefined : installedAppIcon(app));
  const source = $derived(bundledIcon ? bundledIconUrl(bundledIcon) : app.hasIcon ? icon : null);
  let loadedSource = $state<string | null>(null);

  function observe(node: HTMLElement, available: boolean) {
    if (!available || icon) return;
    let mounted = true;
    const load = () => {
      void readIcon(app.id).then(url => {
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
    {#if !source || loadedSource !== source}<span class="fallback"><AppWindow size={18} strokeWidth={1.6} /></span>{/if}
    {#if source}
      <img src={source} class:loaded={loadedSource === source} alt="" loading="lazy" decoding="async"
        onload={() => { loadedSource = source; }} onerror={() => { if (bundledIcon) bundledIconFailed = true; else icon = null; }} />
    {/if}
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
  .fallback, img { grid-area: 1 / 1; }
  img { width: 26px; height: 26px; object-fit: contain; opacity: 0; }
  img.loaded { opacity: 1; }
</style>
