// The last five minutes of every reading, as the page saw them, and what MYLE read before the page was there.
import { dashboard, type Device, type Kind } from "./api";
import { SPAN, type Point } from "./graph";

export interface Source { device: Device; metric: string }
const key = (kind: Kind, device: string, metric: string) => `${kind} ${device} ${metric}`;

export class History {
  #kept = new Map<string, Point[]>();
  #asked = new Set<string>();
  /** When the last readings came. Whatever draws a graph follows this. */
  at = $state(0);
  /** Milliseconds from one reading to the next. */
  pace = $state(1000);

  /** So long without a reading is a gap. */
  get gap(): number {
    return Math.max(3 * this.pace, 3000);
  }
  add(devices: Device[], at = performance.now()) {
    for (const { kind, id, readings } of devices) {
      for (const [metric, { value, peak, state }] of Object.entries(readings)) {
        // A core has no graph of its own.
        if (value === undefined || state || metric.startsWith("load.") || metric === "total") continue;
        this.#keep(key(kind, id, metric), [at, value, peak ?? value]);
      }
    }
    this.at = at;
  }
  #keep(name: string, point: Point) {
    const points = this.#kept.get(name), last = points?.at(-1);
    if (!points || !last) return void this.#kept.set(name, [point]);
    // The page is also told between two readings, when something else changes.
    if (point[0] - last[0] < this.pace * 0.6) return;
    points.push(point);
    while (point[0] - points[0]![0] > SPAN + this.gap) points.shift();
  }
  /** The oldest first. The first time, it asks MYLE for what was before. */
  of({ device: { kind, id }, metric }: Source): readonly Point[] {
    void this.at;
    const name = key(kind, id, metric);
    if (!this.#asked.has(name)) {
      this.#asked.add(name);
      void this.#before(name, () => dashboard.history(kind, id, metric));
    }
    return this.#kept.get(name) ?? [];
  }
  async #before(name: string, ask: () => ReturnType<typeof dashboard.history>) {
    try {
      const moments = await ask(), now = performance.now();
      const before = moments.map(([ago, mean, peak]): Point => [now - ago * 1000, mean, peak]), last = before.at(-1);
      if (!last) return;
      this.#kept.set(name, [...before, ...(this.#kept.get(name) ?? []).filter(([at]) => at - last[0] >= this.pace * 0.6)]);
      this.at = now;
    } catch {
      // The graph begins with what the page sees from now on.
    }
  }
}
