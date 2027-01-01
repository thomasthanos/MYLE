// A graph of the last five minutes, as paths in an SVG box. The newest is at its right edge.

/** When, by the page's clock in milliseconds; the mean of that moment, and the highest in it. */
export type Point = readonly [at: number, mean: number, peak: number];
export const SPAN = 5 * 60_000;
/** The ones of the last while. */
export const recent = (points: readonly Point[], now: number, span: number): readonly Point[] => (span < SPAN ? points.filter(([at]) => now - at <= span) : points);
export const BOX = { width: 300, height: 100 };

export interface Scale { low: number; top: number }
export interface Paths { line: string; area: string; peaks: string }

/** The stretches without a gap. Where nothing was read, nothing is drawn. */
export function stretches(points: readonly Point[], gap: number): Point[][] {
  const all: Point[][] = [];
  for (const point of points) {
    const last = all.at(-1);
    if (last && point[0] - last.at(-1)![0] <= gap) last.push(point);
    else all.push([point]);
  }
  return all;
}
export function draw(points: readonly Point[], now: number, { low, top }: Scale, gap: number, span = SPAN): Paths {
  const x = (at: number) => (BOX.width * (1 - (now - at) / span)).toFixed(1);
  const y = (value: number) => (BOX.height * (1 - Math.min(1, Math.max(0, (value - low) / (top - low))))).toFixed(1);
  const paths: Paths = { line: "", area: "", peaks: "" };
  for (const stretch of stretches(points.filter(([at]) => now - at <= span), gap)) {
    const mean = stretch.map(([at, value]) => `${x(at)} ${y(value)}`), first = x(stretch[0]![0]), last = x(stretch.at(-1)![0]);
    // One moment alone is a dot: a line without a length, with round ends.
    paths.line += `M${mean.join("L")}${mean.length === 1 ? "h0" : ""}`;
    paths.area += `M${first} ${BOX.height}L${mean.join("L")}L${last} ${BOX.height}Z`;
    if (stretch.some(([, value, peak]) => peak > value)) {
      paths.peaks += `M${stretch.map(([at, , peak]) => `${x(at)} ${y(peak)}`).join("L")}L${[...mean].reverse().join("L")}Z`;
    }
  }
  return paths;
}
export interface Extremes { lowest: number; highest: number }
export function extremes(points: readonly Point[]): Extremes | undefined {
  if (!points.length) return undefined;
  return { lowest: Math.min(...points.map(([, mean]) => mean)), highest: Math.max(...points.map(([, , peak]) => peak)) };
}
/** Where a scale ends that has no end of its own: a round number a little above the highest. */
export function ceiling(highest: number, base = 10): number {
  if (!(highest > 0)) return 1;
  const unit = base ** Math.floor(Math.log(highest) / Math.log(base) + 1e-9);
  const steps = [1, 1.5, 2, 3, 4, 5, 6, 8, 10, 15, 20, 30, 50, 80, 100, 150, 200, 300, 500, 800, 1000];
  return unit * (steps.find((step) => step <= base && step * unit >= highest * 1.04) ?? base);
}
/** The point nearest to a moment, unless nothing was read around then. */
export function nearest(points: readonly Point[], at: number, gap: number): Point | undefined {
  let found: Point | undefined;
  for (const point of points) if (!found || Math.abs(point[0] - at) < Math.abs(found[0] - at)) found = point;
  return found && Math.abs(found[0] - at) <= gap ? found : undefined;
}
/** "1:24 ago" */
export function ago(milliseconds: number): string {
  const seconds = Math.round(milliseconds / 1000);
  return seconds < 1 ? "now" : `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")} ago`;
}
