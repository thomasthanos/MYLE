# Uninstall Apps: complete uninstaller — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn MYLE's Uninstall Apps page into a complete uninstaller: real sizes and dates, an IObit-style batch confirmation with restore point and automatic residual removal, a scored leftover scanner, and in-app removal of files, Registry, services, drivers, tasks and firewall rules with undo.

**Architecture:** Keep inventory, uninstaller launch, journal and Install Monitor. Add a `leftovers` module (evidence snapshot → scanners → scoring), extend the cleanup `Target`s and the History journal, add an elevated cleanup helper over `elevated_pipe` for machine-wide work, and replace the start/batch commands with one `uninstall_run` command that drives the whole flow. The Svelte page gets a confirmation dialog, a progress/results panel and a grouped review list.

**Tech Stack:** Rust (Tauri 2, `winreg` with transactions, `windows-sys`), Svelte 5 runes, Node test runner for source tests.

**Spec:** `docs/superpowers/specs/2026-11-30-uninstall-apps-design.md`

## Global Constraints

- **No commits.** The user commits when they say so. Every "commit" step in this plan is replaced by "leave uncommitted". Work on `main`; do not create branches.
- No kernel driver, and no third-party binaries, DLLs, rule databases or code (IObit's included). Only Windows APIs and tools in `System32`.
- MYLE runs unelevated; machine-wide work only through the elevated helper (one UAC prompt per session).
- `history.json` stays journal `version: 1`; new fields are `#[serde(default)]`.
- Notifications use MYLE's own toast (`frontend/lib/toast.svelte.ts`), never Windows toasts.
- Roaming data (vault, sign-in, settings) is never moved. New files live under `storage::local_dir()\uninstall-apps\`.
- Scores: Explicit +5 · Exact +3 · Close +2 · Dodgy −2 · Depth `2 − 2×depth` · Publisher parent +4 · Name equals publisher −2 · Empty or all sub-folders matched +4 · Still used by another app −7 · Executables (no explicit link) −4 · Many files (> 200) −2 · Generic name −3 · Similar installed app −2 · Directly inside a known folder −1 · Personal files: 0, caps level at Questionable · Driver outside install folder: caps level at Good.
- Levels: Very good ≥ 5 · Good 2–4 · Questionable 0–1 · Bad < 0 (hidden). Automatic removal acts on Very good only.
- Name matching: Exact needs ≥ 4 normalized characters; Close and Dodgy need ≥ 5.
- Generic names: install, settings, config, configuration, users, data, common, shared, temp, cache, logs, update, updater, plugins, bin.
- Confirmation defaults: restore point **off**, automatic removal **on**, remembered with `readFlag`/`writeFlag` under `myle.uninstall.restorePoint` and `myle.uninstall.autoClean`.
- Existing user additions stay intact: MSYS2 (`launchers::is_msys2`, `msys2_command`, `allow_elevation`).

## Review Focus

1. **Short or generic app names** ("Go", "Data", "Wand"): an unrelated folder must never reach Very good by name alone. → Task 3 tests.
2. **Shared publisher folders** (Photoshop removed, Creative Cloud still installed): `…\Adobe` is kept; only the Photoshop sub-folder is offered. → Task 5 test.
3. **Links inside leftovers** (junction in a leftover folder pointing to Documents): never followed, never deleted through. → Task 3 guard test and Task 8 removal test.
4. **UAC declined mid-queue**: uninstalls continue; machine-wide findings become "Needs administrator"; nothing crashes. → Task 10 test.
5. **Cancelled or still-installed app in a batch**: no leftover scan or cleanup for that app, and the queue moves on. → Task 10 test.

---

## File structure

| File | Responsibility |
|---|---|
| `backend/src/uninstall/sizes.rs` (modify) | Parallel folder measurement with nested-claim exclusion |
| `backend/src/uninstall/inventory.rs`, `presentation.rs` (modify) | Key last-write date fallback |
| `backend/src/uninstall/leftovers/mod.rs` (create) | `Evidence`, `scan()`, `Group`, wiring |
| `backend/src/uninstall/leftovers/score.rs` (create) | Name normalization, matching, `Reason`, `Score`, `Level` |
| `backend/src/uninstall/leftovers/guard.rs` (create) | Hard deny list for paths and Registry keys |
| `backend/src/uninstall/leftovers/files.rs` (create) | Filesystem scanner |
| `backend/src/uninstall/leftovers/registry.rs` (create) | `Software` keys and per-app Registry values |
| `backend/src/uninstall/leftovers/system.rs` (create) | Services, drivers, tasks, firewall rules |
| `backend/src/uninstall/cleanup.rs` (modify) | New `Target` variants, `Finding` fields; old scanning removed |
| `backend/src/uninstall/removal.rs` (create) | User-level removal, backups, restore |
| `backend/src/uninstall/elevated.rs` (create) | Elevated cleanup helper (requests, validation, session) |
| `backend/src/uninstall/history.rs` (modify) | `Job.evidence`, `Change.restore`, "scheduled" verification |
| `backend/src/uninstall/mod.rs` (modify) | `uninstall_run`, progress events, apply/restore for new targets |
| `backend/src/debloat/helper.rs` (modify) | `restore_point` made `pub(crate)` with a description parameter |
| `backend/src/lib.rs`, `backend/src/main.rs` (modify) | Command and helper registration |
| `frontend/app/pages/uninstall-apps/api.ts`, `state.svelte.ts`, `UninstallApps.svelte` (modify) | New API, flow state, table labels |
| `frontend/app/pages/uninstall-apps/ConfirmUninstall.svelte` (create) | IObit-style confirmation dialog |
| `frontend/app/pages/uninstall-apps/RunPanel.svelte` (create) | Queue progress and results |
| `frontend/app/pages/uninstall-apps/LeftoverReview.svelte` (create) | Grouped review list |
| `scripts/tests/uninstall-apps.test.mjs` (modify) | Source tests for commands and UI wiring |
| `backend/src/uninstall/related.rs`, `rules.rs` (delete) | Folded into `leftovers` |

Rust tests run with `cargo test --manifest-path backend/Cargo.toml --locked <filter>`. Filesystem fixtures use `std::env::temp_dir()` folders named `myle-<topic>-<uuid>`; Registry fixtures use `HKCU\Software\MYLE-test-<uuid>` and are deleted at the end of each test.

---

### Task 1: Real install sizes

**Files:**
- Modify: `backend/src/uninstall/sizes.rs`, `backend/src/uninstall/mod.rs:281-303`
- Test: `backend/src/uninstall/sizes.rs` (tests module)

**Interfaces:**
- Produces: `sizes::Task::new(app_id: &str, record: &Record) -> Option<Task>` now returns a task whenever a private folder (or Steam/Store source) exists, **even if** `record.display.size_bytes` is set. `sizes::measure(tasks, claims, stop, report: impl Fn(&Measured) + Sync) -> Vec<Measured>`. `directory_bytes(root: &Path, exclude: &[PathBuf], expires: Instant, stop: &AtomicBool) -> Option<u64>`.

- [ ] **Step 1: Write failing tests**

```rust
#[test]
fn a_folder_is_measured_without_the_folders_other_apps_claim() {
    // root/file (5 bytes), root/Other/file (7 bytes); "Other" is claimed by another app.
    assert_eq!(directory_bytes(&root, &[root.join("Other")], deadline, &AtomicBool::new(false)), Some(5));
}
#[test]
fn a_registry_estimate_no_longer_prevents_measuring_the_real_folder() {
    // record with display.size_bytes = Some(1024) and a measured_folder fixture
    assert!(Task::new("app", &record).is_some());
}
#[test]
fn an_app_inside_another_apps_folder_is_still_measured() {
    // claims: [("outer", root), ("inner", root/Inner)]; measuring "inner" yields Some(bytes of Inner)
}
```

- [ ] **Step 2: Run** `cargo test --manifest-path backend/Cargo.toml --locked uninstall::sizes` — Expected: the three new tests FAIL.
- [ ] **Step 3: Implement.** Drop the `size_bytes.is_some()` early return in `Task::new`. In `measure`, give each task the claims strictly inside its folder as `exclude` (instead of returning `None` on any overlap), run tasks on 4 worker threads (`std::thread::scope` + shared index), per-task budget **20 s**. A timed-out task reports nothing, so the frontend keeps the registry estimate. Update `uninstall_sizes` to pass a `Fn` closure.
- [ ] **Step 4: Run** the same command — Expected: PASS, including the existing `a_folder_measurement_counts_nested_file_lengths_and_respects_cancellation` (updated for the new signature).
- [ ] **Step 5:** Leave uncommitted.

### Task 2: Dates from the Registry key's last write

**Files:**
- Modify: `backend/src/uninstall/inventory.rs` (`read_desktop`, `DisplayDetails`), `backend/src/uninstall/presentation.rs` (`DateSource`, `enrich`), `frontend/app/pages/uninstall-apps/UninstallApps.svelte` (`dateLabel`, `dateDetail`), `frontend/app/pages/uninstall-apps/api.ts` (`dateSource` union)

**Interfaces:**
- Produces: `presentation::DateSource::RegistryKeyUpdated` (serialized `"registryKeyUpdated"`); `DisplayDetails.key_written_on: Option<String>` (local `YYYY-MM-DD`, from `RegQueryInfoKey` last-write time via `presentation::local_file_time_day`).

- [ ] **Step 1: Write failing test** in `inventory.rs` tests: create `HKCU\Software\MYLE-test-<uuid>\Uninstall\App` with `DisplayName` only, read it through a test seam `read_key(&RegKey, identity)`; assert `display.key_written_on == Some(today_local)`.
- [ ] **Step 2: Run** `cargo test … uninstall::inventory` — FAIL.
- [ ] **Step 3: Implement.** Order in `enrich`: `InstallDate` → MSI `InstallDate` → `key_written_on` (`RegistryKeyUpdated`) → folder creation (`FolderCreated`) → executable creation. Frontend: the cell shows `new Intl.DateTimeFormat(undefined, { dateStyle: "short", timeZone: "UTC" })` with no "≈"; `dateDetail` adds `"registryKeyUpdated": "Date the installation's Registry entry was last updated"`.
- [ ] **Step 4: Run** `cargo test … uninstall::inventory uninstall::presentation` and `npm run check` — PASS / no errors.
- [ ] **Step 5:** Leave uncommitted.

### Task 3: Scoring and the hard deny list

**Files:**
- Create: `backend/src/uninstall/leftovers/mod.rs` (module declarations only for now), `leftovers/score.rs`, `leftovers/guard.rs`
- Modify: `backend/src/uninstall/mod.rs` (`mod leftovers;`)

**Interfaces:**
- Produces (`score.rs`):
  - `pub fn normalize(text: &str, publisher: &str) -> String`: lowercase; drop parenthesized parts, version-like tokens (`\d+(\.\d+)+`), `x64|x86|64-bit|32-bit`, and the publisher's first word when the name starts with it; non-alphanumerics → single spaces; trimmed.
  - `pub enum NameMatch { Exact, Close, Dodgy }` and `pub fn name_match(app: &str, publisher: &str, candidate: &str) -> Option<NameMatch>`
  - `pub enum Reason { Explicit, Exact, Close, Dodgy, Depth(u8), PublisherParent, NameIsPublisher, EmptyOrAllMatched, StillUsed, Executables, ManyFiles, Generic, SimilarApp, KnownFolder, PersonalFiles, DriverOutsideFolder }` with `fn points(&self) -> i32` (values in Global Constraints) and `fn describe(&self) -> &'static str` (English UI text).
  - `#[derive(Clone, Copy, Serialize, PartialEq, Eq, PartialOrd, Ord)] #[serde(rename_all = "camelCase")] pub enum Level { Bad, Questionable, Good, VeryGood }`
  - `pub struct Score { pub reasons: Vec<Reason> }` with `points() -> i32`, `level() -> Level` (thresholds, then caps).
  - `pub fn is_generic(name: &str) -> bool`
- Produces (`guard.rs`):
  - `pub struct Places { pub windows: Vec<PathBuf>, pub protected_roots: Vec<PathBuf>, pub never_below: Vec<PathBuf>, pub myle: Vec<PathBuf> }` with `pub fn of_this_pc() -> Self` built from `crate::disk_analyzer::protect::Places::of_this_pc()` plus Start Menu (user and common), Public Desktop, `Common Files` (both), WinSxS, `System32\DriverStore`, `Windows\Installer`.
  - `pub fn check_path(path: &Path, places: &Places, allow_driver_file: bool) -> Result<(), String>`: refuses drive roots, any `protected_roots` entry itself, anything at or below `windows`/`never_below`/`myle` (except `System32\drivers\*.sys` when `allow_driver_file`), and any path with a reparse point in itself or an ancestor.
  - `pub fn check_key(hive: Scope, key: &str) -> Result<(), String>`: refuses `Software`, `Software\Microsoft`, `Software\Windows`, `Software\Classes`, `Software\Policies`, `Software\WOW6432Node` themselves and anything below `…\Microsoft\Windows\` or `…\Microsoft\Windows NT\` except the exact per-app branches listed in spec §3.4 (App Paths\<exe>, Run/RunOnce values, AppCompatFlags values, MuiCache values, UserAssist values, Installer\Folders values, SharedDLLs values, Uninstall\<leaf>); refuses `SYSTEM\…` except `SYSTEM\CurrentControlSet\Services\<name>` and `…\Services\EventLog\<log>\<source>`.

- [ ] **Step 1: Write failing tests**

```rust
#[test] fn exact_names_score_very_good_directly_inside_appdata() {
    let s = Score { reasons: vec![Reason::Exact, Reason::Depth(0)] };
    assert_eq!(s.points(), 5); assert_eq!(s.level(), Level::VeryGood);
}
#[test] fn explicit_connection_alone_is_very_good() { assert_eq!(Score { reasons: vec![Reason::Explicit] }.level(), Level::VeryGood); }
#[test] fn personal_files_cap_the_level_at_questionable() {
    assert_eq!(Score { reasons: vec![Reason::Explicit, Reason::PersonalFiles] }.level(), Level::Questionable);
}
#[test] fn a_driver_outside_the_install_folder_is_never_automatic() {
    assert_eq!(Score { reasons: vec![Reason::Explicit, Reason::Exact, Reason::DriverOutsideFolder] }.level(), Level::Good);
}
#[test] fn short_and_generic_names_do_not_match_by_name() {
    assert_eq!(name_match("Go", "Google", "Go"), None);
    assert_eq!(name_match("Data", "X", "Data"), Some(NameMatch::Exact)); // 4 chars: exact allowed…
    assert!(is_generic("data"));                                        // …but Generic −3 applies
    assert_eq!(name_match("Wand", "Wand", "Wanda"), None);              // close needs ≥ 5
}
#[test] fn normalization_strips_versions_architecture_and_publisher() {
    assert_eq!(normalize("Grand Theft Auto V Enhanced (x64)", "Rockstar Games"), "grand theft auto v enhanced");
    assert_eq!(normalize("Microsoft Edge", "Microsoft Corporation"), "edge");
    assert_eq!(normalize("7-Zip 26.06 (x64 edition)", "Igor Pavlov"), "7 zip");
}
#[test] fn the_guard_refuses_roots_windows_and_links() {
    // Places fixture with windows=[C:\Windows], protected_roots=[C:\Program Files, %APPDATA%]
    assert!(check_path(Path::new(r"C:\Program Files"), &places, false).is_err());
    assert!(check_path(Path::new(r"C:\Windows\System32\x.dll"), &places, false).is_err());
    assert!(check_path(Path::new(r"C:\Windows\System32\drivers\x.sys"), &places, true).is_ok());
    assert!(check_path(Path::new(r"C:\"), &places, false).is_err());
    // temp dir with a junction "link" → check_path(link/child) is Err
}
#[test] fn the_guard_refuses_shared_registry_branches() {
    assert!(check_key(Scope::User, r"Software\Microsoft").is_err());
    assert!(check_key(Scope::Machine, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run").is_err());
    assert!(check_key(Scope::User, r"Software\Wand").is_ok());
    assert!(check_key(Scope::Machine, r"SYSTEM\CurrentControlSet\Services\WandSvc").is_ok());
    assert!(check_key(Scope::Machine, r"SYSTEM\CurrentControlSet\Control").is_err());
}
```

- [ ] **Step 2: Run** `cargo test … uninstall::leftovers` — FAIL (module missing).
- [ ] **Step 3: Implement** `score.rs` and `guard.rs` to the interfaces. Edit distance: plain Levenshtein on the normalized strings (they are short).
- [ ] **Step 4: Run** — PASS.
- [ ] **Step 5:** Leave uncommitted.

### Task 4: Evidence snapshot and journal fields

**Files:**
- Modify: `backend/src/uninstall/leftovers/mod.rs`, `backend/src/uninstall/history.rs`, `backend/src/uninstall/msi_metadata.rs`

**Interfaces:**
- Produces:
  - `#[derive(Clone, Debug, Default, Serialize, Deserialize)] pub struct Evidence { pub name: String, pub publisher: String, pub root: Option<PathBuf>, pub executables: Vec<PathBuf>, pub msi_files: Vec<PathBuf>, pub msi_keys: Vec<String>, pub services: Vec<String>, pub tasks: Vec<String>, pub firewall: Vec<String>, pub store_family: Option<String> }`
  - `impl Evidence { pub fn capture(record: &Record) -> Evidence }` — `root` from `cleanup::root`; `executables` = display-icon exe, uninstaller exe (`inventory::desktop_command`), and up to 16 `.exe` files at depth ≤ 2 in `root`; MSI component key paths via `msi_metadata::Product::component_paths() -> (Vec<PathBuf>, Vec<String>)` (new, uses `MsiGetComponentPathExW` over the package's `Component` table); `services`/`tasks`/`firewall` from `leftovers::system::references(root, &executables)` (Task 7; until then empty).
  - `history::Job` gains `#[serde(default)] pub evidence: Option<Evidence>`.
  - `history::Change` gains `#[serde(default)] pub restore: Option<Restore>` with `#[derive(Clone, Debug, Serialize, Deserialize)] #[serde(tag = "kind", rename_all = "camelCase")] pub enum Restore { RegFile { file: PathBuf, hive: Scope }, TaskXml { path: String, file: PathBuf }, FirewallRule { id: String, data: String } }`; `ChangeSummary.can_restore` is also true for `restore.is_some()` with status `removed | conflict`.
  - `pub fn backups_dir(job_id: &str) -> Result<PathBuf, String>` = `storage::local_dir()?\uninstall-apps\backups\<job_id>` (created on demand).

- [ ] **Step 1: Write failing tests**: (a) a version-1 journal JSON without `evidence`/`restore` fields deserializes, and round-trips with them; (b) `Evidence::capture` on a fixture record whose `location` is a temp folder holding `app.exe` and `sub\tool.exe` lists both executables and sets `root`.
- [ ] **Step 2: Run** `cargo test … uninstall::history uninstall::leftovers` — FAIL.
- [ ] **Step 3: Implement** to the interfaces.
- [ ] **Step 4: Run** — PASS.
- [ ] **Step 5:** Leave uncommitted.

### Task 5: Filesystem scanner

**Files:**
- Create: `backend/src/uninstall/leftovers/files.rs`
- Modify: `backend/src/uninstall/cleanup.rs` (`Finding`, `Candidate`, `Target`)

**Interfaces:**
- Consumes: `Evidence`, `score::*`, `guard::check_path`, `cleanup::owned_by_other`, `cleanup::file_identity`.
- Produces:
  - `cleanup::Finding` gains `group: Group`, `level: Level`, `reasons: Vec<&'static str>`, `size_bytes: Option<u64>`, `needs_admin: bool`; `eligible` = target present and level ≥ Questionable.
  - `#[derive(Clone, Copy, Serialize)] #[serde(rename_all = "camelCase")] pub enum Group { Files, Registry, Services, Tasks, Firewall }` (in `leftovers/mod.rs`).
  - `Candidate::scored(label: String, detail: String, group: Group, score: &Score, target: Option<Target>, size_bytes: Option<u64>, needs_admin: bool) -> Candidate`.
  - `cleanup::Target::Path { path: PathBuf, identity: FileIdentity, dir: bool }`.
  - `pub struct Roots { pub program_files: Vec<PathBuf>, pub data: Vec<PathBuf>, pub start_menu: Vec<PathBuf>, pub desktops: Vec<PathBuf>, pub prefetch: Option<PathBuf>, pub crash_dumps: Vec<PathBuf>, pub packages: Option<PathBuf> }` with `of_this_pc()`; `data` = Roaming, Local, LocalLow, ProgramData, `Local\Programs`, and each `Local\VirtualStore\*` child.
  - `pub fn scan(e: &Evidence, others: &[Record], roots: &Roots, places: &guard::Places, out: &mut Vec<Candidate>)`.
- Rules: the install folder (if it still exists) → `Explicit`. Under `program_files` and `data`, visit folders to depth ≤ 2, score names with `name_match` plus `Depth`, `PublisherParent` (parent name matches the publisher's normalized first word), `NameIsPublisher`, `EmptyOrAllMatched`, `StillUsed` (`owned_by_other`), `Executables`, `ManyFiles`, `Generic`, `SimilarApp` (another installed app's normalized name contains the folder name), `KnownFolder`, `PersonalFiles` (contains `saves`, `profiles`, `user data`, `documents`, `projects`, or any of `.doc .docx .xls .xlsx .pdf .jpg .jpeg .png .mp4 .mov .mp3 .psd .sav`). Shortcuts (`.lnk`) in Start Menu and desktops whose target is in `executables` or inside `root` → `Explicit`; a Start Menu folder whose name matches and holds only such shortcuts → `Explicit + EmptyOrAllMatched`. Prefetch `<EXE>-*.pf` and CrashDumps `<exe>.*.dmp` for each captured executable → `Explicit`. Store `Packages\<family>` → `Explicit`. Size = sum of file lengths (no links followed). `needs_admin` = path under `program_files` or ProgramData. Skip anything `guard::check_path` refuses. Never descend into reparse points.

- [ ] **Step 1: Write failing tests** with a fixture `Roots` in a temp dir:

```rust
#[test] fn exact_named_appdata_folder_is_very_good() { /* data/Wand → one Path finding, level VeryGood */ }
#[test] fn the_shared_publisher_folder_is_kept_when_another_app_uses_it() {
    // program_files/Adobe/Photoshop (subject) and program_files/Adobe/Creative Cloud (other installed app's location)
    // → finding for Adobe\Photoshop; no eligible finding for Adobe itself
}
#[test] fn a_folder_with_saves_is_shown_but_never_very_good() { /* data/Game/saves/x.sav → level Questionable */ }
#[test] fn a_junction_inside_a_leftover_is_not_followed() { /* data/Wand/link → junction to another temp dir; its files are not counted or listed */ }
#[test] fn shortcuts_to_captured_executables_are_explicit() { /* start_menu/Wand.lnk → target in executables → VeryGood */ }
```

- [ ] **Step 2: Run** `cargo test … uninstall::leftovers::files` — FAIL.
- [ ] **Step 3: Implement.** Create junctions in tests with `cmd /c mklink /J`. Resolve `.lnk` targets with the existing `mslnk`-free reader in `shortcuts.rs` if it exposes one; otherwise `IShellLinkW` via `windows-sys` COM.
- [ ] **Step 4: Run** — PASS.
- [ ] **Step 5:** Leave uncommitted.

### Task 6: Registry scanner

**Files:**
- Create: `backend/src/uninstall/leftovers/registry.rs`
- Modify: `backend/src/uninstall/cleanup.rs` (move `app_path_value`, `startup_values`, `compatibility_values` here and generalize to both hives)

**Interfaces:**
- Produces:
  - `cleanup::Target::Key { hive: Scope, view: View, key: String }` and `cleanup::Target::Value { hive: Scope, view: View, key: String, name: String }`.
  - `pub struct RegRoots { pub software: Vec<(Scope, View, String)> }` with `of_this_pc()` = HKCU `Software` (64), HKLM `SOFTWARE` (64 and 32), HKCU and HKLM `Software\Classes\VirtualStore\MACHINE\SOFTWARE`.
  - `pub fn scan(e: &Evidence, others: &[Record], roots: &RegRoots, out: &mut Vec<Candidate>)`.
- Rules: under each `software` root, keys to depth ≤ 2, skipping Microsoft, Windows, Classes, Clients, Policies, RegisteredApplications, WOW6432Node. Score by name like files; `Explicit` when any value named InstallDir, Install_Dir, Install Directory, InstDir, ApplicationPath, Install folder, TARGETDIR, Path, Path64, AppPath, ExePath, Executable, or the default value, points inside `root` or at a captured executable. A remaining `…\Uninstall\<leaf>` of the subject → `Explicit`. Values (all `Target::Value`, `Explicit`): App Paths `<exe>` keys (`Target::Key`), Run and RunOnce, AppCompatFlags Layers and Compatibility Assistant Store/Persisted, `Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache` names starting with a captured executable path, UserAssist `Count` values whose ROT13-decoded name contains a captured executable path, `Installer\Folders` values under `root`, `SharedDLLs` values for files under `root` that no longer exist, EventLog sources whose `EventMessageFile` is under `root` (`Target::Key`), CLSIDs whose InprocServer32/LocalServer32 default is under `root` plus their `TypeLib` and `AppID` keys and every `shellex\…Handlers\<name>` and `Shell Extensions\Approved` value naming those CLSIDs, ProgIDs under `Software\Classes` whose `shell\*\command` points under `root`. `needs_admin` = HKLM. Skip anything `guard::check_key` refuses.

- [ ] **Step 1: Write failing tests** with `RegRoots { software: vec![(Scope::User, View::Registry64, test_root)] }`:

```rust
#[test] fn an_exact_software_key_is_very_good() { /* test_root\Wand → VeryGood Key finding */ }
#[test] fn a_publisher_key_with_an_install_dir_value_is_explicit() { /* test_root\Vendor\App with InstallDir = root → reasons include Explicit */ }
#[test] fn the_microsoft_branch_is_skipped() { /* test_root\Microsoft\Wand → no finding */ }
#[test] fn rot13_userassist_names_are_decoded() { assert_eq!(rot13("P:\\Cebtenz Svyrf\\Jnaq.rkr"), "C:\\Program Files\\Wand.exe"); }
```

- [ ] **Step 2: Run** `cargo test … uninstall::leftovers::registry` — FAIL.
- [ ] **Step 3: Implement.** Per-app value scanners take the key path as a parameter so tests can point them at `test_root`.
- [ ] **Step 4: Run** — PASS; existing `cleanup` Registry tests still pass after the move.
- [ ] **Step 5:** Leave uncommitted.

### Task 7: Services, drivers, tasks and firewall rules

**Files:**
- Create: `backend/src/uninstall/leftovers/system.rs`
- Delete: `backend/src/uninstall/related.rs` (its CLSID part moved to Task 6, its probe moved here)
- Modify: `backend/Cargo.toml` (`windows-sys` feature `Win32_Storage_FileSystem` already present; add `Win32_System_Services` if missing)

**Interfaces:**
- Produces:
  - `cleanup::Target::Service { name: String, driver: bool }`, `Target::Task { path: String }`, `Target::FirewallRule { id: String }`.
  - `pub struct SystemItems { pub services: Vec<(String, String, bool)>, pub tasks: Vec<(String, String)>, pub firewall: Vec<(String, String)> }` (name, executable, is_driver) / (task path, action) / (rule id, raw rule string).
  - `pub fn read() -> Result<SystemItems, String>`: one PowerShell probe (`sys::powershell`) for `Win32_Service`, `Win32_SystemDriver` and `Get-ScheduledTask`; firewall rules from `HKLM\SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules` (values `v2.x|…|App=<path>|…`).
  - `pub fn references(root: Option<&Path>, executables: &[PathBuf], items: &SystemItems) -> (Vec<String>, Vec<String>, Vec<String>)` (used by `Evidence::capture`).
  - `pub fn scan(e: &Evidence, items: &SystemItems, out: &mut Vec<Candidate>)`.
- Rules: a service, driver, task or firewall rule named in `e.services/tasks/firewall` or whose executable is under `root` → `Explicit`. A driver `.sys` outside `root` counts only when its file CompanyName (`GetFileVersionInfoW`/`VerQueryValueW`) normalizes equal to the publisher **and** its service name matches the app by `name_match`: reasons `Explicit, DriverOutsideFolder`. A task whose folder matches the publisher or app name → name score. All `needs_admin = true` except per-user tasks.

- [ ] **Step 1: Write failing tests** on a fixture `SystemItems` (no system calls): service under `root` → VeryGood; driver in `C:\Windows\System32\drivers\wandflt.sys` with matching CompanyName stub → Good; unrelated service → nothing; firewall raw string parsing extracts `App=`.
- [ ] **Step 2: Run** `cargo test … uninstall::leftovers::system` — FAIL.
- [ ] **Step 3: Implement.** CompanyName lookup goes through a `fn company(path: &Path) -> Option<String>` parameter so tests inject it.
- [ ] **Step 4: Run** — PASS.
- [ ] **Step 5:** Leave uncommitted.

### Task 8: User-level removal, backups and restore

**Files:**
- Create: `backend/src/uninstall/removal.rs`
- Modify: `backend/src/uninstall/cleanup.rs` (delete `scan_directory`, `find`, `registered_executable` users; keep `file_identity`, `Backup`, `recycle_target` for old history), `backend/src/uninstall/leftovers/mod.rs`

**Interfaces:**
- Consumes: `guard`, `delete::recycle_checked`, `history::backups_dir`, `Restore`.
- Produces:
  - `pub fn scan(e: &Evidence, others: &[Record]) -> Vec<Candidate>` in `leftovers/mod.rs` = files + registry + system scanners, then `cleanup::prepare_preview`, sorted by group then level descending; Bad findings dropped.
  - `pub enum Outcome { Removed, Recycled, Scheduled, NeedsAdmin, TooLargeForBin, Failed(String) }`
  - `pub fn remove_as_user(target: &Target, job_id: &str, places: &guard::Places) -> (Outcome, Option<Restore>)`: `Path` → re-check guard and identity, `recycle_checked`; Bin refusal for size → `TooLargeForBin`; access denied → `NeedsAdmin`; sharing violation → name the holder via Restart Manager (`RmStartSession`/`RmRegisterResources`/`RmGetList`) in `Failed("In use by <process>")`. `Key`/`Value` in HKCU → `reg.exe export "<HKCU\…>" <backups_dir>\<uuid>.reg /y /reg:64|32` then delete (`delete_subkey_all` for keys), returning `Restore::RegFile`. HKLM, services, tasks and firewall → `NeedsAdmin` (Task 9 routes them).
  - `pub fn restore_as_user(restore: &Restore) -> Result<(), String>`: `RegFile` with `hive = User` → `reg.exe import`; others → `Err("needs administrator")` (Task 9).

- [ ] **Step 1: Write failing tests**: (a) a temp folder `Wand` goes to the Recycle Bin and is gone (purge it from the Bin in cleanup, as `disk_analyzer::delete` tests do); (b) a `HKCU\Software\MYLE-test-<uuid>\Wand` key with two values is exported, deleted, then restored with identical values; (c) a `Path` target whose folder was replaced (different identity) is refused; (d) a `Path` whose parent became a junction is refused.
- [ ] **Step 2: Run** `cargo test … uninstall::removal` — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — PASS.
- [ ] **Step 5:** Leave uncommitted.

### Task 9: Elevated cleanup helper

**Files:**
- Create: `backend/src/uninstall/elevated.rs`
- Modify: `backend/src/debloat/helper.rs` (`restore_point`), `backend/src/uninstall/removal.rs`, `backend/src/lib.rs`, `backend/src/main.rs`

**Interfaces:**
- Produces:
  - `const HELPER: Helper = Helper { flag: "--uninstall-elevated-helper", pipe_prefix: r"\\.\pipe\myle-uninstall-", what: "administrator cleanup" };`
  - `#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")] pub enum Request { RestorePoint, DeleteKey { view: View, key: String, backup: PathBuf }, DeleteValue { view: View, key: String, name: String, backup: PathBuf }, DeletePath { path: PathBuf, dir: bool }, DeleteOnRestart { path: PathBuf }, DeleteService { name: String, driver: bool, backup: PathBuf }, DeleteTask { path: String, backup: PathBuf }, RemoveFirewallRule { id: String }, ImportReg { file: PathBuf }, CreateTask { path: String, file: PathBuf }, AddFirewallRule { id: String, data: String } }` — all machine-hive (HKLM) only.
  - `#[serde(tag = "result", rename_all = "camelCase")] pub enum Reply { Done, RestorePoint(crate::debloat::helper::RestorePoint), Refused { message: String }, Failed { message: String } }`
  - `pub async fn ask(request: &Request) -> Result<Reply, String>` (static `SESSION` like `disk_analyzer::elevated`); `pub fn run_helper_from_args() -> Option<i32>`; `crate::run_uninstall_cleanup_helper()` in `lib.rs`, called from `main.rs` next to the Install Monitor helper.
  - `pub(crate) fn restore_point(turn_on: bool, description: &str) -> RestorePoint` in `debloat/helper.rs` (Debloat passes `"MYLE Debloat"`, Uninstall passes `"MYLE Uninstall"`).
  - `pub async fn remove_as_admin(target: &Target, job_id: &str) -> (Outcome, Option<Restore>)` and `pub async fn restore_as_admin(restore: &Restore) -> Result<(), String>` in `removal.rs`.
- Rules: the helper validates **every** request with `guard::check_key(Scope::Machine, …)` / `guard::check_path(…, allow_driver_file = DeleteService with driver)` and the `backup`/`file` path must be inside `storage::local_dir()` of the app's account (resolve via `elevated_pipe::process_account(app_pid)` profile) before acting. Backups are written by the app (`reg export` and `schtasks /query /xml` work unelevated) before the request is sent. `DeleteService` stops the service (`ControlService` STOP, wait ≤ 10 s) then `DeleteService`; for drivers also `DeletePath` of the `.sys` with `allow_driver_file`. Tasks: `schtasks /delete /tn <path> /f`. Firewall: `powershell Remove-NetFirewallRule -Name '<id>'`; restore writes the raw value back into `FirewallRules` (takes effect after restart; the History message says so). `DeleteOnRestart` uses `MoveFileExW(path, null, MOVEFILE_DELAY_UNTIL_REBOOT)` → `Outcome::Scheduled`.

- [ ] **Step 1: Write failing tests** (no elevation needed): request JSON round-trip for every variant; `validate(&Request::DeleteKey { key: r"SOFTWARE\Microsoft".into(), .. })` is `Err`; `validate` of a `backup` path outside the local data dir is `Err`; Debloat still compiles and its existing restore-point test passes with the new signature.
- [ ] **Step 2: Run** `cargo test … uninstall::elevated debloat` — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — PASS. Manual check later (Task 12): an HKLM fixture key is removed through one UAC prompt.
- [ ] **Step 5:** Leave uncommitted.

### Task 10: `uninstall_run` — the whole flow

**Files:**
- Modify: `backend/src/uninstall/mod.rs`, `backend/src/uninstall/history.rs`, `backend/src/lib.rs`
- Delete from `mod.rs`: `uninstall_start`, `uninstall_batch` (replaced)

**Interfaces:**
- Produces:
  - `#[derive(Deserialize)] #[serde(rename_all = "camelCase")] pub struct RunRequest { pub app_ids: Vec<String>, pub restore_point: bool, pub auto_clean: bool, pub force: bool }` (1–100 unique ids; `force` only with exactly one id whose row has `can_force`).
  - `Progress` variants: `RestorePoint { state: "creating" | "created" | "failed" | "off", message: Option<String> }`, `Started { app_name, job_id, index: usize, total: usize }`, `Verifying { job_id }`, `Scanning { job_id }`, `Cleaning { job_id, done: usize, total: usize }`, `Finished { job_id, status: Status, removed: usize, freed_bytes: u64, review: usize }`.
  - `#[serde(rename_all = "camelCase")] pub struct RunSummary { pub jobs: Vec<JobSummary>, pub previews: Vec<Preview>, pub restore_point: Option<String> }` — one `Preview` per app with remaining findings (the review state now holds a `HashMap<String, Pending>` keyed by preview id instead of one `Option<Pending>`).
  - `#[tauri::command] pub async fn uninstall_run(request: RunRequest, on_event: Channel<Progress>, state, jobs) -> Result<RunSummary, String>`; `#[tauri::command] pub async fn uninstall_continue_without_restore_point(…)` is **not** added — on restore-point failure the command returns `Err("RESTORE_POINT_FAILED: <message>")` before any uninstaller runs and the UI asks, then calls again with `restore_point: false`.
  - `InstalledApp.can_force: bool` = not protected, not component, not driver, and (`!can_uninstall` or the registered uninstaller executable is missing).
- Flow per app: `Evidence::capture` before launch (stored in `Job.evidence`) → existing launch/verify (or, with `force`, skip launch and add the uninstall entry as an `Explicit` finding) → if status is not `Removed`, emit `Finished` with zeros and continue → `leftovers::scan` → if `auto_clean`, remove every Very good finding (user-level first; `NeedsAdmin` ones through the helper; helper refusal or declined UAC keeps them as findings marked `needs_admin`); journal each `Change` before acting, as `uninstall_apply` does → remaining findings become that app's `Preview`.
- `uninstall_apply` handles the new targets through `removal::remove_as_user` / `remove_as_admin`; `uninstall_restore` handles `Change.restore`; `uninstall_history` turns `scheduled` changes into `removed` or `failed` once `history::boot_record()` is newer than the job's.

- [ ] **Step 1: Write failing tests** with a fake launcher seam `trait Runner { async fn run(&self, launch) -> Result<i32,String>; async fn absent(&self, record) -> Result<bool,String> }` injected into a new `run_queue(…)` core:

```rust
#[tokio::test] async fn a_cancelled_app_is_not_scanned_and_the_queue_continues() {
    // runner returns 1602 for app A, 0 + absent for app B → A: Cancelled, no Scanning event; B: Removed, Scanning emitted
}
#[tokio::test] async fn declined_administrator_approval_keeps_machine_findings_for_review() {
    // admin remover returns Err(DECLINED) → Finished.removed counts only user-level items; Preview contains the HKLM finding with needs_admin
}
#[tokio::test] async fn automatic_removal_acts_on_very_good_findings_only() {
    // scan stub returns VeryGood + Good → removed == 1, preview has the Good one
}
#[test] fn force_requires_one_forceable_app() { /* RunRequest { app_ids: two ids, force: true } → Err */ }
```

- [ ] **Step 2: Run** `cargo test … uninstall::tests` — FAIL.
- [ ] **Step 3: Implement.** Register `uninstall_run` in `lib.rs`, remove `uninstall_start`/`uninstall_batch` there.
- [ ] **Step 4: Run** — PASS, plus the existing `completion_depends_on_inventory_and_restart_state` and `a_pinned_fixture_executable_launches_and_returns_its_exit_code`.
- [ ] **Step 5:** Leave uncommitted.

### Task 11: Confirmation dialog, progress and review UI

**Files:**
- Create: `frontend/app/pages/uninstall-apps/ConfirmUninstall.svelte`, `RunPanel.svelte`, `LeftoverReview.svelte`
- Modify: `frontend/app/pages/uninstall-apps/api.ts`, `state.svelte.ts`, `UninstallApps.svelte`, `scripts/tests/uninstall-apps.test.mjs`

**Interfaces:**
- Consumes: Task 10 types.
- Produces (api.ts): `run(request: RunRequest, onEvent) => invoke<RunSummary>("uninstall_run", { request, onEvent: channel(onEvent) })`; `Finding` gains `group`, `level: "veryGood" | "good" | "questionable"`, `reasons: string[]`, `sizeBytes: number | null`, `needsAdmin: boolean`; `InstalledApp` gains `canForce`; `Progress` mirrors Task 10.
- Produces (state): `confirming = $state<InstalledApp[] | null>(null)`, `restorePoint`/`autoClean` backed by `readFlag`/`writeFlag` with the keys in Global Constraints, `run: { current?: string; index: number; total: number; step: string; results: Finished[] } | null`, `previews: Preview[]`, methods `askUninstall(apps: InstalledApp[])`, `confirmRun()`, `forceUninstall(app)`. On `RESTORE_POINT_FAILED:` the state calls `confirm({ title: "Restore point failed", message, confirmLabel: "Continue without it", danger: true })` and retries with `restorePoint: false`.
- UI:
  - `ConfirmUninstall.svelte` follows `github-releases/FoundDialog.svelte` (portal, `dialogFocus`, Escape closes): a grid of selected apps (`InstalledIcon`, name ellipsized, `formatBytes(size)`), total size, the question "Uninstall the selected N programs?" (singular for one), checkboxes "Create a restore point before uninstall" and "Automatically remove residual files", buttons Cancel and Uninstall (danger).
  - `RunPanel.svelte`: current app and step text ("Creating a restore point…", "Uninstalling X (2 of 5)…", "Scanning leftovers…", "Removing leftovers (3 of 12)…"), a `ProgressBar`, Cancel queue; afterwards one row per app with status, "N items removed · X freed", and "Review N items".
  - `LeftoverReview.svelte`: sections Files, Registry, Services & drivers, Scheduled tasks, Firewall; each row: checkbox (unchecked by default), label, badge (Very good / Good / Questionable), reasons on hover, size for files, "Needs administrator" tag, "Open location" for paths; footer "Remove selected (N)". Items marked too large for the Bin show "Deleted permanently".
  - Table: the trash button and "Uninstall selected (N)" both open the dialog; a row menu offers "Force uninstall" when `canForce`; size cell drops "≈"; `quietUninstaller` hint moves into the dialog.
  - Toasts (`toast.success`) summarize a finished run: "Uninstalled N apps · X freed".

- [ ] **Step 1: Update failing source tests** in `scripts/tests/uninstall-apps.test.mjs`:

```js
test("the page runs uninstalls through one command with the dialog's options", () => {
  const api = source("frontend/app/pages/uninstall-apps/api.ts");
  assert.match(api, /"uninstall_run", \{ request, onEvent: channel\(onEvent\) \}/);
  assert.doesNotMatch(api, /"uninstall_start"|"uninstall_batch"/);
});
test("the dialog remembers its two choices with the agreed defaults", () => {
  const state = source("frontend/app/pages/uninstall-apps/state.svelte.ts");
  assert.match(state, /readFlag\("myle\.uninstall\.restorePoint", false\)/);
  assert.match(state, /readFlag\("myle\.uninstall\.autoClean", true\)/);
});
test("review findings start unchecked", () => {
  const review = source("frontend/app/pages/uninstall-apps/LeftoverReview.svelte");
  assert.doesNotMatch(review, /checked=\{true\}|selected = findings\.map/);
});
```
Also update the command list test: `["list", "sizes", "icon", "run", "preview", "apply", "history", "restore", "force_preview", "monitor_start", "monitor_stop"]`.

- [ ] **Step 2: Run** `node --test scripts/tests/uninstall-apps.test.mjs` — FAIL.
- [ ] **Step 3: Implement** the components and state.
- [ ] **Step 4: Run** `node --test "scripts/tests/*.test.mjs"` and `npm run check` — PASS / 0 errors.
- [ ] **Step 5:** Leave uncommitted.

### Task 12: Remove the old cleanup paths and verify everything

**Files:**
- Delete: `backend/src/uninstall/rules.rs`
- Modify: `backend/src/uninstall/mod.rs` (`mod` list), `backend/src/uninstall/cleanup.rs` (dead code), `backend/src/uninstall/shortcuts.rs` (keep only what `files.rs` uses)

- [ ] **Step 1:** Remove `rules.rs`, `related.rs` leftovers and any code `cargo clippy` reports unused.
- [ ] **Step 2: Run** `npm run lint` — Expected: no warnings.
- [ ] **Step 3: Run** `npm test` — Expected: all Rust and Node tests pass (ignored tests stay ignored).
- [ ] **Step 4: Run** `npm run check` — Expected: 0 errors, 0 warnings.
- [ ] **Step 5: Manual check in the app** (`npm run dev`, or the `run` skill): sizes for Wand, Edge and VS Code read about 1.1 GB; Steam, League of Legends and Teamfight Tactics show a date; select two small test apps → the dialog matches the IObit layout; with automatic removal on, one UAC prompt appears, leftovers in AppData and HKCU are gone, History lists them with Restore. Record any mismatch in the final report instead of hiding it.
- [ ] **Step 6:** Leave uncommitted; report to the user.

---

## Self-review notes

- Spec coverage: §1 → Tasks 1–2; §2 → Tasks 10–11; §3.1 → Task 4; §3.2–3.3 → Task 3; §3.4 → Tasks 5–7; §4 → Tasks 8–9; §5 → Task 9; §6 → Task 3 (`guard`) used by Tasks 5–9; §7 → Task 11; §8 → Tasks 8 and 12; post-restart verification → Task 10.
- Types used across tasks: `Evidence`, `Score`/`Level`/`Reason`, `Group`, `Target::{Path, Key, Value, Service, Task, FirewallRule}`, `Restore`, `Outcome`, `Request`/`Reply`, `RunRequest`/`RunSummary`/`Progress` — each defined once in the task that produces it.
