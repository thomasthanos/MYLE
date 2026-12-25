/* What a tooltip says and where it stands. TooltipHost draws it. */

export interface TipLine {
  text: string;
  /** A folder or a file: other letters, and it may break after every "\". */
  path: boolean;
}

export interface Tip {
  /** The first line: the name, when there is more under it. */
  head: TipLine;
  more: TipLine[];
  /** The keys that do the same. */
  keys: string[];
  note: string;
}

/** At the end of the first line: "(Ctrl+N)", "(Esc)", or "[F]" for a letter alone (a "(C)" may well be a drive). */
const KEYS = /\s*(?:\(((?:(?:Ctrl|Alt|Shift|Win)\+)+(?:[A-Z0-9/]|F\d{1,2}|Enter|Space|Tab|Delete)|Esc|Enter|Space|Delete|F\d{1,2})\)|\[([A-Z])\])$/;
const PATH = /^(?:[A-Za-z]:[\\/]|\\\\[^\\]|~[\\/])/;

const line = (text: string): TipLine => ({ text, path: PATH.test(text) });

/** Reads a `title`: its lines, and the keys written after the first one. */
export function parseTip(raw: string, note = ""): Tip | null {
  const [first, ...rest] = raw.split("\n").map((part) => part.trim()).filter(Boolean);
  if (!first) return null;
  const keys = first.match(KEYS);
  const head = keys && keys.index ? first.slice(0, keys.index) : first;
  return { head: line(head), more: rest.map(line), keys: keys && keys.index ? (keys[1] ?? keys[2]).split("+") : [], note };
}

/** A path in the pieces it may break between. */
export const pathPieces = (path: string) => path.split(/(?<=[\\/])/);

export interface Box { left: number; top: number; width: number; height: number }
type TipSide = "below" | "above" | "right" | "left";
export interface PlacedTip {
  left: number;
  top: number;
  side: TipSide;
  /** Where along its edge the arrow stands. */
  arrow: number;
}

/** From the arrow's point to the element, and from the window's edges. */
const GAP = 9;
const EDGE = 8;
/** The arrow stays clear of the rounded corners. */
const CORNER = 16;

const between = (value: number, low: number, high: number) => Math.max(low, Math.min(value, Math.max(low, high)));

/** Puts a tooltip of `size` beside `anchor`, whole inside the window, its arrow on the element. */
export function placeTip(anchor: Box, size: { width: number; height: number }, view: { width: number; height: number }, options: { beside?: boolean; pointerX?: number | null } = {}): PlacedTip {
  const middle = anchor.top + anchor.height / 2;
  if (options.beside) {
    const right = anchor.left + anchor.width + GAP;
    const fits = right + size.width <= view.width - EDGE;
    const side = fits || anchor.left - GAP - size.width < EDGE ? "right" : "left";
    // Room for the shadow of a taller one.
    const top = between(middle - size.height / 2, 2 * EDGE, view.height - size.height - 2 * EDGE);
    return { left: side === "right" ? Math.min(right, view.width - size.width - EDGE) : anchor.left - GAP - size.width, top, side, arrow: between(middle - top, CORNER, size.height - CORNER) };
  }
  // On something wide the pointer says where; else the middle of the element.
  const pointed = options.pointerX != null && anchor.width > size.width ? options.pointerX : anchor.left + anchor.width / 2;
  const x = between(pointed, anchor.left, anchor.left + anchor.width);
  const left = between(x - size.width / 2, EDGE, view.width - size.width - EDGE);
  const under = anchor.top + anchor.height + GAP;
  const below = under + size.height <= view.height - EDGE || view.height - under > anchor.top;
  return { left, top: below ? Math.min(under, view.height - size.height - EDGE) : Math.max(anchor.top - GAP - size.height, EDGE), side: below ? "below" : "above", arrow: between(x - left, CORNER, size.width - CORNER) };
}
