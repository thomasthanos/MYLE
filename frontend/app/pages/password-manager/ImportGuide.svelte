<script lang="ts">
  /* How to get the passwords out of each program, and the file into MYLE. */
  import Archive from "@lucide/svelte/icons/archive";
  import Download from "@lucide/svelte/icons/download";
  import FileText from "@lucide/svelte/icons/file-text";
  import Banner from "../../../lib/components/Banner.svelte";
  import SubScreen from "./SubScreen.svelte";

  let { onpick, choosing }: { onpick: () => void; choosing: boolean } = $props();

  type Source = { name: string; icon?: string; steps: string[]; file: string };
  const sources: Source[] = [
    { name: "Chrome", icon: "Google-Chrome", file: "a CSV file", steps: ["Open chrome://password-manager/settings", "Next to “Export passwords”, choose “Download file”", "Confirm with your Windows PIN or password"] },
    { name: "Edge", icon: "Microsoft-Edge", file: "a CSV file", steps: ["Open Edge's settings, and search them for “passwords”", "Above the saved passwords choose ⋯, then “Export passwords”", "Confirm with your Windows PIN or password"] },
    { name: "Firefox", icon: "Firefox", file: "a CSV file", steps: ["Open about:logins", "Choose ⋯ at the top right, then “Export passwords…”", "Confirm, and save the file"] },
    { name: "Brave", icon: "Brave", file: "a CSV file", steps: ["Open brave://password-manager/settings", "Next to “Export passwords”, choose “Download file”"] },
    { name: "Opera", icon: "Opera", file: "a CSV file", steps: ["Open Opera's settings, and search them for “passwords”", "Choose “Export passwords”, and save the file"] },
    { name: "Bitwarden", icon: "Bitwarden", file: "a JSON file", steps: ["Open the web vault or the app: Tools › Export vault", "File format: “.json”, not the encrypted one. It brings your 2FA keys, passkeys and old passwords along", "Type your master password and export"] },
    { name: "1Password", file: "a CSV file", steps: ["Open 1Password on this PC and unlock it", "☰ › File › Export, then your account", "File format: CSV. Passkeys are not in it: make new ones on those websites"] },
    { name: "LastPass", file: "a CSV file", steps: ["Open the LastPass website and sign in", "Advanced options › Export", "Confirm from the email they send, then export again"] },
    { name: "Apple Passwords", file: "a CSV file", steps: ["On a Mac, open Passwords", "File › Export All Passwords to File…", "Bring the file to this PC, and delete it from the Mac"] },
    { name: "KeePassXC", icon: "KeePassXC", file: "a CSV file", steps: ["Open your database and unlock it", "Database › Export › CSV File…"] },
    { name: "Dashlane", file: "a CSV file", steps: ["Open the Dashlane web app", "Settings › Export data › Export to CSV", "From the ZIP it gives, take out “credentials.csv”"] },
    { name: "Proton Pass", file: "a CSV file", steps: ["Open Proton Pass: Settings › Export", "File format: CSV, without a password"] },
    { name: "NordPass", icon: "NordPass", file: "a CSV file", steps: ["Open NordPass: Settings › Export Items", "Type your master password, and choose CSV"] },
  ];
  /** Neither a browser nor another manager: what MYLE itself saves, and any other CSV. */
  const others: (Source & { Icon: typeof Archive })[] = [
    { name: "MYLE backup", Icon: Archive, file: "your .myle-vault file", steps: ["Find the backup you saved from MYLE (it ends in .myle-vault)", "You are asked for the password you gave it"] },
    { name: "Another program", Icon: FileText, file: "a CSV file", steps: ["Export to CSV: nearly every password manager can", "The first line has to name the columns. MYLE looks for name, url, username, password, notes and totp"] },
  ];

  let chosen = $state<string>("Chrome");
  const source = $derived([...sources, ...others].find((s) => s.name === chosen)!);
</script>

<SubScreen title="Import passwords" subtitle="From your browser, another password manager, or a MYLE backup.">
  <div class="sources glass" role="radiogroup" aria-label="Where your passwords are now">
    {#each sources as s (s.name)}
      <button role="radio" aria-checked={chosen === s.name} class:chosen={chosen === s.name} onclick={() => (chosen = s.name)}>
        <span class="tile" aria-hidden="true">{#if s.icon}<img src="/icons/installapps/{s.icon}.svg" alt="" draggable="false" />{:else}<b>{s.name[0]}</b>{/if}</span>
        {s.name}
      </button>
    {/each}
    {#each others as s (s.name)}
      {@const Icon = s.Icon}
      <button role="radio" aria-checked={chosen === s.name} class:chosen={chosen === s.name} onclick={() => (chosen = s.name)}>
        <span class="tile" aria-hidden="true"><Icon size={18} strokeWidth={1.8} /></span>
        {s.name}
      </button>
    {/each}
  </div>

  <section class="how glass">
    <h3>From {source.name === "Another program" ? "another program" : source.name === "MYLE backup" ? "a MYLE backup" : source.name}</h3>
    <ol>
      {#each source.steps as step, i (step)}<li><span aria-hidden="true">{i + 1}</span><p class="selectable">{step}</p></li>{/each}
      <li><span aria-hidden="true">{source.steps.length + 1}</span><p>Choose {source.file} here. You see what is in it before anything is added.</p></li>
    </ol>
    <button class="btn primary" disabled={choosing} onclick={onpick}><Download size={15} /> Choose the file…</button>
  </section>

  {#if source.name !== "MYLE backup"}
    <Banner tone="warn" title="The exported file is not encrypted">Anyone who opens it can read every password. Delete it as soon as the import is done, from the Recycle Bin too.</Banner>
  {/if}
</SubScreen>

<style>
  .sources { display: grid; grid-template-columns: repeat(auto-fill, minmax(148px, 1fr)); gap: 6px; padding: 10px; }

  .sources button { display: flex; align-items: center; gap: 10px; min-width: 0; padding: 7px 10px 7px 7px; border: 1px solid transparent; border-radius: var(--radius-sm); color: var(--text-2); font-size: var(--fs-md); text-align: left; transition: background var(--dur-fast), color var(--dur-fast); }

  .sources button:hover { background: var(--hover); color: var(--text-1); }

  .sources .chosen { border-color: rgb(var(--accent-rgb) / 0.35); background: var(--selected); color: var(--text-1); }

  .tile { display: grid; place-items: center; flex: none; width: 34px; height: 34px; border-radius: var(--radius-sm); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--tile-ink); }

  .tile img { width: 22px; height: 22px; object-fit: contain; }

  .how { display: grid; justify-items: start; gap: 14px; padding: 18px 20px 20px; }

  h3 { font-size: var(--fs-lg); }

  ol { display: grid; gap: 10px; margin: 0; padding: 0; list-style: none; }

  li { display: flex; align-items: baseline; gap: 12px; }

  li span { display: grid; place-items: center; flex: none; width: 24px; height: 24px; border-radius: 50%; background: var(--btn-fill); box-shadow: var(--btn-sheen); font: 600 var(--fs-sm)/1 "Segoe UI Variable Text", "Segoe UI", sans-serif; }

  li p { color: var(--text-2); font-size: var(--fs-md); line-height: 1.5; }

  .how .btn { height: 38px; padding: 0 16px; }
</style>
