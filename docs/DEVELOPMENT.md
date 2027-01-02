# MYLE · development guide

Everything about building, the structure, each page, the updater and the setup.
For what the app does, see the <a href="../README.md"><img alt="README" src="https://img.shields.io/static/v1?label=&message=README&color=8b83ff&labelColor=151c31&style=flat-square" /></a>.

**Contents**

- <a href="#1-get-started"><img alt="1 · Get started" src="https://img.shields.io/static/v1?label=&message=1%20%C2%B7%20Get%20started&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#commands"><img alt="commands" src="https://img.shields.io/static/v1?label=&message=commands&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#ci"><img alt="CI" src="https://img.shields.io/static/v1?label=&message=CI&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#where-builds-land"><img alt="where builds land" src="https://img.shields.io/static/v1?label=&message=where%20builds%20land&color=8b83ff&labelColor=151c31&style=flat-square" /></a>
- <a href="#2-repository-map"><img alt="2 · Repository map" src="https://img.shields.io/static/v1?label=&message=2%20%C2%B7%20Repository%20map&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#not-in-git"><img alt="not in git" src="https://img.shields.io/static/v1?label=&message=not%20in%20git&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#versions-that-must-agree"><img alt="versions" src="https://img.shields.io/static/v1?label=&message=versions&color=8b83ff&labelColor=151c31&style=flat-square" /></a>
- <a href="#3-frontend"><img alt="3 · Frontend" src="https://img.shields.io/static/v1?label=&message=3%20%C2%B7%20Frontend&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#add-a-page"><img alt="add a page" src="https://img.shields.io/static/v1?label=&message=add%20a%20page&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#frontend-conventions"><img alt="conventions" src="https://img.shields.io/static/v1?label=&message=conventions&color=8b83ff&labelColor=151c31&style=flat-square" /></a>
- <a href="#4-backend"><img alt="4 · Backend" src="https://img.shields.io/static/v1?label=&message=4%20%C2%B7%20Backend&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#start-up-and-the-hand-over"><img alt="start-up" src="https://img.shields.io/static/v1?label=&message=start-up&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#shared-backend-modules"><img alt="shared modules" src="https://img.shields.io/static/v1?label=&message=shared%20modules&color=8b83ff&labelColor=151c31&style=flat-square" /></a>
- <a href="#5-the-pages"><img alt="5 · The pages" src="https://img.shields.io/static/v1?label=&message=5%20%C2%B7%20The%20pages&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#install-apps"><img alt="Install Apps" src="https://img.shields.io/static/v1?label=&message=Install%20Apps&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#creative-suite"><img alt="Creative Suite" src="https://img.shields.io/static/v1?label=&message=Creative%20Suite&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#spotify-hub"><img alt="Spotify Hub" src="https://img.shields.io/static/v1?label=&message=Spotify%20Hub&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#game-saves"><img alt="Game Saves" src="https://img.shields.io/static/v1?label=&message=Game%20Saves&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#project-backups"><img alt="Project Backups" src="https://img.shields.io/static/v1?label=&message=Project%20Backups&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#github-releases"><img alt="GitHub Releases" src="https://img.shields.io/static/v1?label=&message=GitHub%20Releases&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#uninstall-apps"><img alt="Uninstall Apps" src="https://img.shields.io/static/v1?label=&message=Uninstall%20Apps&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#system-cleaner"><img alt="System Cleaner" src="https://img.shields.io/static/v1?label=&message=System%20Cleaner&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#system-maintenance"><img alt="System Maintenance" src="https://img.shields.io/static/v1?label=&message=System%20Maintenance&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#disk-analyzer"><img alt="Disk Analyzer" src="https://img.shields.io/static/v1?label=&message=Disk%20Analyzer&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#auto-clicker--macros"><img alt="Auto Clicker" src="https://img.shields.io/static/v1?label=&message=Auto%20Clicker&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#password-manager"><img alt="Password Manager" src="https://img.shields.io/static/v1?label=&message=Password%20Manager&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#myle-passwords-android-and-iphone"><img alt="MYLE Passwords" src="https://img.shields.io/static/v1?label=&message=MYLE%20Passwords&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#settings"><img alt="Settings" src="https://img.shields.io/static/v1?label=&message=Settings&color=8b83ff&labelColor=151c31&style=flat-square" /></a>
- <a href="#6-owner-only-pages"><img alt="6 · Owner-only pages" src="https://img.shields.io/static/v1?label=&message=6%20%C2%B7%20Owner-only%20pages&color=8b83ff&labelColor=151c31&style=flat-square" /></a>
- <a href="#7-where-things-live-on-disk"><img alt="7 · Where things live on disk" src="https://img.shields.io/static/v1?label=&message=7%20%C2%B7%20Where%20things%20live%20on%20disk&color=8b83ff&labelColor=151c31&style=flat-square" /></a>
- <a href="#8-updates-and-releases"><img alt="8 · Updates and releases" src="https://img.shields.io/static/v1?label=&message=8%20%C2%B7%20Updates%20and%20releases&color=8b83ff&labelColor=151c31&style=flat-square" /></a> <a href="#the-cloudflare-pages-site"><img alt="the site" src="https://img.shields.io/static/v1?label=&message=the%20site&color=8b83ff&labelColor=151c31&style=flat-square" /></a>
- <a href="#9-setup-and-uninstall"><img alt="9 · Setup and uninstall" src="https://img.shields.io/static/v1?label=&message=9%20%C2%B7%20Setup%20and%20uninstall&color=8b83ff&labelColor=151c31&style=flat-square" /></a>
- <a href="#10-tests"><img alt="10. Tests" src="https://img.shields.io/static/v1?label=&message=10.%20Tests&color=8b83ff&labelColor=151c31&style=flat-square" /></a>
- <a href="#11-conventions"><img alt="11. Conventions" src="https://img.shields.io/static/v1?label=&message=11.%20Conventions&color=8b83ff&labelColor=151c31&style=flat-square" /></a>

---

## 1. Get started

### Requirements

| | |
|---|---|
| Node.js | 20 or newer |
| Rust | stable, MSVC toolchain (`winget install Rustlang.Rustup`) |
| Visual Studio | 2022 Build Tools, `Desktop development with C++` |
| Windows | 10 or 11, with the WebView2 Runtime |

### Commands

~~~powershell
npm install
npm run dev       # the app, with hot reload
npm run build     # the whole Windows setup
npm run build:fast # a Windows setup for local testing, with quicker builds
npm run check     # site check, svelte-check and TypeScript
npm test          # Rust tests (workspace), then the script tests
npm run lint      # cargo clippy -D warnings
~~~

`npm run check` is `node scripts/check-site.mjs && svelte-check --tsconfig ./tsconfig.app.json && tsc -p tsconfig.node.json`.
`npm test` is `cargo test --workspace` followed by `node --test "scripts/tests/*.test.mjs"`.

`npm run build:fast` uses an incremental Cargo profile without LTO and a faster XZ preset. The first run populates its own Cargo cache. Use `npm run build` for the size-optimized installer intended for distribution. Both commands print the time spent in each build step.

On Windows, startup migrates the Passwords vault and its icon cache, the account session and access verdict, and the pending cleanup list into the hidden `internal/` folder under the MYLE Roaming AppData directory. Each group uses a journal in `internal/.storage-layout-v1/`. The next start resumes an interrupted move before opening that group. If MYLE reports conflicting or incomplete files, close it and back up both locations before resolving the conflict. Keep the vault and icon cache together. Older releases expect those files in the AppData root. To downgrade, close MYLE and restore a matching pre-upgrade backup or move the current files back together after backing them up. Preserve the journal with the newer layout if switching back.

Everything else runs directly:

| Command | What it does |
|---|---|
| `npx tauri dev` | The app with hot reload (what `npm run dev` runs) |
| `npx tauri build --no-bundle` | Release exe, no setup |
| `npx vite` | The app's pages in a browser (no Rust behind them); `http://localhost:1420` |
| `npx vite build` | The app's two windows → `backend/target/web/` |
| `npx vite build --mode setup` | The setup and uninstaller window → `backend/target/web-setup/` |
| `npm run web:mobile` | MYLE Passwords' page (`vite build --mode mobile`) → `backend/target/web-mobile/`; `npx vite --mode mobile` serves it at `/mobile.html` |
| `cargo run -p myle-passwords` | MYLE Passwords on Windows, to try it (no Face ID, sign-in or camera there) |
| `node scripts/prepare-extension.mjs` | Copies the extension's shared files into `extension/firefox/` and packs the store zips |
| `node scripts/update-psl.mjs` | Writes `extension/psl.js` from the `psl` crate the app uses |
| `scripts/bootstrap-game-saves.ps1` | Downloads and SHA-256-verifies the pinned Game Saves resources |
| `scripts/verify-install.ps1` | Checks an install; `-Removed` checks an uninstall |
| `node --test "scripts/tests/*.test.mjs"` | Only the script tests |

Tauri's `beforeDevCommand` and `beforeBuildCommand` (in `backend/tauri.conf.json`) run the Game Saves bootstrap and the extension preparation, so `npm run dev` and `npm run build` need nothing else.

### CI

`.github/workflows/`:

| File | Runs on | Does |
|---|---|---|
| `ci.yml` | pushes to `main` and pull requests | frontend checks, Rust lint and tests, and Windows install, upgrade and uninstall smoke tests using `npm run build:fast`. The test installer is kept for 7 days |
| `release.yml` | a `v*` tag, or by hand | the signed release (see <a href="#8-updates-and-releases"><img alt="Updates and releases" src="https://img.shields.io/static/v1?label=&message=Updates%20and%20releases&color=8b83ff&labelColor=151c31&style=flat-square" /></a>) |
| `mobile.yml` | a `mobile/…` branch, a tag, or by hand | the Android and iOS builds |
| `keepalive.yml` | a schedule | keeps the workflows' storage alive |

### Where builds land

Everything goes under `backend/target/`, which is ignored by git:

| Build | Output |
|---|---|
| Rust | `backend/target/debug/`, `backend/target/release/` |
| `vite build` | `backend/target/web/` |
| `vite build --mode setup` | `backend/target/web-setup/` |
| `vite build --mode mobile` | `backend/target/web-mobile/` |
| `npm run build` | `backend/target/release/bundle/setup/` |
| `npm run build:fast` | `backend/target/fast/bundle/setup/` |

---

## 2. Repository map

```
.github/workflows/            ci.yml, release.yml, mobile.yml, keepalive.yml
scripts/
  build-setup.ps1             the whole setup (npm run build)
  bootstrap-game-saves.ps1    download and SHA-256 verification of the pinned resources
  sign.ps1                    exe signing (release.yml)
  smoke-test-setup.ps1        silent install and update, then interactive uninstall (CI)
  verify-install.ps1          checks one install, or with -Removed an uninstall
  compare-readings.ps1        the Touch Dashboard's readings against nvidia-smi and Windows' counters
  compare-temperatures.ps1    the processor's temperature against LibreHardwareMonitor, on a PC that has it
  measure-dashboard.ps1       what the Touch Dashboard costs while it is open; with -Hours 8, what grows
  picture-dashboard.mjs       pictures of it at every size, and a check that all of it can be read and touched
  pretend-discord.mjs         a made-up Discord for trials of it, and pretend-player.mjs a silent player
  check-site.mjs              checks site/ (files, links, headers, stale references)
  android-sdk.mjs             one compileSdk for every Android plugin (mobile.yml)
  mobile-feeds.mjs            sidestore.json and mobile-latest.json for R2
  update-psl.mjs              extension/psl.js from the psl crate's list
  update-sidestore.mjs        refreshes the SideStore source
  prepare-extension.mjs       the Firefox mirror, plus the store zips
  tests/                      node --test suites for everything outside Rust
site/                         the static site (Cloudflare Pages; wrangler.toml)
frontend/                     Svelte 5 + TypeScript, the Vite root
  index.html                  main window → main.ts → app/
  splash.html                 start-up window → splash.ts → splash/
  installer.html              setup/uninstaller window → installer/
  mobile.html                 MYLE Passwords for phones → mobile/
  notice.html                 the corner notice window → notice/
  touch-dashboard.html        the Touch Dashboard's window → touch-dashboard/
  app/App.svelte              titlebar + sidebar + content
  app/shell/                  Titlebar, Sidebar, ContentArea
  app/pages/registry.ts       ← every page is listed here
  app/pages/<page>/           one folder per page (UI, state, typed IPC)
  app/account/                Discord/Google sign-in and settings sync
  installer/, splash/, mobile/, notice/   the other windows
  lib/                        shared: components/, icons/, assets/ (the logo), toast, confirm, tooltips, context menu, updater, format, errors, platform
  styles/                     tokens.css (colours, sizes, motion), glass.css, controls.css, base.css, background.css, fonts.css
  public/                     static files shipped with the app (icons/)
backend/                      Rust + Tauri
  src/lib.rs                  what runs from the start, the command table
  src/opening.rs              the splash, the main window behind it, and the change from one to the other
  src/one_copy.rs             one MYLE at a time: a second launch hands its arguments over
  src/leaving.rs              the question before MYLE closes or restarts while it works
  src/<feature>/              account, apps, autoclicker, cleaner, cloud, disk_analyzer,
                              firmware_restart, game_saves, github_releases, maintenance, passwords,
                              project_backups, spotify_hub, steam_automation, steam_helper,
                              touch_dashboard
  src/updater/                the updater: feed, stage (download and checks), install, state
  src/whats_new.rs            the "What's new" notes
  src/storage.rs              where settings and data live (and the one-time folder move)
  src/elevated_pipe.rs        the administrator helper pipe, shared by every feature that needs admin
  src/paths.rs, processes.rs  comparing paths as Windows does, and what runs on this PC
  src/closing.rs              closing another program, and who has a file open
  installer/                  setup.exe + uninstall.exe (Rust, its own Tauri window)
  vault/                      myle-vault: the Password Manager's vault, sync and account
  burned/                     myle-burned: finds subtitles in a video's picture (pixels only, built for speed)
  sensors/                    myle-sensors: what the PC is doing, and MYLE Sensors, its small service
  mobile/                     MYLE Passwords for Android and iPhone (gen/ is made by CI)
  mobile/plugin/              its native code (Kotlin, Swift)
  catalog/                    creative-apps.json, custom-apps.json (baked into the exe)
  resources/                  what ships next to the exe (Ludusavi, Spicetify)
  icons/                      app-icon.png and app-icon-small.png (the sources; under 48 px only the figure, without the tile) and the PNG/ICO that `node scripts/make-icons.mjs` makes from them
  tauri.conf.json             name, version, windows, resources
  capabilities/               the Tauri capability files
extension/                    the browser extension (Manifest V3 + the Firefox manifest)
  background.js, background/  who asks and what for; sites, the line to MYLE, offers to save, passkeys
  content/                    in the pages: core, fields, layer (what is drawn), menu, save, passkeys, codes
  passkeys.js                 in the page's own world, for navigator.credentials
  popup.html, popup/          the toolbar menu: logins, generator, codes, settings
  psl.js, fonts/, icons/      the Public Suffix List, the app's font, the icons
vite.config.ts                one config: `vite build` → web/, `--mode setup` → web-setup/, `--mode mobile` → web-mobile/
wrangler.toml                 the Pages project (pages_build_output_dir = "./site")
docs/                         this guide, release notes, Supabase SQL, the site's assets
supabase/functions/           what runs in the account: emergency (the emails of emergency access)
```

### Not in git

From `.gitignore`:

| Ignored | Why / what makes it |
|---|---|
| `node_modules/` | npm |
| `backend/target/` | every build (Rust, Vite, the setup) |
| `backend/gen/`, `backend/installer/gen/` | Tauri's generated schema |
| `backend/resources/ludusavi/*` (except its README) | fetched and verified by `scripts/bootstrap-game-saves.ps1` |
| `extension/firefox/*` (except `manifest.json`) | copied by `scripts/prepare-extension.mjs` — the bundle and `cargo` builds need them there |
| `extension/*.zip` | the packed store packages |
| `.preview/` | the local page-preview harness and its verification scripts (see its README) |
| `.claude/`, `*.bak`, `.vscode/*` (except `extensions.json`), `.idea/`, `*.local` | tooling and editor noise |

### Versions that must agree

The app's version lives in **`package.json`** and **`backend/Cargo.toml`**, and `backend/tauri.conf.json` reads it from `package.json` (`"version": "../package.json"`). `release.yml` refuses a tag that disagrees with either.

The phones have their own: `backend/mobile/tauri.conf.json` and `backend/mobile/Cargo.toml`.

---

## 3. Frontend

Svelte 5 (runes: `$state`, `$derived`, `$props`), TypeScript, Vite 8. No SvelteKit.

`frontend/` holds five entry points, each its own window:

| Entry | Window |
|---|---|
| `index.html` → `main.ts` | the main window |
| `splash.html` → `splash.ts` | the start-up window |
| `installer.html` → `installer/` | setup and uninstaller |
| `mobile.html` → `mobile/` | MYLE Passwords (the Password Manager page in a phone shell) |
| `notice.html` → `notice.ts` | the notice pop-up at the corner of the screen |

### Add a page

1. Create `frontend/app/pages/my-page/MyPage.svelte`, starting with `<PageHeader title="…" subtitle="…" />`.
2. Add one entry to `app/pages/registry.ts`:

```ts
{ id: "my-page", label: "My page", group: "system", icon: SomeIcon, component: MyPage,
  description: "One line for the sidebar's tooltip." }
```

`group` is one of `apps`, `data`, `system`, `owner`, `bottom` (Settings). Use `load: () => import(...)` instead of `component` for a page that should not be in the main bundle (owner-only pages do this). `fill: true` makes the page fill the window and scroll inside itself. `numbered: false` keeps a page out of the Ctrl+number order.

3. Give it an icon in `lib/icons/` and list it in the sidebar (nothing else to touch: `lib/sidebar.ts` derives groups, order and shortcuts from the registry).

Icons come from <a href="https://lucide.dev/icons"><img alt="Lucide" src="https://img.shields.io/static/v1?label=&message=Lucide&color=8b83ff&labelColor=151c31&style=flat-square" /></a>: `import Star from "@lucide/svelte/icons/star"`.

