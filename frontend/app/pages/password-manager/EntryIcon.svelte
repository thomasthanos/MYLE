<script lang="ts">
  // What stands for an entry in a list: a login's website icon, or its kind's own picture; a card shows whose it is.
  import type { Component } from "svelte";
  import CreditCard from "@lucide/svelte/icons/credit-card";
  import FileKey from "@lucide/svelte/icons/file-key";
  import IdCard from "@lucide/svelte/icons/id-card";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import Shapes from "@lucide/svelte/icons/shapes";
  import SquareTerminal from "@lucide/svelte/icons/square-terminal";
  import StickyNote from "@lucide/svelte/icons/sticky-note";
  import Wifi from "@lucide/svelte/icons/wifi";
  import type { Summary } from "./api";
  import Favicon from "./Favicon.svelte";
  import { isLogin } from "./kinds";
  import { passwords as p } from "./state.svelte";

  let { entry, size = 36 }: { entry: Pick<Summary, "title" | "urls"> & Partial<Pick<Summary, "kind" | "card">>; size?: number } = $props();

  type Icon = Component<{ size?: number | string; strokeWidth?: number | string }>;
  const looks: Record<string, { icon: Icon; hue: number }> = {
    // The menu that makes a new one: there is no website yet to take an icon from.
    "new-login": { icon: KeyRound, hue: 250 },
    card: { icon: CreditCard, hue: 210 },
    identity: { icon: IdCard, hue: 160 },
    note: { icon: StickyNote, hue: 42 },
    wifi: { icon: Wifi, hue: 190 },
    license: { icon: FileKey, hue: 285 },
    sshKey: { icon: SquareTerminal, hue: 120 },
  };
  const names: Record<string, string> = { visa: "VISA", amex: "AMEX", discover: "DISC", diners: "DINERS", jcb: "JCB", unionpay: "UPAY" };
  const look = $derived(looks[entry.kind ?? ""] ?? { icon: Shapes, hue: 225 });
  const Icon = $derived(look.icon);
  const brand = $derived(entry.card?.brand ?? "");
</script>

{#if isLogin(entry) || p.iconFor(entry.urls)}
  <Favicon title={entry.title} urls={entry.urls} {size} />
{:else}
  <span class="kind-icon" style:--size="{size}px" style:--hue={look.hue} aria-hidden="true">
    {#if brand === "mastercard" || brand === "maestro"}
      <span class="circles" class:maestro={brand === "maestro"}><i></i><i></i></span>
    {:else if names[brand]}
      <span class="brand" class:long={names[brand].length > 4}>{names[brand]}</span>
    {:else}
      <Icon size="50%" strokeWidth={1.9} />
    {/if}
  </span>
{/if}

<style>
  .kind-icon {
    display: grid;
    place-items: center;
    flex: none;
    width: var(--size);
    height: var(--size);
    border: 1px solid hsl(var(--hue) 55% 70% / 0.2);
    border-radius: calc(var(--size) * 0.3);
    background: linear-gradient(145deg, hsl(var(--hue) 55% 62% / 0.34), hsl(var(--hue) 55% 50% / 0.1));
    box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.08);
    color: hsl(var(--hue) 75% 88%);
    user-select: none;
  }

  .brand { font: italic 800 calc(var(--size) * 0.28) / 1 var(--font-sans); letter-spacing: 0.01em; }

  .brand.long { font-size: calc(var(--size) * 0.2); }

  .circles { display: flex; }

  .circles i { width: calc(var(--size) * 0.36); height: calc(var(--size) * 0.36); border-radius: 50%; background: #eb001b; opacity: 0.92; }

  .circles i + i { margin-left: calc(var(--size) * -0.13); background: #f79e1b; mix-blend-mode: screen; }

  .circles.maestro i { background: #0a7ddb; }

  .circles.maestro i + i { background: #eb001b; }
</style>
