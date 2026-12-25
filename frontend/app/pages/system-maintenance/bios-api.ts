import { invoke } from "@tauri-apps/api/core";
type FirmwareType = "uefi" | "legacyBios" | "unknown";
type FirmwareRestartResult =
  | "scheduled"
  | "cancelled"
  | "needsAdmin"
  | "unsupported";
export interface FirmwareRestartSnapshot {
  firmwareType: FirmwareType;
  available: boolean;
  blockedReason: string | null;
  active: boolean;
}
export interface FirmwareRestartOutcome {
  result: FirmwareRestartResult;
  note: string | null;
}
export const biosApi = {
  getState: () => invoke<FirmwareRestartSnapshot>("firmware_restart_get_state"),
  restart: () => invoke<FirmwareRestartOutcome>("firmware_restart_run"),
};
