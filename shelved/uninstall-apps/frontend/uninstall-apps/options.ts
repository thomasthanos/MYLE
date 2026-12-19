import { readFlag, writeFlag } from "../../../lib/storage";

/** The confirmation dialog's two choices, remembered between uninstalls. */
export interface UninstallOptions { restorePoint: boolean; autoCleanup: boolean }

export function savedUninstallOptions(): UninstallOptions {
  return {
    restorePoint: readFlag("myle.uninstall.restorePoint", false),
    autoCleanup: readFlag("myle.uninstall.autoClean", true),
  };
}

export function rememberUninstallOptions(options: UninstallOptions) {
  writeFlag("myle.uninstall.restorePoint", options.restorePoint);
  writeFlag("myle.uninstall.autoClean", options.autoCleanup);
}
