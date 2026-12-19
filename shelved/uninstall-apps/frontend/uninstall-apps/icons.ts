import { DOTNET_ICON, resolveCustomIcon } from "../install-apps/icons";
import type { InstalledApp } from "./api";

const iconRoot = "/icons/installapps/";

export function installedAppIcon(app: Pick<InstalledApp, "name" | "publisher" | "kind" | "scope">): string | undefined {
  const name = app.name.trim().toLowerCase();
  const publisher = app.publisher.trim().toLowerCase();
  const driver = app.kind === "driver";
  const desktop = app.kind === "win32" || app.kind === "msi";

  if (/^intel(?:\(r\))?(?: corporation)?$/.test(publisher) && (driver || (desktop &&
    /^intel(?:\(r\))? (?:chipset device software|management engine|serial io|me wmi provider)\b/.test(name)))) {
    return iconRoot + "Intel-Driver.svg";
  }
  if (/^realtek(?: semiconductor corp\.?)?$/.test(publisher) && (driver || (desktop &&
    /^realtek (?:usb|high definition|audio|ethernet|pcie|wireless)\b/.test(name)))) {
    return iconRoot + "Realtek-Driver.svg";
  }
  if (/^nvidia(?: corporation)?$/.test(publisher) && (driver || (desktop &&
    /^nvidia (?:app|graphics driver|hd audio driver)\b/.test(name)))) {
    return resolveCustomIcon("Custom.NvidiaApp");
  }
  if (driver && /^broadcom(?: inc\.?)?$/.test(publisher)) return iconRoot + "Broadcom-Driver.svg";
  if (driver && publisher === "xbox") return iconRoot + "Xbox-Service.svg";
  if (!desktop) return;

  if (name === "github cli" && /^github(?:,? inc\.?)?$/.test(publisher)) {
    return resolveCustomIcon("GitHub.cli");
  }
  if (name === "ffmpeg" && publisher === "gyan") {
    return resolveCustomIcon("Gyan.FFmpeg");
  }
  if (/^blancco file eraser(?: - enterprise edition)?$/.test(name) && /^blancco(?: oy ltd\.?)?$/.test(publisher)) {
    return iconRoot + "Blancco-File-Eraser.svg";
  }
  if (/^apple(?: inc\.?)?$/.test(publisher) && /^apple application support\b/.test(name)) {
    return iconRoot + "Apple-Application-Support.svg";
  }
  const microsoft = /^microsoft(?: corporation)?$/.test(publisher);
  if (name === "microsoft windows application compatibility fix database"
    && app.kind === "win32" && app.scope === "machine" && (microsoft || !publisher)) {
    return iconRoot + "Windows-Compatibility.svg";
  }
  if (!microsoft) return;

  if (/^(?:microsoft\s+)?(?:\.net|asp\.net core|windows desktop runtime)(?:\s|$)/.test(name)) return DOTNET_ICON;
  if (/^microsoft xna framework redistributable\b/.test(name)) return iconRoot + "Microsoft-XNA.svg";
  if (/^microsoft visual c\+\+\s.*\bredistributable\b/.test(name)) return resolveCustomIcon("Microsoft.VCRedist.2015+.x64");
  if (name === "microsoft gameinput") return resolveCustomIcon("Microsoft.GameInput");
  if (name === "vs_coreeditorfonts") return resolveCustomIcon("Microsoft.VisualStudio.2022.Community");
  if (/^windows (?:sdk addon|software development kit)\b/.test(name)) return iconRoot + "Windows-SDK.svg";
  if (name === "microsoft onedrive") return iconRoot + "Microsoft-OneDrive.svg";
  if (name === "xbox service") return iconRoot + "Xbox-Service.svg";
}
