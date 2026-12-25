// The main window loads hidden behind the splash and opens once it has drawn. What its first look doesn't need (winget, pictures of other pages, network checks) waits until it is open, so the open itself stays quick.
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
/** Opens anyway if the hand-over never says so (a broken splash, a reload). */
const GIVE_UP_MS = 15_000;
let opened: Promise<void> | null = null;
let shown: Promise<void> | null = null;
/** Hidden webviews can suspend animation frames while they wait to be shown. */
export function afterPaint(work: () => void) {
  let finished = false;
  function finish() {
    if (finished) return;
    finished = true;
    clearTimeout(fallback);
    work();
  }
  const fallback = setTimeout(finish, 180);
  requestAnimationFrame(() => {
    if (!finished) requestAnimationFrame(finish);
  });
}
/** Tells the backend the main page has drawn: the window can open. */
export function mainReady() {
  if (!isTauri()) return;
  afterPaint(() => void invoke("main_ready").catch(() => {}));
}
/** The window covers the splash now, which can go. */
export function mainEntered() {
  if (isTauri()) void invoke("main_entered").catch(() => {});
}
/** Resolves once the main window is open and has painted (or is in the tray, started at sign-in): what can wait does not hold up its first frame. */
export function whenShown(): Promise<void> {
  if (!isTauri()) return Promise.resolve();
  shown ??= whenOpened().then(() => new Promise<void>((resolve) => afterPaint(resolve)));
  return shown;
}
/** Resolves the moment the main window opens, still empty. */
export function whenOpened(): Promise<void> {
  if (!isTauri()) return Promise.resolve();
  opened ??= new Promise<void>((resolve) => {
    let settled = false;
    let unlisten: (() => void) | undefined;
    const finish = () => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      unlisten?.();
      unlisten = undefined;
      resolve();
    };
    const timer = setTimeout(finish, GIVE_UP_MS);
    void listen("myle-shown", finish).then((stop) => {
      // The window may have opened before registering its listener completed.
      if (settled) stop();
      else unlisten = stop;
    }, () => {});
    void getCurrentWindow().isVisible().then((visible) => visible && finish(), () => {});
  });
  return opened;
}
