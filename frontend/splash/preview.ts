// Development only: the start-up window in a browser, without Rust. `npx vite`, then /splash.html?demo (a plain start), =slow (one that takes long), =update (an update comes down) or =updated. In the app itself, debug builds take MYLE_UPDATER_DEMO.
import type { UpdateState } from "../lib/update-text";
import { updater } from "../lib/updater.svelte";
const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));
export async function preview(mode: string, reach: (stage: number) => void) {
  const set = (change: Partial<UpdateState>) => (updater.state = { ...updater.state, ...change });
  set({ current: "13.3.0", justUpdated: mode === "updated" });
  const pace = mode === "slow" ? 3000 : 250;
  void (async () => {
    for (const stage of [1, 2, 3, 4]) {
      await sleep(pace);
      reach(stage);
    }
  })();
  if (mode !== "update") return;
  await sleep(600);
  const total = 13_606_875;
  set({ step: "downloading", release: { version: "13.4.0", size: total } });
  for (let downloaded = 0; downloaded < total; ) {
    await sleep(100);
    // An uneven connection, so the speed has something to say.
    downloaded = Math.min(total, downloaded + 90_000 + Math.random() * 260_000);
    updater.progress = { downloaded, total, perSecond: 2_100_000 };
  }
  for (const [step, ms] of [["verifying", 800], ["authorizing", 1200], ["installing", 1600], ["restarting", 1200]] as const) {
    set({ step });
    await sleep(ms);
  }
}
