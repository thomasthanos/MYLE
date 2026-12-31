// What the page says about the dashboard, apart from the component so it can be tested (scripts/tests/touch-dashboard.test.mjs).
import type { Screen, Status } from "../../shell/dashboard.svelte";

/** The choice "find it by itself". */
export const AUTOMATIC = "";

/** How it stands, and what to know about that. */
export function standing(status: Status | undefined): { title: string; detail: string } {
  if (!status) return { title: "The dashboard is closed", detail: "" };
  if (status.away === "noScreen") return { title: "The touch screen is not connected", detail: "The dashboard comes back by itself as soon as the screen does." };
  if (status.away === "putAway") return { title: "The dashboard is put away", detail: "It is open and out of sight. Nothing is measured until you bring it back." };
  const screen = status.screens.find(({ id }) => id === status.screen);
  const where = screen ? `It fills your touch screen (${screen.width} × ${screen.height}), and your game keeps the keyboard and the mouse.`
    : status.asks ? "Two of your screens take touches. Open it, and touch the one it should be on."
    : "No touch screen is connected, so it opens as an ordinary window.";
  return { title: status.open ? "The dashboard is open" : "The dashboard is closed", detail: where };
}
/** The screens to choose from, by where they stand on the desk: Windows' own names for them can be wrong. */
export function choices({ screens, chosen }: Pick<Status, "screens" | "chosen">): { value: string; label: string }[] {
  const name = (screen: Screen, index: number) => `Screen ${index + 1} from the left, ${screen.width} × ${screen.height}${screen.touch ? ", touch" : ""}`;
  const list = [{ value: AUTOMATIC, label: "The one that takes touches" }, ...screens.map((screen, index) => ({ value: screen.id, label: name(screen, index) }))];
  if (chosen && !screens.some(({ id }) => id === chosen)) list.push({ value: chosen, label: "The one you chose, not connected" });
  return list;
}
