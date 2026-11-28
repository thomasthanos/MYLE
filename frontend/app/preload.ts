import { getCurrentWindow } from "@tauri-apps/api/window";
import { whenShown } from "../lib/startup";

/** Run once after the splash, when the desktop window is visible and idle. */
export function schedulePreload(work: (signal: AbortSignal) => Promise<unknown>): () => void {
  const controller = new AbortController();
  const { signal } = controller;
  const view = window;
  const page = document;
  const main = getCurrentWindow();
  let cancelIdle: (() => void) | undefined;
  let started = false;

  function stopScheduling() {
    view.removeEventListener("focus", queue);
    page.removeEventListener("visibilitychange", queue);
    cancelIdle?.();
    cancelIdle = undefined;
  }

  async function runIfVisible() {
    try {
      const [visible, minimized] = await Promise.all([main.isVisible(), main.isMinimized()]);
      if (signal.aborted || started || !visible || minimized || page.visibilityState === "hidden") return;
      started = true;
      stopScheduling();
      await work(signal);
    } catch (error) {
      if (!signal.aborted) console.debug("Background preload skipped:", error);
    }
  }

  function queue() {
    if (signal.aborted || started || cancelIdle || page.visibilityState === "hidden") return;
    const run = () => {
      cancelIdle = undefined;
      void runIfVisible();
    };
    if (typeof view.requestIdleCallback === "function") {
      const id = view.requestIdleCallback(run, { timeout: 1200 });
      cancelIdle = () => view.cancelIdleCallback(id);
    } else {
      const id = setTimeout(run, 150);
      cancelIdle = () => clearTimeout(id);
    }
  }

  void whenShown().then(() => {
    if (signal.aborted) return;
    view.addEventListener("focus", queue);
    page.addEventListener("visibilitychange", queue);
    queue();
  });

  return () => {
    controller.abort();
    stopScheduling();
  };
}
