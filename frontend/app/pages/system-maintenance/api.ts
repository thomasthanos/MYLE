// Typed bridge to the maintenance commands in backend/src/maintenance/.
import { invoke } from "@tauri-apps/api/core";
import { channel } from "../../../lib/ipc";
export type SectionId = "quick" | "repair" | "setup";
export interface MaintenanceAction {
  id: string;
  /** On the button. */
  label: string;
  /** In messages: "SFC finished." */
  name: string;
  /** Actions with the same menu share one button that opens it. */
  menu: string | null;
  cancellable: boolean;
  /** Shown before starting; null runs straight away. */
  confirm: string | null;
  /** Shown before stopping a run in progress. */
  cancelConfirm: string | null;
}
export interface MaintenanceCard {
  id: string;
  section: SectionId;
  title: string;
  /** A few words under the title; the description is the tooltip. */
  summary: string;
  description: string;
  icon: string;
  /** Windows always asks for administrator approval. */
  admin: boolean;
  /** The summary is a warning, and the confirmation a dangerous one. */
  caution: boolean;
  /** Its output goes to the output panel. */
  console: boolean;
  actions: MaintenanceAction[];
}
export type TaskEvent =
  /** The UAC prompt is on screen; nothing is running yet. */
  | { event: "waiting" }
  | { event: "started" }
  | { event: "line"; data: { text: string; replace: boolean } };
export type TaskOutcome =
  | { result: "done"; note: string | null }
  | { result: "rebootRequired" }
  | { result: "cancelled" }
  | { result: "needsAdmin" };
export const maintenanceApi = {
  cards: () => invoke<MaintenanceCard[]>("maintenance_cards"),
  run: (id: string, onEvent: (e: TaskEvent) => void) =>
    invoke<TaskOutcome>("maintenance_run", { id, onEvent: channel(onEvent) }),
  cancel: (id: string) => invoke<void>("maintenance_cancel", { id }),
  /** The action the backend still has running, if the page was reloaded. */
  running: () => invoke<string | null>("maintenance_running"),
};
