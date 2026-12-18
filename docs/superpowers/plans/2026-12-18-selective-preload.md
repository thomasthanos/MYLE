# Selective preload implementation plan

**Goal** Make the first view and common navigation responsive while deferring unused features.

**Architecture** Rust reports lightweight local readiness. The desktop shell uses those flags and confirmed owner access to schedule eligible work in idle turns. Active navigation shares the same component cache. Mobile keeps its independent vault entry.

**Tech stack** Tauri v2, Rust, Svelte 5, Vite 8 and Node tests.

**Constraints** Preserve existing vault migration, saved backup schedules and owner authorization. Keep fonts and font imports unchanged.

- [x] Implement local readiness for Password Manager, Game Saves and Discord Quests in `backend/src/boot.rs`. Test default and existing Game Saves settings and keep the first-use paths available.
- [x] Use readiness and session access in the shell and warm-up queue. Verify cancellation, selected-page priority and owner chunk reachability.
- [x] Canonicalize local SVG URLs and cap icon warm-ups around the first viewport. Stage the Uninstall Apps desktop inventory while the Store list loads and verify actions wait for a complete result.
- [x] Split the Cleaner tabs and defer their mounts. Cover restored tab selection and keep active work across tab changes.
- [x] Make Maintenance rows compact and keep expanded output with the associated action.
- [x] Run type checks, Rust workspace and Node tests, and desktop, setup and mobile Vite builds. Verify first-use and common navigation in a desktop browser harness and with the mobile entry.
- [ ] Run the native Android target check on a machine with the Android NDK. The local check stopped because the C compiler was unavailable.
