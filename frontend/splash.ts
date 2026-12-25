import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/controls.css";
import { mount } from "svelte";
import Splash from "./splash/Splash.svelte";
import { hardenWebview } from "./lib/desktop";
// The theme is on already (splash.html).
hardenWebview();
export default mount(Splash, { target: document.getElementById("splash")! });