### Frontend conventions

- **Shared parts first.** `lib/components/`: `PageHeader` (title, one line under it, actions at the right), `Tabs`, `SearchField`, `Select`, `NumberField`, `Slider`, `Badge`, `Facts`, `Banner` (what went wrong, or needs a decision, with its buttons), `EmptyState`, `Skeleton`, `ProgressBar`, `Disclosure`, `Popover`, `Dialog` (every window over a page: focus, Esc and scrolling are its own), `Console`. Buttons, fields and links are the classes of `styles/controls.css`. A page draws its own only for what none of them is.
- **Sizes.** Letters are `--fs-xs` to `--fs-3xl` (11 to 28 px, one step larger on phones), corners `--radius-xs` to `--radius-xl`, buttons `--btn-h` or `--btn-h-small`; round chips are only filters and choices. One bright button per page.
- **Tooltips.** `title="…"` on the element is all it takes (`lib/tip.ts`, `TooltipHost.svelte`): the first line is the name, the rest explains, `(Ctrl+N)` at the end becomes keys and a path gets its own letters. An icon-only button shows its `aria-label`. Nothing appears that only repeats what is written in full on the element. `data-tip-side="right"` picks the side, `data-no-tooltip` turns it off. Things drawn on a canvas use `lib/tooltip.svelte.ts`.
- **Sizes, times and errors** are written by `lib/format.ts` (`formatBytes`, `ago`, `formatRelative`, `formatDuration`, `formatClock`, `formatTransfer`) and `lib/errors.ts` (`errorMessage`), never by a page.
- **Panels.** `.surface` for a card inside a page; `.glass` for the big raised shell panels (always solid). Colours only from `styles/tokens.css`, so they follow the theme (Dark is the default, `:root.dark` is Navy).
- **Style.** Both themes share one style, in the `:root` block of `tokens.css`: panels are raised, fields, icon tiles and the open page are sunk (`--well`, `--sunk`), a page has an outline (`--shell-rim`) but no fill, and nothing glows. A theme block holds colours only, the same names in both. `.in-dark` or `.in-navy` gives a part of a page one theme, whatever the app wears.
- **Colour in Dark.** On, chosen and primary are off-white with dark ink (`--on`, `--on-ink`), never a hue; colour only says something: `--good`, `--notice`, `--bad`, `--stop`, `--info`. Where Navy keeps its own shade, write it as the fallback: `rgb(var(--good-rgb, 62 207 142) / 0.2)`.
- **State.** A page's state is a class in `state.svelte.ts`, exported as one singleton, because `ContentArea` destroys the page component on navigation and scan results must survive it.
- **IPC.** Each page has an `api.ts` with typed `invoke` wrappers and the shapes Rust sends. The page never builds a path or a command line: it sends ids, and Rust resolves everything else from its own tables.
- **Long lists** are virtualised (`DiskAnalyzer`'s folder list) or drawn to a canvas (`Treemap`).
- **Motion** is a token (`--dur-fast`, `--dur-med`, `--ease-out`), and every animation respects `prefers-reduced-motion`.
- **Text** is sentence case, buttons say what they do, and a destructive action always asks first (`.danger` in the confirm dialog).
- **Failures stay on their page.** `ContentArea` wraps each page in `lib/components/PageBoundary.svelte`: an error while a page draws shows a recovery message, a Try again action, and collapsed technical details; the sidebar and other pages carry on. A promise nothing awaits ends in `.catch`, so a failed call never surfaces as an unhandled rejection.
- **What could not be read is said, with Try again.** A page tells three things apart: still loading (`Skeleton`), could not be read (`Banner` with a button), and really empty (`EmptyState`). "Checking…" never stays after a failure, and an empty list is never shown for one that did not come.
- **Nothing on the window's thread.** A plain `#[tauri::command] fn` runs there: one that touches a file, a program or the network is `async` or `#[tauri::command(async)]`. Those may finish in any order, so changes that carry a whole state go one after the other (`#inOrder` in `steam-automation/state.svelte.ts`).
- **Questions.** What waits for a backend answer before it asks takes a guard first (`#asking`), so a double press never queues the same question twice.
- **Scrolling lists** that are a grid set `grid-auto-rows: max-content`; without it rows with a `min-height` are squeezed when the list does not fit.

---

## 4. Backend

`backend/` is a Cargo workspace:

| Member | What |
|---|---|
| `.` (`make-your-life-easier`) | the app: Tauri commands and every Windows feature |
| `installer` | `setup.exe` and `uninstall.exe` |
| `vault` (`myle-vault`) | the Password Manager's vault, shared with the phone app |
| `mobile` (`myle-passwords`) | MYLE Passwords for Android and iPhone |

### Start-up and the hand-over

`run()` in `src/lib.rs` first takes its place (`src/one_copy.rs`: a named mutex and a hidden window). If another copy has it, the arguments go to that one and this launch ends before anything of its own starts.

Only the splash is created at first (`src/opening.rs`). Its first frame is plain HTML: the theme's colour, which the window has too, and the icon. If Windows will not make that window, a new copy tries once more and then says why. Once drawn it calls `splash_shown` and the main window loads behind it. Its line follows real stages (`startup-stage`: the window, its page, its data, drawn), and after 2 seconds it says which one it is at. The shell resolves the requested destination before mounting a page. The main window opens when its page has drawn (`main_ready`) and the updater lets it: it fades in over the splash (`myle-shown`, `.shell.waiting`), which goes once it is covered. The update check never holds it more than 0.3 seconds after that. A page while its code loads shows its own outline (`outline` in `registry.ts`, `Skeleton.svelte`), after 120 ms.

Pages load their code and data when opened, or before that: three seconds after the window opened, `warm-up.ts` fetches every allowed page's code, then reads what some of them show first, one step at a time while the page is idle. A page whose first read takes long, changes something or counts as using it stays out of `firstLook`. Hovering or focusing an allowed sidebar item still preloads its code at once. Install Apps waits for `whenShown()` before checking winget, and the account waits for the handover before checking access and syncing. Once the window is visible and idle, MYLE reads the local Game Saves snapshot for the sidebar badge and checks for notices. The installed apps list, which takes seconds to read, follows 15 seconds later (`schedulePreload`'s `afterMs`); folder sizes are measured when Uninstall Apps is opened and kept for a day. If the page never draws, the watchdog starts trying after 12 seconds.

The main window is sized for the screen the cursor is on, in physical pixels:

| Screen | Window |
|---|---|
| 3840×2160 (4K) | 2560×1440 |
| 2560×1440 (QHD) | 1920×1080 |
| 1920×1080 (Full HD) | 1280×720 |
| 2560×1080 (WFHD) | 1706×720 |
| 3440×1440 (UWQHD) | 2580×1080 |
| 3840×1600 (UWQHD+) | 2592×1080 |
| 5120×2160 (WUHD) | 3413×1440 |
| 3840×1080 (Dual Full HD) | 2560×720 |
| 5120×1440 (Dual QHD) | 3840×1080 |
| 7680×2160 (Dual 4K) | 5120×1440 |
| smaller | 90% of the usable area |

Ultrawide displays at 1080p or above use their aspect ratio to set the window width. The target size is capped at 95% of the work area outside the taskbar before applying the DPI-aware window minimum (`src/window_sizing.rs`). Resizing, snapping and maximizing change the space available to the page. Responsive grids use that space to add columns, with spacing and text that account for the available height. While it is minimised or hidden in the tray, the web view draws nothing and keeps little in memory (`src/webview_memory.rs`). A hidden window still gets events, such as the focus as the splash goes: they do not wake it, `tray::show_window` does.

### Shared backend modules

| File | What |
|---|---|
| `src/lib.rs` | what runs from the start, `owner_gate`, the command table |
| `src/opening.rs`, `src/one_copy.rs`, `src/leaving.rs` | the start, one copy at a time, and the question before MYLE goes while it works |
| `src/storage.rs` | settings (roaming) and data (local) folders, and the one-time move from the 7.0.x folders |
| `src/elevated_pipe.rs` | the administrator helper pipe: one UAC prompt per session, used by the System Cleaner and the Disk Analyzer |
| `src/console.rs` | the console output the maintenance and GitHub pages read |
| `src/download.rs` | the one downloader (progress over a channel, cancellable) |
| `src/paths.rs` | whether two paths are the same place, or one holds the other: Windows' own table of letters, so `Αρχεία` and `ΑΡΧΕΊΑ` are one folder |
| `src/processes.rs` | what runs on this PC, the program file of a process, and whether it is this program |
| `src/closing.rs` | closes a program the way Windows does when it shuts down (Restart Manager), ends it if it stays, and says which programs have a file open. It never asks: the caller did |
| `src/com.rs` | COM on a thread, and the one thread that deletes through the Windows shell |
| `src/updater/`, `src/whats_new.rs` | see <a href="#8-updates-and-releases"><img alt="Updates and releases" src="https://img.shields.io/static/v1?label=&message=Updates%20and%20releases&color=8b83ff&labelColor=151c31&style=flat-square" /></a> |
| `src/startup.rs`, `src/tray.rs`, `src/taskbar.rs`, `src/shortcut_preferences.rs` | Windows start-up, the tray icon, the taskbar pin |
| `src/webview_policy.rs` | the CSP and navigation rules the web views run under |
| `src/apps/` | winget, the job registry (`Jobs`), process control, the catalog |

---

## 5. The pages

### Install Apps

An app store on top of **winget**: `frontend/app/pages/install-apps/` and `backend/src/apps/`.

| File | Content |
|---|---|
| `frontend/app/pages/install-apps/data/apps.json` | the fixed list (winget ids, site, `selfUpdating`, `iconDomain`/`icon`) and the app packs |
| `backend/catalog/custom-apps.json` | the apps outside winget: resolver (`github` / `page` / `static`), install kind (`installer` / `portable` / `zip`), detection, `activate` |
| `categories.ts` | keywords for the automatic categories (override with `"category"` in the JSON) |

- **Status** (green installed, blue update, grey not installed) comes from `winget list`. Special apps are detected from the registry or a file. Anything `selfUpdating` never counts toward updates.
- **Search** looks in the list first; if nothing turns up, it searches winget live ("More from catalog"), and whatever you tick there stays **Pinned**.
- **Install and update via winget** use `--silent` and `--disable-interactivity` on every attempt, including the `--scope user` retry.
- **A hash mismatch** asks first; agreeing briefly opens a UAC prompt to set `InstallerHashOverride`, installs, and closes it again.
- **Special apps:** the resolver finds the latest link (6-hour cache). A malformed SHA-256 is always rejected. An executable installer needs either a valid SHA-256 or a valid Authenticode signature from a publisher pinned in the catalog (e.g. NVIDIA Corporation).
- **Safety:** the UI sends ids only. URLs and command lines exist only in the JSON baked into the binary.
- **Vencord / BetterDiscord:** installing downloads the official tool (`VencordInstallerCli.exe` / `bdcli.exe`) and patches classic Discord Stable. The cards show the status of each channel and offer **Patch Stable** or **Patch PTB** when the respective client is available and unpatched. The two declare `conflicts` with each other, so installing one asks for confirmation while the other is active.

### Creative Suite

Cards for **your own** packages (zip or installer): download with progress, extraction, running the setup, cleaning up temp files. `frontend/app/pages/creative-hub/`, `backend/src/apps/creative.rs`.

The list is only `backend/catalog/creative-apps.json`, baked into the exe: the user cannot change it, so a change needs a new build.
An entry can set `disabledReason` to display an unavailable state and block its install/launch actions until it is ready again.

```jsonc
{
  "id": "creative.video",
  "name": "…", "description": "…", "category": "Video",
  "sizeHint": 1500000000,          // optional, for a size estimate
  "digest": "sha256:…",            // optional, checked before setup runs
  "source": { "type": "gdrive", "fileId": "ID_FROM_THE_LINK", "fileName": "suite.zip" },
  "setup": { "type": "zip", "run": "setup.exe", "args": [] }
}
```

- `source`: `gdrive` (a file id **or the whole Drive link**), `static` (any https URL: R2, B2, Dropbox, your own server), `github`, `page`.
- `setup`:
  - `zip` unpacks and runs `run`; without it, it finds a `setup.exe`/`.msi` itself. `"onlyRun": true` extracts **only** that file, for a zip that holds a whole project.
  - `installer` runs a plain exe/msi.
  - `extract` only unpacks, into `to` (default `%USERPROFILE%\Downloads\<name>`).
  - `"password": "…"` for locked zips (AES or classic).
- `icon` (optional): `"/icons/app.svg"` from `frontend/public/icons/`; an `https://…` image; or a local path (read by the backend, never uploaded). Prefer SVG, or 256×256 PNG/WebP with transparency. Accepted: svg, png, webp, jpg, gif, avif, ico, up to 4 MB.
- **Where files go:** the package downloads to `%USERPROFILE%\Downloads\` and unpacks into `%USERPROFILE%\Downloads\<name>\`; the installer runs from there, and asks for admin rights through UAC if it needs them.
- **Cleanup:** the download and the folder unpacked for an installer are deleted **when the app closes**, not sooner, so an installer that restarts itself never loses its files mid-run. An `extract` destination is **never** deleted.
- Progress (percentage) shows for both the download and the extraction, with the file name. If `run` matches nothing in the zip, the error names the `.exe`/`.msi` the package does contain. A malformed JSON shows an error with the line number instead of being ignored.

**Google Drive.** Uses `https://drive.usercontent.google.com/download?id=<ID>&export=download&confirm=t`, which skips the "can't scan this file" page.

- The file must be shared as **"Anyone with the link"**.
- Drive has a **daily per-file download quota**. Once it is hit it returns a web page instead of the file, and the app says so; there is no way around it.
- For large or often-downloaded packages, **Cloudflare R2** (no egress fees), **Backblaze B2** or **GitHub Releases** (2 GB per file) are better, with `"source": { "type": "static", "url": "…" }`.

### Spotify Hub

Two actions on Spotify Desktop, resolved entirely in Rust (`backend/src/spotify_hub/`, page in `frontend/app/pages/spotify-hub/`): **install Spicetify** (with a theme) and **restore Spotify** to stock. A third, **Purge all**, removes Spicetify and its leftovers after a preview.

- The webview picks one of three action ids. Release URLs, process arguments, registry keys and filesystem targets are all resolved from compile-time allowlists (`actions.rs`), so a page cannot name a path.
- Release downloads come from Spicetify's GitHub releases, SHA-256 checked; the install runs the tool with the app closed, writes the placeholder theme from `backend/resources/spicetify/`, and reopens Spotify.
- **Purge** first shows a preview of exactly what it will delete (5-minute grant), then removes it; MYLE closes Spotify first and never touches a user's own Spotify cache outside that list.
- Detection (`detection.rs`, `installed.rs`) reads Spotify's install folders, its version and whether Spicetify is applied; the page's status comes from there, and a Spotify update that wipes the patch brings the install button back.
- Phases are reported over a channel (`Preparing`, `Downloading`, `Verifying`, `Installing`, `Restoring`, `Uninstalling`, `Cleaning`, `Finalizing`, then `Done` / `Cancelled` / `Partial` / `NeedsAdmin`), and the page shows them as a progress line.
- Anything that needs administrator rights goes through `elevated_pipe`.

### Game Saves

Uses a bundled **Ludusavi v0.31.0** with its own config directory, so it never touches a user's own Ludusavi install. `backend/src/game_saves/`, page in `frontend/app/pages/game-saves/`.

