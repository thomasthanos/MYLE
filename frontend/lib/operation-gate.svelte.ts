/* A small UI-side mutex for workflows that must not overlap. The Rust side is still authoritative; this gate keeps the two pages consistent before an IPC request reaches it.
 *
 * One page can run several workflows, such as a run started here and one the backend still reports. Each holds the gate under its own key. The gate stays held until all keys are released. */
export type OperationOwner = "install-apps" | "spotify-hub" | "firmware-restart";
class OperationGate {
  owner = $state<OperationOwner | null>(null);
  /** The workflows of `owner` holding the gate. */
  keys = $state<string[]>([]);
  begin(owner: OperationOwner, key = "main"): boolean {
    if (this.owner !== null && this.owner !== owner) return false;
    this.owner = owner;
    if (!this.keys.includes(key)) this.keys = [...this.keys, key];
    return true;
  }
  end(owner: OperationOwner, key = "main") {
    if (this.owner !== owner) return;
    this.keys = this.keys.filter((held) => held !== key);
    if (this.keys.length === 0) this.owner = null;
  }
  lockedFor(owner: OperationOwner): boolean {
    return this.owner !== null && this.owner !== owner;
  }
}
export const operationGate = new OperationGate();
