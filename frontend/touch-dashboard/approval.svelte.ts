// What Windows tells administrators only, some temperatures and the fans, comes through MYLE Sensors after one approval
// (backend/src/touch_dashboard/sensors.rs). How it stands with that, the processor's temperature itself says.
import { errorMessage } from "../lib/errors";
import { dashboard, type Device } from "./api";
import { withheld } from "./readings";

/** The reading follows within a second or two. */
const FOLLOWS = 3000;

export class Approval {
  /** Windows is asking, on another screen. */
  asking = $state(false);
  /** Why it did not work the last time. */
  problem = $state("");
  /** Chosen just now. */
  #chosen = $state<boolean>();
  #timer: ReturnType<typeof setTimeout> | undefined;
  readonly #devices: () => Device[];
  constructor(devices: () => Device[]) {
    this.#devices = devices;
  }
  /** Why it is not there. Without a reason it is, or will be in a moment. */
  readonly why = $derived.by(() => withheld(this.#devices()));
  readonly on = $derived.by(() => this.#chosen ?? this.why !== "turnedOff");

  approve = async () => {
    if (this.asking) return;
    this.asking = true;
    await this.#attempt(dashboard.approve);
    // Approved, and not here yet: meanwhile there is nothing to be pressed again.
    for (let waited = 0; !this.problem && this.why === "needsApproval" && waited < FOLLOWS; waited += 100) await new Promise((next) => setTimeout(next, 100));
    this.asking = false;
  };
  use = async (on: boolean) => {
    clearTimeout(this.#timer);
    this.#chosen = on;
    await this.#attempt(() => dashboard.useTemperatures(on));
    this.#timer = setTimeout(() => { this.#chosen = undefined; }, FOLLOWS);
  };
  async #attempt(what: () => Promise<void>) {
    this.problem = "";
    try {
      await what();
    } catch (error) {
      this.problem = errorMessage(error);
    }
  }
}