- A normal scan is offline (`--no-manifest-update`) and recognises saves from the pinned database plus the user's custom games. `Update database` is the only action that talks to the manifest source; a failed download or validation keeps the previous database atomically.
- Backups are ZIP/Deflate 6, three full snapshots per game, no differential snapshots. Restore runs a fresh preview, asks for confirmation and keeps a safety copy for seven days; `Undo last restore` puts it back.
- The frontend sends opaque ids. Titles reach Ludusavi over stdin, never as arguments.
- Settings are saved atomically in the app data: launcher roots, custom games, exclusions, path mappings, database metadata and the last scheduled result.
- **Daily/Weekly auto-backup** creates a per-user Windows Scheduled Task with the chosen calendar trigger, a logon catch-up trigger, and `StartWhenAvailable` with a calendar end boundary so sleep/resume catches up a missed run. It has no elevation and never wakes the PC. Start-up repairs older or disabled tasks and launches an overdue run. The headless process compares calendar slots in date-aware local time under the operation lock; a PC-local activation timestamp stops a newly chosen schedule from backing up an earlier slot. `Off` and uninstall both remove the task.
- A **scheduled run ends with a notice of MYLE's own** (`game_saves/notice.rs`, window in `frontend/notice/`): the headless backup starts `MYLE.exe --game-saves-notice=<base64 JSON>`, which opens only a small frameless, transparent, always-on-top window at the bottom right of the main screen's work area. It does not take the focus, plays a short chime (`chime.ts`, Web Audio, no sound file) and closes itself after a few seconds: the ring around × runs out (slower after a failure, and not while the pointer is on it). What each kind says is in `view.ts`. It has its own WebView2 profile (`internal\webview-notice`), so it cannot read the theme: the main window tells the backend (`set_notice_theme`), which keeps a `navy` marker file next to that profile. Clicking it runs `MYLE.exe --open-game-saves`: a running MYLE is focused and goes to Game Saves. Preview with `npx vite` at `/notice.html?kind=backedUp` (or `nothingNew`, `failed`, `freeOnSteam`; add `&navy` for the other theme).
- A backup folder whose drive is not connected (Google Drive's `G:` while Drive is not running) does not stop a scan: the saves on this PC are listed with an unknown backup status and the page says the backups are out of reach. Backups and restores stop with the same explanation.
- **Cloud backup**: buttons for Dropbox, Google Drive, MEGA and OneDrive. Each creates `<cloud>\Make Your Life Easier\Game Saves Backups` and makes it the backup folder — never the root of the cloud folder. Only each app's local synced folder is used; no cloud APIs, no accounts:
  - **Dropbox**: `info.json` in `%LOCALAPPDATA%` or `%APPDATA%\Dropbox` (personal and business), else `%USERPROFILE%\Dropbox`.
  - **Google Drive**: Drive for desktop's drive (from its registry settings, or a drive named "Google Drive") and its "My Drive" folder in whatever language, or the mirror folder in the profile.
  - **MEGA**: its settings are encrypted, so `MEGA` / `MEGAsync` is looked for in the profile and in Documents.
  - **OneDrive**: the `OneDrive*` environment variables.
  - If a service is not found, its button asks for its folder and creates the backup folder inside it. Earlier backups stay where they are.

The pinned binaries and manifest are ignored by git: a fresh checkout fetches them in `beforeDevCommand`/`beforeBuildCommand` (or with `scripts/bootstrap-game-saves.ps1`). The URLs and SHA-256 values live in that script; the licences ship from `backend/resources/ludusavi/`.

### Project Backups

Zips of project folders in Google Drive or Dropbox (`backend/src/project_backups/`, page in `frontend/app/pages/project-backups/`). It is a port of the standalone `backup_projects` app, writing the same folders and names, so both apps add to one history:

```
<cloud>\Projects Backup\<AppName>\<YYYY-MM Month>\<AppName>_D<day>_V<n>.zip
```

- **Names.** Month folders are named in Greek as `backup_projects` does and read in any language (`2026-10 October` too). The version carries on from the highest `<AppName>_…_V<n>` in any month folder (`_D_V`, `_V_D` and `_V` names, zips and the old folder backups); `__partial__` leftovers and `all - pre release backups` never count.
- **A backup.** The folder is walked with the exclusions (`walk.rs`), the zip is streamed (Deflate 6) into `%LOCALAPPDATA%\…\data\internal\project-backups-staging`, every entry is read back against the size and CRC-32 read from the source, and the folder is walked once more trusting only metadata to make sure no file is missing (`audit`). Only then is it copied next to the backups as `__partial__<name>__<ms>.zip` (SHA-256 while copying), re-read until size and SHA-256 match (stale cloud views are retried for about a minute) and renamed with `MoveFileExW` **without** `MOVEFILE_REPLACE_EXISTING`: a zip of that name saved meanwhile — by `backup_projects`, say — fails the backup with `NAME_TAKEN` and is never overwritten. Without room for staging it is built and checked at the destination. `.backup-info.json` inside each zip has `backup_projects`' fields plus totals, exclusions and the items that cannot be zipped.
- **Reparse points** (OneDrive/Dropbox placeholders, WOF-compressed files) are ordinary files to Rust's std and are backed up; links to files are followed, links to folders and junctions are listed as skipped. An online-only file whose app is not running (os error 362) starts OneDrive, Dropbox or Google Drive and the backup is tried once more.
- **Exclusions.** A global list (`rules.rs`, `DEFAULT_PATTERNS`) of names that are never sources: VCS and agent folders (`.git`, `.agents`, `.claude`, `.codex`), editor caches (`.idea`, `.vs`, `ipch`), JS/TS (`node_modules`, `dist`, `.next`, `.nuxt`, `.svelte-kit`, `.vite`, `.turbo`, `.angular`, `.expo`, `coverage`, `*.tsbuildinfo`, …), Python (`__pycache__`, `.venv`, `.pytest_cache`, `.mypy_cache`, `.ruff_cache`, `.tox`, `*.egg-info`, …), `.gradle`, `.dart_tool`, `DerivedData`, `.build`, `xcuserdata`, `.godot`, `cmake-build-*`, `CMakeFiles`, `*.o`, `*.pdb`, `*.ilk`, logs, temp files, archives and OS junk. Each project adds its own and its "always back up" patterns. `name/` is a folder anywhere, `a/b/` is anchored to the project folder, `*.log` a file.
- **Names that are sometimes sources** (`target`, `build`, `bin`, `obj`, `out`, `Debug`, `Release`, `x64`, `packages`, `Pods`, `Library`, `Temp`, `venv`, `env`, `gen`, …) are decided by markers (`detect.rs`), read from the folder's own listing and its parent's: `CACHEDIR.TAG`/`.rustc_info.json` or `Cargo.toml` next to `target` (Rust), `pom.xml` (Maven), Gradle files, `pubspec.yaml` (Flutter), `pyproject.toml`/`setup.py` (Python), `*.xcodeproj`/`Package.swift` (Xcode/SwiftPM), `CMakeCache.txt` or `CMakeLists.txt` (CMake), a `.csproj`/`.fsproj`/`.vbproj` next to `bin`/`obj` (.NET), a `.sln`/`.vcxproj` next to `Debug`/`Release`/`x64` (Visual Studio), `go.mod` next to `bin`, `pyvenv.cfg`/`conda-meta` inside (virtual environments), electron-builder's config next to `release`, `Assets` + `ProjectSettings` next to `Library`/`Temp`/`Obj`/`Logs` (Unity), `project.godot` next to `.import`, a NuGet layout next to a `.sln`, a `Podfile` next to `Pods`, Tauri's `gen/schemas`. Without a marker such a folder is left out only when git tracks nothing in it (`build`, `out`, `target`, `bin`, `obj`, `debug`, `release`, `gen`; the index is read directly in `gitindex.rs`) or a `.gitignore` lists it — and a folder git tracks files in is always kept.
- **Preview.** The editor and the Exclusions panel show what a backup holds before it runs: the project as a tree (folders with file count and size, at most 4,000 lines; folders and what is left out always listed), each left-out item with the rule that leaves it out (a pattern, a detected build folder, `.gitignore`), and a count per rule. A new preview stops the running one, and closing the dialog stops it (`project_backups_cancel_preview`).
- **Destination.** It is made ready before anything else (before closing the program). A failure answers a code the page offers an action for: `NO_PROVIDER` (choose one), `CLOUD_NOT_INSTALLED` (the other cloud, or install Google Drive), `CLOUD_NOT_READY` (start it, try again) or `DESTINATION_MISSING` (choose the folder again) — and the remaining projects are not tried. Every attempt is kept on the project (`lastResult`: when, ok/cancelled, code, message) for the page's status tags. Cloud apps are started detached from MYLE (`DETACHED_PROCESS`, breakaway from its job). Google Drive's drive exists only while `GoogleDriveFS.exe` runs: the newest installed version is started and the drive waited for (2 minutes, cancellable); if it comes up under another letter and only one Drive folder is found, that one is used. Dropbox is found through its `info.json` and `Dropbox.exe` is started if needed. Detection and launching live in `backend/src/cloud/`, shared with Game Saves.
- **Before a backup** an optional program (`MyApp.exe`) is asked to close and gets 12 seconds: it may be asking whether to save. One that stays answers `APP_STILL_OPEN`, and the page asks before it is ended by force. MYLE never closes itself. A project whose folder is missing answers `SOURCE_MISSING`: the page opens the editor on the folder and the backup carries on after saving.
- **Compare** two backups, or a backup with the project folder: names are normalised (`\` → `/`, Unicode NFC, a single wrapper folder ignored when that pairs more files, case-insensitive), files are matched by size and CRC-32 (a folder side is hashed), and the same exclusions apply. A deleted file that is still in the project folder is flagged (the newer backup is incomplete). Reporting progress, cancellable also mid-file; only one backup or comparison runs at a time, and closing the dialog cancels only the comparison. Clicking a file shows its preview, read on demand from the zip or folder (`project_backups_file_diff`): text as a side-by-side or unified diff with line numbers (`similar`, up to 2 MB a side and 20,000 rows; UTF-8/UTF-16 BOMs are read; a CRLF/LF-only difference is said so), an added or deleted text file in full, images (png, jpg, gif, webp, ico, bmp, avif, svg up to 8 MB) old next to new with an SVG's source as text, other files by size and SHA-256 (up to 512 MB). The list draws 400 rows at a time; ↑/↓ step through files.
- **Three-day change check.** While MYLE runs, the owner's state compares every saved project afresh every three days and shows a Review notification for pending changes or missing backups, even when the count is unchanged. The last check time is local to this PC (`myle.projectBackups.lastChangeCheck`), so restarting keeps the deadline and an overdue check runs on the next start. Busy operations wait; failed native requests are retried. Unreachable, missing or unreadable folders are reported separately. It never creates backups; the live folder watcher and manual checks still update the badges between reminders.
- **First start.** `backup_projects`' `%APPDATA%\ThomasThanos\Backup-projects\projects.json`, else its copy `Projects Backup\.backup-projects.json`, else the project folders in `Projects Backup` are imported once (by backup name; a program to close is dropped when it is MYLE). **Import** runs it again for new ones. Settings: `%APPDATA%\ThomasThanos\MakeYourLifeEasier\project-backups.json`.
- Tests (`cargo test project_backups`) include a zip made by `backup_projects` 2.0.6 (`project_backups/testdata/`), read, compared and continued.

### GitHub Releases

Commit, build and release git projects to GitHub (`backend/src/github_releases/`, page in `frontend/app/pages/github-releases/`). It replaces the standalone `Github-Build-Release` app, whose last project and DeepSeek key are brought over once on first open (the plain-text key is then removed from its `grm-config.json`, and the page says so).

- **Projects.** Add a repository (a folder inside one adds the repository), or scan a folder (four levels down, not inside repositories). A monorepo (no version at its top, or npm workspaces) shows each app folder with a manifest as its own project, with the id `<repo id>/<folder>`; the backend accepts only folders the repository really has. `/` or Ctrl+F searches. Saved in `github-releases.json` in the roaming folder. The owner account also syncs repository paths through `user_settings.data.githubReleases` in Supabase, separately from the legacy `v7` preferences so older clients cannot erase them. The list has its own change timestamp, so changing the theme after a reinstall cannot overwrite cloud projects with an empty list. First sync uploads existing local paths when the account has no list; missing paths on another PC remain listed. Explicit removals sync too. Imports preserve local ids and build settings for retained paths, reject malformed input before editing, and wait for running operations. Commands, GitHub/AI credentials and build outputs are never included. No new table or RLS policy is needed.
- **Status.** Branch, ahead/behind (a quiet `git fetch` when a project is opened), changed files, the versions of every version file (`package.json`, `package-lock.json`, `Cargo.toml` + `Cargo.lock`, `tauri.conf.json` unless it points at `package.json`, `pyproject.toml`, `.csproj`, an extension's `manifest.json`; in the project folder and in a Tauri folder one level down) with a warning when they disagree, the last tag and GitHub release, the last Actions run, and badges for what the project is built with.
- **Git.** Run with `git -C`, no pager or prompts, `core.quotepath=false`, file paths only after `--` with `--literal-pathspecs`, and checked against the current status. Push and pull first use the user's own credentials; on an authentication failure they retry with the GitHub token as an `http.https://github.com/.extraheader` passed through `GIT_CONFIG_COUNT`/`GIT_CONFIG_KEY_0`/`GIT_CONFIG_VALUE_0` in the child's environment — never on a command line or in `.git/config`. Failures get codes (no identity, nothing to commit, hook failed, rejected, protected branch, secret blocked by push protection, workflow scope, no upstream, conflict, network, auth) and the page offers the fix. Pull is `--rebase --autostash`; a conflict aborts the rebase.
- **Changes.** Each changed file can be picked (staged) or left out; its diff is Project Backups' `DiffView` (HEAD against the file on disk, `project_backups::compare::bytes_diff`). Commit, Commit & Push (Ctrl+Enter / Ctrl+Shift+Enter), and "Generate with AI" from the staged diff (lock files left out, 14,000 characters at most). With nothing to commit the tab shows the commits since the last release (unpushed ones marked, `github_releases_recent_commits`) and the next steps: pull/push when needed, Build, Release, the folder, GitHub. Alt+1–4 switch tabs, Alt+R refreshes (F5 and Ctrl+R stay blocked app-wide).
- **Build.** Detected commands (a `build-all`/`release`/`dist`/`build` script with the right package manager, `tauri build`, `cargo build --release`, `dotnet publish`, PyInstaller, `go build`, `flutter build windows`) or a typed one. The project's own top-level script is its full build and comes first: its chain (`&&`, `npm run …`) and the named steps of a script file it starts (`Invoke-Step "App" { … }`, `==> App`; MYLE's own `build-setup.ps1`) show as a pipeline that lights up as the log reaches each step (`build/detect.rs`, `pipeline.ts`). `tauri build` is offered on its own only when no script runs it, and says so when `bundle.active` is off (the app alone, no installer); picking or typing anything else than the full build shows that, with a button back. A release built here runs the same command. It runs through `cmd /d /s /c` in a Job Object (cancel kills the whole tree), with colours off; the log streams in batches, is saved to `%LOCALAPPDATA%\…\internal\github-releases\logs` (10 per project), and errors and warnings (rustc, tsc, svelte-check, MSBuild, ESLint, esbuild, Vite/Rollup, electron-builder, NSIS, Python, Go) fill the Problems panel; a problem opens in VS Code or Cursor (`vscode://file/…:line:col`). Progress follows stages and the last build's length. Fresh installers, update files and signatures are listed with their SHA-256.
- **Release.** Patch/minor/major or a typed version; every version file (and the lock files) is set to it with a preview, keeping the files' formatting. Notes are written by hand, by AI from the commits since the last tag (and the diff), or polished. Checks first (version, files agree, GitHub remote, branch up to date, uncommitted changes, tag free locally and on GitHub, account, workflow or build command). Then: version files → build → commit → push → annotated tag → push the tag, then either a draft release with the files uploaded (streamed, 3 tries each) and published, or — **Actions mode**, picked by itself when a workflow runs on the tag — the workflow followed job by job, with its notes written to `docs/release-notes/<version>.md` when the workflow reads that folder. A failure before the push puts the files and commit back; after it, **Resume** carries on (remaining uploads, publishing). Monorepo apps tag as `<folder>-v<version>`; their earlier shared `v…` tags count as their last release (same major, not newer). Actions mode follows the run of the workflow the tag starts, found by its file (a tag can start several: MYLE's also starts MYLE Passwords, done in seconds); without notes, `release.yml` publishes GitHub's generated ones. Building here while a workflow also runs on the tag is a warning. The checks follow the form, fetching at most every 90 seconds, and only the newest answer is shown.
- **Releases (history).** The project's releases with downloads; edit title, notes and pre-release; delete one or several (their tags too, when asked); **combine** several: AI merges their notes into the newest, and one confirmation that names the release getting the notes and every release and tag to go saves the notes, checks GitHub kept them, and only then deletes the others with their tags (on GitHub and here). Nothing is deleted when saving fails; the kept release's tag, and any tag another release still uses, is never deleted; what could not be deleted is listed with **Try again**. **Tags without a release** (a failed or abandoned release leaves one) are listed apart, here and on GitHub, from every page of releases (drafts count); one, several or all are deleted on GitHub and here after a confirmation that names them, and the backend looks again first and refuses a tag a release uses.
- **GitHub account.** The GitHub CLI's sign-in (`gh auth token`, read once and checked with `GET /user`) or a pasted token, sealed with DPAPI in `%LOCALAPPDATA%\…\internal\github-releases\github-token.bin`. MYLE never installs anything by itself: a missing Git or GitHub CLI shows a button that runs `winget install` in a visible window, and "Sign in" opens `gh auth login --web` in its own console. Device-flow sign-in needs a registered OAuth App and is not built.
- **AI.** One OpenAI-compatible client for Groq (first; `openai/gpt-oss-120b`), Google Gemini (`gemini-flash-latest`), OpenRouter's free models (`openrouter/free`), DeepSeek (`deepseek-v4-flash`) and Ollama on this PC; the order and models are the user's. Keys are checked with the provider, then sealed with DPAPI (`ai-<provider>.bin`) and never sent back to the page. Signed in, they also go to the account, sealed with the password vault's key, so only while the vault is open; what the account could not hear (a key saved or removed offline, or behind a locked vault) is noted in the settings (`keysGoingUp`, `keysLeaving`) and done later (`settle_ai_keys` in `account/mod.rs`). A failure (429 with its wait, bad key, no credit, model gone) names the next ready provider and the page offers it; nothing is sent elsewhere unasked.
- Tests (`cargo test github_releases`): porcelain v2 status, remotes, tags and log, failure codes, token environment, version files (a MYLE-like layout, mismatches, format-preserving JSON/TOML edits, bumps), monorepos and their tags, workflows and tag patterns, build detection, the error parsers, the runner (a real `cmd`), artifacts, the AI requests and replies (a mock server with a 429), the GBR import and settings.

### Uninstall Apps

Shelved: not built and not in the app. The code, tests and this section's notes are in [`shelved/uninstall-apps/`](../shelved/uninstall-apps/README.md), with the steps to bring it back.

### System Cleaner

Measures and removes the usual Windows leftovers (`backend/src/cleaner/`, page in `frontend/app/pages/system-cleaner/`). The page sends category ids only; paths, patterns and the elevated script all come from the fixed table in `targets.rs` and from `cache-rules.json`.

