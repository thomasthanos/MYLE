import type { Change, Job, Status } from "./api";

export const uninstallStatuses: Record<Status, string> = {
  removed: "Removed",
  running: "In progress",
  cancelled: "Cancelled",
  rebootRequired: "Restart required",
  stillInstalled: "Still installed",
  verificationUnavailable: "Removal unconfirmed",
  failed: "Couldn't uninstall",
  needsSettings: "Uninstaller unavailable",
  staleEntry: "Outdated entry",
  awaitingLauncher: "Waiting for uninstall to finish",
};

const appList = new Intl.ListFormat("en", { type: "conjunction" });

export function checkUninstallLabel(status: Status | null) {
  return status === "rebootRequired" ? "Check after restart" : "Check uninstall status";
}

export function uninstallOutcomeCopy({ status, message }: Pick<Job, "status" | "message">) {
  // History may contain messages saved by an older version of MYLE.
  switch (status) {
    case "removed":
      if (message.startsWith("The Recycle Bin couldn't take this item. MYLE moved it to a local backup.")) {
        return { label: "Moved to backup", message };
      }
      break;
    case "failed": {
      const reason = message.replace(/^Could not run the uninstaller: /, "");
      if (reason.startsWith("In use by ")) {
        const apps = reason.slice("In use by ".length).split(", ");
        return { label: "Files in use", message: `Close ${appList.format(apps)}, then try uninstalling again.` };
      }
      if (reason === "Another installed app uses this folder. It was kept.") {
        return { label: "Shared folder kept", message: "Another installed app uses this folder, so MYLE stopped the uninstall and kept it." };
      }
      if (reason === "Another installed app uses this file. It was kept.") {
        return { label: "Shared file kept", message: "Another installed app uses this file, so MYLE stopped the uninstall and kept it." };
      }
      if (reason.startsWith("The folder is too large for the Recycle Bin")) {
        return { label: "Recycle Bin limit", message: reason };
      }
      break;
    }
    case "stillInstalled":
      if (message === "The selected installation still appears to be present.") {
        message = "Its uninstaller closed without removing it. Unless you cancelled it, try again with this app alone.";
      }
      break;
    case "rebootRequired":
      if (message === "Restart Windows, then verify the installation again.") {
        message = "Restart Windows to finish uninstalling, then check the result.";
      }
      break;
    case "verificationUnavailable":
      if (message === "Windows could not verify the removal. Cleanup is paused.") {
        message = "MYLE will look for leftovers once it confirms the app was removed.";
      }
      break;
    case "awaitingLauncher":
      message = message.replace(/, then choose Check again\.$/, ", then check the uninstall status here.");
      break;
  }
  return { label: uninstallStatuses[status], message };
}

export function cleanupOutcomeCopy({ status, message }: Pick<Change, "status" | "message">) {
  if (status === "failed") {
    if (message === "The Registry key changed. Preview again before removing anything."
        || message === "The Registry value changed. Scan again.") {
      return { status: "changed", message: "Run Clean leftovers again to check the current Registry entry." };
    }
    if (message === "The executable is present again or could not be checked. Scan again.") {
      return { status: "waitingForFiles", message: "MYLE couldn't confirm the executable was gone. Check the file, then run Clean leftovers again." };
    }
    if (message?.endsWith("is shared by Windows or other programs.")) {
      return { status: "protected", message: "Windows or another app may still use this Registry item. MYLE kept it." };
    }
    if (message === "The administrator cleanup could not be verified.") {
      return { status, message: "MYLE couldn't verify its administrator helper. Run Clean leftovers again to check what remains." };
    }
  }
  return { status, message };
}
