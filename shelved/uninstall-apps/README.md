# Uninstall Apps (shelved)

Shelved in 13.2.0: the page (with Install Monitor and Uninstall History), its engine, its four administrator helper modes and its tests are out of the build.
How it worked: [docs/DEVELOPMENT-section.md](docs/DEVELOPMENT-section.md) (the section of `docs/DEVELOPMENT.md` as it was) and [docs/uninstall-engine-review.md](docs/uninstall-engine-review.md). The design and plan stay in `docs/superpowers/` (`2026-11-30-uninstall-apps-*.md`).

## What is here

| Here | Was at |
|---|---|
| `backend/uninstall/` | `backend/src/uninstall/` |
| `frontend/uninstall-apps/` | `frontend/app/pages/uninstall-apps/` |
| `tests/uninstall-apps.test.mjs`, `tests/uninstall-preload.test.mjs` | `scripts/tests/` |
| `docs/uninstall-engine-review.md` | `docs/uninstall-engine-review.md` |
| `docs/readme-card.svg` | `docs/assets/cards/uninstall-apps.svg` |

## What other tools kept

Other tools used two pieces of the engine. They were copied out, unchanged, before it was shelved; the copies in `backend/uninstall/` are untouched. One is still in use:

- **`backend/src/registry_read.rs`**: `safe_values`, `readable_keys`, `readable_values`, `not_text` (from `uninstall/leftovers/mod.rs`). Used by System Cleaner, Game Saves, Spotify Hub, Steam Automation, cloud detection and Install Apps, which now call `crate::registry_read::…` instead of `crate::uninstall::…`.
- `backend/src/admin_env.rs` was the second piece, kept for the Debloat helper. It was removed after 13.2.4 together with Windows Optimization.

When the engine comes back it can keep its own copy (it is private to it), or switch to this module.

The engine also calls `crate::debloat::helper` (`restore_point`, `RestorePoint`, `system_powershell`, `ps_home`) and `crate::windows_optimization::elevated`. Both left with Windows Optimization after 13.2.4: take the first from `git show a37707ec:backend/src/debloat/helper.rs`; the second is now `backend/src/elevated_process.rs`.

## What was unwired

Backend:

- `backend/src/lib.rs`: `mod uninstall;`, `run_install_monitor_helper()`, `run_steam_registration_helper()`, `run_uninstall_cleanup_helper()`, `run_uninstall_vendor_helper()`, `.manage(uninstall::UninstallState::default())`, the 24 `uninstall::…` commands in `generate_handler!`, the monitor shutdown on exit, and `uninstall::relaunch::OPEN_FLAG` (`--open-uninstall-apps`) in `page_asked`.
- `backend/src/main.rs`: the calls to those four helper modes.
- `backend/Cargo.toml`: `ferrisetw = "1.2"` (the Install Monitor's ETW tracing; nothing else used it). Removing it took 19 crates out of `Cargo.lock`, among them an older second copy of `windows`. Add it back first when restoring.
- Kept with `#[allow(dead_code)]` / `#[allow(unused_imports)]`, because only this page used them: `elevated_pipe::{Session::start_lifetime, Session::answers_for_current_account, serve_lifetime, serve_lifetime_until_idle}`, `cleaner::health::operation`, and the `game_saves::parse_library_paths` re-export.

Frontend:

- `frontend/app/pages/registry.ts`: the `uninstall-apps` entry and its icon import (`@lucide/svelte/icons/package-minus`).
- `frontend/app/App.svelte`: the page's warm-up priority, the `uninstall-inventory` preload, and `inventoryReady` with its 10-second `schedulePreload`.
- `frontend/app/shell/ContentArea.svelte`: the `uninstaller` class and its CSS rule (`.page.fill.uninstaller { min-height: 0; }`).
- `frontend/lib/operation-gate.svelte.ts`: `"uninstall-apps"` in `OperationOwner`.

Scripts, docs and tests:

- `scripts/check-preload-chunks.mjs`: the UninstallHistory and InstallMonitor lazy-chunk check.
- `scripts/build-readme-art.mjs` and `README.md`: the Uninstall Apps card.
- `scripts/tests/sidebar.test.mjs`: page count, the apps group, and the `uninstall-apps` shortcut assertion.
- `backend/src/lib.rs` `start_page_tests`: `--open-uninstall-apps` now opens nothing.

Left as it was: the Settings page's "Uninstall cleanup" section (it also covers the old cleanup service), and the `uninstall-apps` data folder in `storage.rs`.

## Bringing it back

1. Move the files back (`git mv`) to the places in the first table.
2. Put back what the list above took out. `git show <shelving commit>` has every removed line; reverting the hunks of that commit that name Uninstall Apps is the quickest way. Keep `registry_read.rs`: the other tools use it.
3. Remove the `#[allow(...)]` lines marked "Uninstall Apps (shelved/uninstall-apps)".
4. Run `npm run lint`, `npm test` and `npm run check`, then build the frontends and `node scripts/check-preload-chunks.mjs` as CI does.
