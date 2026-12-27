<script lang="ts">
  /* The app in both themes, one over the other: the line between them can be dragged, and the side that is pressed is the one it wears. */
  import Check from "@lucide/svelte/icons/check";
  import Palette from "@lucide/svelte/icons/palette";
  import Search from "@lucide/svelte/icons/search";
  import Logo from "../../../lib/components/Logo.svelte";
  import { settings } from "../../../lib/settings.svelte";
  import { GROUP_LABELS, sections } from "../../../lib/sidebar";
  import { bundledIconUrl } from "../install-apps/icons";
  import { pages } from "../registry";
  import Panel from "./Panel.svelte";
  import { CARDS, search } from "./search.svelte";

  /** The picture is laid out at least this wide, and drawn as large as the card is: never larger than the app itself. */
  const WIDTH = 1040;
  /** This near the line, a press takes hold of it. */
  const REACH = 26;

  const themes = [{ name: "Dark", navy: false }, { name: "Navy", navy: true }];
  const radios = $props.id();
  /** The page that is open in the picture, and the sidebar beside it as everyone has it. */
  const [open] = pages;
  const sidebar = sections(pages).filter(({ group }) => group !== "owner");
  const apps: [name: string, icon: string, state: "Installed" | "Update"][] = [
    ["Firefox", "Firefox", "Installed"], ["Discord", "Discord", "Installed"], ["Steam", "Steam", "Update"], ["Spotify", "Spotify", "Installed"],
    ["Blender", "Blender", "Update"], ["GitHub Desktop", "GitHub-Desktop", "Installed"], ["Microsoft Edge", "Microsoft-Edge", "Installed"], ["OBS Studio", "OBS-Studio", "Installed"],
    ["VLC", "VLC-media-player", "Installed"], ["7-Zip", "7-Zip", "Installed"], ["Notion", "Notion", "Update"], ["Zoom", "Zoom", "Installed"],
    ["Telegram", "Telegram", "Installed"], ["Obsidian", "Obsidian", "Installed"], ["Audacity", "Audacity", "Installed"], ["Krita", "Krita", "Installed"],
    ["Dropbox", "Dropbox", "Installed"], ["Signal", "Signal", "Installed"], ["WinRAR", "WinRAR", "Installed"], ["Python", "Python-3-14", "Installed"],
    ["Everything", "Everything", "Installed"], ["ShareX", "ShareX", "Installed"], ["Rufus", "Rufus", "Installed"], ["Git", "Git", "Installed"],
  ];

  let scene = $state<HTMLElement>();
  let width = $state(0);
  /** Never 0, not even before the card is measured: the picture is as wide as the card divided by it. */
  const scale = $derived(width ? Math.min(1, width / WIDTH) : 1);
  let split = $state(50);
  let dragging = $state(false);
  let pressedAt: number | null = null;

  const share = (event: PointerEvent) => {
    const box = scene!.getBoundingClientRect();
    return Math.min(100, Math.max(0, ((event.clientX - box.left) / box.width) * 100));
  };
  function press(event: PointerEvent) {
    if (!event.isPrimary || event.button !== 0) return;
    pressedAt = event.clientX;
    if (Math.abs(share(event) - split) * (scene!.clientWidth / 100) > REACH) return;
    dragging = true;
    scene!.setPointerCapture(event.pointerId);
  }
  function move(event: PointerEvent) {
    if (dragging) split = share(event);
  }
  function release(event: PointerEvent) {
    if (!dragging && pressedAt !== null && Math.abs(event.clientX - pressedAt) < 5) settings.setDark(share(event) > split);
    letGo();
  }
  function letGo() {
    dragging = false;
    pressedAt = null;
  }
</script>

