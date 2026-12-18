type Work = (signal: AbortSignal) => Promise<unknown>;
type Schedule = (work: Work) => () => void;

/** One idle lane. Repeated requests for a page share the same work. */
export class WarmUp {
  #pending = new Map<string, { priority: number; work: Work }>();
  #completed = new Set<string>();
  #active: { key: string; abort: AbortController } | undefined;
  #cancelIdle: (() => void) | undefined;
  #closed = false;
  readonly #schedule: Schedule;

  constructor(schedule: Schedule) {
    this.#schedule = schedule;
  }

  enqueue(key: string, priority: number, work: Work) {
    if (this.#closed || this.#completed.has(key)
        || (this.#active?.key === key && !this.#active.abort.signal.aborted)) return;
    this.#pending.set(key, { priority, work });
    this.#next();
  }

  remove(key: string) {
    this.#pending.delete(key);
    this.#completed.delete(key);
    if (this.#active?.key === key) this.#active.abort.abort();
  }

  close() {
    this.#closed = true;
    this.#pending.clear();
    this.#cancelIdle?.();
    this.#active?.abort.abort();
  }

  #next() {
    if (this.#closed || this.#cancelIdle || this.#active || !this.#pending.size) return;
    this.#cancelIdle = this.#schedule(async () => {
      this.#cancelIdle = undefined;
      const next = [...this.#pending].sort((a, b) => a[1].priority - b[1].priority)[0];
      if (!next || this.#closed) return;
      const [key, { work }] = next;
      this.#pending.delete(key);
      const abort = new AbortController();
      this.#active = { key, abort };
      try {
        await work(abort.signal);
        if (!abort.signal.aborted) this.#completed.add(key);
      } catch {
        // Navigation can retry a failed preload.
      } finally {
        this.#active = undefined;
        this.#next();
      }
    });
  }
}
