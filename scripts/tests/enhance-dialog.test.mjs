import assert from "node:assert/strict";
import test from "node:test";
import { createServer } from "vite";

test("the enhancement dialog can open the player while the first export is still running", async (t) => {
  const server = await createServer({ server: { middlewareMode: true }, logLevel: "error" });
  t.after(() => server.close());
  const storage = Object.getOwnPropertyDescriptor(globalThis, "localStorage");
  Object.defineProperty(globalThis, "localStorage", {
    configurable: true,
    value: { getItem: () => null },
  });
  t.after(() => {
    if (storage) Object.defineProperty(globalThis, "localStorage", storage);
    else delete globalThis.localStorage;
  });

  const { render } = await server.ssrLoadModule("svelte/server");
  const { default: EnhanceDialog } = await server.ssrLoadModule("/app/pages/subtitle-translator/EnhanceDialog.svelte");
  const props = {
    name: "Wangan Midnight",
    folder: null,
    files: { preview: null, video: null },
    notice: null,
    error: "",
    pending: false,
    skipped: 0,
    progress: { label: "Saving enhanced video…", done: 0.9, total: 2, cancelling: false },
  };
  const playerButton = (selected, ready) => {
    const { body } = render(EnhanceDialog, { props: { ...props, selected, ready } });
    const button = body.match(/<button[^>]*aria-haspopup="dialog"[^>]*>.*?<\/button>/s)?.[0];
    assert.ok(button, "player action is available while enhancement runs");
    assert.doesNotMatch(button, /\bdisabled\b/);
    return button;
  };

  assert.match(playerButton([1, 2], 0), /Open player/);
  assert.match(playerButton([1, 2], 1), /Watch enhanced episodes \(1\)/);
  assert.match(playerButton(null, 1), /Open player/);
});
