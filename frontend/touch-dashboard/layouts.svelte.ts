// The profiles as MYLE keeps them (backend/src/touch_dashboard/profiles.rs): which one is shown, and what was made of its pages.
import { errorMessage } from "../lib/errors";
import { dashboard, type Given } from "./api";
import { adapt, mend } from "./arrange";
import { GRIDS, LAYOUT_NAMES, ready, size, type Grid, type Layout } from "./grid";
import type { Page, Profile, Widget } from "./widgets";

export const readyOf = ({ ready }: Page): Layout => LAYOUT_NAMES.find((name) => name === ready) ?? LAYOUT_NAMES[0]!;
/** The cards of a page on this screen. */
export function widgetsOn(page: Page, grid: Grid): Widget[] {
  const cells = (grid: Grid) => { const { columns, rows } = size(grid); return columns * rows; };
  const made = GRIDS.filter((one) => page.own[one]).sort((one, other) => Math.abs(cells(one) - cells(grid)) - Math.abs(cells(other) - cells(grid)));
  const from = page.own[grid] ? grid : made[0];
  // A ready one is drawn for each grid. One made by hand on another goes along as far as it fits.
  return !from ? ready(readyOf(page), grid) : from === grid ? mend(page.own[grid]!, grid) : adapt(page.own[from]!, from, grid);
}
/** By hand, here or on another screen. */
export const isOwn = (page: Page): boolean => Object.keys(page.own).length > 0;
export const withPage = (profile: Profile, page: Page): Profile => ({ ...profile, pages: profile.pages.map((one) => (one.id === page.id ? page : one)) });

export class Layouts {
  given = $state.raw<Given>();
  profiles = $derived(this.given?.profiles ?? []);
  /** The one that is shown. */
  profile = $derived(this.profiles.find(({ id }) => id === this.given?.profile) ?? this.profiles[0]);
  #say: (problem: string) => void;
  /** What was said last is still there to be read. */
  #failed = false;
  constructor(say: (problem: string) => void) {
    this.#say = say;
  }
  /** MYLE says with every reading which one is to be shown, and how often they have changed. */
  heard(profile: number, version: number) {
    if (this.given && (version !== this.given.version || profile !== this.given.profile)) void this.look();
  }
  look = () => this.#after(async () => {});
  save = (profile: Profile) => this.#after(() => dashboard.saveProfile(profile));
  choose = (id: number) => this.#after(() => dashboard.chooseProfile(id));
  remove = (id: number) => this.#after(() => dashboard.removeProfile(id));
  restore = (at: number) => this.#after(() => dashboard.restore(at));
  /** As they are after that. `false`: it did not work, and was said. */
  async #after(what: () => Promise<void>): Promise<boolean> {
    try {
      await what();
      this.given = await dashboard.layouts();
      if (this.#failed) this.#say("");
      this.#failed = false;
      return true;
    } catch (error) {
      this.#failed = true;
      this.#say(errorMessage(error));
      return false;
    }
  }
}
