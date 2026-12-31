// The window on the touch screen (backend/src/touch_dashboard/).
import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/glass.css";
import "./styles/controls.css";
import "./touch-dashboard/scale.css";
import { settings } from "./lib/settings.svelte"; // the theme, before the first paint
import { mount } from "svelte";
import App from "./touch-dashboard/App.svelte";
import ChooseScreen from "./touch-dashboard/ChooseScreen.svelte";
import { hardenWebview } from "./lib/desktop";
import { tellTouchFromMouse } from "./touch-dashboard/touch";
hardenWebview();
tellTouchFromMouse(document.documentElement);
// The theme is chosen in MYLE's main window, which shares its storage with this one.
window.addEventListener("storage", () => settings.reload());
const target = document.getElementById("touch-dashboard")!;
/** Only in the windows that ask which screen it is. */
const number = new URLSearchParams(location.search).get("number");
export default number ? mount(ChooseScreen, { target, props: { number } }) : mount(App, { target });
