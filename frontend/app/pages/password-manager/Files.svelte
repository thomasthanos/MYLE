<script lang="ts">
  /* The files on an entry: adding one, showing a picture, saving one out, taking one off. What is in them is encrypted before it is kept, here and in the account. */
  import File from "@lucide/svelte/icons/file";
  import FileImage from "@lucide/svelte/icons/file-image";
  import FileKey from "@lucide/svelte/icons/file-key";
  import FileText from "@lucide/svelte/icons/file-text";
  import Download from "@lucide/svelte/icons/download";
  import Eye from "@lucide/svelte/icons/eye";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Paperclip from "@lucide/svelte/icons/paperclip";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import { confirm } from "../../../lib/confirm.svelte";
  import { formatBytes } from "../../../lib/format";
  import { DEVICE, MOBILE } from "../../../lib/platform";
  import { toast } from "../../../lib/toast.svelte";
  import { passwordsApi as api, type FileInfo, type FilePlace, type Picture } from "./api";
  import { FILE_MOST, canShow, kindOfFile, placeNote } from "./files";
  import { passwords as p, sayError } from "./state.svelte";

  /** `fixed`: in a shared vault the user may only look at. */
  let { id, files, fixed = false }: { id: string; files: FileInfo[]; fixed?: boolean } = $props();

  const icons = { picture: FileImage, text: FileText, key: FileKey, other: File };
  let input = $state<HTMLInputElement>();
  /** What is being done, and to which: "add", or a file's id. */
  let busy = $state<string | null>(null);
  let places = $state<FilePlace[]>([]);
  let picture = $state<Picture | null>(null);

  // Asked again whenever the files change, and after each sync.
  $effect(() => {
    void files;
    void p.sync;
    if (files.length) void api.filePlaces(id).then((list) => (places = list), () => {});
  });
  $effect(() => {
    if (p.status !== "unlocked") picture = null;
  });

  async function run(what: string, work: () => Promise<void>) {
    if (busy) return;
    busy = what;
    try {
      await work();
    } catch (error) {
      sayError(error);
    } finally {
      busy = null;
    }
  }

  const read = (file: globalThis.File) => new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).replace(/^[^,]*,/, ""));
    reader.onerror = () => reject(new Error("That file could not be read."));
    reader.readAsDataURL(file);
  });

  function add(event: Event & { currentTarget: HTMLInputElement }) {
    const chosen = [...(event.currentTarget.files ?? [])];
    event.currentTarget.value = "";
    void run("add", async () => {
      for (const file of chosen) {
        if (file.size > FILE_MOST) {
          toast.error({ title: `“${file.name}” is too large`, detail: "A file can be up to 10 MB." });
          continue;
        }
        await api.fileAdd(id, file.name, await read(file));
      }
      await p.refresh();
      void p.syncNow();
    });
  }

  const show = (file: FileInfo) => run(file.id, async () => {
    picture = await api.fileShow(id, file.id);
  });
  const save = (file: FileInfo) => run(file.id, async () => {
    const path = await api.fileSave(id, file.id);
    if (path && !MOBILE) toast.success({ title: "Saved, readable by anyone who opens it", detail: path });
  });

  async function remove(file: FileInfo) {
    const sure = await confirm({ title: `Take “${file.name}” off for good?`, message: "It goes from every device and from your account. Unlike an entry, a file does not wait in Recently deleted.", confirmLabel: "Delete it", danger: true });
    if (sure) await run(file.id, async () => {
      await api.fileRemove(id, file.id);
      await p.refresh();
      void p.syncNow();
    });
  }
</script>

<section aria-label="Files">
  {#if files.length}
    <h3><Paperclip size={13} aria-hidden="true" /> Files</h3>
    {#each files as file (file.id)}
      {@const Icon = icons[kindOfFile(file.name)]}
      {@const note = placeNote(places.find((place) => place.id === file.id), p.sync.kind, DEVICE)}
      <div class="file">
        <Icon size={18} strokeWidth={1.7} aria-hidden="true" />
        <span class="text"><strong title={file.name}>{file.name}</strong><small>{formatBytes(file.size)}{#if note}{" · "}<span class:warn={note.warn} title={note.title}>{note.text}</span>{/if}</small></span>
        {#if busy === file.id}<LoaderCircle size={15} class="spin" />{/if}
        {#if canShow(file.name)}<button class="icon-btn" title="Show" aria-label="Show {file.name}" disabled={!!busy} onclick={() => show(file)}><Eye size={15} /></button>{/if}
        <button class="icon-btn" title={MOBILE ? "Share or save" : "Save as…"} aria-label="Save {file.name}" disabled={!!busy} onclick={() => save(file)}><Download size={15} /></button>
        {#if !fixed}<button class="icon-btn" title="Delete" aria-label="Delete {file.name}" disabled={!!busy} onclick={() => remove(file)}><Trash2 size={15} /></button>{/if}
      </div>
    {/each}
  {/if}
  {#if !fixed}
    <button class="add" disabled={!!busy} onclick={() => input?.click()}>
      {#if busy === "add"}<LoaderCircle size={14} class="spin" /> Encrypting…{:else}<Paperclip size={14} /> Add a file{/if}
    </button>
    <input bind:this={input} type="file" multiple hidden onchange={add} />
  {/if}
</section>
{#if picture}
  <Dialog title={picture.name} icon={FileImage} width={760} onclose={() => (picture = null)}>
    <img src={picture.source} alt={picture.name} data-sensitive />
  </Dialog>
{/if}

<style>
  section { display: grid; gap: 4px; }

  h3 { display: flex; align-items: center; gap: 6px; margin: 0 0 2px; color: var(--text-2); font-size: var(--entry-label, 13px); font-weight: 600; }

  .file { display: flex; align-items: center; gap: 10px; min-height: 44px; padding: 4px 4px 4px 12px; border: 1px solid rgb(255 255 255 / 0.06); border-radius: var(--radius-sm); background: rgb(0 0 0 / 0.14); }

  .file > :global(svg) { flex: none; color: var(--text-3); }

  .text { display: grid; flex: 1; min-width: 0; }

  .text strong { overflow: hidden; font-size: var(--entry-value, 15px); font-weight: 600; text-overflow: ellipsis; white-space: nowrap; }

  .text small { color: var(--text-3); font-size: var(--entry-label, 13px); }

  .warn { color: var(--warn); }

  .add { display: inline-flex; align-items: center; gap: 6px; justify-self: start; min-height: 28px; color: var(--text-3); font-size: var(--entry-label, 13px); }

  .add:hover { color: var(--text-1); }

  img { display: block; max-width: 100%; max-height: min(70vh, 900px); margin: 0 auto; border-radius: var(--radius-sm); object-fit: contain; }
</style>
