<script lang="ts">
  /* What the dashboard shows: its profiles, with their layouts, names and games, and files of them (backend/src/touch_dashboard/profiles.rs). On the dashboard itself the same editor is under its settings. */
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import FileInput from "@lucide/svelte/icons/file-input";
  import Gamepad2 from "@lucide/svelte/icons/gamepad-2";
  import HistoryIcon from "@lucide/svelte/icons/history";
  import LayoutDashboard from "@lucide/svelte/icons/layout-dashboard";
  import Banner from "../../../lib/components/Banner.svelte";
  import { confirm } from "../../../lib/confirm.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { toast } from "../../../lib/toast.svelte";
  import { dashboard, type Earlier } from "../../../touch-dashboard/api";
  import { gridFor } from "../../../touch-dashboard/grid";
  import { Layouts } from "../../../touch-dashboard/layouts.svelte";
  import { inWords, nextId, type Profile } from "../../../touch-dashboard/widgets";
  import { CHANGED } from "../../shell/dashboard.svelte";
  import SettingRow from "../settings/SettingRow.svelte";
  import ChangeProfile from "./ChangeProfile.svelte";
  import EditLayout from "./EditLayout.svelte";
  import PickLayouts from "./PickLayouts.svelte";

  let { page }: { /** How much the dashboard's page has on its screen. */ page: [width: number, height: number] | null } = $props();

  let error = $state("");
  const layouts = new Layouts((problem) => { error = problem; });
  let editing = $state.raw<Profile>();
  let changing = $state.raw<Profile>();
  let earlier = $state.raw<Earlier[]>();
  let fromFile = $state.raw<Profile[]>();
  const [width, height] = $derived(page ?? [1024, 600]);
  const grid = $derived(gridFor(width, height));
  const when = new Intl.DateTimeFormat("en-GB", { weekday: "short", day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
  const pages = ({ pages }: Profile) => (pages.length === 1 ? "1 page" : `${pages.length} pages`);

  async function attempt(what: () => Promise<void>) {
    error = "";
    try {
      await what();
    } catch (failure) {
      error = errorMessage(failure);
    }
  }
  const isThere = (profile: Profile) => layouts.profiles.some(({ id }) => id === profile.id);
  /** It begins as the one that is shown, and is there once it is saved. */
  function another() {
    const id = nextId(layouts.profiles);
    if (layouts.profile) changing = { ...layouts.profile, id, name: `Profile ${id}`, when: [] };
  }
  const toFile = () => attempt(async () => {
    if (await invoke<boolean>("touch_dashboard_export")) toast.success("The layouts are saved. Nothing of Discord or of this PC is in the file.");
  });
  const openFile = () => attempt(async () => { fromFile = await invoke<Profile[] | null>("touch_dashboard_import") ?? undefined; });
  const addThem = (profiles: Profile[]) => attempt(async () => {
    fromFile = undefined;
    await invoke("touch_dashboard_add_profiles", { profiles });
    await layouts.look();
  });
  const openEarlier = () => attempt(async () => { earlier = await dashboard.earlier(); });
  async function drop(profile: Profile) {
    if (!(await confirm({ title: `Delete ${profile.name}?`, message: "Its layout goes with it. It is among the earlier layouts for a while.", confirmLabel: "Delete", danger: true }))) return;
    changing = undefined;
    await layouts.remove(profile.id);
  }

  onMount(() => {
    void layouts.look();
    const stop = listen(CHANGED, () => void layouts.look());
    return () => void stop.then((off) => off());
  });
</script>

{#if layouts.given}
  <section class="glass" aria-label="Layouts and profiles">
    {#if layouts.given.lost}<Banner tone="warn">The settings of the dashboard could not be read, so new ones have begun. Your layouts are under “Earlier…”.</Banner>{/if}
    {#each layouts.profiles as profile (profile.id)}
      <SettingRow icon={profile.when.length ? Gamepad2 : LayoutDashboard} title={profile.name} detail={[profile.id === layouts.profile?.id ? "Shown now" : "", inWords(profile.when), pages(profile)].filter(Boolean).join(" · ")}>
        {#if profile.id !== layouts.profile?.id}<button class="btn small" onclick={() => void layouts.choose(profile.id)}>Show</button>{/if}
        <button class="btn small" onclick={() => { changing = profile; }}>Change…</button>
        <button class="btn small" onclick={() => { error = ""; editing = profile; }}>Edit layout…</button>
      </SettingRow>
    {/each}
    <SettingRow icon={HistoryIcon} title="Another profile, or an earlier layout" detail="A profile can come up by itself with a game. The last ten layouts are kept."><button class="btn small" onclick={openEarlier}>Earlier…</button><button class="btn small" onclick={another}>New profile</button></SettingRow>
    <SettingRow icon={FileInput} title="Layouts in a file" detail="To keep them, or for somebody else. Nothing of Discord or of this PC is in it."><button class="btn small" onclick={openFile}>Open…</button><button class="btn small" onclick={toFile}>Save…</button></SettingRow>
    {#if error}<Banner tone="bad">{error}</Banner>{/if}
  </section>
  {#if editing}<EditLayout profile={editing} given={layouts.given} problem={error} {width} {height} ondone={async (profile) => { if (!profile || await layouts.save(profile)) editing = undefined; }} />{/if}
{/if}
{#if changing}{@const profile = changing}<ChangeProfile {profile} fresh={!isThere(profile)} onsave={(next) => { changing = undefined; void layouts.save(next); }} ondelete={layouts.profiles.length > 1 && isThere(profile) ? () => void drop(profile) : undefined} onclose={() => { changing = undefined; }} />{/if}
{#if earlier}
  <PickLayouts title="Earlier layouts" icon={HistoryIcon} about={earlier.length ? "Each as it was then, with all profiles. What you have now is kept as well." : "There are none yet: they are kept from the first change on."} {grid} onclose={() => { earlier = undefined; }}
    rows={earlier.map(({ at, profiles }) => ({ key: at, name: when.format(at), detail: profiles.map(({ name }) => name).join(", "), page: profiles[0]?.pages[0], onpick: () => { earlier = undefined; void layouts.restore(at); } }))} />
{/if}
{#if fromFile}{@const profiles = fromFile}
  <PickLayouts title="Layouts from the file" icon={FileInput} about="They go beside the ones that you have." {grid} main={{ label: "Add them", onpick: () => void addThem(profiles) }} onclose={() => { fromFile = undefined; }}
    rows={profiles.map((profile, key) => ({ key, name: profile.name, detail: [inWords(profile.when), pages(profile)].join(" · "), page: profile.pages[0] }))} />
{/if}

<style>
  section { margin-top: 14px; padding: 10px 20px; }
</style>
