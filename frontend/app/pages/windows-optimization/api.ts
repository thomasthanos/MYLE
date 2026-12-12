import { invoke } from "@tauri-apps/api/core";
export type FirmwareType = "uefi" | "legacyBios" | "unknown";
export type FirmwareRestartResult =
  | "scheduled"
  | "cancelled"
  | "needsAdmin"
  | "unsupported";
export interface FirmwareRestartState {
  firmwareType: FirmwareType;
  available: boolean;
  blockedReason: string | null;
  active: boolean;
}
export interface FirmwareRestartOutcome {
  result: FirmwareRestartResult;
  note: string | null;
}
export interface WindowsOptimizationSnapshot {
  firmwareRestart: FirmwareRestartState;
}
export const windowsOptimizationApi = {
  getState: () =>
    invoke<WindowsOptimizationSnapshot>("windows_optimization_get_state"),
  restartToFirmware: () =>
    invoke<FirmwareRestartOutcome>("windows_optimization_restart_to_firmware"),
};
