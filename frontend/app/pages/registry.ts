// Every page of the app. Add an entry here and it shows up in the sidebar.
import type { Component } from "svelte";
import IconInstallApps from "../../lib/icons/IconInstallApps.svelte";
import IconSpotifyHub from "../../lib/icons/IconSpotifyHub.svelte";
import IconGameSaves from "../../lib/icons/IconGameSaves.svelte";
import IconProjectBackups from "../../lib/icons/IconProjectBackups.svelte";
import IconGithubReleases from "../../lib/icons/IconGithubReleases.svelte";
import IconSubtitleTranslator from "../../lib/icons/IconSubtitleTranslator.svelte";
import IconTouchDashboard from "../../lib/icons/IconTouchDashboard.svelte";
import IconSteamHelper from "../../lib/icons/IconSteamHelper.svelte";
import IconSteamAutomation from "../../lib/icons/IconSteamAutomation.svelte";
import IconCreativeHub from "../../lib/icons/IconCreativeHub.svelte";
import IconSystemCleaner from "../../lib/icons/IconSystemCleaner.svelte";
import IconSystemMaint from "../../lib/icons/IconSystemMaint.svelte";
import IconAutoClicker from "../../lib/icons/IconAutoClicker.svelte";
import IconPasswords from "../../lib/icons/IconPasswords.svelte";
import IconSettings from "../../lib/icons/IconSettings.svelte";
import type { SkeletonShape } from "../../lib/components/Skeleton.svelte";
import type { NavGroup } from "../../lib/sidebar";
/** A page's component, loaded the first time it is needed. */
type PageModule = () => Promise<{ default: Component }>;
export interface PageDef {
  id: string;
  label: string;
  description: string;
  icon: Component;
  group: NavGroup;
  /** Loaded on demand, then cached. The sidebar may prefetch a page when it is hovered or focused. */
  load?: PageModule;
  /** Its shape while it loads (lib/components/Skeleton.svelte). */
  outline: SkeletonShape;
  /** Fills the window's height and scrolls inside itself (a list beside its details), instead of the whole page scrolling. */
  fill?: boolean;
  /** Only for the app's owner (see backend/src/account/owner.rs): hidden from everyone else, and the backend refuses its commands. */
  ownerOnly?: boolean;
  /** Extra tools can opt out to preserve the established Ctrl+number mappings. */
  numbered?: boolean;
}
// The sidebar shows them in this order, group by group: what you install, what you keep, the PC itself, then the owner's tools. Install Apps comes first: it is the page the app opens on.
const defs = [
  { id: "install-apps", label: "Install & Update Apps", group: "apps", icon: IconInstallApps,
    outline: "cards", load: () => import("./install-apps/InstallApps.svelte"),
    description: "Install, update and keep track of your apps." },
  { id: "creative-hub", label: "Creative Suite", group: "apps", icon: IconCreativeHub,
    outline: "cards", load: () => import("./creative-hub/CreativeHub.svelte"),
    description: "Adobe, Clip Studio Paint and Office, set up in one click." },
  { id: "spotify-hub", label: "Spotify Hub", group: "apps", icon: IconSpotifyHub,
    outline: "settings", load: () => import("./spotify-hub/SpotifyHub.svelte"),
    description: "Customize Spotify with Spicetify, or return it to stock." },
  { id: "auto-clicker", label: "Auto Clicker & Macros", group: "apps", icon: IconAutoClicker,
    outline: "panes", load: () => import("./auto-clicker/AutoClicker.svelte"),
    description: "Repeat clicks or run a sequence of points, with F6 to start and stop." },
  { id: "steam-helper", label: "Steam Game Helper", group: "apps", icon: IconSteamHelper,
    outline: "cards", load: () => import("./steam-helper/SteamHelper.svelte"),
    description: "Free games, this week's picks and the best deals on Steam." },
  { id: "password-manager", label: "Password Manager", group: "data", icon: IconPasswords, fill: true,
    outline: "panes", load: () => import("./password-manager/PasswordManager.svelte"),
    description: "Your logins, cards and notes, encrypted on this PC before they are saved or synced." },
  { id: "game-saves", label: "Game Saves", group: "data", icon: IconGameSaves,
    outline: "list", load: () => import("./game-saves/GameSaves.svelte"),
    description: "Back up your game progress and restore it when you need." },
  { id: "system-cleaner", label: "System Cleaner", group: "system", icon: IconSystemCleaner, fill: true,
    outline: "cards", load: () => import("./system-cleaner/SystemCleaner.svelte"),
    description: "Clean temporary files, manage software leftovers and see what fills your drives." },
  { id: "system-maintenance", label: "System Maintenance", group: "system", icon: IconSystemMaint,
    fill: true, outline: "settings", load: () => import("./system-maintenance/SystemMaintenance.svelte"),
    description: "Repair connections, check system files, restart to BIOS / UEFI, sign in automatically." },
  { id: "project-backups", label: "Project Backups", group: "owner", icon: IconProjectBackups, ownerOnly: true,
    outline: "list", load: () => import("./project-backups/ProjectBackups.svelte"),
    description: "Zip your projects into Google Drive or Dropbox, checked before they are kept." },
  { id: "github-releases", label: "GitHub Releases", group: "owner", icon: IconGithubReleases, ownerOnly: true, fill: true,
    outline: "panes", load: () => import("./github-releases/GithubReleases.svelte"),
    description: "Commit, build and release your projects to GitHub." },
  { id: "steam-automation", label: "Steam Automation", group: "owner", icon: IconSteamAutomation, ownerOnly: true, fill: true,
    outline: "cards", load: () => import("./steam-automation/SteamAutomation.svelte"),
    description: "Your Steam library, card farming, idling, achievements and inventory, in one place." },
  { id: "subtitle-translator", label: "AI Subtitle Translator", group: "owner", icon: IconSubtitleTranslator, ownerOnly: true, numbered: false,
    outline: "panes", load: () => import("./subtitle-translator/SubtitleTranslator.svelte"),
    description: "Greek subtitles for any video, with one button." },
  { id: "touch-dashboard", label: "Touch Dashboard", group: "owner", icon: IconTouchDashboard, ownerOnly: true,
    outline: "settings", load: () => import("./touch-dashboard/TouchDashboard.svelte"),
    description: "Your PC at a glance on a small touch screen, while you play." },
  { id: "settings", label: "Settings", group: "bottom", icon: IconSettings,
    outline: "board", load: () => import("./settings/Settings.svelte"),
    description: "Your account, how MYLE looks and starts, and its updates." },
] as const satisfies readonly PageDef[];
export type PageId = (typeof defs)[number]["id"];
export const pages: readonly (PageDef & { id: PageId })[] = defs;
