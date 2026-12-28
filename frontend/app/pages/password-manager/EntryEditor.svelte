<script lang="ts">
  import { onMount, untrack } from "svelte";
  import ClipboardPaste from "@lucide/svelte/icons/clipboard-paste";
  import Eye from "@lucide/svelte/icons/eye";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import ImageUp from "@lucide/svelte/icons/image-up";
  import LifeBuoy from "@lucide/svelte/icons/life-buoy";
  import LockKeyhole from "@lucide/svelte/icons/lock-keyhole";
  import Plus from "@lucide/svelte/icons/plus";
  import ScanQrCode from "@lucide/svelte/icons/scan-qr-code";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import Star from "@lucide/svelte/icons/star";
  import X from "@lucide/svelte/icons/x";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Popover from "../../../lib/components/Popover.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { MOBILE, QUICK_UNLOCK } from "../../../lib/platform";
  import { scanner } from "../../../mobile/camera.svelte";
  import { passwordsApi as api, type AppLink, type Strength, type TotpInfo } from "./api";
  import FieldsEditor from "./FieldsEditor.svelte";
  import FolderField from "./FolderField.svelte";
  import Generator from "./Generator.svelte";
  import NewName from "./NewName.svelte";
  import { editable, isLogin, kindOf, saveable, type EditField } from "./kinds";
  import { iconHost, passwords as p, sayError, type Draft } from "./state.svelte";
  import StrengthMeter from "./StrengthMeter.svelte";
  import TagField from "./TagField.svelte";

  /** The website fields as saved: trimmed, empty ones dropped, each address once. */
  const cleanUrls = (list: string[]) => [...new Set(list.map((u) => u.trim()).filter(Boolean))];

  let { id }: { id: string | null } = $props();
  const uid = $props.id();

  // Keyed by entry in the parent: a new editor opens for another entry.
  const existing = untrack(() => (id ? p.entry(id) : null));
  /** A new login for the Windows program the hotkey was pressed in. */
  const program = untrack(() => (!id && p.panel.kind === "edit" ? p.panel.program : undefined));
  /** What was being written here when the page was left, or the vault locked. */
  const kept = untrack(() => p.draftOf(id));
  const before = kept ?? existing;
  /** What it is: that never changes, once it is there. */
  const kind = untrack(() => existing?.kind ?? kept?.kind ?? (p.panel.kind === "edit" ? p.panel.of : undefined) ?? "login");
  const spec = kindOf(kind);
  const login = isLogin({ kind });
  /** In twos, the folder stands next to the kind's last field when they are odd: the tags then have a row of their own. */
  const tagsAlone = spec.fields.filter((field) => !field.wide).length % 2 === 1;
  let title = $state(before?.title ?? program?.name ?? "");
  let username = $state(before?.username ?? "");
  /** `null` until typed or loaded: an unchanged password is not sent back. */
  let password = $state<string | null>(kept?.password ?? null);
  let urls = $state<string[]>(before?.urls.length ? [...before.urls] : [""]);
  let apps = $state<AppLink[]>(before ? before.apps.map((a) => ({ ...a })) : program ? [{ ...program }] : []);
  /** `null`: a guarded entry's saved ones, until the user asks to see them. */
  let notes = $state<string | null>(before ? before.notes : "");
  let loadedNotes = $state<string | null>(null);
  /** Its secrets ask that it is the user, each time. A card always starts so. */
  let guarded = $state(before?.guarded ?? kind === "card");
  /** The emergency contacts do not get it. */
  let leftOut = $state(before?.leftOut ?? false);
  // A new login goes where the list is looking.
  let folder = $state(before?.folder ?? untrack(() => (id ? "" : (p.folder ?? ""))));
  /** Where a new one is kept: a shared vault, or "" for the user's own. It goes where the list is looking. */
  let vault = $state(untrack(() => (id || !p.vault || !p.open.some((space) => space.id === p.vault) ? "" : p.vault)));
  let favorite = $state(before?.favorite ?? false);
  let tags = $state<string[]>(before ? [...before.tags] : untrack(() => (!id && p.tag ? [p.tag] : [])));
  let fields = $state<EditField[]>(editable(kind, before?.fields ?? []));
  /** Secret fields the user had shown, and what they hold. */
  let loaded = $state<Record<string, string>>({});
  const secrets = new Set((existing?.fields ?? []).filter((field) => field.value === null).map((field) => field.id));
  let show = $state(false);
  let strength = $state<Strength>(existing?.strength ?? "none");
  let generatorOpen = $state(false);
  let newApp = $state("");
  let saving = $state(false);
  let programError = $state<string | null>(null);
  let titleInput = $state<HTMLInputElement>();
  /** A new 2FA key or link, typed or scanned; empty keeps the saved one. */
  let totpText = $state(kept?.totp ?? "");
  /** The saved key is to go when this is saved. */
  let totpRemoved = $state(kept?.totpRemoved ?? false);
  /** Shows the key's field: there is none yet, or the user replaces it. */
  let totpEditing = $state(!existing?.hasTotp || !!kept?.totp);
  let totpInfo = $state<TotpInfo | null>(null);
  let totpError = $state<string | null>(null);
  let scanning = $state(false);
  let checkTimer: ReturnType<typeof setTimeout> | undefined;
  let form = $state<HTMLFormElement>();
  /** The saved password, as loaded: changing it is a change. */
  let loadedPassword = $state<string | null>(null);

  /** The fields as they are saved: one that was only shown is as it was. */
  const fieldsNow = () => saveable(fields.map((field) => (field.value !== null && field.value === loaded[field.id] ? { ...field, value: null } : field)));
  /** The notes the same way: null keeps the saved ones. */
  const notesNow = () => (loadedNotes !== null && notes === loadedNotes ? null : notes);
  /** What the form says, to tell whether anything was changed. */
  const snapshot = () =>
    JSON.stringify({ title: title.trim(), username, urls: cleanUrls(urls), apps, notes: notesNow(), folder, favorite, guarded, leftOut, tags, fields: fieldsNow() });
  /** As it is saved; a new one, as it starts. */
  const initial = untrack(() =>
    kept
      ? JSON.stringify({ title: existing?.title.trim() ?? "", username: existing?.username ?? "", urls: cleanUrls(existing?.urls ?? []), apps: existing?.apps ?? [], notes: existing ? existing.notes : "", folder: existing?.folder ?? "", favorite: existing?.favorite ?? false, guarded: existing?.guarded ?? kind === "card", leftOut: existing?.leftOut ?? false, tags: existing?.tags ?? [], fields: saveable(editable(kind, existing?.fields ?? [])) })
      : snapshot(),
  );
  const dirty = $derived(
    snapshot() !== initial || (password !== null && password !== (loadedPassword ?? "")) || !!totpText.trim() || totpRemoved,
  );

  // What is not saved is kept by the app, sealed: another page, a lock or a closed MYLE does not lose it.
  $effect(() => {
    const draft: Draft | null = dirty && !saving
      ? { id, kind, title, username, password: password === loadedPassword ? null : password, urls: [...urls], apps: apps.map((a) => ({ ...a })), notes: notesNow(), folder, favorite, guarded, leftOut, totp: totpText, totpRemoved, tags: [...tags], fields: fieldsNow() }
      : null;
    untrack(() => p.keepDraft(draft));
  });

  /** Another login with this user name for the same website, if there is one. */
  const duplicate = $derived.by(() => {
    if (!login) return null;
    const user = username.trim().toLowerCase();
    const hosts = urls.map(iconHost).filter((h): h is string => !!h);
    if (!user || !hosts.length) return null;
    return (
      p.entries.find(
        (e) => e.id !== id && isLogin(e) && e.username.trim().toLowerCase() === user && e.urls.some((u) => hosts.includes(iconHost(u) ?? "")),
      ) ?? null
    );
  });

  onMount(async () => {
    // A phone's keyboard would cover the entry being edited.
    if (!MOBILE || !id) titleInput?.focus();
    // A guarded login's password comes only when it is asked for.
    if (id && existing?.hasPassword && !existing.guarded) {
      const saved = await api.reveal(id).catch(() => null);
      loadedPassword = saved;
      // Only if nothing was typed meanwhile.
      if (password === null) password = saved;
    }
    if (totpText) checkTotp(totpText, true);
  });

  /** Saved, and not here: a guarded login's password until it is shown. */
  const passwordKept = $derived(password === null && !!existing?.hasPassword && !!existing.guarded);
  async function toggleShow() {
    if (!show && passwordKept) {
      try {
        loadedPassword = await api.reveal(id!);
        password = loadedPassword;
      } catch (error) {
        sayError(error);
        return;
      }
    }
    show = !show;
  }
  async function showNotes() {
    try {
      loadedNotes = await api.reveal(id!, "notes");
      notes = loadedNotes;
    } catch (error) {
      sayError(error);
    }
  }

  /** A new login named after its website, when it has no name yet. */
  function nameFromSite(url: string) {
    if (title.trim()) return;
    const host = iconHost(url.trim());
    if (host) title = host;
  }

  /** Esc leaves (asking first if something changed), Ctrl+S saves. */
  function onKeydown(e: KeyboardEvent) {
    if (e.key === "Escape" && !generatorOpen && !e.defaultPrevented) {
      e.preventDefault();
      void cancel();
    } else if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "s") {
      e.preventDefault();
      form?.requestSubmit();
    }
  }

  $effect(() => {
    const value = password ?? "";
    void api
      .strength(value)
      .then((s) => {
        if (value === (password ?? "")) strength = s;
      })
      .catch(() => {});
  });

  function addApp() {
    const raw = newApp.trim().replace(/^"|"$/g, "").replaceAll("/", "\\");
    const exe = raw.split("\\").pop() ?? "";
    if (!exe) return;
    const linked = /^(?:[a-z]:\\|\\\\)/i.test(raw) ? raw : exe;
    const withExe = (name: string) => (name.toLowerCase().endsWith(".exe") ? name : `${name}.exe`);
    const file = withExe(linked);
    // A full path takes the place of the same program added by name only.
    if (linked !== exe) {
      apps = apps.filter((app) => app.exe.toLowerCase() !== withExe(exe).toLowerCase());
    }
    if (!apps.some((a) => a.exe.toLowerCase() === file.toLowerCase())) {
      apps = [...apps, { exe: file, name: exe.replace(/\.exe$/i, "") }];
    }
    newApp = "";
  }

  /** Checks a typed or scanned key with the app (which never sends it back). */
  function checkTotp(text: string, now = false) {
    clearTimeout(checkTimer);
    totpInfo = null;
    totpError = null;
    if (!text.trim()) return;
    checkTimer = setTimeout(
      async () => {
        try {
          const info = await api.totpCheck(text);
          if (text === totpText) totpInfo = info;
        } catch (error) {
          if (text === totpText) totpError = errorMessage(error);
        }
      },
      now ? 0 : 350,
    );
  }

  async function scan(from: "clipboard" | "file" | "camera") {
    scanning = true;
    try {
      const link =
        from === "camera" ? await scanner.readTotp() : from === "clipboard" ? await api.totpScanClipboard() : await api.totpScanFile();
      if (link) {
        totpText = link;
        totpRemoved = false;
        checkTotp(link, true);
      }
    } catch (error) {
      totpInfo = null;
      totpError = errorMessage(error);
    } finally {
      scanning = false;
    }
  }

  const totpBlocks = $derived(!!totpText.trim() && !totpInfo);

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!title.trim() || saving || totpBlocks) return;
    saving = true;
    await p.save({
      id: id ?? undefined,
      kind,
      title,
      username,
      password: password ?? undefined,
      urls: cleanUrls(urls),
      apps,
      notes: notesNow() ?? undefined,
      folder,
      favorite,
      guarded,
      leftOut,
      totp: totpText.trim() ? totpText.trim() : totpRemoved ? "" : undefined,
      fields: fieldsNow(),
      tags: [...tags],
      vault: vault || undefined,
    });
    saving = false;
  }

  async function browseProgram() {
    programError = null;
    try {
      const path = await api.pickProgram();
      if (path) {
        newApp = path;
        addApp();
      }
    } catch (error) {
      programError = errorMessage(error);
    }
  }

  const cancel = () => p.show(id ? { kind: "view", id } : { kind: "none" });
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<form class="editor" onsubmit={submit} onkeydown={onKeydown} bind:this={form}>
  <div class="scroll">
  <header>
    <h2>{id ? "Edit" : "New"} {spec.one}{#if kept}<span class="unsaved">not saved yet</span>{/if}</h2>
    <button
      type="button"
      class="icon-btn star"
      class:on={favorite}
      aria-pressed={favorite}
      title="Favorite"
      aria-label="Favorite"
      onclick={() => (favorite = !favorite)}><Star size={16} /></button
    >
  </header>

  <div class="grid" class:login>
  <label class="field name">
    <span>Name</span>
    <input class="input" bind:value={title} bind:this={titleInput} placeholder={spec.example} required />
  </label>

  {#if !login}
    <FieldsEditor {id} bind:fields bind:loaded saved={secrets} part="own" />
  {:else}
  <div class="field user">
    <span id="{uid}-user">Email or user name</span>
    <div class="user-row">
      <input class="input" bind:value={username} aria-labelledby="{uid}-user" autocomplete="off" spellcheck="false" />
      <NewName site={urls.map(iconHost).find(Boolean) ?? ""} onuse={(name) => (username = name)} />
    </div>
    {#if duplicate}
      <small class="duplicate"><TriangleAlert size={12} /> <span>“{duplicate.title}” already has this user name for this website. <button type="button" class="link-btn" onclick={() => p.show({ kind: "edit", id: duplicate.id })}>Edit that one</button></span></small>
    {/if}
  </div>

  <div class="field password">
    <span>Password</span>
    <div class="password-row">
      <input
        class="input mono"
        type={show ? "text" : "password"}
        value={password ?? ""}
        placeholder={passwordKept ? "Saved. Type to replace it" : ""}
        oninput={(e) => (password = e.currentTarget.value === "" && loadedPassword === null && existing?.guarded ? null : e.currentTarget.value)}
        autocomplete="new-password"
        spellcheck="false"
      />
      <button type="button" class="icon-btn" title={show ? "Hide" : "Show"} aria-label={show ? "Hide password" : "Show password"} onclick={toggleShow}>
        {#if show}<EyeOff size={15} />{:else}<Eye size={15} />{/if}
      </button>
      <Popover align="end" bind:open={generatorOpen}>
        {#snippet trigger({ toggle })}
          <button type="button" class="btn small generate" title="Generate a password" onclick={toggle}><Sparkles size={13} /> <span class="label">Generate</span></button>
        {/snippet}
        {#snippet children({ close })}
          <div class="menu">
            <Generator
              onuse={(value) => {
                password = value;
                show = true;
                close();
              }}
            />
          </div>
        {/snippet}
      </Popover>
    </div>
    <div class="strength">{#if password}<StrengthMeter {strength} />{/if}</div>
  </div>

  <div class="field totp">
    <span>2FA codes <small>The key the site gives when you turn on an authenticator app</small></span>
    {#if !totpEditing}
      <div class="totp-set">
        {#if totpRemoved}
          <span class="muted">Removed when you save.</span>
          <button type="button" class="link-btn" onclick={() => (totpRemoved = false)}>Undo</button>
        {:else}
          <ShieldCheck size={14} />
          <span>MYLE shows its codes</span>
          <button type="button" class="link-btn" onclick={() => (totpEditing = true)}>Replace</button>
          <button type="button" class="link-btn danger" onclick={() => (totpRemoved = true)}>Remove</button>
        {/if}
      </div>
    {:else}
      <div class="row">
        <input
          class="input mono"
          bind:value={totpText}
          oninput={() => checkTotp(totpText)}
          placeholder="Key or otpauth:// link"
          autocomplete="off"
          spellcheck="false"
        />
        {#if MOBILE}
          <button type="button" class="icon-btn" title="Scan the QR code with the camera" aria-label="Scan a QR code" disabled={scanning} onclick={() => scan("camera")}><ScanQrCode size={17} /></button>
        {:else}
          <button type="button" class="icon-btn" title="Read a QR code you snipped or copied (Win+Shift+S)" aria-label="Paste a QR code" disabled={scanning} onclick={() => scan("clipboard")}><ClipboardPaste size={15} /></button>
          <button type="button" class="icon-btn" title="Read a QR code from a picture" aria-label="Open a QR code picture" disabled={scanning} onclick={() => scan("file")}><ImageUp size={15} /></button>
        {/if}
        {#if existing?.hasTotp}
          <button type="button" class="link-btn" onclick={() => ((totpEditing = false), (totpText = ""), checkTotp(""))}>Keep</button>
        {/if}
      </div>
      {#if totpError}
        <p class="totp-note bad">{totpError}</p>
      {:else if totpInfo}
        <p class="totp-note good">
          <ShieldCheck size={12} />
          Codes{totpInfo.issuer || totpInfo.account ? ` for ${[totpInfo.issuer, totpInfo.account].filter(Boolean).join(" · ")}` : ""}:
          {totpInfo.digits} digits every {totpInfo.period} s
        </p>
      {:else if !totpText}
        {#if MOBILE}
          <p class="totp-note">Paste the key, or press <ScanQrCode size={11} /> and point the camera at the site's QR code.</p>
        {:else}
          <p class="totp-note">Paste the key, or snip the QR code (Win+Shift+S) and press <ClipboardPaste size={11} />.</p>
        {/if}
      {/if}
    {/if}
  </div>
  {/if}

  {#if spec.websites}
  <div class="field sites">
    <span>{login ? "Websites" : "Website"}</span>
    {#each urls as _, i (i)}
      <div class="row">
        <input class="input" bind:value={urls[i]} placeholder="https://example.com" spellcheck="false" onblur={() => i === 0 && nameFromSite(urls[0])} />
        {#if urls.length > 1}
          <button type="button" class="icon-btn" aria-label="Remove website" onclick={() => (urls = urls.filter((_, j) => j !== i))}><X size={14} /></button>
        {/if}
      </div>
    {/each}
    <button type="button" class="add" onclick={() => (urls = [...urls, ""])}><Plus size={13} /> Another website</button>
  </div>
  {/if}

  <!-- Filling Windows programs is MYLE's on the PC; a phone keeps the links as they are. -->
  {#if login && !MOBILE}
  <div class="field apps-field">
    <span>Windows programs <small>Its full .exe path: then Ctrl+Shift+L in it fills this login</small></span>
    {#if apps.length}
      <div class="apps">
        {#each apps as app (app.exe)}
          <span class="app-chip">
            {app.name} <code>{app.exe}</code>
            <button type="button" aria-label="Unlink {app.name}" onclick={() => (apps = apps.filter((a) => a.exe !== app.exe))}><X size={11} /></button>
          </span>
        {/each}
      </div>
    {/if}
    <div class="row">
      <input
        class="input"
        bind:value={newApp}
        placeholder="C:\Program Files\Riot Games\RiotClientUx.exe"
        spellcheck="false"
        onkeydown={(e) => e.key === "Enter" && (e.preventDefault(), addApp())}
      />
      <button type="button" class="btn small" disabled={!newApp.trim()} onclick={addApp}>Link</button>
      <button type="button" class="btn small" onclick={browseProgram}>Browse…</button>
      {#if p.windowsTarget}
        <button type="button" class="btn small" title={p.windowsTarget.path} onclick={() => ((newApp = p.windowsTarget!.path), addApp())}>Use detected program</button>
      {/if}
    </div>
    {#if programError}<p class="totp-note bad" role="alert">{programError}</p>{/if}
  </div>
  {/if}

  {#if !id && p.open.length}
    <label class="field vault">
      <span>Vault</span>
      <select class="input" bind:value={vault}>
        <option value="">Only mine</option>
        {#each p.open as space (space.id)}<option value={space.id}>{space.name} (shared)</option>{/each}
      </select>
    </label>
  {/if}

  <div class="field folder">
    <span>Folder</span>
    <FolderField bind:value={folder} />
  </div>

  <div class="field tags" class:whole={tagsAlone}>
    <span>Tags</span>
    <TagField bind:value={tags} />
  </div>

  <label class="field notes-field" class:whole={kind === "note"}>
    <span>{kind === "note" ? "Note" : "Notes"}</span>
    {#if notes === null}
      <button type="button" class="kept" onclick={showNotes}><Eye size={14} /> Show {kind === "note" ? "it" : "them"} to change {kind === "note" ? "it" : "them"}</button>
    {:else}
      <textarea class="input notes" bind:value={notes} rows={kind === "note" ? 12 : 3}></textarea>
    {/if}
  </label>

  <FieldsEditor {id} bind:fields bind:loaded saved={secrets} part="more" />

  <label class="guard">
    <LockKeyhole size={16} aria-hidden="true" />
    <span><strong>Ask that it is me</strong><small>{QUICK_UNLOCK} or your master password, each time this {spec.one} is shown, copied or filled in. Even while the vault is open.</small></span>
    <input type="checkbox" class="switch" role="switch" bind:checked={guarded} />
  </label>
  {#if (p.hasContacts || leftOut) && !vault && !existing?.vault}
    <label class="guard">
      <LifeBuoy size={16} aria-hidden="true" />
      <span><strong>Leave out of emergency access</strong><small>Your emergency contacts never see this {spec.one}, whatever happens.</small></span>
      <input type="checkbox" class="switch" role="switch" bind:checked={leftOut} />
    </label>
  {/if}
  </div>
  </div>

  <footer>
    {#if !MOBILE}<span class="keys"><kbd>Ctrl</kbd><kbd>S</kbd> saves <kbd>Esc</kbd> cancels</span>{/if}
    <button type="button" class="btn" onclick={cancel}>Cancel</button>
    <button type="submit" class="btn primary" disabled={!title.trim() || saving || totpBlocks}>{id ? "Save" : "Add to vault"}</button>
  </footer>
</form>

<style>
  /* The form scrolls between its panel's top and the buttons, which are always in sight. */
  .editor { display: flex; flex: 1; flex-direction: column; min-height: 0; container: editor / inline-size; }

  .scroll { flex: 1; display: grid; align-content: start; gap: 14px; min-height: 0; padding: clamp(14px, 2.2vw, 28px) clamp(16px, 2.6vw, 38px); overflow-y: auto; }

  /* The same readable width as the login it edits; two columns when the panel is wide enough, so the whole form shows at 1080p. */
  .scroll > * { width: min(100%, 760px); margin-inline: auto; }

  .unsaved { margin-left: 10px; padding: 2px 8px; border-radius: 999px; background: color-mix(in srgb, var(--warn) 14%, transparent); color: var(--warn); font: 600 var(--fs-xs) / 1.5 var(--font-sans); vertical-align: 2px; }

  .grid { display: grid; grid-template-columns: minmax(0, 1fr); gap: 14px; align-items: start; }

  @container editor (min-width: 600px) {
    .grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
      column-gap: 16px;
    }

    .grid.login {
      grid-template-areas:
        "name folder"
        "user password"
        "sites apps"
        "totp notes"
        "tags tags";
    }

    .login > .vault { grid-column: 1 / -1; }
    .login > .name { grid-area: name; }
    .login > .folder { grid-area: folder; }
    .login > .user { grid-area: user; }
    .login > .password { grid-area: password; }
    .login > .sites { grid-area: sites; }
    .login > .apps-field { grid-area: apps; }
    .login > .notes-field { grid-area: notes; }
    .login > .totp { grid-area: totp; }
    .login > .tags { grid-area: tags; }

    /* Anything else: its name, its own fields in twos, where it is kept, and its notes. */
    .grid:not(.login) > .name,
    .grid:not(.login) > .notes-field,
    .grid:not(.login) > .tags.whole,
    .grid:not(.login) > .sites { grid-column: 1 / -1; }
  }

  header { display: flex; align-items: center; justify-content: space-between; }

  h2 { font-size: var(--fs-xl); }

  .star.on { color: var(--warn); }

  .field { display: grid; grid-template-columns: minmax(0, 1fr); gap: 6px; }

  .field > span { color: var(--text-2); font-size: var(--fs-sm); font-weight: 600; }

  .field small { margin-left: 6px; color: var(--text-3); font-size: var(--fs-xs); font-weight: 400; }

  .user-row,
  .password-row,
  .row { display: flex; align-items: center; gap: 6px; }

  .password-row .input,
  .user-row .input,
  .row .input { flex: 1; min-width: 0; }

  .strength { min-height: 18px; }

  .mono { font-family: var(--font-mono); }

  .mono::placeholder { font-family: var(--font-sans); }

  .field .duplicate { display: flex; align-items: center; gap: 5px; margin: 0; color: var(--warn); font-size: var(--fs-sm); }

  footer .keys { display: flex; flex-wrap: wrap; align-items: center; gap: 4px; margin-right: auto; color: var(--text-3); font-size: var(--fs-sm); }

  footer .keys kbd:nth-of-type(3) { margin-left: 8px; }

  /* A phone's narrow row: the generator by its icon only. */
  :global(html.mobile) .generate { width: 40px; height: 40px; padding: 0; justify-content: center; }

  :global(html.mobile) .generate .label,
  :global(html.mobile) .user-row :global(.label) { display: none; }

  .menu { padding: 0; }

  .add { display: inline-flex; align-items: center; gap: 5px; justify-self: start; color: var(--text-3); font-size: var(--fs-sm); }

  .add:hover { color: var(--text-1); }

  .apps { display: flex; flex-wrap: wrap; gap: 6px; }

  .app-chip { display: inline-flex; align-items: center; gap: 6px; max-width: 100%; min-width: 0; padding: 3px 5px 3px 10px; border: 1px solid rgb(var(--accent-rgb) / 0.25); border-radius: 999px; background: rgb(var(--accent-rgb) / 0.1); font-size: var(--fs-sm); }

  .app-chip code { min-width: 0; overflow: hidden; color: var(--text-3); font-size: var(--fs-xs); text-overflow: ellipsis; white-space: nowrap; }

  .app-chip button { display: grid; place-items: center; width: 18px; height: 18px; flex: none; border-radius: 50%; color: var(--text-3); }

  .app-chip button:hover { background: var(--hover); color: var(--text-1); }

  .totp-set { display: flex; align-items: center; gap: 10px; min-height: var(--field-h); padding: 5px 12px; border: 1px solid color-mix(in srgb, var(--ok) 26%, transparent); border-radius: var(--radius-sm); background: color-mix(in srgb, var(--ok) 6%, transparent); color: var(--ok); font-size: var(--fs-md); }

  .totp-set > :global(svg) { flex: none; }

  .totp-set span { flex: 1; color: var(--text-2); }

  .totp-set .muted { color: var(--text-3); }

  .link-btn { color: rgb(var(--accent-soft-rgb)); font-size: var(--fs-sm); }

  .link-btn:hover { text-decoration: underline; }

  .link-btn.danger { color: var(--danger); }

  .totp-note { display: flex; align-items: center; gap: 5px; margin: 0; color: var(--text-3); font-size: var(--fs-sm); line-height: 1.35; }

  .totp-note.good { color: var(--ok); }

  .totp-note.bad { color: var(--danger); }

  .notes { height: auto; padding: 9px 12px; resize: vertical; line-height: 1.45; }

  .kept { display: flex; align-items: center; gap: 8px; min-height: var(--field-h); padding: 0 12px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); color: var(--text-2); font-size: var(--fs-md); }

  .kept:hover { color: var(--text-1); }

  .guard { display: flex; grid-column: 1 / -1; align-items: center; gap: 12px; padding: 10px 12px; border: 1px solid var(--line); border-radius: var(--radius-sm); }

  .guard > :global(svg) { flex: none; color: var(--text-3); }

  .guard span { display: grid; flex: 1; gap: 1px; min-width: 0; }

  .guard strong { font-size: var(--fs-md); }

  .guard small { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.4; }

  footer { display: flex; align-items: center; justify-content: flex-end; gap: 8px; padding: 10px 14px 12px; border-top: 1px solid var(--line); }

  @media (max-height: 1000px) {
    .scroll,
    .grid {
      gap: 10px;
    }

    .field {
      gap: 4px;
    }

    .notes-field:not(.whole) .notes {
      min-height: 58px;
      height: 58px;
    }
  }
</style>