- **Categories:** Temporary files (`temp`, only what is older than a day), Windows Update leftovers, Thumbnails, Prefetch, the Recycle Bin, and Windows Error Reporting (`errors`). Each has a title, a description, a hint, an icon and `may_need_admin` (set when at least one of its folders is readable only as administrator).
- **Caches of known programs** (`rules.rs`, `cache-rules.json`): browser, app, graphics shader and developer caches. To add a program, add a rule: its name, its folder, the cache folders in it (`*` is any one folder, such as a browser profile) and the programs that must not be running. The file is built into MYLE and never downloaded. A rule is refused unless its root is in the user's application data and the folder it empties is itself called a cache, so cookies, sign-ins and history cannot be named. `optIn` categories cost a slower start or a download and are ticked only from their card. A card appears only when one of its programs is on the PC.
- **Before a scan.** The ticks show empty, and Select all, Clean and the ticks wait for the first scan, with a not-allowed pointer: the scan measures everything and ticks it all. The light goes over every card the scan looks at until all of it is done, and at least once. **Scan everything** measures all of it anew, not only the system folders. After a clean the first number is what was freed, and what is left counts only what can still be ticked. A card's whole head ticks its box. Cards with system folders carry an "Admin" tag and are drawn fainter until the scan's UAC prompt is approved.
- **Measuring.** A scan is a read-only walk with a size and file count per category, reported over a channel; it can be cancelled. Files that are in use are counted and reported honestly ("Freed X · Y in use") instead of pretending they went.
- **Removing.** Categories the user picked are deleted; Recycle Bin contents go through the shell's own API (`recycle_bin.rs`), never a hand-rolled delete. Anything outside the current user's reach goes through the administrator helper (`elevated.rs`, `--cleaner-elevated-helper` over `elevated_pipe.rs`); a file the helper could not delete is counted as skipped (`skip()`), not as freed.
- **Downloads** (`downloads.rs`): the Downloads folder is listed with each file's size and date for the page to show, and deletion is by id with a re-check, never by a path the page names. Documents, and what is newer than a week, are kept; a folder is judged by everything in it, not by its own date.
- **Software Health** (`health/`, `SoftwareHealth.svelte`): eight read-only scans, four of what can be cleaned (leftovers of programs that are gone, broken uninstall entries, caches and logs of known programs, old setup files) and four of what apps may do (start-up and background, permissions, notifications, unsigned programs and odd extensions). The page sends ids; what an id points at stays in `FOUND`, so a change only ever touches what a scan listed. Files go to the Recycle Bin, a Registry key is exported first, every switch is written down with the value it had: the History puts them back.
  - **What a finding asks for.** `recommended`: surely left over, chosen by itself after a scan, and gone without a question. Not recommended: `review_reason` says why to look first. `blocked`: its program is open, or only an administrator may. `health-model.ts` turns these into the groups on the page (Safe to clean, In use by a program, Look first, Only an administrator…, Only to know); the page never reads meaning out of a text.
  - **Open programs.** Clean names them in its question and closes them after a yes (`closing.rs`), only the ones that were named; Steam stays while a game runs. A program closed by hand is noticed within seconds (`cleaner_health_recheck`, only while the page is in sight).
  - **No scan after a change.** Each answer carries the findings that are different now (`changed`: a switch that turned, something that turned out to be blocked); only a lost answer makes the page scan again.
  - **The layout.** The numbers and the button are at the top (`CleanerHero.svelte`, shared with Cleanup) and only the results scroll: `.workspace` takes the height that is left, not the height of its list.
  - To add a cache, add a `Rule` in `scans.rs` with what it is good for, and `careful` if somebody may miss something in it (then it is never cleaned by itself). A new kind of switch needs a flag and a line in `KINDS`.
  - Tests: `cargo test health`, `cargo test closing` (with stand-in programs, one that ends when asked and one that only hides) and `scripts/tests/software-health-*.test.mjs`. `install_locations` from here is reused by the Disk Analyzer's protection rules.
- A run holds the job registry (`Jobs::start("system-cleaner")`), so a delete cannot overlap with the Disk Analyzer's or a backup's.

### System Maintenance

Windows diagnostics and repairs, one at a time (`backend/src/maintenance/`, page in `frontend/app/pages/system-maintenance/`). The page sends an action id; the command, its arguments and the elevated script all come from the fixed table in `tasks.rs`.

| Section | Actions |
|---|---|
| **Quick fixes** | Flush DNS, renew the IP, restart Bluetooth, restart audio |
| **Repair** | `sfc /scannow`, `DISM /RestoreHealth`, an online disk scan, Network reset |
| **Windows setup** | Chris Titus Tech's WinUtil (its Minimal and Standard presets, or its own window), BIOS / UEFI, Auto login |

- **Administrator.** A shield on a button (`AdminShield.svelte`) means Windows always asks for approval; it comes from the card's `elevation` in `tasks.rs`. `IfNeeded` (only Renew IP) has no shield: it runs without rights first and asks, in the same run, only if that fails.
- Every tool is a `Tile.svelte`: a few words (`summary`), with the full `description` as its tooltip, or in the tile where the window has room (`layout.svelte.ts`). The page fills the window at each of its three opening sizes (`window_sizing.rs`); check it at 1280×720, 1920×1080 and 2560×1440, and at 125% and 150% scaling, with the output panel open and closed. Actions with the same `menu` share one button.
- Actions run one at a time. Those with `console` stream their output to the page's one panel (`OutputPanel.svelte`), which opens with the run. Long repairs that support cancellation show a Stop button. Exit code `3010` reports that the repair finished and Windows needs a restart.
- Elevated actions use `apps::process::run_elevated`. The elevated worker creates the log exclusively and writes through the same open handle. Commands send raw output through a pipe.
- The output is parsed into sections and bullet points (`output.ts`) rather than shown as raw log lines where a known tool produced it.
- **WinUtil** (`winutil.rs`) is what `irm https://christitus.com/win | iex` runs: that address leads to the latest `winutil.ps1` on GitHub. MYLE downloads it from the release, checks it against the SHA-256 GitHub publishes, locks it and runs it through the same hidden elevated worker, so no PowerShell window appears and its output streams to the console. With `-Preset` WinUtil is headless; without one its own window opens.

Two tools of **Windows setup** have their own state and backend:

- **Restart to BIOS / UEFI** (`backend/src/firmware_restart/`, `BiosCard.svelte`, `BiosRestartDialog.svelte`, `bios.svelte.ts`): `shutdown /r /fw` with fixed arguments through one UAC prompt, offered only when Windows itself started through UEFI. It holds the exclusive job, maintenance and Game Saves lanes, and the page's operation gate (`firmware-restart`), until Windows has answered.
- **Auto Login** (`backend/src/autologin.rs`, `AutoLoginCard.svelte`): downloads the owner's Auto Login tool (a rebranded Sysinternals Autologon) from Google Drive to a folder of its own in `%TEMP%`, runs it as administrator and deletes it once it is closed. The rebranding broke Microsoft's signature, so MYLE checks a fixed SHA-256 instead: **replacing the file on Drive needs the new `SHA256` and `SIZE` in `autologin.rs`**, or the card refuses it. The password is typed into the tool; MYLE never sees it.

### Disk Analyzer

What is filling a drive or a folder (`backend/src/disk_analyzer/`, page in `frontend/app/pages/disk-analyzer/`), written from scratch: a treemap, the folder tree, the largest files, file types, moving items to the Recycle Bin — and, below those, **Cloud Storage**. No administrator rights, except one prompt when a fast scan starts its helper.

- **Scanning** (`scan.rs`). The page sends one path: a drive chip's root or a folder from the picker. Each folder is opened once (`CreateFileW` with `FILE_LIST_DIRECTORY`, `\\?\` paths) and read in 128 KB batches with `GetFileInformationByHandleEx(FileIdExtdDirectoryInfo)` (`FileIdBothDirectoryInfo`, then `FileFullDirectoryInfo`, where a file system refuses it): size, size on disk, attributes, reparse tag and date for many entries per call, and no file is ever opened. A `std::thread::scope` pool (the logical CPUs, at most 8) shares a stack of folders to read; each finished listing goes to the one thread that owns the results. Junctions, symbolic links, mount points and app execution aliases are listed as links of size 0 and never followed; a OneDrive folder (`IO_REPARSE_TAG_CLOUD*`) is walked like any folder. Cloud placeholders (`RECALL_ON_DATA_ACCESS`, `RECALL_ON_OPEN`, `OFFLINE`, cloud tags) count their size, take the size on disk as reported (often 0) and are never opened. A folder that cannot be read is counted (`inaccessible`) and the walk goes on. Hard links are not known without opening files, so on the Windows drive a hard-linked file (WinSxS) counts once per link; the page says so (the fast scan counts it once). Progress goes out at most 10 times a second (`Throttle`, tested with a fake clock); a new scan, `disk_analyzer_cancel` or closing the app stops a running one.
- **Results** (`tree.rs`). One flat list of 40-byte nodes (sizes, parent, the name's place in one shared buffer, extension, kind, flags, date); a folder's children are added together, so a folder keeps only where they start and how many. Totals are summed bottom-up in one pass from the end. The page never gets the whole tree: it asks for a page of a folder's children (sorted by size, name, files or date; at most 500, plus what is left as "N smaller items"), a treemap of at most 20,000 nodes as flat arrays (big folders are opened first; entries below `minBytes`, about 9 pixels, are merged per folder), the 1,000 largest files (worked out once, or filtered by name), and file types (the scan's 20 largest extensions, the rest as "Other types"). Every answer carries the scan's id, and an id from an earlier scan is refused.
- **Recycle Bin** (`delete.rs`, `protect.rs`). By ids only, while no System Cleaner run holds the job registry (`Jobs::start("disk-analyzer-delete")`). Each item is checked again just before it moves: still there, inside the scanned folder (compared by path parts), not a link, the same kind as in the scan, and not protected. Protected, whatever the page sends: drives, the scanned folder, Windows and everything in it, `Program Files` / `Program Files (x86)` / `ProgramData` themselves (what is inside goes with a warning), `System Volume Information`, `$Recycle.Bin`, `$WinREAgent`, `Recovery`, `Boot`, `EFI`, the page/hibernation/swap files, `DumpStack.log*` and every `$` name at a drive's root, system files directly under a root, `Users`, every profile and its main folders (and the current user's known folders wherever they were moved), MYLE's install and data folders, the folder of every installed program that says where it lives (`InstallLocation` of the Uninstall keys, through `cleaner::health::install_locations`: "uninstall it from Apps instead"), every running program's file and the folder it runs from (`processes.rs`: "close it first"), and any folder that holds one of those. A program or game that names a drive, a profile, Documents or a folder holding one of those keeps that place's usual rule, so a bad registry entry cannot claim a whole folder. Some things go only after a warning that names them, shown with each item in the question before anything moves: what is inside an installed program (the closest one names it) or the folder of a running one, browser data in every profile (Chrome, Edge, Brave, Vivaldi, Chromium, Yandex, Opera, Opera GX, Firefox, LibreWolf, Waterfox, and Thunderbird's mail) and the folders that hold it, the save folders Game Saves found in its last scan (`game_saves::known_save_folders`) and the folders that hold them, and what is inside `Program Files` or `ProgramData`. The confirmation and the move each take the job lock, so the two cannot interleave.
- **The page.** `fill: true`: drive chips with a used/free bar, Choose folder…, Size / Size on disk (on disk by default, kept and synced with the other view choices), Scan / Cancel. The folder list draws only the rows on screen (a folder of 100,000 entries scrolls like a short one); ↑/↓, →/←, Enter (show in the treemap), Space and Del work there, and every action is in the context menu too. The treemap (`treemap.ts`, the squarified layout of Bruls, Huijsen and van Wijk, pure functions tested in Node) is drawn on a canvas, again only when the data or the size changes; hover, selection and the kind in focus go on a second canvas, and the tooltip (`lib/tooltip.svelte.ts`) and the right-click menu (`lib/context-menu.ts`) find the item in the layout's flat arrays. Double-click opens a folder, Backspace or Alt+← goes up. Colours go by kind of file, not by extension (`palette.ts`: video, images, audio, archives and disk images, apps and games, documents, code and data, system, other, from a fixed extension table), muted, one set per theme; the treemap, File types and Largest files share them. The legend under the map has one chip per kind with its size; a chip dims everything else. The three tabs are **Folders**, **Largest files** and **File types** (arrow keys move between them).
- **Recycle failures.** The action never falls back to permanent deletion by itself. When Windows cannot recycle an item, the result includes its node id and `canDeletePermanently`, and the page offers a separate **Delete permanently** with another danger confirmation naming the items and their logical size (including online-only files). `disk_analyzer_delete_permanently` repeats the same id, path, link, protection and job checks; only its shell mode differs.
- **Deletion progress** forwards the shell's `UpdateProgress` work estimates, throttled to ten a second. The bar includes work inside the current folder and sweeps while Windows has not provided a total. From the press of Scan the drive cards are folded behind **Change drive**, so the page does not jump around the results; those take the height that is left, with a minimum, and the page scrolls in short windows so the map and its legend stay reachable. Folder frames use five stable muted accents, separate from the file-type colours.
- **Fast scan** (`mft.rs`, `elevated.rs`). For a whole fixed NTFS drive (`mftPossible`) with the fast scan on (the default; kept per PC as `myle.diskAnalyzer.fast`, not synced), `disk_analyzer_scan` gets `fast: true` and reads the drive's file table instead of walking it, as WizTree does — written from the public NTFS layout, not from any other program. Opening `\\.\C:` needs an administrator, so it goes through the elevated helper on the `elevated_pipe` pattern (`--disk-analyzer-elevated-helper`, one UAC prompt, then reused until idle for half an hour). The app asks by drive letter only (`{"op":"scan","drive":"C"}`); the helper checks the drive is fixed and NTFS and answers with a JSON line followed by bytes (`serve_with_payload` / `Session::ask_with_payload`: an 8-byte length, then the payload) — a compact snapshot of the files in use (record number, folder or not, attributes, reparse tag, date, size, size on disk) and their names with their folders, never the volume handle. Reading: the boot sector gives the sector, cluster and record sizes and where the table starts; the table's own record 0 gives its data runs (and, through its attribute list, the extension records holding more of them when it is very fragmented); the table is then read in 4 MB chunks, and each record has its update sequence checked and put back, then `$STANDARD_INFORMATION`, `$FILE_NAME` (every name but the 8.3 ones, each with its folder's reference), `$DATA` (the main stream's size; on disk, the clusters every stream's data runs really point at, so a hole takes nothing, a cloud placeholder takes nothing, a WOF-compressed file takes its compressed stream, and `$BadClus` takes nothing), `$INDEX_ALLOCATION` and `$REPARSE_POINT`. Extension records add to their base record.
- **Cloud Storage** (`backend/src/cloud/online_only.rs`, page in `disk-analyzer/cloud-storage/`). Below the map: make a cloud app's files **online-only**, so they stop taking space on this PC while staying in the cloud. Google Drive, MEGA, Dropbox and OneDrive are listed with their synced folders and a `mode`:
  - `native` — MYLE can do it itself by setting the file's cloud attribute (Google Drive's Online only, and any other app Windows exposes a sync root for).
  - `guided` — the app needs its own controls, so the page shows what to press.
  - `unavailable` — nothing found on this PC.
  The run reports `visited`, `requested`, `alreadyOnline`, `pendingUploads`, `skipped`, `failed`, `foldersRequested`, `foldersAlreadyOnline` and the file it is on, over a channel, and can be cancelled. Google Drive's cache is cleared through Drive's own storage window (the page waits for it), and the answer says how much was cleared, that it was already empty, or that the window was not opened.
