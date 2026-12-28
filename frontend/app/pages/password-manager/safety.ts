// How safe the vault's logins are, in one number, and what would raise it; and which websites offer more than a password. Worked out from the list alone.
import type { Summary } from "./api";
import { isLogin } from "./kinds";

export type Cause = "leaked" | "weak" | "reused" | "fair" | "old";
/** What each takes from a login's 100 points. Only the worst counts. */
const COSTS: Record<Cause, number> = { leaked: 100, weak: 80, reused: 60, fair: 20, old: 10 };
/** While there is any of these, the vault is no better than this, however many good ones stand beside it. */
const CAPS: Partial<Record<Cause, number>> = { leaked: 69, weak: 89, reused: 89 };

export interface Score {
  /** 0 to 100; null: no login has a password. */
  points: number | null;
  /** What the logins with each cause cost, in points, the dearest first. */
  lost: { cause: Cause; logins: number; points: number }[];
}
export function scoreOf(entries: Summary[], causesOf: (entry: Summary) => Cause[]): Score {
  const logins = entries.filter((entry) => isLogin(entry) && entry.hasPassword);
  if (!logins.length) return { points: null, lost: [] };
  const lost = new Map<Cause, { logins: number; cost: number }>();
  let cap = 100;
  for (const entry of logins) {
    const worst = causesOf(entry).sort((a, b) => COSTS[b] - COSTS[a])[0];
    if (!worst) continue;
    const sum = lost.get(worst) ?? { logins: 0, cost: 0 };
    lost.set(worst, { logins: sum.logins + 1, cost: sum.cost + COSTS[worst] });
    cap = Math.min(cap, CAPS[worst] ?? 100);
  }
  const total = [...lost.values()].reduce((sum, { cost }) => sum + cost, 0) / logins.length;
  // Anything wrong at all is not a hundred.
  const points = Math.max(0, Math.min(cap, lost.size ? 99 : 100, Math.round(100 - total)));
  return {
    points,
    lost: [...lost].map(([cause, sum]) => ({ cause, logins: sum.logins, points: Math.max(1, Math.round(sum.cost / logins.length)) }))
      .sort((a, b) => COSTS[b.cause] - COSTS[a.cause]),
  };
}
export const verdictOf = (points: number) => (points >= 90 ? "Excellent" : points >= 70 ? "Good" : points >= 45 ? "Needs work" : "At risk");

/** Domain -> the page that explains it, or "". */
export type Directory = Record<string, string>;
/** The directory's entry for a host: its own, or a domain's above it (accounts.example.com is example.com's). */
export function offerOf(host: string | null, directory: Directory): { domain: string; help: string } | null {
  for (let name = host ?? ""; name.includes("."); name = name.slice(name.indexOf(".") + 1)) {
    if (Object.hasOwn(directory, name)) return { domain: name, help: directory[name] };
  }
  return null;
}
