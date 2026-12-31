import { defineConfig, type Plugin, type UserConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const host = process.env.TAURI_DEV_HOST;
const project = import.meta.dirname;
const frontend = resolve(project, "frontend");
// Next to the Rust builds, so every build output lives in one ignored folder.
const target = resolve(project, "backend/target");
// The browser extension's download pages (`myle.extensionUrl` and `myle.firefoxExtensionUrl` in package.json).
const myleConfig = JSON.parse(readFileSync(resolve(project, "package.json"), "utf8")).myle ?? {};
const extensionUrl: string = myleConfig.extensionUrl ?? "";
const firefoxExtensionUrl: string = myleConfig.firefoxExtensionUrl ?? "";

/**
 * The start-up window's icon goes into its HTML. As a file of its own it would
 * be asked for just while the main window is being made, which holds every
 * answer up, and the first frames would have no icon.
 */
const splashIcon: Plugin = {
  name: "splash-icon",
  transformIndexHtml: {
    order: "pre",
    handler: (html) => html.replace('src="/lib/assets/logo.png"', () => {
      const picture = readFileSync(resolve(frontend, "lib/assets/logo.png"));
      return `src="data:image/png;base64,${picture.toString("base64")}"`;
    }),
  },
};

// https://v2.tauri.app/start/frontend/vite/
//
// The pages live in frontend/ (index.html, splash.html, notice.html,
// touch-dashboard.html, installer.html, mobile.html), static files in frontend/public/. Three builds come out of it:
//   vite build                the app's windows -> backend/target/web/
//                             (embedded by the app, backend/tauri.conf.json)
//   vite build --mode setup   the setup and uninstaller window -> backend/target/web-setup/
//                             (embedded by backend/installer only)
//   vite build --mode mobile  MYLE Passwords for phones -> backend/target/web-mobile/
//                             (embedded by backend/mobile; `MYLE_MOBILE` is true)
// The dev server serves all the pages (`--mode mobile` for the phone's words).
export default defineConfig(({ mode }): UserConfig => {
  const setup = mode === "setup";
  const mobile = mode === "mobile";
  return {
    root: frontend,
    envDir: project,
    plugins: [svelte(), splashIcon],
    define: {
      "import.meta.env.VITE_EXTENSION_URL": JSON.stringify(extensionUrl),
      "import.meta.env.VITE_FIREFOX_EXTENSION_URL": JSON.stringify(firefoxExtensionUrl),
      "import.meta.env.MYLE_MOBILE": JSON.stringify(mobile),
    },
    clearScreen: false,
    server: {
      port: 1420,
      strictPort: true,
      host: host || false,
      hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
      watch: { ignored: ["**/backend/**"] },
    },
    envPrefix: ["VITE_", "TAURI_ENV_"],
    build: {
      // WebView2 is evergreen Chromium; phones run Android's WebView (also
      // evergreen) and iOS 15's Safari at least.
      target: mobile ? ["chrome120", "safari15"] : "chrome120",
      sourcemap: !!process.env.TAURI_ENV_DEBUG,
      // WebView2 and the phones' web views preload modules themselves: no polyfill in the entry.
      modulePreload: { polyfill: false },
      // Gzip sizes are only printed, never shipped: skipping them keeps builds quicker.
      reportCompressedSize: false,
      outDir: resolve(target, setup ? "web-setup" : mobile ? "web-mobile" : "web"),
      emptyOutDir: true,
      // The setup window and the phone need none of the app's icons.
      copyPublicDir: !setup && !mobile,
      rolldownOptions: {
        input: setup
          ? { installer: resolve(frontend, "installer.html") }
          : mobile
            ? { mobile: resolve(frontend, "mobile.html") }
            : {
                // One entry page per window: the updater splash, the main shell.
                main: resolve(frontend, "index.html"),
                splash: resolve(frontend, "splash.html"),
                // A scheduled Game Saves backup's notice, a window of its own.
                notice: resolve(frontend, "notice.html"),
                // The owner's touch screen, a second window beside the main one.
                "touch-dashboard": resolve(frontend, "touch-dashboard.html"),
              },
      },
    },
  };
});
