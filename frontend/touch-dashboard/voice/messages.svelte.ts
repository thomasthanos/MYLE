// Who writes to you. MYLE keeps the last few in its memory, and this page until it closes; nobody writes them down.
import { invoke } from "@tauri-apps/api/core";
import { errorMessage } from "../../lib/errors";
import { channel } from "../../lib/ipc";
import type { Inbox, Message } from "./model";

/** So long a new one stands in the bar. */
const NEW_FOR = 8000;

export class Messages {
  inbox = $state.raw<Inbox>({ standing: "waiting", list: [] });
  /** The one that has just come. */
  fresh = $state.raw<Message | null>(null);
  #last = "";
  #timer: ReturnType<typeof setTimeout> | undefined;
  #problem: (text: string) => void;
  constructor(problem: (text: string) => void) {
    this.#problem = problem;
  }
  start() {
    void this.#do("touch_dashboard_messages", { messages: channel((inbox: Inbox) => this.#tell(inbox)) });
  }
  /** Discord asks you, in its own window. */
  ask = () => this.#do("touch_dashboard_read_messages");
  #tell(inbox: Inbox) {
    this.inbox = inbox;
    const [newest] = inbox.list, left = newest ? newest.at + NEW_FOR - Date.now() : 0;
    if (!newest) this.#seen();
    // What came while nobody looked is on the list, and not news any more.
    else if (newest.id !== this.#last && left > 0) {
      clearTimeout(this.#timer);
      this.fresh = newest;
      this.#timer = setTimeout(() => this.#seen(), Math.min(left, NEW_FOR));
    } else if (this.fresh) this.fresh = inbox.list.find(({ id }) => id === this.fresh?.id) ?? null;
    this.#last = newest?.id ?? "";
  }
  #seen() {
    clearTimeout(this.#timer);
    this.fresh = null;
  }
  async #do(command: string, given: Record<string, unknown> = {}) {
    try {
      await invoke(command, given);
    } catch (error) {
      this.#problem(errorMessage(error));
    }
  }
}
