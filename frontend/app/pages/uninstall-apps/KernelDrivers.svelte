<script lang="ts">
  import { api, type DriverDetail } from "./api";

  let { appId }: { appId: string } = $props();
  let drivers = $state<DriverDetail[] | null>(null);
  let checking = $state(false);
  let error = $state<string | null>(null);

  async function checkDrivers() {
    if (checking) return;
    checking = true;
    error = null;
    drivers = null;
    try {
      drivers = await api.registeredDrivers(appId);
    } catch (reason) {
      error = String(reason);
    } finally {
      checking = false;
    }
  }

  function onToggle(event: Event & { currentTarget: HTMLDetailsElement }) {
    if (event.currentTarget.open && drivers === null && !error) void checkDrivers();
  }
</script>

<details class="driver-details" ontoggle={onToggle}>
  <summary>
    <span>Kernel drivers</span>
    {#if drivers}<small>{drivers.length} found</small>{/if}
  </summary>
  {#if checking}
    <p class="driver-message" role="status">Checking Windows for this app’s drivers…</p>
  {:else if error}
    <p class="driver-message" role="status">{error}</p>
    <button class="btn" type="button" onclick={checkDrivers}>Try again</button>
  {:else if drivers}
    <button class="btn" type="button" onclick={checkDrivers}>Check again</button>
    {#if drivers.length}
      <ul class="driver-list" aria-label="Registered kernel drivers">
        {#each drivers as driver (driver.name)}
          <li>
            <div class="driver-heading">
              <strong>{driver.name}</strong>
              <span class="state" class:running={driver.state === "Running"}>{driver.state ?? "State unknown"}</span>
            </div>
            <span class="driver-kind">{driver.kind}{#if driver.startup}<span class="startup">Startup · {driver.startup}</span>{/if}</span>
            <code title={driver.path}>{driver.path}</code>
            {#if driver.filePresent === false}<small class="driver-message">Driver file missing</small>{/if}
          </li>
        {/each}
      </ul>
    {:else}
      <p class="driver-message" role="status">No registered drivers were linked to this app.</p>
    {/if}
  {/if}
</details>

<style>
  .driver-details { padding-block-start: 10px; border-block-start: 1px solid var(--glass-border); min-width: 0; }
  summary { cursor: pointer; font-size: .86rem; font-weight: 650; color: var(--text-1); }
  summary small { margin-inline-start: 8px; color: var(--text-2); font-weight: 400; }
  summary:focus-visible { outline: 2px solid var(--accent); outline-offset: 3px; border-radius: 3px; }
  .driver-details > .btn { margin-block-start: 9px; font-size: .79rem; }
  .driver-message { color: var(--text-2); font-size: .79rem; margin: 8px 0 0; }
  .driver-list { display: grid; max-block-size: 15rem; overflow-y: auto; padding: 0 6px 0 0; margin: 8px 0 0; list-style: none; }
  li { display: grid; gap: 4px; padding-block: 9px; min-width: 0; }
  li + li { border-block-start: 1px solid var(--glass-border); }
  .driver-heading { display: flex; justify-content: space-between; align-items: baseline; flex-wrap: wrap; gap: 2px 9px; font-size: .82rem; }
  .driver-heading strong { min-width: 0; overflow-wrap: anywhere; }
  .state { color: var(--text-2); font-size: .73rem; }
  .state.running { color: var(--ok); }
  .driver-kind { display: flex; flex-wrap: wrap; gap: 2px 8px; }
  .driver-kind, code { color: var(--text-2); font-size: .74rem; }
  .startup { color: var(--text-3); }
  code { font-family: var(--font-mono); overflow-wrap: anywhere; user-select: text; }
</style>
