// The sidebar's order, groups, shortcuts and keyboard moves, kept apart from the components so they can be tested on their own (scripts/tests).
export type NavGroup = "apps" | "data" | "system" | "owner" | "bottom";
/** The groups of the upper list, in order. "bottom" (Settings) is pinned below. */
export const TOP_GROUPS: readonly NavGroup[] = ["apps", "data", "system", "owner"];
export const GROUP_LABELS: Record<NavGroup, string> = { apps: "Apps & Tools", data: "Your Data", system: "System", owner: "Owner Tools", bottom: "App" };
export interface NavEntry { id: string; group: NavGroup; numbered?: boolean }
export interface NavSection<T extends NavEntry> { group: NavGroup; pages: T[] }
/** Access rules shared by navigation, page loading, and hover prefetch. */
export function canOpen(page: { id: string; ownerOnly?: boolean }, owner: boolean, showDiscordQuests: boolean): boolean {
  return (!page.ownerOnly || owner) && (page.id !== "discord-quests" || showDiscordQuests);
}
/* The upper list's groups, each with its pages in registry order; empty groups (the owner's, for everyone else) are left out. */
export function sections<T extends NavEntry>(pages: readonly T[]): NavSection<T>[] {
  return TOP_GROUPS.map((group) => ({ group, pages: pages.filter((page) => page.group === group) })).filter((section) => section.pages.length > 0);
}
/* Ctrl+1 … Ctrl+9, then Ctrl+0, follow the general tools' order (apps, data, system). Owner tools use Ctrl+Shift+1..3. Ctrl+. opens Settings; Ctrl+, remains an alias. */
export const SETTINGS_SHORTCUT = "Ctrl+.";
export const SIDEBAR_SHORTCUT = "Ctrl+B";
export function shortcutOf<T extends NavEntry>(pages: readonly T[], id: string): string | null {
  const page = pages.find((p) => p.id === id);
  if (!page) return null;
  if (page.group === "bottom") return id === "settings" ? SETTINGS_SHORTCUT : null;

  if (page.group === "owner") {
    const ownerPages = pages.filter((p) => p.group === "owner" && p.numbered !== false);
    const index = ownerPages.findIndex((p) => p.id === id);
    return index >= 0 && index < 9 ? `Ctrl+Shift+${index + 1}` : null;
  }

  const generalPages = sections(pages)
    .filter((section) => section.group !== "owner")
    .flatMap((section) => section.pages)
    .filter((p) => p.numbered !== false);
  const index = generalPages.findIndex((p) => p.id === id);
  return index >= 0 && index < 10 ? `Ctrl+${(index + 1) % 10}` : null;
}
interface Keys { key: string; code?: string; ctrlKey: boolean; shiftKey: boolean; altKey: boolean; metaKey: boolean }
function ctrlOnly(event: Keys): boolean {
  return event.ctrlKey && !event.shiftKey && !event.altKey && !event.metaKey;
}
/** Match the physical B key too, so Greek β/Β does not break the toggle. */
export function isSidebarToggle(event: Keys): boolean {
  return ctrlOnly(event) && (event.code === "KeyB" || event.key.toLowerCase() === "b");
}
/** The page a navigation shortcut asks for, if the keys are one. */
export function pageForShortcut<T extends NavEntry>(pages: readonly T[], event: Keys): T | undefined {
  if (event.altKey || event.metaKey || !event.ctrlKey) return undefined;
  if (!event.shiftKey && (event.code === "Period" || event.code === "Comma" || event.key === "." || event.key === ",")) {
    return pages.find((page) => page.id === "settings");
  }

  const codeDigit = event.code?.match(/^Digit([0-9])$/)?.[1];
  const keyDigit = /^[0-9]$/.test(event.key) ? event.key : undefined;

  if (event.shiftKey) {
    const shiftKeyMap: Record<string, string> = { "!": "1", "@": "2", "#": "3", "$": "4", "%": "5", "^": "6", "&": "7", "*": "8", "(": "9" };
    const digit = codeDigit ?? keyDigit ?? shiftKeyMap[event.key];
    if (!digit || digit === "0") return undefined;
    const num = Number(digit);
    const ownerPages = pages.filter((page) => page.group === "owner" && page.numbered !== false);
    return ownerPages[num - 1];
  }

  const digit = codeDigit ?? keyDigit;
  if (!digit) return undefined;
  const generalPages = sections(pages)
    .filter((section) => section.group !== "owner")
    .flatMap((section) => section.pages)
    .filter((page) => page.numbered !== false);
  return generalPages[digit === "0" ? 9 : Number(digit) - 1];
}
/* Leave room for the floating panel's shadow while keeping its arrow on the button. The arrow stays clear of the rounded panel corners. */
export function tooltipPosition(anchorY: number, height: number, viewportHeight: number) {
  const top = Math.max(32, Math.min(anchorY - height / 2, viewportHeight - height - 32));
  return { top, arrow: Math.max(18, Math.min(anchorY - top, height - 18)) };
}
/* Arrow keys, Home and End inside the sidebar: the index to focus next (wrapping around), or null for any other key. */
export function nextFocus(current: number, count: number, key: string): number | null {
  if (count <= 0) return null;
  switch (key) {
    case "ArrowDown": return current < 0 ? 0 : (current + 1) % count;
    case "ArrowUp": return current < 0 ? count - 1 : (current - 1 + count) % count;
    case "Home": return 0;
    case "End": return count - 1;
    default: return null;
  }
}
