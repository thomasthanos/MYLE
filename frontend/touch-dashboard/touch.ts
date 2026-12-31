// Touches that leave the focus where it is. The window does not take it from the game (backend/src/touch_dashboard/guard.rs); here the page does not ask for it either.

/** Until it is called off, a press gives nothing on the page the focus, unless `editing`. Clicks arrive as always. */
export function leaveFocus(editing: () => boolean): () => void {
  const press = (event: Event) => {
    if (!editing()) event.preventDefault();
  };
  // A long press is a press, not a right click.
  const menu = (event: Event) => event.preventDefault();
  document.addEventListener("mousedown", press, true);
  document.addEventListener("contextmenu", menu, true);
  return () => {
    document.removeEventListener("mousedown", press, true);
    document.removeEventListener("contextmenu", menu, true);
  };
}

/** Marks the page while fingers use it (scale.css), and no longer once a mouse moves over it. */
export function tellTouchFromMouse(root: HTMLElement): () => void {
  const notice = (event: PointerEvent) => {
    if (event.pointerType === "mouse") delete root.dataset.touched;
    else root.dataset.touched = "";
  };
  // Fingers, until a mouse shows itself: the first touch counts too.
  root.dataset.touched = "";
  document.addEventListener("pointerdown", notice, true);
  document.addEventListener("pointermove", notice, true);
  return () => {
    document.removeEventListener("pointerdown", notice, true);
    document.removeEventListener("pointermove", notice, true);
  };
}

/** A finger that moved less than this, in pixels, was a tap. */
export const TAP = 10;

/** For what is dragged. A finger that leaves while it moves would set the page gliding, for all the browser knows, and the next tap, within two seconds and anywhere, would only stop that. `dragging`: where a finger may also move the list. */
export function noGliding(element: HTMLElement, dragging: () => boolean = () => true): () => void {
  const stay = (event: Event) => {
    if (event.cancelable && dragging()) event.preventDefault();
  };
  element.addEventListener("touchmove", stay, { passive: false });
  return () => element.removeEventListener("touchmove", stay);
}

/** For what answers as the finger leaves it. The click comes only after that, and would go to whatever has just opened under the finger. */
export function noClick(element: HTMLElement): () => void {
  const swallow = (event: Event) => {
    if (event.cancelable) event.preventDefault();
  };
  element.addEventListener("touchend", swallow, { passive: false });
  return () => element.removeEventListener("touchend", swallow);
}

export interface Range {
  min: number;
  max: number;
  /** The value it rests on when it comes close. */
  rest?: number;
}
/** How close to `rest`, as a part of the whole range. */
const CLOSE = 0.02;

/** Where a drag has taken a value: a whole width of the card is the whole range, from the value it had, wherever the finger went down. */
export function dragged(from: number, moved: number, width: number, { min, max, rest }: Range): number {
  if (!(width > 0)) return from;
  const range = max - min;
  const value = Math.min(max, Math.max(min, from + (moved / width) * range));
  if (rest !== undefined && Math.abs(value - rest) <= range * CLOSE) return rest;
  return Math.round(value);
}
