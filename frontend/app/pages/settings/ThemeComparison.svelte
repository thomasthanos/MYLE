<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import Gamepad2 from "@lucide/svelte/icons/gamepad-2";
  import Layers from "@lucide/svelte/icons/layers";
  import Package from "@lucide/svelte/icons/package";
  import Search from "@lucide/svelte/icons/search";
  import SettingsIcon from "@lucide/svelte/icons/settings";
  import Shield from "@lucide/svelte/icons/shield";
  import Logo from "../../../lib/components/Logo.svelte";
  import { bundledIconUrl } from "../install-apps/icons";
  import { settings } from "../../../lib/settings.svelte";

  let split = $state(50);
  let dragging = $state(false);
  const group = $props.id();
  const previewApps = [
    { name: "Firefox", icon: "Firefox", status: "Installed", tone: "installed" },
    { name: "Blender", icon: "Blender", status: "Update available", tone: "update" },
    { name: "GitHub Desktop", icon: "GitHub-Desktop", status: "Installed", tone: "installed" },
    { name: "Microsoft Edge", icon: "Microsoft-Edge", status: "Installed", tone: "installed" },
  ];

  function updateSplit(event: PointerEvent & { currentTarget: HTMLInputElement }) {
    const bounds = event.currentTarget.closest(".comparison")?.getBoundingClientRect();
    if (!bounds || bounds.width <= 0) return;
    split = Math.round(Math.min(1, Math.max(0, (event.clientX - bounds.left) / bounds.width)) * 100);
  }

  function startDrag(event: PointerEvent & { currentTarget: HTMLInputElement }) {
    event.preventDefault();
    if (!event.isPrimary || event.button !== 0) return;
    const bounds = event.currentTarget.getBoundingClientRect();
    const handleX = bounds.left + (split / 100) * bounds.width;
    if (Math.abs(event.clientX - handleX) > 20) return;
    dragging = true;
    event.currentTarget.focus({ preventScroll: true });
    event.currentTarget.setPointerCapture(event.pointerId);
    updateSplit(event);
  }

  function moveDrag(event: PointerEvent & { currentTarget: HTMLInputElement }) {
    if (dragging) updateSplit(event);
  }

  function stopDrag() {
    dragging = false;
  }

</script>