{#snippet picture()}
  <div class="bar"><Logo size={24} /><b>MYLE</b><span>/ {open.label}</span><i></i><i></i><i></i></div>
  <div class="glass side">
    {#each sidebar as { group, pages: items } (group)}
      <strong>{GROUP_LABELS[group]}</strong>
      {#each items as { id, label, icon: Icon } (id)}
        <span class="item" class:open={id === open.id}><Icon size={18} strokeWidth={1.8} />{label}</span>
      {/each}
    {/each}
  </div>
  <div class="page">
    <h4>{open.label}</h4>
    <div class="line"><span class="field"><Search size={14} /> Search apps</span><span class="btn">Category</span><span class="btn primary">Update 3</span></div>
    <div class="line"><span class="chip active">All 84</span><span class="chip">Installed 9</span><span class="chip">Updates 3</span></div>
    <div class="apps">
      {#each apps as [name, icon, state] (name)}
        <div class="surface app">
          <img src={bundledIconUrl(`/icons/installapps/${icon}.svg`)} alt="" width="36" height="36" decoding="async" draggable="false" />
          <b>{name}</b>
          <small class:newer={state === "Update"}>{state}</small>
        </div>
      {/each}
    </div>
  </div>
{/snippet}

<Panel icon={Palette} title="Appearance" detail="Press the side you like. Drag the line to compare them." area="theme" away={search.away(CARDS.theme)}>
  <div class="frame">
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="scene" class:dragging bind:this={scene} bind:clientWidth={width} style:--split="{split}%" style:--scale={scale}
      onpointerdown={press} onpointermove={move} onpointerup={release} onpointercancel={letGo}>
      <div class="sample in-navy" aria-hidden="true" inert>{@render picture()}</div>
      <div class="sample over in-dark" aria-hidden="true" inert>{@render picture()}</div>
      <span class="line-between" aria-hidden="true"><span class="grip"></span></span>
    </div>
    <input class="slider" type="range" min="0" max="100" bind:value={split} aria-label="Where the line between Dark and Navy stands" />
    <div class="choices" role="radiogroup" aria-label="Theme">
      {#each themes as { name, navy } (name)}
        {@const chosen = settings.dark === navy}
        <label class="choice {navy ? 'in-navy' : 'in-dark'}" class:chosen>
          <input type="radio" name={radios} checked={chosen} onchange={() => settings.setDark(navy)} />
          <span class="dot" aria-hidden="true">{#if chosen}<Check size={12} strokeWidth={3} />{/if}</span>{name}
        </label>
      {/each}
    </div>
  </div>
</Panel>

<style>
  /* The picture runs to the card's own edges. */
  .frame { position: relative; flex: 1; min-height: 150px; margin: 0 -14px -14px; overflow: hidden; border-top: 1px solid var(--line); border-radius: 0 0 calc(var(--radius-md) - 1px) calc(var(--radius-md) - 1px); }

  @container room (max-width: 619px) { .frame { flex: none; aspect-ratio: 16 / 10; } }

  .frame:has(.slider:focus-visible) { outline: 2px solid var(--accent); outline-offset: -2px; }

  .scene { position: absolute; inset: 0; cursor: pointer; touch-action: pan-y; user-select: none; }

  .dragging { cursor: ew-resize; }

  .sample { position: absolute; top: 0; left: 0; display: grid; grid-template: 46px minmax(0, 1fr) / 216px minmax(0, 1fr); gap: 0 12px; width: calc(100% / var(--scale)); height: calc(100% / var(--scale)); padding: 0 12px 12px; overflow: hidden; transform: scale(var(--scale)); transform-origin: 0 0; background: var(--shell-fill); color: var(--text-1); }

  .over { clip-path: inset(0 calc(100% - var(--split)) 0 0); }

  .bar { display: flex; grid-column: 1 / -1; align-items: center; gap: 10px; margin: 0 -12px 10px; padding: 0 16px; border-bottom: 1px solid var(--frame-line); font: 17px/1 var(--font-titlebar); }

  .bar b { font-weight: 400; }

  .bar span { flex: 1; color: var(--text-2); }

  .bar i { width: 9px; height: 9px; border-radius: 50%; background: var(--idle); }

  .side { display: flex; flex-direction: column; gap: 3px; min-height: 0; padding: 12px 9px; overflow: hidden; border-radius: var(--radius-lg); background: var(--sidebar-fill); }

  .side strong { margin: 4px 0 3px; padding: 0 12px; font-size: 14px; }

  .item { display: flex; flex: none; align-items: center; gap: 13px; height: 34px; padding: 0 14px; border-radius: var(--radius-md); color: var(--text-3); font-size: 14px; white-space: nowrap; }

  .open { background: var(--well); box-shadow: var(--sunk); color: var(--text-1); font-weight: 700; }

  .page { display: grid; align-content: start; gap: 12px; min-width: 0; padding: 16px 18px; overflow: hidden; border: 1px solid var(--frame-line); border-radius: var(--radius-lg); }

  h4 { margin: 0; font: 700 27px/1.1 var(--font-handwritten); }

  .line { display: flex; gap: 8px; }

  .field { display: flex; flex: 1; align-items: center; gap: 10px; height: 34px; padding: 0 14px; border-radius: var(--radius-sm); background: var(--input-fill); box-shadow: var(--sunk); color: var(--text-3); font-size: 13px; }

  .apps { display: grid; grid-template-columns: repeat(auto-fill, minmax(170px, 1fr)); gap: 10px; }

  .app { display: grid; grid-template-columns: 36px minmax(0, 1fr); align-items: center; gap: 0 11px; padding: 12px; }

  .app img { grid-row: 1 / 3; }

  .app b { overflow: hidden; font-size: 14px; text-overflow: ellipsis; white-space: nowrap; }

  .app small { color: var(--ok); font-size: 12px; }

  .app .newer { color: var(--info); }

  .line-between { position: absolute; inset-block: 0; left: var(--split); width: 2px; margin-left: -1px; background: #fff; box-shadow: 0 0 0 1px rgb(0 0 0 / 0.45), 0 0 18px rgb(0 0 0 / 0.55); pointer-events: none; }

  .grip { position: absolute; top: 50%; left: 50%; display: grid; place-items: center; width: 34px; height: 34px; border: 1px solid rgb(0 0 0 / 0.25); border-radius: 50%; background: #fff; box-shadow: 0 3px 12px rgb(0 0 0 / 0.55); translate: -50% -50%; transition: scale 160ms var(--ease-out); }

  /* Two small arrows, one each way. */
  .grip::before,
  .grip::after { content: ""; position: absolute; width: 6px; height: 6px; border: solid #18181a; border-width: 0 2px 2px 0; }

  .grip::before { left: 8px; rotate: 135deg; }

  .grip::after { right: 8px; rotate: -45deg; }

  .scene:hover .grip { scale: 1.08; }

  .dragging .grip { scale: 0.94 !important; }

  /* For the keyboard: the pointer has the picture itself. */
  .slider { position: absolute; bottom: 0; left: 0; width: 100%; height: 1px; opacity: 0; pointer-events: none; }

  .choices { position: absolute; inset: auto 12px 12px; display: flex; justify-content: space-between; pointer-events: none; }

  .choice { position: relative; display: flex; align-items: center; gap: 9px; height: 34px; padding: 0 15px 0 9px; border: 1px solid var(--btn-border); border-radius: 999px; background: var(--btn-fill); box-shadow: 0 4px 16px rgb(0 0 0 / 0.5); color: var(--text-1); font-size: var(--fs-md); font-weight: 700; cursor: pointer; pointer-events: auto; transition: background var(--dur-fast); }

  .choice:hover { background: var(--btn-fill-hover); }

  .choice input { position: absolute; inset: 0; margin: 0; opacity: 0; cursor: pointer; }

  .choice:has(input:focus-visible) { outline: 2px solid #fff; outline-offset: 2px; }

  .dot { display: grid; place-items: center; width: 18px; height: 18px; border-radius: 50%; background: var(--well); box-shadow: var(--sunk); }

  .chosen .dot { background: var(--btn-primary); box-shadow: none; color: var(--btn-primary-text); }

  @media (prefers-reduced-motion: reduce) { .grip { transition: none; } }
</style>
