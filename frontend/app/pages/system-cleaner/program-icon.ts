// The icon of a program that is known only by a name someone else wrote: "Discord logs", "GoogleChromeAutoLaunch", "Steam".
import { bundledIconUrl } from "../install-apps/icons";

/** The files in public/icons/installapps whose name is the program's. Left out: names that are everyday words (Go, Rust, Everything). */
export const ICON_FILES = `7-Zip Adobe-Acrobat-Reader AltServer AnyDesk Audacity Battle-net BetterDiscord Bitwarden BleachBit Blender Brave CPU-Z ChatGPT Claude CrystalDiskInfo
CrystalDiskMark Discord Discord-Canary Discord-PTB Docker-Desktop Driver-Booster Dropbox EA-app Epic-Games-Launcher FFmpeg Fan-Control Firefox Free-Download-Manager GIMP GOG-Galaxy GPU-Z Git
GitHub-CLI GitHub-Copilot GitHub-Desktop Google-Chrome Google-Drive HWMonitor HWiNFO HandBrake Inkscape JetBrains-Toolbox KeePassXC Krita LibreOffice LibreWolf MPC-HC MSI-Afterburner
Malwarebytes Microsoft-Edge Microsoft-OneDrive Microsoft-Outlook Microsoft-Teams Minecraft-Launcher NanaZip NordPass Notepad-Plus-Plus Notion OBS-Studio Obsidian OpenSCAD Opera Opera-GX
Playnite Postman PowerToys Proton-VPN Revo-Uninstaller Roblox Rufus ShareX Signal Slack Spotify Steam Stremio SumatraPDF TeamSpeak TeamViewer Telegram Thunderbird Tor-Browser Ubisoft-Connect
VLC-media-player Vencord VeraCrypt Viber Visual-Studio-Code Visual-Studio Vivaldi Vortex WinRAR WireGuard Wireshark Zen-Browser Zoom foobar2000 qBittorrent`.split(/\s+/);
/** Programs people know by another name than the file's. */
const ALSO: Record<string, string> = { npm: "Node-js-LTS", pip: "Python-3-14", chrome: "Google-Chrome", "ms edge": "Microsoft-Edge", "one drive": "Microsoft-OneDrive", teams: "Microsoft-Teams" };

/** "GoogleChromeAutoLaunch_1A2B" and "Google-Chrome" both start with "google chrome". */
const words = (name: string) => name.replace(/(\p{Ll})(\p{Lu})/gu, "$1 $2").toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean).join(" ");
// The longest first: "Discord PTB" is not Discord.
const KNOWN: [string, string][] = [...ICON_FILES.map((file): [string, string] => [words(file), file]), ...Object.entries(ALSO)].sort((a, b) => b[0].length - a[0].length);

export function programIcon(...names: (string | null | undefined)[]): string | null {
  for (const name of names) {
    const spelled = `${words(name ?? "")} `;
    const file = KNOWN.find(([known]) => spelled.startsWith(`${known} `))?.[1];
    if (file) return bundledIconUrl(`/icons/installapps/${file}.svg`);
  }
  return null;
}
