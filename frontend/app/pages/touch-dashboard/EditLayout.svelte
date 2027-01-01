<script lang="ts">
  /* The dashboard's own editor in MYLE's window, for the mouse. */
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import LayoutDashboard from "@lucide/svelte/icons/layout-dashboard";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import { confirm } from "../../../lib/confirm.svelte";
  import type { Device, Given, Kind } from "../../../touch-dashboard/api";
  import Editor from "../../../touch-dashboard/Editor.svelte";
  import { gridFor } from "../../../touch-dashboard/grid";
  import { History } from "../../../touch-dashboard/history.svelte";
  import { textOf } from "../../../touch-dashboard/options";
  import "../../../touch-dashboard/scale.css";
  import type { Profile } from "../../../touch-dashboard/widgets";

  let { profile, given, problem, width, height, ondone }: {
    profile: Profile;
    given: Given;
    /** Why it could not be kept. */
    problem: string;
    /** Of the dashboard's screen. */
    width: number;
    height: number;
    /** `null`: it stays as it was. */
    ondone: (profile: Profile | null) => void;
  } = $props();

  const EVERY = 1000;
  /** What is large enough for a finger is too large for the mouse. */
  const SMALLER = 0.78;
  const KINDS: Kind[] = ["cpu", "board", "memory", "gpu", "disk", "volume", "network"];
  const history = new History();
  let devices = $state.raw<Device[]>([]);
  let changed = $state(false);
  let room = $state({ w: 0, h: 0 });
  const grid = $derived(gridFor(width, height));

  async function look() {
    try {
      devices = await invoke<Device[]>("touch_dashboard_devices", { kinds: KINDS });
      history.add(devices);
    } catch {
      // The cards are there without their numbers as well.
    }
  }
  async function close() {
    if (!changed || await confirm({ title: "Leave it as it was?", message: "What you changed here is not kept.", confirmLabel: "Leave it" })) ondone(null);
  }
  onMount(() => {
    void look();
    const timer = setInterval(() => void look(), EVERY);
    return () => clearInterval(timer);
  });
</script>

<Dialog title={`The layout of ${profile.name}`} icon={LayoutDashboard} width={1400} height={900} onclose={() => void close()}>
  <div class="room" bind:clientWidth={room.w} bind:clientHeight={room.h}>
    <div class="dashboard-sizes" style:width={`${room.w / SMALLER}px`} style:height={`${room.h / SMALLER}px`} style:transform={`scale(${SMALLER})`}>
      <Editor {profile} at={0} {grid} {width} {height} text={textOf(given.options)} {devices} {history} units={{ ...given.options, fans: given.fans }} {problem} bind:changed ondone={(next) => { if (next) ondone(next); else void close(); }} />
    </div>
  </div>
</Dialog>

<style>
  .room { position: relative; min-width: 0; min-height: 0; overflow: hidden; }

  .dashboard-sizes { position: absolute; top: 0; left: 0; padding: var(--gap); transform-origin: 0 0; }
</style>
