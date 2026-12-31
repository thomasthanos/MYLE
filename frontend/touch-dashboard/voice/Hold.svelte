<script lang="ts">
  /* A button that has to be held down for a moment: for what nobody wants to do by mistake. */
  import type { Component } from "svelte";

  let { label, icon: Icon, onhold }: { label: string; icon: Component<{ size?: number }>; onhold: () => void } = $props();

  const LONG = 600;
  let pressed = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  function press() {
    clearTimeout(timer);
    pressed = true;
    timer = setTimeout(() => {
      pressed = false;
      onhold();
    }, LONG);
  }
  function lift() {
    clearTimeout(timer);
    pressed = false;
  }
  $effect(() => lift);
</script>

<button class="btn" class:pressed style:--long={`${LONG}ms`}
  onpointerdown={(event) => { if (event.button === 0) { event.currentTarget.setPointerCapture(event.pointerId); press(); } }}
  onpointerup={lift} onpointercancel={lift} onlostpointercapture={lift}
  onkeydown={(event) => { if (!event.repeat && (event.key === "Enter" || event.key === " ")) press(); }} onkeyup={lift} onblur={lift}><Icon size={22} /> <span>{label}</span></button>

<style>
  .btn { position: relative; flex: none; overflow: hidden; touch-action: none; font-size: var(--fs-md); }

  /* It fills up while the finger rests on it. */
  .btn::before { content: ""; position: absolute; inset: 0; background: var(--danger); opacity: 0.55; transform: scaleX(0); transform-origin: left; }

  .pressed::before { transform: scaleX(1); transition: transform var(--long) linear; }

  .btn > :global(*) { position: relative; }
</style>