{#snippet preview(theme: "charcoal" | "navy")}
  <div class="sample {theme}">
    <div class="sample-titlebar">
      <Logo size={16} /> <b>MYLE</b>
      <span class="window-controls"><i></i><i></i><i></i></span>
    </div>
    <div class="sample-body">
      <div class="sample-sidebar">
        <span class="sample-nav-heading">Apps &amp; Tools</span>
        <span class="sample-link active"><Package size={11} /> <span>Install &amp; Update</span></span>
        <span class="sample-link secondary"><Layers size={11} /> <span>Creative Suite</span></span>
        <span class="sample-link secondary"><Shield size={11} /> <span>Password Manager</span></span>
        <span class="sample-link"><Gamepad2 size={11} /> <span>Game Saves</span></span>
        <span class="sample-link settings"><SettingsIcon size={11} /> <span>Settings</span></span>
      </div>
      <div class="sample-content">
        <strong>Install &amp; Update Apps</strong>
        <span class="sample-search"><Search size={10} /> Search apps…</span>
        <div class="sample-filters">
          <span class="sample-filter active">All</span>
          <span class="sample-filter">Installed</span>
          <span class="sample-filter">Updates</span>
        </div>
        <div class="sample-apps">
          {#each previewApps as app (app.icon)}
            <div class="sample-card">
              <img src={bundledIconUrl(`/icons/installapps/${app.icon}.svg`)} alt="" width="22" height="22" decoding="async" />
              <div class="sample-card-text">
                <b>{app.name}</b>
                <small class={app.tone}>{app.status}</small>
              </div>
            </div>
          {/each}
        </div>
        <div class="sample-footer">
          <span>Selected 1</span>
          <span class="sample-action">Update (1)</span>
        </div>
      </div>
    </div>
  </div>
{/snippet}

<div class="comparison" style:--split={`${split}%`}>
  <div class="scene" aria-hidden="true">
    {@render preview("navy")}
    {@render preview("charcoal")}
    <span class="divider"></span>
    <span class="handle">
      <span class="handle-arrow left"></span>
      <span class="handle-grip"></span>
      <span class="handle-arrow right"></span>
    </span>
  </div>
  <input
    class="slider"
    type="range"
    min="0"
    max="100"
    bind:value={split}
    aria-label="Compare Dark and Navy themes"
    aria-valuetext={`${split}% Dark, ${100 - split}% Navy`}
    onpointerdown={startDrag}
    onpointermove={moveDrag}
    onpointerup={stopDrag}
    onpointercancel={stopDrag}
  />
</div>

<div class="choices" role="radiogroup" aria-label="App theme">
  {#each ["Dark", "Navy"] as name (name)}
    {@const navy = name === "Navy"}
    {@const selected = settings.dark === navy}
    <label class="theme {navy ? 'navy' : 'charcoal'}" class:chosen={selected}>
      <input type="radio" name={group} checked={selected} onchange={() => settings.setDark(navy)} />
      <span class="swatch" aria-hidden="true"></span>
      <strong>{name}</strong>
      {#if selected}<span class="theme-check" aria-hidden="true"><Check size={12} strokeWidth={2.5} /></span>{/if}
    </label>
  {/each}
</div>

<style>
  .charcoal {
    --preview-chrome: #0f0f0f;
    --preview-sidebar: #161616;
    --preview-bg: #171717;
    --preview-panel: #1c1c1c;
    --preview-card: #262626;
    --preview-input: #121212;
    --preview-selected: #24304c;
    --preview-accent: #6b85ff;
    --preview-primary: #4960da;
    --preview-muted: #aaa;
    --preview-rim: #303030;
  }

  .navy {
    --preview-chrome: #141820;
    --preview-sidebar: #191f2b;
    --preview-bg: #1b202b;
    --preview-panel: #202738;
    --preview-card: #2b3344;
    --preview-input: #171c26;
    --preview-selected: #303a55;
    --preview-accent: #919ee6;
    --preview-primary: #5d50b4;
    --preview-muted: #aab5c9;
    --preview-rim: #303847;
  }

  .comparison {
    --handle-width: 38px;
    position: relative;
    container-type: inline-size;
    min-width: 0;
    border: 1px solid var(--glass-border);
    border-radius: 9px;
    box-shadow: var(--elev-1);
  }
  .comparison:has(.slider:focus-visible) { outline: 2px solid var(--accent); outline-offset: 2px; }
  .scene { position: relative; height: clamp(155px, 43cqw, 180px); overflow: hidden; border-radius: inherit; }
  .sample { position: absolute; inset: 0; display: grid; grid-template-rows: auto minmax(0, 1fr); background: var(--preview-bg); color: #f3f3f3; }
  .sample.charcoal { clip-path: inset(0 calc(100% - var(--split)) 0 0); }
  .sample-titlebar { display: flex; align-items: center; gap: 5px; padding: 4px 8px; border-bottom: 1px solid var(--preview-rim); background: var(--preview-chrome); font: 11px var(--font-titlebar); }
  .window-controls { display: flex; gap: 4px; margin-inline-start: auto; }
  .window-controls i { width: 5px; height: 5px; border-radius: 50%; background: #edb64d; }
  .window-controls i:first-child { background: #ee685f; }
  .window-controls i:last-child { background: #54c578; }
  .sample-body { display: grid; grid-template-columns: minmax(64px, 28%) minmax(0, 1fr); gap: 7px; padding: 7px; }
  .sample-sidebar, .sample-content { min-width: 0; border: 1px solid var(--preview-rim); border-radius: 5px; }
  .sample-sidebar { display: flex; flex-direction: column; gap: 3px; padding: 5px; background: linear-gradient(var(--preview-sidebar), var(--preview-chrome)); }
  .sample-nav-heading { padding: 2px 3px 1px; color: var(--preview-muted); font-size: 8px; font-weight: 700; line-height: 1.2; }
  .sample-link { display: flex; align-items: center; gap: 4px; min-width: 0; padding: 3px 4px; border-radius: 3px; color: var(--preview-muted); font-size: clamp(8px, 2.3cqw, 10px); line-height: 1.25; }
  .sample-link :global(svg) { flex: none; }
  .sample-link > span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sample-link.active { background: var(--preview-selected); color: #f3f3f3; box-shadow: inset 2px 0 var(--preview-accent); }
  .sample-link.settings { margin-top: auto; }
  .sample-content {
    display: flex;
    flex-direction: column;
    gap: 5px;
    padding: clamp(5px, 1.6cqw, 8px);
    background: linear-gradient(var(--preview-panel), var(--preview-bg));
    font-size: clamp(11px, 3.1cqw, 16px);
  }
  .sample-content > strong { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-family: var(--font-handwritten); line-height: 1.1; }
  .sample-search, .sample-card { display: flex; align-items: center; gap: 4px; min-width: 0; padding: 3px 4px; border: 1px solid var(--preview-rim); border-radius: 4px; font-size: clamp(7px, 2.2cqw, 10px); white-space: nowrap; overflow: hidden; }
  .sample-search { background: var(--preview-input); color: var(--preview-muted); }
  .sample-filters { display: flex; align-items: center; gap: 4px; color: var(--preview-muted); font-size: 8px; }
  .sample-filter { padding: 1px 5px; border: 1px solid var(--preview-rim); border-radius: 5px; background: var(--preview-sidebar); line-height: 1.2; }
  .sample-filter.active { border-color: var(--preview-accent); background: var(--preview-selected); color: #f3f3f3; }
  .sample-apps { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 5px; }
  .sample-card { background: linear-gradient(var(--preview-card), var(--preview-panel)); box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.07); }
  .sample-card img { width: clamp(12px, 4.5cqw, 22px); height: auto; flex: none; }
  .sample-card-text { display: grid; gap: 1px; min-width: 0; line-height: 1.1; }
  .sample-card-text > * { overflow: hidden; text-overflow: ellipsis; }
  .sample-card-text small { color: var(--preview-muted); font-size: clamp(6px, 1.85cqw, 8px); }
  .sample-card-text .installed { color: #75c3a5; }
  .sample-card-text .update { color: var(--preview-accent); }
  .sample-footer { display: flex; justify-content: flex-end; align-items: center; gap: 6px; margin-top: auto; color: var(--preview-muted); font-size: 8px; }
  .sample-action { padding: 2px 5px; border: 1px solid rgb(255 255 255 / 0.17); border-radius: 4px; background: linear-gradient(rgb(255 255 255 / 0.13), transparent), var(--preview-primary); color: white; line-height: 1.2; }

  @container (max-width: 420px) {
    .sample-apps > .sample-card:nth-child(n+3),
    .sample-link.secondary { display: none; }
  }
  @container (width > 420px) {
    .scene { height: clamp(205px, 42cqw, 226px); }
  }

  .divider {
    position: absolute;
    inset-block: 0;
    left: var(--split);
    transform: translateX(-50%);
    width: 2px;
    background: linear-gradient(rgb(255 255 255 / 0.22), rgb(var(--accent-soft-rgb) / 0.84), rgb(255 255 255 / 0.22));
    box-shadow: 0 0 0 1px rgb(0 0 0 / 0.32);
  }

  .handle {
    --half-width: calc(var(--handle-width) / 2);
    position: absolute;
    top: 50%;
    left: clamp(var(--half-width), var(--split), calc(100% - var(--half-width)));
    transform: translate(-50%, -50%);
    display: grid;
    grid-template-columns: 1fr 6px 1fr;
    place-items: center;
    width: var(--handle-width);
    height: 27px;
    padding-inline: 3px;
    border: 1px solid color-mix(in srgb, var(--text-2) 30%, var(--glass-border));
    border-radius: 8px;
    background: linear-gradient(
      180deg, color-mix(in srgb, var(--text-1) 16%, var(--bar-fill)), var(--bar-fill) 65%, var(--shell-fill)
    );
    color: var(--text-1);
    box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.16), inset 0 -2px 0 rgb(0 0 0 / 0.4), 0 3px 8px rgb(0 0 0 / 0.6);
    transition: border-color var(--dur-fast), transform var(--dur-fast);
    cursor: ew-resize;
    touch-action: none;
    user-select: none;
  }

  .handle-arrow { width: 6px; height: 6px; border: solid currentColor; border-width: 0 1.5px 1.5px 0; }
  .handle-arrow.left { transform: rotate(135deg); }
  .handle-arrow.right { transform: rotate(-45deg); }
  .handle-grip {
    width: 2px;
    height: 2px;
    border-radius: 50%;
    background: currentColor;
    color: rgb(var(--accent-soft-rgb) / 0.85);
    box-shadow: 0 -4px currentColor, 0 4px currentColor;
  }

  .comparison:is(:hover, :focus-within) .handle { border-color: rgb(var(--accent-rgb) / 0.7); }
  .comparison:has(.slider:active) .handle { transform: translate(-50%, calc(-50% + 1px)); }

  .slider { position: absolute; inset: 0; width: 100%; height: 100%; margin: 0; appearance: none; border-radius: inherit; background: transparent; cursor: ew-resize; opacity: 0; }
  .slider::-webkit-slider-runnable-track { height: 100%; }
  .slider::-webkit-slider-thumb { appearance: none; width: 1px; height: 100%; }

  .choices { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; min-width: 0; }
  .theme {
    position: relative;
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    padding: 6px 8px;
    border: 1px solid var(--glass-border);
    border-radius: 9px;
    background: linear-gradient(180deg, var(--bar-fill), var(--input-fill));
    box-shadow: var(--panel-edge);
    color: var(--text-2);
    font-size: 12px;
    cursor: pointer;
    transition: border-color var(--dur-fast), background var(--dur-fast);
  }
  .theme:hover { border-color: color-mix(in srgb, var(--preview-accent) 45%, var(--glass-border)); }
  .theme.chosen {
    border-color: color-mix(in srgb, var(--preview-accent) 65%, var(--glass-border));
    background: linear-gradient(180deg, color-mix(in srgb, var(--preview-accent) 12%, var(--bar-fill)), var(--bar-fill));
    color: var(--text-1);
  }
  .theme:has(input:focus-visible) { outline: 2px solid var(--accent); outline-offset: 2px; }
  .theme input { position: absolute; inset: 0; width: 100%; height: 100%; margin: 0; opacity: 0; }

  .swatch {
    position: relative;
    flex: none;
    width: 29px;
    height: 22px;
    overflow: hidden;
    border: 1px solid color-mix(in srgb, var(--preview-muted) 27%, var(--preview-rim));
    border-radius: 5px;
    background: linear-gradient(90deg, var(--preview-chrome) 34%, var(--preview-card) 34%);
    box-shadow: var(--elev-1);
  }
  .swatch::before {
    content: "";
    position: absolute;
    inset: 0 0 auto;
    height: 5px;
    border-bottom: 1px solid var(--preview-rim);
    background: var(--preview-chrome);
  }
  .swatch::after {
    content: "";
    position: absolute;
    top: 9px;
    left: 3px;
    width: 4px;
    height: 2px;
    border-radius: 1px;
    background: var(--preview-accent);
    box-shadow: 9px 0 var(--preview-muted), 9px 4px var(--preview-rim);
  }
  .theme-check {
    display: grid;
    place-items: center;
    flex: none;
    width: 19px;
    height: 19px;
    margin-inline-start: auto;
    border: 1px solid color-mix(in srgb, var(--preview-accent) 55%, transparent);
    border-radius: 50%;
    background: color-mix(in srgb, var(--preview-accent) 18%, transparent);
    color: color-mix(in srgb, var(--preview-accent) 70%, var(--text-1));
  }
</style>
