<script lang="ts">
  /* What was done with the vault's entries on this device: shown, copied, filled in, changed. All of them, or one entry's. */
  import type { Component } from "svelte";
  import Send from "@lucide/svelte/icons/send";
  import Copy from "@lucide/svelte/icons/copy";
  import Eye from "@lucide/svelte/icons/eye";
  import FileOutput from "@lucide/svelte/icons/file-output";
  import History from "@lucide/svelte/icons/history";
  import LogIn from "@lucide/svelte/icons/log-in";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Plus from "@lucide/svelte/icons/plus";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import UserKey from "@lucide/svelte/icons/user-key";
  import EmptyState from "../../../lib/components/EmptyState.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { DEVICE } from "../../../lib/platform";
  import { toast } from "../../../lib/toast.svelte";
  import { dayOf, sayEvent } from "./activity";
  import { passwordsApi as api, type ActivityEvent } from "./api";
  import { passwords as p } from "./state.svelte";
  import SubScreen from "./SubScreen.svelte";

  type Icon = Component<{ size?: number | string; strokeWidth?: number | string }>;
  const icons: Record<ActivityEvent["what"], Icon> = { shown: Eye, copied: Copy, filled: LogIn, signedIn: UserKey, added: Plus, changed: Pencil, deleted: Trash2, restored: RotateCcw, exported: FileOutput, sent: Send, other: History };
  /** Lines drawn before "Show more". */
  const SOME = 100;

  let events = $state<ActivityEvent[] | null>(null);
  let most = $state(SOME);

  async function load() {
    events = await api.activity().catch((error) => {
      toast.error(errorMessage(error));
      return [];
    });
  }
  // Again when an entry changes meanwhile (saved from the browser, a sync).
  $effect(() => {
    void p.entries;
    void load();
  });

  const only = $derived(p.activityFor ? p.entry(p.activityFor) : null);
  const listed = $derived((events ?? []).filter((event) => !p.activityFor || event.id === p.activityFor));
  const days = $derived.by(() => {
    const groups: { day: string; events: ActivityEvent[] }[] = [];
    for (const event of listed.slice(0, most)) {
      const day = dayOf(event.at);
      if (groups.at(-1)?.day !== day) groups.push({ day, events: [] });
      groups.at(-1)!.events.push(event);
    }
    return groups;
  });
  const time = (at: number) => new Date(at * 1000).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });

  async function keep(on: boolean) {
    await p.setKeepActivity(on);
    if (!on) events = [];
  }
  async function forget() {
    await api.activityForget().catch((error) => toast.error(errorMessage(error)));
    events = [];
  }
</script>

<SubScreen title={only ? `Activity of “${only.title}”` : "Activity"} subtitle="What was done here in the last three months. It stays on this {DEVICE}, encrypted, and never says what a password was.">
  {#snippet actions()}
    {#if p.activityFor}<button class="btn" onclick={() => (p.activityFor = null)}>Show everything</button>{/if}
    {#if events?.length && !p.activityFor}<button class="btn" onclick={forget}><Trash2 size={14} /> Clear</button>{/if}
  {/snippet}

  <label class="keep glass">
    <span><strong>Keep a history</strong><small>Turned off, MYLE forgets what is here and writes nothing more down.</small></span>
    <input type="checkbox" class="switch" role="switch" checked={p.keepActivity} onchange={(event) => keep(event.currentTarget.checked)} />
  </label>

  {#each days as group (group.day)}
    <section>
      <h3>{group.day}</h3>
      <ul class="glass">
        {#each group.events as event, i (i)}
          {@const Icon = icons[event.what] ?? History}
          {@const there = event.id && p.entry(event.id)}
          <li>
            <span class="tile" class:danger={event.what === "deleted" || event.what === "exported"} aria-hidden="true"><Icon size={15} strokeWidth={1.9} /></span>
            <span class="text">
              {#if there}<button class="title" onclick={() => p.show({ kind: "view", id: event.id })}>{event.title}</button>{:else}<strong class="title">{event.title}</strong>{/if}
              <small>{sayEvent(event)}</small>
            </span>
            <time>{time(event.at)}</time>
          </li>
        {/each}
      </ul>
    </section>
  {/each}
  {#if listed.length > most}<button class="btn more" onclick={() => (most += SOME * 3)}>Show more</button>{/if}
  {#if events && !listed.length}
    <EmptyState icon={History} title={p.keepActivity ? "Nothing yet" : "Not kept"}>
      {p.keepActivity ? "What you show, copy or fill in from now on is listed here." : "Turn it on to see when each password was used."}
    </EmptyState>
  {/if}
</SubScreen>

<style>
  .keep { display: flex; align-items: center; justify-content: space-between; gap: 16px; padding: 12px 16px; }

  .keep span { display: grid; gap: 1px; }

  small { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.4; }

  section { display: grid; gap: 6px; }

  h3 { padding-left: 4px; color: var(--text-2); font-size: var(--fs-md); }

  ul { display: grid; margin: 0; padding: 4px; list-style: none; }

  li { display: flex; align-items: center; gap: 12px; min-width: 0; padding: 7px 12px 7px 8px; border-radius: var(--radius-sm); }

  li:hover { background: var(--hover); }

  .tile { display: grid; place-items: center; flex: none; width: 32px; height: 32px; border-radius: var(--radius-sm); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--tile-ink); }

  .tile.danger { color: var(--danger); }

  .text { display: grid; flex: 1; justify-items: start; min-width: 0; }

  .title { max-width: 100%; overflow: hidden; font-size: var(--fs-md); font-weight: 600; line-height: 1.35; text-overflow: ellipsis; white-space: nowrap; }

  button.title:hover { text-decoration: underline; }

  time { flex: none; color: var(--text-3); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; }

  .more { justify-self: center; }
</style>
