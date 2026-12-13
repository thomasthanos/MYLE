import { getCurrentWindow } from "@tauri-apps/api/window";
import { whenShown } from "../lib/startup";

/** Run once after the splash, when the desktop window is visible and idle. `afterMs` keeps heavier work out of the first moments, when the open page still loads. */
export function schedulePreload(work: (signal: AbortSignal) => Promise<unknown>, afterMs = 0): () => void {
  const controller = new AbortController();
  const { signal } = controller;
  const view = window;
  const page = document;
  const main = getCurrentWindow();
  let cancelIdle: (() => void) | undefined;
  let delay: ReturnType<typeof setTimeout> | undefined;
  let started = false;

  function stopScheduling() {
    clearTimeout(delay);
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

  function begin() {
    view.addEventListener("focus", queue);
    page.addEventListener("visibilitychange", queue);
    queue();
  }

  void whenShown().then(() => {
    if (signal.aborted) return;
    if (afterMs) delay = setTimeout(begin, afterMs);
    else begin();
  });

  return () => {
    controller.abort();
    stopScheduling();
  };
}
