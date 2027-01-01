// What the page says about the dashboard, apart from the component so it can be tested (scripts/tests/touch-dashboard.test.mjs).
import type { Screen, Status } from "../../shell/dashboard.svelte";
import type { Link } from "../../../touch-dashboard/voice/model";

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
/** Discord, as MYLE has it. */
export interface Connection {
  /** There is an application to connect as. */
  known: boolean;
  standing: Link;
  /** Whose account it is, while it is connected. */
  name: string | null;
  /** The Touch app that came before this one, if it is still on this PC. */
  old: { connection: boolean; starts: boolean; runs: boolean } | null;
}
/** What the page can do about it: take over the old Touch's connection, type in an application, let Discord ask, forget it all. */
export type Remedy = "old" | "set" | "ask" | "forget";
export function discord({ known, standing, name, old }: Connection): { title: string; detail: string; remedies: Remedy[] } {
  const say = (title: string, detail: string, ...remedies: Remedy[]) => ({ title, detail, remedies });
  if (!known) {
    if (old?.connection) return say("Discord is not connected", "MYLE can take over the connection of the old Touch, so you type nothing. Its files stay as they are, but the old Touch may lose its own connection.", "old", "set");
    return say("Discord is not connected", "For who is in the channel with you, how loud they are, and your own mute.", "set");
  }
  switch (standing) {
    case "on": return say(`Connected to Discord${name ? ` as ${name}` : ""}`, "From now on it connects by itself.", "forget");
    case "off": return say("Discord connects with the dashboard", "It waits until you open that.", "forget");
    case "connecting": return say("Connecting to Discord…", "", "forget");
    case "closed": return say("Discord is closed", "It connects by itself as soon as you open Discord.", "forget");
    case "asking": return say("Discord asks for your OK", "The question is in Discord's own window.", "forget");
    case "needsOk": return say("Discord needs your OK again", "The question comes in Discord's own window.", "ask", "forget");
    case "denied": return say("Discord did not get your OK", "The question comes in Discord's own window.", "ask", "forget");
    case "another": return say("Somebody else is signed in to Discord", "With their OK it connects to that account instead.", "ask", "forget");
    case "wrongApplication": return say("Discord does not know your application any more", "Its ID or its secret has changed.", "set", "forget");
    case "noInternet": return say("Discord's website cannot be reached", "It is tried again by itself.", "forget");
  }
}

/** What Windows tells administrators only, as MYLE finds it: how warm processor, board and memory are, and how fast the fans turn. */
export interface Temperatures {
  /** MYLE Sensors, the program that reads it: not approved, changed since, turned off, or on. */
  standing: "missing" | "outdated" | "off" | "on";
  /** PawnIO, the driver that reads the processor, runs on this PC. */
  driver: boolean;
}
export function temperatures({ standing, driver }: Temperatures): { detail: string; button: string; on: boolean; installed: boolean } {
  const without = driver ? "" : " It also needs PawnIO, a driver that is not on this PC. MYLE does not install it.";
  const say = (detail: string, button = "") => ({ detail: detail + without, button, on: standing === "on", installed: standing !== "missing" });
  switch (standing) {
    case "missing": return say("Windows tells only an administrator how warm the processor, the board and the memory are, and how fast the fans turn. Approve MYLE Sensors once: a small program that only reads.", "Turn on all temperatures");
    case "outdated": return say("MYLE Sensors has changed with this version, and needs your approval once more.", "Approve it again");
    case "on": return say("MYLE Sensors reads them, and runs only while the dashboard shows them. Turn it off if a game complains about it.");
    case "off": return say("MYLE Sensors does not run. It stays approved.");
  }
}

/** A fan on the board, by its plug. */
export interface Fan {
  plug: number;
  /** Rounds per minute; `null` while they are not known. */
  rounds: number | null;
  /** The one the user gave it. */
  name: string | null;
}
export const rounds = ({ rounds }: Fan): string => (rounds === null ? "–" : rounds < 1 ? "Off" : `${Math.round(rounds)} rpm`);

/** The screens to choose from, by where they stand on the desk: Windows' own names for them can be wrong. */
export function choices({ screens, chosen }: Pick<Status, "screens" | "chosen">): { value: string; label: string }[] {
  const name = (screen: Screen, index: number) => `Screen ${index + 1} from the left, ${screen.width} × ${screen.height}${screen.touch ? ", touch" : ""}`;
  const list = [{ value: AUTOMATIC, label: "The one that takes touches" }, ...screens.map((screen, index) => ({ value: screen.id, label: name(screen, index) }))];
  if (chosen && !screens.some(({ id }) => id === chosen)) list.push({ value: chosen, label: "The one you chose, not connected" });
  return list;
}