- Tests: `cargo test disk_analyzer` (a temp tree with an empty folder, a path past 260 characters, Greek and emoji names, a junction that must not be followed, a folder an ACL locks, cancelling; totals, pages, top files, file types, removing; every protected rule; the re-checks and a real move to the Recycle Bin, which is taken back out of it; the file table on synthetic records and a small volume image whose table is in two pieces: boot sector, update sequence, data runs, an extension record, a hard link, a junction, a WOF file, a deleted record and a reused folder; the snapshot's bytes; the helper over its pipe) and `scripts/tests/disk-analyzer.test.mjs` (the layout, the colours, the rows, the page state). `cargo test measure_a_whole_drive -- --ignored --nocapture` scans `C:\` (or `MYLE_SCAN_ROOT`) and prints the numbers; from an elevated terminal, `cargo test mft_matches_the_walk -- --ignored --nocapture` reads `C:`'s file table (or `MYLE_MFT_DRIVE`'s), walks the same drive and prints both.

### Auto Clicker & Macros

Repeat clicks, or a sequence of recorded points (`backend/src/autoclicker/`, page in `frontend/app/pages/auto-clicker/`). It sends real input through Win32 `SendInput`, so it works in any program.

- **Two modes.** *Simple clicker* clicks wherever the cursor is; *multi-point sequence* moves to each saved screen coordinate and performs its configured clicks there. Negative coordinates are allowed, for a monitor to the left of or above the main one.
- **Timing.** Millisecond intervals internally (10 ms minimum, 24 hours maximum); the simple editor also shows seconds. In a sequence, the interval separates clicks and the transition delay runs after each step, including before a repeated pass. A click count counts one single or double action, not the down/up pair.
- **Repeat.** A finite count must be positive; unlimited runs until Stop or F6. Simple mode takes an optional finite click count through the same control.
- **Countdown.** A 3-second start countdown, cancellable, leaves time to move away from the Start button. Every wait (countdown, interval, transition) is interruptible, and Stop never leaves a mouse button held down.
- **F6.** Registered with `MOD_NOREPEAT` only while the page is open, and until a run has ended: other programs keep the key the rest of the time. It starts the last valid profile or stops a running or picking operation. A conflicting registration is reported on the page; nothing is silently replaced. A profile never starts by itself when the app opens.
- **Pick a location.** Temporarily hooks physical left clicks outside MYLE and consumes the chosen down/up pair, so the target is not activated; injected clicks are ignored. It cleans up on success, on Stop/F6/Escape, on a 30-second timeout and on exit. Clicks inside MYLE's window still reach it, so Cancel and moving the window work.
- **Profiles.** Versioned JSON in the roaming folder, with the active selection, validated bounds and unique ids (100 at most). Writes are atomic and keep the previous file on error; a malformed file is reported, never silently overwritten.
- **Code.** `model.rs` validates, `engine.rs` runs the schedule (driven by a fake driver in tests, so no real clicks), `native.rs` is the Win32 input, `store.rs` persists, and `mod.rs` orchestrates and emits `autoclicker-status`. The page is `api.ts` + `model.ts` + `state.svelte.ts` + `AutoClicker.svelte` + `StepEditor.svelte`.
- Tests: `cargo test autoclicker` (malformed and oversized configs, finite/infinite boundaries, click and step counts, cancellation during countdown, interval and transition, worker exclusion, profile round-trips, the native event builder's paired events) and `scripts/tests/auto-clicker.test.mjs`, `auto-clicker-state.test.mjs`.

### Password Manager

An end-to-end encrypted vault (`backend/src/passwords/`, page in `frontend/app/pages/password-manager/`). The vault itself — encryption, entries, 2FA codes, passkeys, imports, website icons, sync and the account's Supabase sign-in — is the `myle-vault` crate in `backend/vault/`, shared with MYLE Passwords for phones. `backend/src/passwords/` keeps what only Windows does (Windows Hello, the clipboard, the browser extension's host, filling Windows programs, reading pictures with WIC) and the commands.

- **Keys.** The master password gives a master key through Argon2id (64 MiB, 3 passes). A random vault key encrypts each entry on its own with XChaCha20-Poly1305. The associated data is `entry id | revision`, so a ciphertext cannot be moved to another entry or rolled back unnoticed. The vault key is stored only wrapped: by the master key, and by a 52-character recovery code shown once, to print, save or copy. Changing the master password re-wraps it; entries are not encrypted again. A new recovery code can be made any time: its number is sealed with it, so an older copy of the vault never brings the earlier code back. How hard a password is to guess is `strength.rs` (zxcvbn).
- **On this PC.** `%APPDATA%\ThomasThanos\MakeYourLifeEasier\passwords.vault` holds only ciphertext (titles, user names and addresses are encrypted too). It is written whole or not at all, and earlier copies stay beside it, as sealed as it is: the version before the last change and the last one of each of five days (`store.rs`). A file that does not open is replaced by the newest that does, and the page says so. Keys and decrypted entries live only in Rust and are wiped (`zeroize`). The page never gets the vault key; a password reaches it only when revealed. Copying goes from Rust to the clipboard, marked to stay out of clipboard history and cloud clipboard, and is cleared after the chosen time (30 seconds by default), or when MYLE closes. The vault locks after the chosen idle time (5 minutes by default), the moment Windows locks, and when the PC sleeps; half a minute before it locks by itself the page offers to stay open, and what was being written is kept sealed until it opens again. Only what the user does counts as use: the page, and filling, saving or a new password from the extension at the user's click; look-ups from the browser and the sync never keep it open.
- **Windows Hello.** Optional, per PC (`passwords/hello.rs`); opening the page asks it at once if the window is in front (never when the vault locks while the user is on the page). Turning it on makes a Windows Hello key (`KeyCredentialManager`, in the TPM where there is one) and has it sign a random challenge; that signature (RSA PKCS#1 v1.5, the same every time for the same data) is hashed into a key that wraps the vault key. Only the wrapped key and the challenge are stored, sealed with DPAPI in `%LOCALAPPDATA%\ThomasThanos\MakeYourLifeEasier\data\internal\passwords-hello.bin`, never synced. Opening the vault this way has Windows Hello sign again, which it does only after the user's PIN, fingerprint or face. A changed master password keeps it working (the vault key is the same); another vault, or a Hello reset, turns it off and the master password opens the vault. Windows draws the prompt in its own program (`CredentialUIBroker.exe`), which can open behind the browser: MYLE finds it by its window class, or else by that program, and brings it forward (`focus_prompt`, sharing the front program's input for that moment). A sign-in waiting on the vault asks only once MYLE has the focus, or after 1.5 seconds, and the browser's host hands MYLE the right to come to the front (`AllowSetForegroundWindow`) for the requests that bring it forward.
- **Generator.** `backend/vault/src/generator.rs`: random characters (8–128, every chosen kind at least once, no modulo bias) or passphrases from the EFF's large wordlist (`eff_large_wordlist.txt`, CC BY 3.0 US; 7,775 words, about 12.9 bits each; 3–12 words, a separator of up to 3 symbols, capitals and a digit on request). `Options` takes both, so a page that sends only the old fields still gets a password.
- **Guarding it.** After three wrong master passwords (or recovery codes) each try waits longer, doubling up to a minute. Exporting a backup asks for the master password again even while the vault is open, and an import reads only the file just picked in its dialog, never a path the page names. An entry that does not open with the vault key (damaged, or not made with it) is left out and counted instead of keeping the whole vault shut; the page says how many. A shown password, and the password history, hide again after 30 seconds.
- **Sync.** Two Supabase tables with row security per user: `password_vault` (header) and `password_items` (one sealed row per entry, deletions as tombstones). Create them with `docs/supabase/password-manager.sql`. Every change is sent with compare-and-swap on the revision the PC last saw. An entry changed on two devices is merged once unlocked, field by field (`merge.rs`): the last version both had is kept sealed while there are changes, so each side's own changes stay, and where both changed a password the other goes into the history. Deletions are sealed with the vault key too, with their time (`myle-tombstone|id|revision`), and nothing from the account is taken in while the vault is locked: every row must open with the key first, so someone with the account alone can neither add nor delete entries (a row that does not open is refused, and this PC's version goes back over it one revision up). A second PC takes the account's vault and opens it with the same master password.
- **More than logins.** An entry has a `kind` (`vault/src/kinds.rs`; on the page `kinds.ts`): login, card, identity, secure note, Wi-Fi network or software license. A login has none written, so older vaults and copies of MYLE read it as before; an older copy shows any other kind as a login without a password and saves it back whole (`Entry.extra`). What a kind comes with, and any field the user adds to anything, is a `Field`: a fixed id for a kind's own (`card.number`), a random id and a name for the user's. The ids in `SECRET` are secret whatever a file or the page says: the page lists them with no value (`null`, which sent back keeps the saved one, never an empty text) and asks for one at a time (`passwords_reveal`, `passwords_copy` with the field's id). A card's brand and last four digits come from the app. Only logins count in the security check, fill in, or are ever told to a browser (`Vault::logins`, `login_for`). Tags are any number per entry, one whatever its letters' case. A Wi-Fi network's QR code is drawn by the app (`passwords_wifi_qr`). To add a kind: its fields in `kinds.ts`, its secret ones in `SECRET` too (a test compares the two), its icon in `EntryIcon.svelte`.
- **Asking first.** An entry can be guarded (`Entry.guarded`; a new or imported card is): its password, notes, secret fields, codes, history and passkeys are given only after the user confirms it is them, for a minute and for that entry alone, even while the vault is open. The gate is in the vault itself (`entry_for_secret`), so no command can forget it: it answers `CONFIRM_FIRST`, the page's API asks and tries again (`asking` in `api.ts`), and the browser bridge asks before it answers a website (`confirmed_for_browser`: 22 seconds, inside the extension's 30, or two minutes for one that says it waits). Windows Hello confirms, or a phone's face or finger, else the master password (`passwords_confirm`). Taking the guard off, or making a secret field plain, asks too. An older MYLE keeps the mark and does not ask.
- **Activity.** What was shown, copied, filled in, changed or exported on this device, for three months (`vault/src/activity.rs`): names and places, never a value. Sealed beside the vault like the icons (`Beside` in `vault.rs`), never synced, and gone when the user turns it off.
- **Devices.** Each device writes a row of its own in `password_devices` (`docs/supabase/password-devices.sql`; without the table everything else works), its name sealed with the vault key (`vault/src/devices.rs`). Removing one leaves a sealed note in its row: only the vault key can write it, so the account cannot wipe anyone's vault. The device reads it at its next sync, or at its next unlock if it was locked then, deletes its copy with everything beside it, turns quick unlock off and signs out. One that never comes online keeps what it has, and the page says so.
- **Recently deleted.** What is deleted, here or on another device, stays 30 days on this one, sealed, and comes back from there; a deletion can be undone at once too.
- **Security check.** Weak, reused and old passwords and sites without https, from what is in the vault, and a score out of 100 with what each costs (`safety.ts`). Which logins could have 2FA codes or a passkey comes from a list that goes out with MYLE (`two-factor.json`, from 2FA Directory and Passkeys Directory; `node scripts/update-2fa.mjs` before a release now and then), so nobody is asked about the user's sites. "Change" opens the site's own page for it when it has one (`vault/src/change.rs`, `/.well-known/change-password`). Known leaks when the user asks, or every week while the vault is open once they turned that on; what was found is kept sealed (`leaks.rs`): Have I Been Pwned gets the first five characters of a password's SHA-1 and answers with every leaked one that starts so; the comparison is made here.
- **In and out.** Imports (`import.rs`: the CSV that browsers and password managers export, and Bitwarden's JSON) bring 2FA keys, password history, custom fields and tags too, and Bitwarden's cards, identities and secure notes, say before anything is added what comes in and what does not, and fill in what an earlier import of the same file missed. A backup is opened once before "Saved" is said. CSV export is plain text and has only the logins (their own fields go into the notes): it says so, warns, and offers to delete the file.
- **Files.** An entry can have files (`vault/src/files.rs`): up to 20, of 10 MB each. Each has a key of its own inside the entry (`Entry.files`), so it is as safe as the entry and syncs with it; the file itself lies encrypted (XChaCha20-Poly1305) in `passwords-files/` beside the vault and, signed in, in the private bucket `password-files` (`docs/supabase/password-files.sql`; without it a file stays on its device and the page says so), under the user's id and its own, with neither name nor type. After each sync `files::sync` sends what is only here and deletes what is over; a device fetches a file the first time it is opened. What is where is on the shelf (`Beside::Files`). Taken off by the user, a file goes at once; one nothing in the vault speaks of any more waits 31 days (`GRACE`), as the entry may still come back on another device. A backup takes the files along when asked (`Backup.files`, encrypted as they are; an older MYLE passes them by). Only pictures are shown in the page, by their first bytes.
- **SSH keys and the agent.** The kind `sshKey` (`vault/src/ssh.rs`, with the `ssh-key` crate) keeps a key in OpenSSH's format without a passphrase, its public half and its fingerprint; they are made (Ed25519) or read (Ed25519, RSA, ECDSA P-256) in Rust and never edited. The agent (`passwords/ssh_agent.rs`, off until turned on, `Prefs.ssh_agent`) speaks OpenSSH's protocol on `\\.\pipe\openssh-ssh-agent`: it lists public halves while the vault is open, asks for the vault when it is locked (then not again for ten minutes unless it was opened), and signs only after Windows Hello, which says which program asks and what for; anything else is refused. RSA signs with Windows' own cryptography (CNG), as the `rsa` crate has a known timing weakness (RUSTSEC-2023-0071). Windows' `ssh-agent` service holds the same pipe, and Git's own `ssh` does not look there: the page says so, and sets `core.sshCommand` only at a click. A debug copy (`MYLE_COPY`) has a pipe of its own and never raises Windows Hello.
- **Shared vaults.** Entries several people have (`vault/src/spaces.rs`), up to 10 vaults of one's own, 10 members, 1000 entries each. What each part answers for:
  - *People* (`people.rs`). A person has two P-256 key pairs, made the first time they share and kept in their own vault (`Vault::own_field`, `person`): one that keys are locked to (HPKE, RFC 9180: DHKEM(P-256), HKDF-SHA256, ChaCha20-Poly1305), one they sign with (ECDSA). The account is never asked whose key is whose. An invitation's code holds 128 random bits; its id in the account and the keys of both messages come from them one way. Both screens then show six words made from both people's keys and something new from each side, and nothing is handed over before the user says they are the same. The new part matters: with the keys alone, someone who has read the code and stands in between could look for two made-up keys with equal words beforehand.
  - *Sealing* (`sealing.rs`). A shared vault has a key (an epoch) that its owner hands to each member, and a list of members the owner signs, seals and counts: an earlier list is never taken back (`seen.<id>` in the user's own vault, on all their devices). Everyone has the same key, also who may only look, so each entry and deletion is signed by its writer over its vault, id, revision and content, and is taken in only if the list says the writer may write. The owner alone puts a version back over one that is not genuine.
  - *Taking someone out, or letting them do less.* The account cuts them off first, their last changes are taken in on the old list, and then there is a new key and the owner seals and signs everything again (`Space::reseal`). Their MYLE deletes its copy only on the owner's signed word; without one the copy stays and is only looked at.
  - *Records* (`shelf.rs`) are put, deleted, merged and sent the same way in every vault; `Sealing` is the only difference. A shared vault's entries lie open among the user's own under ids like `vault:entry`, so whatever reads entries knows nothing of this, and nobody can send one that takes another's place. An export, a backup, an import and "Delete everything" are about the user's own alone. Favorites are each member's (`shared.favorites`).
  - *The account* (`sharing.rs`, `docs/supabase/password-spaces.sql`) sees who shares with whom, what each may do, how many entries there are and when they change. Its rules check members and roles as well, but nothing rests on them. A sync asks for the entries before the members, so whoever wrote one is in the list by then. Without the SQL, sharing says it is not set up.
  - To try it between several debug copies: `MYLE_COPY=<name>` and `MYLE_ACCOUNT=<address>,<user id>,<name>` sign a debug build in to a made-up account (the token is the id itself). The ignored test `people_share_a_vault_through_the_account` does the same without windows (`MYLE_TEST_ACCOUNT=<address>`).
- **Emergency access.** Someone the user trusts can ask for their passwords, and gets them if the user does not say no in time (`vault/src/emergency.rs`): up to 5 contacts, a wait of 1 to 30 days, 7 unless chosen.
  - *What they get.* Never the vault's key, which would open whatever comes later as well: a copy, with a new key each time, locked to the contact (HPKE) and signed by the user, bound to this contact and this very text. In it are logins, 2FA keys, cards and notes (`for_contact`). Not in it: passkeys, private SSH keys, files, old passwords, shared vaults, and entries the user leaves out (`Entry.left_out`). A device makes one after a sync, at most once a day and only if something changed; at once when something is left out or put back. The contact looks at it in memory (`Unlocked.guest`), under ids of its own; it is never saved, and goes when their vault locks.
  - *Becoming one* takes the same invitation and six words as a shared vault, and then the master password, as an export does: the copy also holds what otherwise asks for the user each time.
  - *The waiting* rests on the account (`docs/supabase/password-emergency.sql`), whose rules give the copy out only once the time is up by its own clock, or the user said yes. It cannot read the copy, and the contact cannot get at it alone; the two together could skip the wait, and the page says so. An ended access leaves no copy behind.
  - *Asking* goes only through the function `supabase/functions/emergency`: it writes to the user first and starts the time only when the mail service (Resend) has taken the email, so nobody gets in without the user having been written to. A second email goes out in the last 24 hours. MYLE tells as well, also while the vault is locked (`emergency::look`, after every sync). After a "no" there are three days before the next request.
  - *Saying no without signing in.* Each email has a link to `site/emergency/` with a token after the `#`; the account keeps only its hash. The page does nothing until its button is pressed, as mail programs open links by themselves, and `password_emergency_deny` can say no and nothing else.
  - *Setting it up*, once: `password-spaces.sql`, then `password-emergency.sql`; a Resend account with the sending domain verified and click tracking off (it would rewrite the link); the secrets `RESEND_API_KEY` (sending only) and `MAIL_FROM` in the Supabase project; `supabase functions deploy emergency --no-verify-jwt` (it checks who asks itself; reminders come without a sign-in); then `password-emergency-reminders.sql`, whose hourly schedule shows the function a secret the database made for itself (`password_emergency_clock`). Until then the page says that emails are not set up, and nobody can be added.
- **Sending by a link.** `vault/src/share.rs` picks the values the page names (never a 2FA key; a guarded entry asks first), encrypts them with AES-256-GCM and puts the ciphertext in the account; the link (`…/share/#<id>.<key>`, `.p` after it when there is a password) goes to the clipboard from Rust. The key is after the `#`, which no browser sends to a server. HKDF-SHA256 makes two things of it: the cipher's key, and a token the account keeps only a hash of; a password is stretched (PBKDF2, 600,000 rounds) and mixed into both. `share_open` (`docs/supabase/password-shares.sql`; without it the rest works and Send says it is not set up) gives the ciphertext out only for the right token, counts it in the same step, ends the link at the tenth wrong one and empties what is over. The page is `site/share/` (`site/assets/share-open.js` is the other half of `share.rs`: change them together, `share-page.test.mjs` holds both to the same numbers); it asks for nothing until its button is pressed, so a chat's preview of the link does not use it up, writes only text, and has rules of its own in `site/_headers`. MYLE's list of links is in the same rows, sealed with the vault key (title and key), so every device can copy one again or end it. The whole way can be tried with `cargo test a_link_goes_through -- --ignored` and `MYLE_TEST_ACCOUNT=<url>,<user id>` pointing at a Postgres of its own behind the few PostgREST calls it makes.
- **Email aliases and user names.** `vault/src/aliases.rs` makes a new address for a website at the user's account with addy.io or SimpleLogin, by the API each documents. Its key is checked, then kept sealed in the vault's own note (`alias.*` fields of `NEVER_ID`) and synced; the page and the browser hear only which service it is. DuckDuckGo is left out: it documents no API. A random user name is two words and a number (`generator::username`). Both are next to a login's user name (`NewName.svelte`), in the generator, and in a sign-up form's menu in the browser (`username`, `alias`; the `logins` answer says whether aliases are set up).
- **Website icons.** The list shows each website's icon (`vault/src/icons.rs`, `Favicon.svelte`; on by default, off in the vault's settings, which deletes them). The app asks each website itself, so no icon service learns the vault's sites: only public names over https, never an IP address, `localhost` or a local, `.arpa` or `.onion` name, following redirects itself and turning `http://` ones into `https://`. It reads the home page up to `</head>` for `<link rel="icon">` and Apple touch icons (or a `<meta http-equiv="refresh">` page), then `/favicon.ico`, and keeps an answer only if its first bytes are an image's (PNG, ICO, GIF, JPEG, WebP or SVG, 200 KB at most, drawn by `<img>` so an SVG's scripts never run). Icons are kept in `passwords-icons.bin` next to the vault, sealed with the vault key, read when the vault opens and fetched again after a month (a site without one after a week). Sites that block background clients use the icons bundled in `backend/vault/src/site-icons/` (see its README), for those exact registered domains and their subdomains only. The extension gets a site's icons from that cache with its answer; the browser never fetches them.
- **2FA codes.** An entry can keep a TOTP key (`vault/src/totp.rs`, RFC 6238: SHA-1/256/512, 6–8 digits, 10 s–5 min), sealed in the entry as an `otpauth://totp/…` link, so it syncs and backs up with it. The editor takes the key or its link, or reads a QR code (`vault/src/qr.rs`, `rqrr`) from a snip on the clipboard (`CF_DIB`) or a picture file (Windows' own decoders, WIC); the page only ever gets the codes (`passwords_totp`, which never counts as using the vault) and whose key it is. The extension fills a code into a site's 2FA field (`autocomplete="one-time-code"`, a name like `otp`/`2fa`/`verification-code`, or a row of one-digit boxes) for a login saved for that site, by the same rules as a password. Entries keep fields a newer MYLE adds (`Entry.extra`), so an edit on an older copy never drops them; copies up to 9.1.1 still drop the 2FA key and passkeys of an entry they edit.
- **Browser filling.** `extension/` is the Manifest V3 extension for the Chromium browsers (Chrome, Edge, Brave, Vivaldi, Opera, Arc, Thorium); `extension/firefox/` has the manifest for Firefox and its forks (Zen, LibreWolf, Waterfox, Floorp). The shared files are copied next to it by `node scripts/prepare-extension.mjs` (they are not committed, and the bundle and `cargo` builds need them there). Its files are plain scripts, read by both manifests in the same order: the page's (`content/`) share one object that the page cannot see, the background's (`background/`) one scope, and `scripts/tests/extension-files.mjs` loads them the same way for the tests. Both background scripts load `psl.js`, the Public Suffix List, so the extension counts `a.github.io` and `b.github.io` as two sites as the app does; after a `psl` crate update, run `node scripts/update-psl.mjs`. Chromium uses `background.service_worker`, Firefox `background.scripts`. The extension talks to a native messaging host (`com.thomasthanos.myle`): this same program, started by the browser with the extension's id (`run_native_host` in `passwords/browser.rs`). Quick questions share one line (`connectNative`, closed after a minute of quiet) instead of a new program for each; a passkey, which waits for the user, gets its own. The host checks the id and that a browser started it, then passes each request over a per-user named pipe to the running app, which answers only a host that is the same program. The app answers only while "Browser filling" is on and the vault is unlocked, only for https pages (or `localhost`), and a password only for an entry saved for that site (same host, or same registrable domain by the Public Suffix List). Nothing is filled without a click. Browser filling is on by default (`Prefs.browser_filling`; a vault made before that had it turned on once, `filling_default_applied`, and the user's choice stands after that). While it is on, the app writes the host manifests to `%LOCALAPPDATA%\ThomasThanos\MakeYourLifeEasier\data\native-messaging` and registers them under `HKCU\Software\{Google\Chrome, Microsoft\Edge, BraveSoftware\Brave-Browser, Chromium, Mozilla}\NativeMessagingHosts`, with Vivaldi, Opera and Arc using Chrome's registration, Thorium Chromium's and the Firefox forks Mozilla's (the browsers the host accepts are `BROWSERS` in `browser.rs`, by program file name), and `ensure_registered` checks that on every start. The store listing is `https://chromewebstore.google.com/detail/mifjffbnaeeljjfboiglbcoaokgdilca` (`package.json` → `myle.extensionUrl`); the packed zips keep the manifest free of `key`, which is what makes the store id differ from a folder install's id.
- **Locked or closed.** When a passkey request arrives at a locked vault, or MYLE is closed on a site known to have a passkey, the prompt offers to unlock or open MYLE (`open`) and then waits for the vault (`waitUnlocked`, ended by `stopWaiting`), carrying on by itself. A status answer that names no vault state ends the wait at once and says the copy of MYLE is older than the extension, instead of polling for two minutes and then blaming the vault.
- **Menu, offers, codes.** The menu opens by itself only where there is something to give (never on a newsletter form), with all the site's logins, filtered as the user types; Ctrl+Shift+L opens it in the field in use (`commands.open-menu`; MYLE, which holds the same keys for Windows programs, hands them on to a browser whose extension uses them, `hand_on` in `windows_fill.rs`). A name typed on an earlier step is kept for that tab only, so the login is saved with it. After a sign-in the page is watched for 30 seconds; the offer (`background/offers.js`) lives in the background's memory, with a time limit, and names the login it would change. With MYLE closed it is still made, and Save opens MYLE. "Never here" is kept sealed in the vault (`NEVER_ID`) and syncs with it.
- **The whole vault in the popup.** The Vault tab (`popup/vault.js`) searches everything (`search`: names, user names, sites, tags, fields that are not secret), shows one item (`item`), and adds or changes a login (`saveItem`; what it does not show stays as it was). MYLE's side is `backend/src/passwords/browser_vault.rs`. The background takes these requests from the popup only (`forPopup`), names come and never a secret: `copyItem` puts the value on the clipboard from MYLE. "Open" opens a login's website and fills that login once, on its own site, in that tab, within a minute (`openSite`, `launched`). A guarded item's request carries `patient`, so MYLE, its host and the extension wait two minutes for Windows Hello instead of half of one, on a program of its own.
- **The number and the right click** (`background/menus.js`). `siteCounts` answers how many logins each site has, for all of them at once; the extension keeps that in the browser's memory for a minute, so a page being opened asks MYLE nothing more, and there is no number with the vault locked. The menu of a right click fills a login or a new password in the field, or copies one of the site's login (asking which, on MYLE's card, when there are more).
- **Cards and addresses** (`content/forms.js`, `background/forms.js`). A field is known by `autocomplete="cc-*"` and the like, else by its name and label in the usual languages; a card's form needs a number with a date or a code, an address two of a street, a city and a postcode. MYLE gives only the values of the fields that are there and on screen (`formFill`, `wants`), never a PIN or a document's number, only over https. A form in a frame of another site says whose it is; a frame with no room for a menu (one field each, as Stripe's) has its page ask on MYLE's card, and the background, not the page, remembers which site asked. A typed card that is not in the vault is offered on that site's next page, by its last four digits, without its security code unless that is ticked, and saved guarded.
- **The right website?** (`content/guard.js`, `vault/src/lookalike.rs`). On a website the vault has no login for, a typed password is compared with the vault's as the field is left (`elsewhere`), and the website's name with the ones it knows: the same with letters of another alphabet or lookalike digits, one letter off (six letters or more), or the real name in front of another owner's. Either way MYLE asks, and the form waits for the answer; a MYLE slower than a second and a half holds nothing up. "It is right" is kept in the vault, next to the "never here" list (`trusted.` fields of `NEVER_ID`), so it syncs. Groups of one owner (`ONE_OWNER`) are no surprise.
- **Trying it by hand.** A debug MYLE started with `MYLE_COPY=<name>` listens on a pipe of its own, which only a browser started with the same `MYLE_COPY` reaches; register the debug program under another host name for it, so the installed MYLE's registration stays as it is.
- **Versions and looks.** Each browser's extension says which one it is and its version with its requests (`contacts.json` per browser, shown in Browser filling); `status` tells it MYLE's theme and the version of the folder copy, and a copy loaded from that folder reloads itself when it is older. The generator's settings are the vault's (`Prefs.generator`), shared by the app, the phone and the extension.
- **The browser's own suggestions.** Edge's "Saved info" and the like are drawn by the browser over the page, so no menu of an extension can be above them. In the Chromium browsers they are off altogether while the extension is in (`quietBrowser` in `background/menus.js`, with the `privacy` permission): saved info and addresses, cards, and the browser's own offer to save a password. The browser takes its settings back by itself when the extension is turned off or removed, and what an administrator or another extension decided stands. The permission has a warning ("Change your privacy-related settings"), so an update that brings it turns the extension off until the user agrees; Firefox's manifest does not have it, as Firefox has only the offer to save. In the page itself, for Firefox and wherever the setting is not MYLE's to change, a field MYLE's menu came to asks for none (`hush` in `content/layer.js`): its `autocomplete` is `off` from the `mousedown` that opens the menu until the user leaves the field, and then what the page wrote. The extension itself always goes by the page's own value (`getAttr`, `autocompleteOf` in `content/core.js`). Where MYLE has nothing to show, the field is given back at once and the next click leaves it alone. It does not reach passwords saved in the browser itself: browsers ignore `off` for those.
- **The extension against the page.** The page's scripts share the document, so what is drawn there (`extension/content/layer.js`) assumes they are hostile. It counts only real input (`isTrusted`); it lives in a closed shadow root under a random tag name, in the browser's top layer (a manual popover, shown again above anything the page put there), with its host's look pinned by `:host { … !important }` rules; a change to its element closes it. A click on it counts only after it has been on screen, still and untouched, for half a second, never as the second click of a double click, only where it is the element under the pointer, and in Chromium only while IntersectionObserver v2 sees nothing drawn over it (otherwise it says so). It never fills hidden fields or a form that sends over plain http (checked before the password is asked for). A sign-in form embedded from another site is filled only from the toolbar popup, where the user sees whose it is; a card's form there says whose it is in its own menu. A login is offered for saving only if the user typed it (or picked the suggested password): the next page gets a random nonce and the user name, never the password, and "Save" works only with that nonce. On a password step, the account the page already shows (Google's, say) comes first. The app answers the host only so many requests a minute (20 fills, checks or saves; 120 look-ups; 300 searches from the popup), and a page may change only the login saved for its own host (the old password goes into the history).
- **Offering to save.** A login the user typed is offered after the form is sent: on the next page, or on the same one when a web app signs in without leaving it (the form gone, or the address changed). While the vault is locked it is offered anyway: Save brings MYLE forward and saves once the vault opens, unless the vault turns out to have it. A 2FA setup page's key, written out or as its `otpauth://` link (only on a page that talks about authenticators, 2FA or a setup key), is offered to keep with the site's login (which one, when there are several), or as a new login; the toolbar popup's "2FA from a QR code" reads a QR code shown in the tab (a screenshot, `captureVisibleTab`, read by the app) the same way. New passkeys are offered in MYLE's prompt.
- **Windows programs.** A login links to a program by its full path (`AppLink.exe`; Browse… in the editor); a program that updates into a new version folder (`app-1.0.9172`, `2.4.1`, `v2.5`) stays linked (`same_program` in `passwords/windows_fill.rs`). The hotkey (Ctrl+Shift+L, or Ctrl+Alt+Shift+L when another program holds that) remembers the program in front and its focused field (Store apps are found inside `ApplicationFrameHost.exe`); MYLE then shows its linked logins: Fill both (user name, Tab, password), or one of them, typed as Unicode keystrokes after checking the window and, where Windows can tell, the field again. A program that runs as administrator gets Copy buttons, since Windows drops keys typed into it. A program with no login gets "New login for it" and "Link a login…"; a login linked by file name only (older links) is linked in one click.
- **Passkeys.** `extension/passkeys.js` runs in the page's own world at `document_start` and takes `navigator.credentials.create/get` calls that carry `publicKey` to `content/passkeys.js`, which asks the user in MYLE's prompt (the same closed shadow root as the menu); "Another device", or no passkey of MYLE's for the site, calls the browser's own as before. The app (`vault/src/passkeys.rs`) is the authenticator: ES256 keys (P-256, PKCS#8 in the entry), attestation "none", MYLE's AAGUID, backup flags set and the counter always 0 (the passkey lives on every PC of the vault). It makes `clientDataJSON` itself from the address the browser reports, takes only the page's own host or a domain above it that is not a public suffix (`rp_id_for`), and signs only after the click; when the site asks for user verification, Windows Hello confirms it (`hello::verify`, owned by the window in front), or, on a PC without it and a site that insists, the master password typed in MYLE (`ask_master`, `VerifyPasskey.svelte`). A sign-in form that offers passkeys as you type (`mediation: "conditional"`) gets MYLE's in the menu on its user name field, while the browser's own request runs alongside. A new passkey goes into the login of that account on the site, or a new one, and replaces one for the same account. In a frame of exactly the page's origin (an empty helper frame, as Google's sign-in uses; `match_about_blank`, `match_origin_as_fallback`) it hands `publicKey` calls to the top page's wrapper; frames of other origins keep the browser's own. Credential ids are compared as bytes (`same_credential`: base64url with or without padding, or plain base64) and relying parties without regard to case (`same_rp`). Which sites have passkeys comes from `passkeySites` (rp ids only, while unlocked, at most every five minutes). Registration details are in `docs/passkey-provider/`.
- **Tray.** Only with "Keep running in the tray" on (Settings; `KeepInTray` in `HKCU\Software\ThomasThanos\MakeYourLifeEasier`, off when unset — the app never stays behind unless the user chose it), closing the window hides the app next to the clock (`src/tray.rs`), so Ctrl+Shift+L and browser filling keep working; the icon's menu opens the app or the vault, locks the vault, or quits. Started by Windows with "Start minimized", the app starts there (minimised in the taskbar with the tray off). With "Start with Windows" off (`StartupShortcut` 0), a Startup shortcut of ours found at start is removed, and a start from one ends at once (`startup::respect_choice`), so an older setup that put it back cannot bring the app up at sign-in. Because a closed window only hides, the setup first sets the event `Local\MakeYourLifeEasier-Quit`, on which the app exits cleanly, before it asks the windows to close (`installer/src/processes.rs`).

### MYLE Passwords (Android and iPhone)

The Password Manager on phones: see, copy and edit the logins, with their 2FA codes, in sync with MYLE on the PC. It does not fill other apps. It is distributed outside the stores: an APK for Android, and an IPA that <a href="https://sidestore.io"><img alt="SideStore" src="https://img.shields.io/static/v1?label=&message=SideStore&color=8b83ff&labelColor=151c31&style=flat-square" /></a> installs with the user's own (free) Apple ID.

- **Code.** `backend/vault` (`myle-vault`) is the vault itself, used by both apps: encryption, entries, 2FA codes, passkeys, imports, website icons, the sync and the account's Supabase sign-in (`account.rs`, `Cloud`). It knows nothing of Tauri or Windows; TLS is native-tls on Windows and rustls on phones (Mozilla's root certificates on Android, `http.rs`). `backend/mobile` answers the page with the same command names as the Windows app (`passwords_*`, `account_*`), so `frontend/app/pages/password-manager/` serves both; `frontend/lib/platform.ts` (`MOBILE`, from `vite build --mode mobile`) leaves out what only Windows does (browser filling, Windows programs, import and export, passkey prompts) and words things for a phone. `frontend/mobile/` is the phone's shell: the bar, the welcome screen, the account sheet, the camera's QR frame, the back button.
- **Account.** Sign-in shows Discord's or Google's page inside the app (`backend/mobile/plugin`, `tauri-plugin-myle-mobile`): iOS's sign-in sheet (`ASWebAuthenticationSession`, sharing Safari's sign-ins), and on Android a Custom Tab over the app (Google refuses sign-in inside an app's own webview). Both come back to `uk.thomast.myle.passwords://auth-callback` (a Redirect URL of the Supabase project, Authentication → URL Configuration): iOS hands the address straight back; on Android it arrives as a link, and a return to the app without it means the tab was closed (the sign-in is cancelled). The PKCE verifier waits in `sign-in.json` for 10 minutes, so a return that starts the app again still finishes. The session is kept in `account.json` in the app's own folder, which no other app can read.
- **Unlocking.** Face ID / Touch ID / fingerprint (`mobile/src/unlock.rs`, behind the `passwords_hello_*` commands): a random key in the Keychain or Keystore (`tauri-plugin-biometry`, pinned), which the phone hands back only after the user's face or finger, wraps the vault key; only the wrapped copy is kept, in `passwords-biometry.json`. The vault locks after the chosen idle time, and when the user comes back after a minute away (`passwords_app_hidden`); the page is blurred while the app is out of sight. Copied passwords leave the clipboard after 30 seconds.
- **Builds.** `.github/workflows/mobile.yml` makes everything on GitHub's runners: `tauri android init/build` (aarch64 + armv7, then `zipalign` and `apksigner` with the key in the `ANDROID_KEYSTORE_*` secrets) and `tauri ios init/build --no-sign` on macOS with Xcode 26. A push to a `mobile/…` branch, or a run by hand, keeps the APK and IPA as artifacts. A release tag `vX.Y.Z` builds them too when `backend/mobile/tauri.conf.json` and `Cargo.toml` have that version, and they go into the same GitHub release as `MYLE.exe` (`release.yml` and `mobile.yml` each create it or add to it, whichever finishes first; the Windows app's run marks it "latest"). A `mobile-v*` tag is a phone release of its own that never becomes "latest". Either way they go to R2 with `sidestore.json` and `mobile-latest.json` (`scripts/mobile-feeds.mjs`). The Android app checks `mobile-latest.json` (`mobile/src/update.rs`), downloads the new APK into its own cache folder (each version has its own address, `MYLE-Passwords-<version>.apk`, so no cache can hand out the previous one), checks its SHA-256 and opens Android's installer (the plugin; the first time, Android's "install unknown apps" setting for the app). Android installs it over the old one only because it is signed with the same key, so that key (backed up outside the repo) must never be lost. The plugin is an ordinary Tauri plugin crate: its Android library (`REQUEST_INSTALL_PACKAGES`, `androidx.browser`) and Swift package are built into the projects `tauri android/ios init` makes; the workflow only raises Kotlin to 2.1 (for the biometrics plugin) and puts the iOS icon's light, dark and tinted looks (`backend/mobile/ios-icon`, `backend/icons/app-icon-*.png`) into the asset catalog. Android credentials are described in `docs/android-credentials.md`.
- **Installing.** Android: open `https://downloads.thomast.uk/MYLE-Passwords.apk` on the phone and allow installing from the browser. iPhone: in SideStore, add the source `https://downloads.thomast.uk/sidestore.json` and install MYLE Passwords; a free Apple ID re-signs it every 7 days (SideStore does it in the background) and allows 3 such apps, SideStore included.

### Settings

`frontend/app/pages/settings/`, `group: "bottom"`: one board of cards that fills the window, laid out in `Settings.svelte` by the room it has (one column, two, or the picture of the app with everything around it). What a card is made of is `Panel.svelte` (its frame) and `SettingRow.svelte` (one line with its switch or buttons).

| Card | What |
|---|---|
| **MYLE** (`MyleCard`) | The version, whether there is a newer one and what to do about it (`lib/updater.svelte.ts`, words in `lib/update-text.ts`), "What's new", download updates by themselves or not, the links |
| **Account** (`AccountCard`) | Discord or Google sign-in, "Sync now", sign out, and what goes to the account versus what stays on this PC |
| **Appearance** (`ThemeCard`) | The app drawn in Dark and in Navy, one over the other: press a side to wear it, drag the line to compare. It is made of the app's own classes under `.in-dark` and `.in-navy` (`tokens.css`), so it cannot drift from the real themes |
| **Starting and closing** (`WindowsCard`) | Start with Windows, start minimized, stay beside the clock when closed, and, only when there is something to do, the publisher's approval and the old cleanup service |
| **Browser extension** (`BrowserCard`) | The browsers of this PC and which of them reach MYLE; any of them opens the same setup as the Password Manager (`BrowserFilling.svelte`) |

The search (Ctrl+F or `/`, `search.svelte.ts`) moves nothing: what was meant keeps its light and the rest steps back. What the page asks Windows is kept in `state.svelte.ts`, so the switches never jump when it opens again.

The choices are written to `HKCU\Software\ThomasThanos\MakeYourLifeEasier` (start-up, tray) or to the settings file (`theme`), and the setup keeps its own remembered shortcut state in step (`src/startup.rs`, `src/shortcut_preferences.rs`). What the account keeps is one row of `user_settings`, made by `docs/supabase/account.sql`.

### Steam Game Helper

A page for everyone: what is free on Steam now, twelve weekly picks, every deal, and the permanently free games. `backend/src/steam_helper/`, page in `frontend/app/pages/steam-helper/`. It reads the public store only: no sign-in, no key, and it never touches an account.

- **Sources** (none is a documented API, so a changed answer becomes a section error, never a crash): the store search listing for lists, `IStoreBrowseService/GetItems` for details, `IStoreQueryService/Query` to scan the top 1,000 games for free weekends. Why the search listing and not `Query` for lists is in `docs/superpowers/specs/2026-11-08-steam-game-helper-design.md`.
- **Steam's limits.** The search listing refuses (429) after about 10 requests in 7 seconds or 30 in 40, and comes back about 15 seconds later; the other API took everything tried. So `store.rs` gives searches their own lane, 1.2 seconds apart, keeps each listing for 10 minutes, and after a 429 closes that lane for 15 seconds and asks again, twice. The page waits for chips to go quiet for 300 ms before asking.
- **Filters.** Online co-op and Single-player are a union; Story only narrows. Free right now ignores them. Adult games never show: tags Hentai and NSFW, descriptors 3 and 4.
- **Picks** are at least 85% positive with 5,000 reviews, story games first, chosen once a week per filter combination and saved in `picks.json`. The week starts Monday, local time, and last week's list is left out.
- **Cache.** One file per section and filter combination. The page shows what was saved at once, for up to a week, and only asks Steam in the background once it is over an hour old. When Steam fails, the page keeps the saved list and says so. Refresh is held to once a minute.
- **Adding games.** A game free to keep has Add to account for the owner, through `steam_automation_claim`, which checks the store again first. Free weekends and free-to-play games open Steam's own install window, by `steam://install/<appid>`, built in Rust from a number.
- **Notice.** While MYLE runs, `watcher.rs` looks a minute after start and then every 3 hours, and raises the corner notice (`game_saves/notice.rs`) for an offer not seen before. The very first look only remembers. Until the page has been opened once it does nothing, so an install that never uses it never asks Steam.

### Discord Quests

Shelved: not built and not in the app. The code, tests and this section's notes are in [`shelved/discord-quests/`](../shelved/discord-quests/README.md), with the steps to bring it back.

### AI Subtitle Translator

Owner-only (`backend/src/subtitle_translator/`, page in `frontend/app/pages/subtitle-translator/`). One button makes a video, or the episodes of a folder, Greek. The user's own video is never changed: what comes of it goes to `MYLE Output` beside it.

- **The four steps** (`make.rs`). *Words*: a track with text, a file beside the video, English in the picture, or nothing (`words.rs`, which looks at 16 places of three seconds as soon as a video is chosen; two of them have to show subtitles). *Picture*: only if the old subtitles are to go or the picture is to be cleaned. Two switches, each by itself, both off at first: then the picture is not touched, and what is read from it is kept as `<name>.read.ass`. *Greek*: the translation. *Video*: an MKV with a Greek track (`.greek.mkv`, nothing encoded anew), a burned one (`.el.burned.mkv`), or only the file. The page's half of it is `model.ts`: what is said, the state of each step, and which button helps with which problem.
- **Nothing is lost by stopping.** A new picture is written in pieces of about four minutes, cut where no subtitle stands (`burned/pieces.rs`, in `MYLE Output/.unfinished`), and joined without encoding. Translated lines are in the cache. `resume.rs` keeps what was started, so "Continue" works after MYLE was closed too; a finished new picture is remembered in `pictures.json` and not made twice. A stop by the user is a notice, never an error.
- **Services** (`translate.rs`). Groq first if there is a key for it: it is free, 100 requests and 200,000 tokens a day. It waits when the minute's share is used up; when the day's is, or an answer is no good, DeepSeek does those lines. The limit is for what DeepSeek costs and is checked before each request. A line no service can do keeps its source text, is marked in the review, and does not fail the episode unless there are many. Lines read from a picture come with the note that letters may be wrong, and the corrected English comes back in the same answer.
- **Names and lines by hand** (`series.rs`). Up to 60 names for each series, one file per series. What the user wrote is marked as their own and never changed. A line written by hand is kept by its time and source text, so it comes back after any new run.
- **Listening** (`heard.rs`). Whisper (large-v3-turbo) through FFmpeg's own `whisper` filter, on the graphics card, for videos without subtitles anywhere. The sound does not leave the PC. It writes the language that is spoken; the services translate it. What it makes up in silence is left out.
- **The look** (`style.rs`). The plain file is the translation; `<name>.el.styled.ass` is made from it, with a look and with time to be read, and can be made again at any time. The font is inside, so the player, VLC and a burned video show the same. The four fonts in `fonts/` are Latin and Greek parts of open ones, renamed as their licence asks (OFL, `LICENSE.txt` beside them). A fansub's own look stays unless it is switched off, its signs and songs always. Where English stays in the picture, the Greek stands above it.
- **Finding** (`backend/burned/src/find.rs`). The lower 42 % of every frame, as if it were 720 high. A letter is a thin bright stroke with something dark right beside it, bright in all three colours, and a subtitle is many such pixels that began and ended within a few frames of each other. So nothing has to be known of the font, and what moves behind the letters falls away. A letter that something bright behind it has grown together with is left out, so that it does not cost the line (`without_joined` in `lines.rs`). A film is read in up to four parts at a time, which overlap by 12 seconds; the same words at the same time are one subtitle (`script.rs`).
- **Reading** (`burned/read.rs`). PaddleOCR's small English network reads each line in up to three pictures of its time. Lines it is not sure of, and those much lower than the usual ones, are another language and left out.
- **Removing** (`cleaner.rs`, `motion.rs`, `picture.rs`). What stood behind letters is often in another frame: before they came, after they went, or beside them once the picture has moved. So up to 72 frames wait, how the picture moves is worked out from what is seen around the letters, and true pixels are taken from the frames before and after. The rest is painted by LaMa, trained further on anime, at 810 lines at most: measured on frames without subtitles that is as true to the original as at full size, in half the time. It paints every frame a little differently, which used to flicker, so each frame keeps most of what stood there in the last one, moved as the picture did. Where the surroundings do not fit, as in fast scenes with several layers, a frame stands for itself. Only covered pixels change.
- **Cleaning** (`CLEANED` in `burned/video.rs`) is three FFmpeg filters on the new picture: a temporal denoiser with low limits, debanding, and light sharpening. More than that is what Enhance is for.
- **The networks** run in Windows ML, which is part of Windows (`net.rs`), so nothing is shipped for them. They and Whisper are fetched when they are first needed, from their makers' pages at a fixed revision, and kept only with the right SHA-256 (`models.rs`). The two for pictures are under Apache 2.0, Whisper under MIT. MI-GAN is smaller and does well too, but its weights are for research only.
- **A preview** is 15 seconds from where the user says. Where there is no subtitle it goes on to the next one, up to ten minutes further (`place_of_preview`).
- **Timestamps** (`video.rs`). Some downloaded videos have frames with the time of the one before them, which Enhance refuses. A new picture gets them at a steady rate, or they share the time until the next frame; what cannot be put right is refused, and the finished file is checked frame by frame. An MP4 can begin before 0 with frames that are not shown; an MKV made of it moves as a whole.
- **Watching** needs none of this: "Just watch" opens any of the known kinds of video in the player at once (`subtitle_translator_player_open` with `file`).
- **The player's bar** covers subtitles, so in fullscreen it shows only for whoever goes for it (`player-bar.ts`): with the pointer low in the picture, with Tab, and for a moment after an arrow. The video is a window of its own in front of the page, so `player/pointer.rs` tells the page where the pointer is, at most ten times a second.
- **Trying it** on a video of your own: `cargo test a_real_video_is_read -- --ignored --nocapture` with `MYLE_TEST_VIDEO`, `MYLE_TEST_MODELS` (a folder with `models/`), and `MYLE_TEST_START=<second>` for a preview, `MYLE_TEST_KEEP=1` to only read, or `MYLE_TEST_CLEAN=1` to clean as well. `MYLE_TEST_PIECE=<seconds>` and `MYLE_TEST_STOP=<percent>` try the pieces. `a_real_video_goes_through` does all four steps with made-up lines, `where_the_words` tells what is found in `MYLE_TEST_VIDEOS`, `a_real_video_is_listened` listens, and `a_few_real_lines` asks both services. `--profile fast` makes it as quick as the app.

### Steam Automation

An owner-only section behind one sidebar button, in four parts across the top: Games, Card farming, Achievements and Inventory. Idling and favorites are filters in Games. Each feature has a Start button for now and a switch for starting when MYLE opens, and everything is off until the owner turns it on. `backend/src/steam_automation/`, page in `frontend/app/pages/steam-automation/`. Design in `docs/superpowers/specs/2026-11-08-steam-automation-design.md`.

- **How a game runs.** Each is its own `MYLE.exe --steam-run=<appid>`, which loads the `steamclient64.dll` already in the Steam folder and connects as that game. Nothing of Valve's ships with MYLE. Helpers, including the short-lived achievement ones, belong to a job object, so they cannot outlive the app. A helper ends when the Steam it joined ends. One that ends without MYLE asking, such as the owner pressing Stop in Steam, leaves that game alone for five minutes, doubling each time.
- **Sign-in.** Steam's own login page opens in a window with no access to MYLE's commands, in its own WebView2 profile. MYLE reads only the resulting cookies, sealed with DPAPI. The store has its own login cookie, separate from Steam Community's, and a hidden page renews either when Steam rejects it.
- **Library.** No API key: the signed-in store session gets a web token, used for owned games, playtime and achievement progress. Licences add games the owned list misses, and Steam Family games come from the family endpoints, marked shared because they drop no cards. Saved for a day in `library.json`.
- **The loop.** `engine.rs` ticks every minute. `decide.rs` is the pure rule for what should be running: card farming runs alone, the idler and achievements wait for it, and a real game, a wrong account, no Steam or Pause stops everything. Pause is saved, and a selling run checks it before each listing.
- **One game's achievements.** A game's tile opens a window (`AchievementsDialog.svelte`) with every achievement: unlocked or not from a helper (`--steam-achievements=<appid>`), with Steam's public `IPlayerService/GetGameAchievements` list for the names, descriptions, icons and the share of players who have each (no sign-in; `game_achievements.rs` keeps icons to plain picture names on Steam's image server). Unlock or lock one, the ones ticked, or all. A change is one helper (`--steam-set=<appid> --steam-names=<JSON> --steam-to=unlocked|locked`) that sets or clears each name and stores them with one `StoreStats`, in parts that fit a command line. Locking asks first: Steam forgets the unlock date. The window also turns Auto-unlock on for the game, the queue that unlocks the rest one at a time. The engine takes the window's fresh list, or reads the game again after a change.
- **Refunds.** A game bought in the last 14 days with under 2 hours played is left alone by card farming and the idler. Unreadable dates, or a recent licence that matches no game, count as bought recently. Games idled by hand are the owner's own choice.
- **Selling.** Automatic selling lists duplicates only; one of each card is always kept, foils count as different cards, and nothing is sold if the Market cannot be read, because a copy on sale must never be the one kept. Selling by hand can list the last copy, asks first for anything in bulk, and never touches a locked item. A listing waiting for Steam Guard stays in the inventory. Every listing needs that confirmation, which MYLE never gives.
- **Steam's rules.** Section 4C of the Steam Subscriber Agreement forbids automation of this kind. It is the owner's choice, on their own account, which is why this page is not offered to anyone else.

### Touch Dashboard

Owner-only. A second window for a small touch screen beside a game: what the PC does, Discord, and what plays. The game keeps the keyboard and the mouse. `backend/src/touch_dashboard/`, the window in `frontend/touch-dashboard/`, its page in MYLE in `frontend/app/pages/touch-dashboard/`. Design, decisions and everything that was measured: `docs/plans/touch-dashboard.md` (Greek).

- **A touch takes the focus from nobody.** The window and all that WebView2 puts in it is never activated (`guard.rs`). WebView2 would take touches in a process of its own, hide the mouse cursor and ask for the focus. So the window gets an environment that differs in one answer, `AllowHostInputProcessing` (`environment.rs`), the guard keeps the touches, and `fingers.rs` gives them to the page by the DevTools protocol: real ones for the page, none for the engine around it. `cursor.rs` leaves the one mouse cursor where it was. Only while a name is typed does the window take the keyboard, for five minutes at most.
- **Where it goes.** Windows says which screen takes touches by its digitizer, not by its name (`screens.rs`). Unplugged, it is hidden in the same step, before Windows can move it over the game, and comes back with its screen (`stay.rs`). Without such a screen it is an ordinary window.
- **The readings** come from the crate `backend/sensors`, without administrator rights and without any other program: a thread for each source that rests while nobody looks at its part, so one that hangs holds up no other. A number that is not known is never a number on the page: it says why. The page gets what it shows once a second (`feed.rs`), and nothing while it is out of sight.
- **MYLE Sensors** is a service for what Windows tells administrators only: the temperatures of processor, board and memory, and the fans. One approval puts `myle-sensors.exe` into Program Files, where only administrators can change it. It runs while the dashboard is open and a minute longer. It sends numbers on a pipe that one account can listen to, and never reads from it, so there is nothing to ask of it. It writes no setting to any chip: a test fails on any other write. PawnIO has to be there already; MYLE neither installs nor removes it. Updates of MYLE leave the service alone unless it has changed itself, which then takes one more approval.
- **Discord** is talked to on its local pipe, as the user's own application there (`discord/`). Its keys are sealed with DPAPI and reach no page and no log. Discord forgets volumes as soon as the program that set them goes, so MYLE keeps them, by account number and without names. Messages are only ever in memory.
- **Pages and profiles** (`model.rs`, `store.rs`, `profiles.rs`, `arrange.ts`, `Editor.svelte`). A profile is a set of pages, and a page has its cards for each grid it was made on. The same editor works by finger on the panel and by mouse in MYLE. Every set that the user makes is written a second time (`earlier.rs`), so the last one is there also when the settings cannot be read. A file to give away has no device, folder or name of this PC in it.
- **What plays** (`media.rs`) is read and pressed through Windows' media controls, as by the media keys of a keyboard.
- **The window may ask little.** `window_gate` in `lib.rs` lets this window use only the commands in `FROM_DASHBOARD`, and its capability has no opener, dialog or files. A test reads `lib.rs` and fails for a command that is on neither list.
- **Trying it** without touching anything real: a debug build with `MYLE_COPY=<name>` and folders of its own. `MYLE_TOUCH_SCREENS=<json>` makes up the screens, `MYLE_DISCORD=pretend-discord,http://127.0.0.1:6464/` talks to `scripts/pretend-discord.mjs`, and `MYLE_MEDIA=MSEdge` sees only `scripts/pretend-player.mjs`. Such a copy never uses the real Discord, player or service. `MYLE_TOUCH_TRACE=<file>` writes down what each touch did; made-up touches prove nothing about the focus, only real ones on the panel do.
---

## 6. Owner-only pages

GitHub Releases, Project Backups, Steam Automation, the AI Subtitle Translator and the Touch Dashboard are for the app's owner only (`backend/src/account/owner.rs`, the address in `OWNER_EMAIL`). The backend decides, never the page:

- **Who.** After sign-in, and again when the window comes back after 10 minutes, the backend asks Supabase for the user (`GET /auth/v1/user` with the session's access token, so Supabase checks the token) and admits only an account whose email is the owner's (any case), confirmed, signed in with Discord (`app_metadata.provider`), with a Discord identity of that email marked verified. Nothing the webview sends counts: the page can only ask for a recheck (`account_access`).
- **Kept.** The verdict is tied to the user id, kept in memory and sealed with DPAPI in `account-access.bin` (roaming folder), so the pages work offline for 30 days after the last check. Signing out, another account or an expired session clears it.
- **Enforced.** `owner_gate` in `lib.rs` wraps the invoke handler: every command named `github_releases_*`, `project_backups_*`, `steam_automation_*`, `subtitle_translator_*` or `touch_dashboard_*` is refused unless the verdict admits the session's user. A test reads `lib.rs` and fails if one of those modules' commands is registered under another name.
- **Live.** The backend sends `account-access` (true/false) on every change. On false the sidebar hides those pages (`ownerOnly` in `registry.ts`), an open one falls back to the first page (deep links and the start page too), and running builds, releases, backups and previews are cancelled. The Touch Dashboard closes, and lets go of Discord and of MYLE Sensors.

---

## 7. Where things live on disk

| What | Where |
|---|---|
| Program | `%LOCALAPPDATA%\ThomasThanos\MakeYourLifeEasier\MYLE.exe` (existing installs keep this folder) |
| Settings, account, Game Saves, Project Backups, GitHub Releases, the vault | `%APPDATA%\ThomasThanos\MakeYourLifeEasier` |
| Cache, WebView2 (localStorage), JSON stores, undo records | `%LOCALAPPDATA%\ThomasThanos\MakeYourLifeEasier\data` |
| Internal files nobody needs to open, in a hidden folder: undo records, caches, logs, the notice window's profile, Discord Quests, Game Saves covers, owner-only app data and Uninstall Apps history | `%LOCALAPPDATA%\ThomasThanos\MakeYourLifeEasier\data\internal` (the `EBWebView`, `native-messaging`, `extension` and `steam` folders are hidden too, where they are, because other programs hold their paths; only folders are hidden, since Windows refuses to overwrite a hidden file by name) |
| Steam Game Helper's cache, weekly picks and seen offers | `%LOCALAPPDATA%\ThomasThanos\MakeYourLifeEasier\data\steam\helper` |
| Steam Automation's settings, sealed session, activity and library | `%LOCALAPPDATA%\ThomasThanos\MakeYourLifeEasier\data\steam\automation` |
| The Touch Dashboard's settings, profiles and layouts | `%APPDATA%\ThomasThanos\MakeYourLifeEasier\touch-dashboard.json` |
| Its sealed Discord connection, how loud each friend is, and the last ten layouts | `%LOCALAPPDATA%\ThomasThanos\MakeYourLifeEasier\data\internal\touch-dashboard` |
| MYLE Sensors, once it is approved | `C:\Program Files\MYLE Sensors`, and the service `MyleSensors` |
| Desktop shortcut | the Windows Desktop known folder (may redirect to OneDrive) · `MYLE.lnk` |
| Start menu shortcut | `%APPDATA%\Microsoft\Windows\Start Menu\Programs\MYLE.lnk` |
| Launch with Windows (opt-in) | `…\Start Menu\Programs\Startup\MYLE.lnk` (with `--autostart`) |
| Uninstall entry | `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\MakeYourLifeEasier` |
| Game Saves scheduled task | `MakeYourLifeEasier Game Saves Backup` (legacy name, kept for existing schedules) |

The web views' caches (pictures, compiled scripts, GPU shaders) are cleared at start after every update and every 14 days (`src/webview_cache.rs`, recorded in `internal\webview-caches.json`), for the main window, the notice window and the Steam sign-in window. Local storage, cookies and settings are never touched. A profile in use (its `lockfile` open) is left for the next start; the cache folders are moved aside in one rename and emptied in the background, so the start does not wait for them.

Install is all-or-nothing: each file is written next to the old one, and if something fails partway through the previous version is restored. `install.json` in the folder records which files the setup put there, so update and uninstall only remove those.

Versions up to 7.0.x kept their data in `com.thomasthanos.makeyourlifeeasier` folders. The app moves them once, whole, with a single rename (`src/storage.rs`). If a folder is in use (during a live update the old version is still running) it uses the old one that time and retries on the next launch — a half-finished move never happens, since that would corrupt the WebView2 profile.

---

## 8. Updates and releases

The old Electron app (v4.x) lives on the `old` branch and no longer receives updates. The current line starts at **7.0.0**. The old `latest.yml` on R2 stays untouched, so old installs simply see "up to date".

### Release

1. Bump the version in **both** `package.json` and `backend/Cargo.toml`, and commit.
2. `git tag vX.Y.Z && git push origin main vX.Y.Z`
3. `.github/workflows/release.yml`:
   - checks the tag and the versions agree, runs `svelte-check`, and builds (downloading Ludusavi too)
   - **signs** the exe, installer and uninstaller with the certificate from `WIN_CSC_LINK` / `WIN_CSC_KEY_PASSWORD` (`scripts/sign.ps1`)
   - uploads `MYLE.exe` to **Cloudflare R2** (`downloads.thomast.uk`, `R2_*` secrets), keeps the old `MakeYourLifeEasier-installer.exe` URL alive for existing links, publishes `latest.json`, and checks R2 serves the exact same bytes
   - publishes the GitHub release too

To test without releasing: Actions → Release → **Run workflow**. It builds and signs the same way, keeps the installer as an artifact, and uploads and publishes nothing.

### How an update goes in

One state for every window (`src/updater/state.rs`), sent as `update-state` whenever it changes and `update-progress` while bytes come down; the splash, the title bar, Settings and the tray's menu only show it (`lib/updater.svelte.ts`, with the words in `lib/update-text.ts`).

- **Looking.** At the start, every 6 hours and soon after the PC wakes: `https://downloads.thomast.uk/latest.json` (`UPDATE_FEED` in `updater/feed.rs`), and GitHub's releases if that does not answer.
- **Bringing.** By itself, unless "Download updates automatically" is off or Windows counts the connection as metered. The setup comes only from `downloads.thomast.uk` or this repository's releases, into `data\\internal\\update`. It is kept if its SHA-256 matches (no hash, no install), it is signed with one of MYLE's certificates (`RELEASE_SIGNERS` in `updater/stage.rs`) and it is the version it should be. All of that is checked again right before it runs, with the file held open.
- **At the start**, if the answer is there in time, the splash shows the download as a ring around the icon and installs it, unless the user presses "Open MYLE now". Later it only gets ready: the title bar says "Update ready", with what changes, "Restart now" and "At next start". One that waited goes in at the next start.
- **Installing** (`updater/install.rs`): the setup runs silently with `/S /UPDATE /LIVE` **while MYLE is still open**: files are swapped in with a rename (Windows allows this even for a running exe), the old ones stay as `*.myle-old`, and the new version deletes them once it starts. MYLE gives its place up, opens the new version with `--just-updated`, and closes as soon as its window appears. If that one does not open, it takes its place back and says so.
- **If the live update fails** (or MYLE does not run from its install folder), the setup's own window does it (`/P /UPDATE /R`): it waits for MYLE to close and opens the new version just before it closes itself.
- **While MYLE works** (an install, a backup, a release: `src/leaving.rs`), "Restart now" asks first and can wait until it is done. Closing the window asks the same question.

To try it without a release, debug builds take `MYLE_UPDATER_DEMO=1` (or `offline`, `slow`, `broken`), and `npx vite` with `/splash.html?demo=update` shows the splash in a browser. `MYLE_COPY=<name>` lets a debug build run beside the installed MYLE; set `APPDATA`, `LOCALAPPDATA` and `TEMP` to other folders with it, so it never touches real data.

> The SHA-256 check catches files that were corrupted or changed along the way. It does not protect against the GitHub or Cloudflare account itself being compromised.

### What's new

`src/whats_new.rs`, `frontend/lib/components/WhatsNewHost.svelte`: on the first start of a new version a small message says so, with "What's new" one click away: the notes of every version since the one this PC ran before (kept in `whats-new.json` in the settings folder), newest first. The same dialog shows what a version that waits would change. The notes are the GitHub release bodies, asked for by Rust without a sign-in (the web view's CSP only reaches the app) and cached in `whats-new-cache.json`; offline or rate-limited, the cache, then this version's `docs/release-notes/<version>.md` (bundled by `backend/build.rs`), then a line with a link stand in. Markdown is read by `frontend/lib/markdown.ts` into plain data rendered as text: raw HTML is reduced to its text, pictures are left out, and only http(s) links open, in the browser.

### The Cloudflare Pages site

`make-your-life-easier.pages.dev` is a static download and marketing site and does not serve the Tauri webview. Its files live in `site/`, and the root `wrangler.toml` declares `pages_build_output_dir = "./site"`. The Pages build command stays empty; it must not point at the Vite build or run `npx vite build`.

- Main download: `https://downloads.thomast.uk/MakeYourLifeEasier-installer.exe`
- GitHub fallback: the repository's latest release
- `/installer.html` redirects to `/` for compatibility with old links
- Desktop sign-in uses the existing loopback callback for PKCE. The callback sends the browser to `/sign-in/complete/` after the app saves the session, or to `/sign-in/failed/` if sign-in fails. Both URLs are on the Pages site and carry only the outcome. Deploy these pages before releasing an app build that links to them.
- `scripts/check-site.mjs` checks required files, internal links, security headers, and stale Electron/Portable references (run by `npm run check`)
- The R2 objects, `latest.json` and the release workflow are independent of the Pages deployment

---

## 9. Setup and uninstall

The setup is our own: the `backend/installer` crate (Rust) with a Svelte window (`frontend/installer/`, `frontend/installer.html`) in the same dark style as the app. It builds two programs.

**`setup.exe`** carries the app as one solid XZ payload (`installer/src/payload.rs`). It shows the install folder, toggles for Desktop / Start menu (All apps) / taskbar pin / launch with Windows / open when finished, per-file progress, and a completion screen. On the same version it plainly says "Reinstall" and keeps settings and data. It repairs the app's own recognised shortcuts and checks their targets, working folders and stable `MYLE.ico` icon; shortcuts and the process share an AppUserModelID. The Startup shortcut launches with `--autostart`. The choices are remembered in `HKCU\Software\ThomasThanos\MakeYourLifeEasier` (`DesktopShortcut`, `StartMenuShortcut`, `StartupShortcut`) and offered again next time. Missing selected links are repaired on updates; explicit opt-outs in the setup or in Settings remain off. `TaskbarShortcut` stores the taskbar checkbox separately from `TaskbarPinPending`. Only an interactive setup request passes `--pin-taskbar` to the foreground app to show Windows' confirmation; passive updates keep both values and never auto-prompt, and a denied pin is not reported as success. A shortcut Windows refuses (retried a few times, since the shell and virus scanners open new `.lnk` files at once) does not fail the install: the app is installed and the completion screen lists what is missing. A dead link, or one to an older copy of the app, under our shortcut name is taken over rather than becoming a second entry beside it. If the app is running, it asks you to close it before changing files. With "Open when finished" checked it opens the app and closes the setup once the install succeeds.

The signed Windows installer requires administrator approval to trust the bundled ThomasT code-signing certificate for every account on the PC. Setup requests approval before changing app files. The updater obtains it before starting a silent update when the certificate is missing. Once Windows trusts the publisher for the PC, subsequent installs and updates proceed without another certificate prompt. The installer and app otherwise use the original Windows account. Computer-wide trust remains under the PC administrator's control after a per-user uninstall. Local unsigned builds do not change the certificate stores.

**`uninstall.exe`** sits next to the app and is what Windows runs from "Installed apps". Its window requires a choice to keep or remove local settings and data, followed by confirmation. This applies to external callers that pass legacy `/S`, `/P` or `/PURGE` flags too. Install and update clear the old `QuietUninstallString` registry value. The remove-data option clears the local and roaming MYLE data folders, including the older identifier-named locations. Both choices keep Game Saves backups and remove the Game Saves scheduled task and MYLE shortcuts.

The app keeps its local settings, caches and web view profile in a `data` folder *inside* the install folder (`storage.rs`), and `install.json` lists only the files the setup wrote. The uninstall therefore sweeps the folder for everything the manifest does not name, not just the listed files: with the data going, nothing is left and the folder disappears; when the data is kept, that one folder stays and the install folder survives holding it. Removing only the listed files used to leave `data` behind, so the folder was never empty and the whole install survived its uninstall.

Alongside the files, the uninstall clears what Windows remembered about the program (`installer/src/cache.rs`): the shell's friendly-name `MuiCache`; the compatibility assistant's `Layers`, `Store` and `Persisted` records; every `Explorer\FeatureUsage\<activity>` counter (`AppLaunch`, `AppSwitched`, `AppBadgeUpdated`, `ShowJumpView`, …), which are keyed by the executable's path *or* the app's AppUserModelID; the ROT13-encoded `UserAssist` launch records; the `App Paths` entry; the `StartupApproved` record of the startup shortcut; any `Run`/`RunOnce` command still pointing into the folder; the `Prefetch` traces (best effort, administrator-only); and the taskbar jump lists, identified by their content (the folder path as UTF-16LE inside the `.destinations-ms` file, since the file name is a hash of the AppUserModelID). It also removes the taskbar pin, which is a separate shortcut file in the profile, and the publisher key once nothing else lives under it. Every name is checked against this install's folder, the app's identifiers and its executable names first, so another program's records are never touched — `uninstall.exe` is matched only inside our own folder, since it is what half of Windows is called. What IObit also sweeps but MYLE never creates (`SharedDLLs`, `Installer\Folders`, shell extensions, `RegisteredApplications`, Event Log sources, COM registrations) is deliberately left alone.

A file another process still holds cannot be deleted while it runs. The uninstaller retries for a while, then asks Windows to delete it at the next start (`MoveFileExW` with `MOVEFILE_DELAY_UNTIL_REBOOT`, which is recorded machine-wide and so needs administrator rights), and finally names what is still there in a message instead of leaving it silently.

The uninstaller runs a copy in `%TEMP%` so it can remove the original executable after it exits. The calling process receives 0 on success and 2 if the user closes the window before confirming. If WebView2 is unavailable, uninstall stops and asks the user to repair or install it.

Setup command line (the same as NSIS's, which the updater already speaks):

| Flag | What it does |
|---|---|
| `/S` | no setup window. Windows can still request administrator approval when a signed setup provisions publisher trust. Silent updates require that trust already in place |
| `/P` | progress only, starts at once and closes itself (the updater runs `/P /UPDATE /R`) |
| `/UPDATE` | shortcuts stay as the user left them |
| `/R` | opens the app afterwards |
| `/NS` | no shortcuts |
| `/LIVE` | (with `/S /UPDATE`) update while the app is running; the app reopens itself |
| `/D=<folder>` | a different folder (last, unquoted); testing only, the window does not change the folder |

For each shortcut the setup remembers whether it is wanted and whether it was made (`0` off, `1` wanted but not made yet, `2` made). `/UPDATE` (and the in-app update) retries a wanted one that never got made; one that was made and has since gone was deleted by the user, so it is not brought back and is saved as off (the setup then offers it unticked). Updates refresh the others of ours and remove none. Uninstall turns `2` back into `1`, so a reinstall offers the same shortcuts. The first update over an install from before any of this was remembered adds the Start menu entry and turns the old app's `Run` value into a Startup shortcut.

- Starting with Windows is off unless chosen: in the setup ("Start with Windows", off for a new install and for `/S`) or in Settings, which adds or removes the same Startup shortcut and keeps the setup's remembered state in step (`src/startup.rs`). Game Saves' scheduled backups do not need it: they run from their own scheduled task (`--game-saves-auto-backup`, no window).
- When the app opens from Startup (`--autostart`), the main window starts minimised to the taskbar unless "Start minimized" is off. The choice is `StartMinimized` in `HKCU\Software\ThomasThanos\MakeYourLifeEasier`, read in `finish_startup` (`src/lib.rs`); unset means minimised.
- Existing installs may keep a `MakeYourLifeEasier.exe` compatibility copy, which hands normal launches to `MYLE.exe` so an old updater or scheduled backup keeps working through the transition. New installs contain only `MYLE.exe`.
- After an install or uninstall, `scripts/verify-install.ps1` (or `-Removed`) checks all of the above.

Preview the window in a browser: `npx vite` and `http://localhost:1420/installer.html?demo=install` (or `=update`, `=reinstall`, `=uninstall`, `=running`, `=error`, `=shortcut-warning`, `=trusted`, `=launch-fail`, `=passive`).

---

## 10. Tests

| Where | What |
|---|---|
| `cargo test --workspace` | everything in Rust, including every feature's unit and integration tests |
| `node --test "scripts/tests/*.test.mjs"` | everything outside Rust: the extension's sites and manifest, the pages' pure logic, the setup's version order, the site check |
| `scripts/smoke-test-setup.ps1` | silent install and update, then uninstall confirmation and cancellation (CI) |
| `scripts/verify-install.ps1` | one install, or with `-Removed` one uninstall |
| `cargo test <feature>` | one feature's tests, e.g. `cargo test project_backups` |
| `cargo test live_steam_still_answers -- --ignored` | asks the real Steam store, for checking by hand when Steam changes something |
| `node scripts/picture-dashboard.mjs [folder]` | the Touch Dashboard on six screens, by touches: nothing scrolls, is cut off, or is too small for a finger |
| `scripts/measure-dashboard.ps1` | what the Touch Dashboard costs, against its limits; `-Hours 8` once before a release |

Some suites only make sense on real Windows and are `#[ignore]`d or gated:

- `cargo test measure_a_whole_drive -- --ignored` and `cargo test mft_matches_the_walk -- --ignored` (a real drive, see <a href="#disk-analyzer"><img alt="Disk Analyzer" src="https://img.shields.io/static/v1?label=&message=Disk%20Analyzer&color=8b83ff&labelColor=151c31&style=flat-square" /></a>)

A Rust test that needs a folder takes it from `crate::test_dirs::temp_dir(name)`: every run gets its own folder under `%TEMP%\myle-tests`, and the next run removes those of runs over an hour old, so tests leave nothing behind in `%TEMP%`.

`npm run check` catches what the tests do not: svelte-check for every component, `tsc` for the Vite config and the scripts, and the site check.

---

## 11. Conventions

- **The page asks, Rust decides.** A page sends ids, never paths, URLs or command lines. Every id is looked up in a table that is fixed at compile time (`targets.rs`, `tasks.rs`, `catalog.rs`, `actions.rs`, `custom-apps.json`), and the administrator helper re-checks whatever it is given against the same table.
- **Nothing needs administrator rights until it truly does**, and then it is one UAC prompt through `elevated_pipe`, with the same program on both ends.
- **A long operation is cancellable** and reports progress over a channel; a second one waits (the `Jobs` registry).
- **Destructive actions ask first**, name what they will touch, and never fall back to something worse on their own.
- **Files are written atomically** (a temporary file next to the target, then a rename), and a malformed file is reported rather than silently replaced.
- **Secrets never reach the page**: API tokens, the GitHub token, the AI keys and the vault key stay in Rust, sealed with DPAPI or the vault key.
- **Comments explain why**, not what. A refactor is formatting only when it changes no compiled output — `.preview/` has the checks used to prove that (`style-identical`, `only-whitespace`, `blank-lines-only`, `comments-same`, `build-identical`).
