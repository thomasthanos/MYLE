// The question before MYLE closes or restarts while it is still working (backend/src/leaving.rs).
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export interface Leaving {
  why: "close" | "update";
  /** What is still running, in words. */
  work: string[];
}

class LeavingState {
  question = $state.raw<Leaving | null>(null);
  /** Hears the question from now on; the answer to stop hearing it. */
  start(): () => void {
    if (!isTauri()) return () => {};
    const stop = listen<Leaving>("myle-leaving", ({ payload }) => (this.question = payload));
    return () => void stop.then((off) => off()).catch(() => {});
  }
  /** It is on screen: Windows' own box need not ask instead. */
  shown = () => void invoke("leaving_shown").catch(() => {});
  answer(answer: "stay" | "whenDone" | "now") {
    this.question = null;
    void invoke("leaving_answer", { answer }).catch(() => {});
  }
}
export const leaving = new LeavingState();
