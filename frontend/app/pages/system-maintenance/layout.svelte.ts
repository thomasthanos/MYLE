import { MediaQuery } from "svelte/reactivity";
// The window opens at 1280×720, 1920×1080 or 2560×1440 physical pixels, and Windows scaling makes each smaller: 2560×1440 at 150%, the usual 4K setting, is 1707×960 here.
/** Larger tiles. */
export const roomy = new MediaQuery("(min-width: 1400px) and (min-height: 820px)");
/** Room for each tool's description in its tile; below this it is the tooltip. */
export const spacious = new MediaQuery("(min-width: 1680px) and (min-height: 945px)");
/** Room for the descriptions and the output panel together. */
export const huge = new MediaQuery("(min-width: 2200px) and (min-height: 1200px)");
