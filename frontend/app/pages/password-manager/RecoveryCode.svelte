<script lang="ts">
  /* The recovery code, shown once: it can be copied, saved as a file or printed. */
  import Check from "@lucide/svelte/icons/check";
  import Copy from "@lucide/svelte/icons/copy";
  import FileDown from "@lucide/svelte/icons/file-down";
  import Printer from "@lucide/svelte/icons/printer";
  import Share from "@lucide/svelte/icons/share";
  import { errorMessage } from "../../../lib/errors";
  import { DEVICE, MOBILE } from "../../../lib/platform";
  import { toast } from "../../../lib/toast.svelte";
  import { passwordsApi as api } from "./api";
  import { passwords as p } from "./state.svelte";

  let { code, saved = $bindable(false) }: { code: string; saved?: boolean } = $props();
  let saving = $state(false);

  async function save() {
    saving = true;
    try {
      if (await api.recoverySave(code)) toast.success(MOBILE ? "Recovery code shared." : "Recovery code saved. Keep the file away from this PC.");
    } catch (error) {
      toast.error(errorMessage(error));
    } finally {
      saving = false;
    }
  }

  /** The sheet alone, in a page of its own: nothing else of the window goes to the printer. */
  function print() {
    const frame = document.createElement("iframe");
    frame.setAttribute("aria-hidden", "true");
    frame.style.cssText = "position:fixed;width:0;height:0;border:0;visibility:hidden";
    document.body.append(frame);
    const page = frame.contentDocument!;
    const add = (tag: string, text: string, css: string) => {
      const element = page.createElement(tag);
      element.textContent = text;
      element.style.cssText = css;
      page.body.append(element);
    };
    page.body.style.cssText = "margin:18mm;color:#000;background:#fff;font:14px/1.5 'Segoe UI',sans-serif";
    add("h1", "MYLE Password Manager: recovery code", "margin:0 0 6mm;font-size:20px");
    add("p", code, "margin:0 0 8mm;padding:6mm;border:1px solid #000;border-radius:3mm;font:600 18px/1.7 Consolas,monospace;overflow-wrap:anywhere");
    add("p", "If you forget your master password, this code opens your vault and lets you set a new one. Keep it somewhere safe: anyone who has it and your vault can read your passwords.", "margin:0 0 4mm");
    add("p", `Printed on ${new Date().toLocaleDateString(undefined, { dateStyle: "long" })}`, "margin:0;color:#444");
    const done = () => frame.remove();
    frame.contentWindow!.addEventListener("afterprint", done, { once: true });
    frame.contentWindow!.print();
    // Some printers' dialogs never say they closed.
    setTimeout(done, 120_000);
  }
</script>

<div class="recovery">
  <div class="code selectable" data-sensitive>{code}</div>
  <div class="actions">
    <button type="button" class="btn" onclick={() => p.copyText(code)}>{#if p.copied === "text"}<Check size={14} /> Copied{:else}<Copy size={14} /> Copy{/if}</button>
    <button type="button" class="btn" disabled={saving} onclick={save}>{#if MOBILE}<Share size={14} /> Share…{:else}<FileDown size={14} /> Save as file…{/if}</button>
    {#if !MOBILE}<button type="button" class="btn" onclick={print}><Printer size={14} /> Print…</button>{/if}
  </div>
  <label class="saved"><input type="checkbox" class="check" bind:checked={saved} /> I have it somewhere safe, away from this {DEVICE}.</label>
</div>

<style>
  .recovery { display: grid; gap: 12px; }

  .code { padding: 14px 16px; border: 1px dashed color-mix(in srgb, var(--warn) 45%, transparent); border-radius: var(--radius-md); background: var(--well); color: var(--text-1); font: 600 14.5px/1.75 var(--font-mono); letter-spacing: 0.03em; text-align: center; overflow-wrap: anywhere; }

  .actions { display: flex; flex-wrap: wrap; justify-content: center; gap: 8px; }

  .saved { display: flex; align-items: center; gap: 10px; font-size: var(--fs-md); }
</style>
