# Uninstall Apps: a complete uninstaller

Date: 2026-11-30 · Status: draft for approval

## Intent

Make MYLE's Uninstall Apps page a complete uninstaller, on par with IObit Uninstaller and Bulk Crap Uninstaller (BCU): every app shows its real size and install date, several apps can be uninstalled in one go from an IObit-style confirmation, and what an uninstaller leaves behind (files, folders, Registry, services, drivers, scheduled tasks, firewall rules) is found and removed inside MYLE. The user should no longer need IObit or Windows Settings to remove an app cleanly.

## Goals

1. **Correct size and date** in the Installed list.
2. **Batch uninstall** from a confirmation dialog with the selected apps (icon, name, size), a **Create a restore point** option and an **Automatically remove residual files** option.
3. **Leftover scan with confidence scoring** after every verified uninstall. With automatic removal on, items rated *Very good* are removed without asking; *Good* and *Questionable* items are listed unchecked for review; *Bad* items are not shown.
4. **Everything happens in MYLE**: services, scheduled tasks, COM entries and firewall rules are removed by MYLE, not handed to a Windows tool.
5. **Force uninstall** for entries whose uninstaller is missing or broken: remove the registration and scan for leftovers.
6. **Undo**: files go to the Recycle Bin, and every Registry key, service, task and firewall rule is backed up before it is removed and can be restored from History.

## Non-goals

- No kernel driver, and no third-party binaries, DLLs, rule databases or code (IObit's included). MYLE uses only Windows' own APIs.
- No cleanup of other Windows accounts' profiles in this version (IObit loads their `NTUSER.DAT`; possible later).
- Not a general junk cleaner for apps that were never uninstalled. The Cleaner page covers that.
- Removing driver-package rows (the "Driver packages" filter) stays out of scope; those rows stay protected.
- Silent/quiet vendor uninstallers are not forced in this version; the vendor UI runs as it does today.

## Anti-goals (a failure even if it "works")

- Removing anything another installed app still uses.
- Removing personal data: documents, pictures, videos, game saves, projects.
- Touching the Windows directory, WinSxS, Program Files roots, known-folder roots, or Microsoft/Windows Registry branches.
- Removing without a backup or a Recycle Bin copy, except where the Bin cannot take the item and the user was told.

## Constraints

- MYLE runs unelevated. Machine-wide work goes through an elevated helper over `elevated_pipe`, as in Debloat: one UAC prompt per session.
- Windows creates at most one restore point per 24 hours by default. Reuse the Debloat helper's routine, which lifts that limit temporarily and restores it.
- The Recycle Bin refuses items larger than its quota.
- The existing `history.json` (journal version 1) must keep loading. New fields are optional; new change kinds keep the version or migrate forward.
- MYLE's own corner notice is used for notifications, never Windows toasts.

## Research summary

- **IObit** (observed from import tables and log strings only): records installs with kernel file, registry and process filter drivers, force-deletes with a fourth driver, and keeps an encrypted rule database. Its scan areas are: AppData (Local/Roaming/LocalLow), ProgramData, Start Menu, Prefetch, CrashDumps, Package Cache; `Software\<Publisher>\<App>` in HKCU/HKLM/WOW6432Node; App Paths, Run, AppCompat, MuiCache, UserAssist; CLSID/TypeLib/shell extensions; Installer Folders and UserData; SharedDLLs; scheduled tasks (TaskCache); firewall rules; services (`ImagePath`); Event Log. Windows APIs it uses: `msi.dll`, `setupapi`, SCM in `advapi32`, `wintrust` (`WinVerifyTrust`), `version.dll`, `MoveFileEx`.
- **MYLE needs no driver**: its Install Monitor already records file, registry and process events through ETW kernel tracing. Locked files are handled with the Restart Manager (`rstrtmgr.dll`), then delete-on-restart (`MoveFileEx`).
- **BCU** (Apache-2.0, read as source): leftover finders scored by additive confidence records, mapped to Very good (≥ 5), Good (2–4), Questionable (0–1) and Bad (< 0). The scoring below is adapted from it; no code is copied.

## Approaches

1. **Chosen: keep the working parts, replace cleanup.** Keep inventory, uninstaller launch (MSI, Steam, Store, WinGet), the journal and the Install Monitor. Replace the cleanup engine with a scored leftover scanner and an elevated cleanup helper; rewrite size and date; rebuild the UI flow.
2. Ship BCU's console tool and call it: less code, but a .NET dependency, English-only output, and no control over safety or UI.
3. Rewrite everything: discards tested MSI dispatch, Steam/Store handling and the journal.

## Design

### 1. Installed list: size and date

**Size**
- If the app has a private install folder (as today: `sizes::desktop_folder`, MSI `InstallLocation`, derived from the display icon), **measure that folder**. `EstimatedSize` from the Registry is used only when no folder is known. Rationale: on this PC Wand reports 253 MB but uses 1.15 GB; Edge reports 2.9 GB but uses 1.15 GB.
- Steam games keep the Steam manifest size; Store apps keep the package folder.
- Measurement runs on a small worker pool and streams results (existing `Channel`). The 3-second cut-off goes; each app gets a generous time cap, and a timed-out app falls back to `EstimatedSize` rather than showing "—".
- A folder that contains another app's folder (Steam containing a library) is measured **minus** the nested claimed folders instead of being skipped.
- Logical file length is summed, as IObit does.

**Date** (first that exists)
1. `InstallDate` of the uninstall entry.
2. Windows Installer `InstallDate` (MSI).
3. Last-write time of the uninstall Registry key (`RegQueryInfoKey`).
4. Creation time of the install folder.

The cell shows a plain short date in the user's locale (e.g. 14/11/2026). The source ("Registry", "Windows Installer", "Registry key updated", "Folder created") moves to the tooltip; the "≈" prefix is dropped from the cell.

### 2. Uninstall flow

1. User ticks one or more apps (or uses a row's trash icon) and chooses **Uninstall selected**.
2. **Confirmation dialog**: a grid of the selected apps with icon, name and size, plus total size; checkboxes **Create a restore point before uninstall** (default off) and **Automatically remove residual files** (default on). Both choices are remembered.
3. If any selected app has machine-wide data, or a restore point was requested, MYLE starts the elevated helper once (one UAC prompt). If the user declines, uninstall still runs; machine-wide leftovers are listed as *Needs administrator* instead of being removed.
4. **Restore point** (if ticked) through the shared restore-point routine. On failure, ask: continue without it, or cancel.
5. For each app, in order:
   1. **Snapshot** the evidence that disappears with the uninstall (see §3.1).
   2. Run the official uninstaller (existing launch code) and verify removal (existing).
   3. **Scan leftovers** (§3) and, if automatic removal is on, remove the *Very good* items (§4).
   4. Record the job and its changes in History.
6. The queue **continues past a failed or cancelled app**; today it stops.
7. **Results view**: per app, status, items removed and space freed, and a **Review N items** button for remaining findings.

**Force uninstall**: offered on rows whose uninstaller is missing or that fail, after an explicit confirmation. MYLE skips the vendor uninstaller, treats the uninstall entry itself as a *Very good* finding, and runs the same scan. The existing **Find app** menu (choose an executable or folder) leads into the same Force uninstall flow when the choice matches no working installation.

**Protected rows stay protected**: system components, entries marked `NoRemove`, MYLE itself and driver packages cannot be uninstalled or force-uninstalled.

### 3. Leftover scanner

#### 3.1 Evidence captured before the uninstaller runs

The uninstaller removes the very evidence that ties leftovers to the app, so this is collected first:
- install folder, display-icon executable, uninstaller path, publisher, display name, MSI product code;
- for MSI products, every component's key path (`MsiEnumComponentsEx` + `MsiGetComponentPathEx`);
- services, kernel drivers, scheduled tasks, firewall rules, COM servers and shortcuts that point inside the install folder;
- the Install Monitor log for this app, when one exists.

#### 3.2 Name matching

Trim version numbers, architecture suffixes ("(x64)"), and the publisher name from the display name. A name matches exactly when the normalized names are equal, closely when the edit distance is 1, and dodgily when one contains the other.

#### 3.3 Scoring

| Evidence | Points |
|---|---|
| Explicit connection: a value, command, shortcut target, ImagePath, task action or firewall path points inside the install folder or at a captured executable; MSI component; Install Monitor log | +5 |
| Exact name match / close match (edit distance 1) / dodgy match (containment) | +3 / +2 / −2 |
| Depth below the search root (0 = directly inside) | 2 − 2 × depth |
| Parent folder or key is the publisher | +4 |
| Item name equals the publisher name | −2 |
| All sub-folders also matched, or folder is empty | +4 |
| Another installed app uses this folder or key | −7 |
| Contains executables (and no explicit connection) | −4 |
| Many files | −2 |
| Generic name (install, settings, config, data, users) | −3 |
| A similarly named installed app could own it | −2 |
| Directly inside a known folder | −1 |
| Contains personal files (documents, media, saves) | 0, but the level is capped at Questionable: shown, never automatic |

Very good ≥ 5 · Good 2–4 · Questionable 0–1 · Bad < 0 (hidden).

Why these values: an explicit connection alone must reach Very good (a leftover install folder), and an exact name directly inside AppData (`AppData\Roaming\Wand`: +3 +2) must too; with +4 and +2 both stayed Good and automatic removal would rarely act. Names shorter than 4 characters never match by name; close and dodgy matches need 5 or more.

#### 3.4 Where it looks

**Files**: the install folder; Program Files (x64 and x86); `AppData\Local\Programs`; ProgramData; AppData Roaming, Local and LocalLow; VirtualStore; Start Menu (user and all users) folders and shortcuts; Desktop and Public Desktop shortcuts whose target is inside the install folder or is a missing captured executable; Prefetch (`<EXE>-*.pf`); CrashDumps and WER reports for captured executables; the MSI product's Package Cache folder; Store apps' `AppData\Local\Packages\<family>` folder. Search depth is at most 2 below each root.

**Registry**: `Software` keys in HKCU, HKLM, both WOW64 views and VirtualStore (depth ≤ 2, skipping Microsoft, Windows, Classes, Clients, Policies, RegisteredApplications), with values checked for explicit connections (InstallDir, Path, ExePath and similar); a remaining uninstall entry; App Paths; Run and RunOnce (HKCU and HKLM, both views); AppCompatFlags Layers and Compatibility Assistant Store/Persisted; MuiCache; UserAssist (ROT13 names); COM: CLSIDs whose InprocServer32/LocalServer32 is inside the install folder, plus their TypeLib, AppID and shell-extension registrations (shellex handlers, Shell Extensions\Approved); ProgIDs and file associations whose command points inside the install folder; RegisteredApplications values; Installer\Folders values; SharedDLLs values (removed only when the file is gone); Event Log sources whose message file is inside the install folder.

**System objects**: services and kernel drivers whose `ImagePath` resolves inside the install folder (explicit connection); a `.sys` outside it counts only if its Authenticode signer (`WinVerifyTrust`) or CompanyName (`version.dll`) matches the publisher and its name matches. That rates at most *Good*, so it is never automatic. Also: scheduled tasks (Task Scheduler COM) whose action is inside the install folder or whose folder is named after the publisher or app; firewall rules (`INetFwPolicy2`) whose application is inside the install folder.

### 4. Removal

- **Files and folders**: Recycle Bin through the existing checked-recycle path. If the Bin refuses an item for size, it is not removed automatically; it is listed as "Too large for the Recycle Bin — will be deleted permanently" and needs a tick. Locked files: the Restart Manager names the process; MYLE offers to close it, otherwise the item is scheduled for deletion on restart (admin).
- **Registry**: each key or value is exported to a `.reg` file under `storage::local_dir()\uninstall-apps\backups\<job>\` and then deleted. Restore imports it (elevated for HKLM). The transactional HKCU value backups already in `cleanup.rs` remain valid for old history entries.
- **Services and drivers**: stop, export the service key, then `DeleteService` (admin).
- **Scheduled tasks**: export the task XML, then delete (admin for machine tasks).
- **Firewall rules**: record the rule's properties, then remove (admin).
- Every change is journalled before it is applied (existing pattern). History shows a **Restore** button for Registry, service, task and firewall items, and **Open Recycle Bin** for files.
- **Delete on restart is verified**: an item scheduled for deletion on restart stays *Scheduled* in History. After Windows has restarted (the existing boot-record check), MYLE checks each such path: gone means *Removed*; still present means *Failed*, with an option to try again.

### 5. Elevated cleanup helper

A new helper (`--uninstall-elevated-helper`) served with `elevated_pipe::serve`, modelled on the Debloat helper. Requests: delete files or folders, delete Registry keys or values (after export), delete a service, delete a task, remove a firewall rule, schedule a delete on restart, import a `.reg` backup, create a restore point. The restore-point routine moves from `debloat/helper.rs` into a shared module used by both helpers.

The helper **re-validates every target** against the hard deny list (§6) before acting, so a tampered request cannot reach system locations.

### 6. Hard deny list

Never removed, whatever the score:
- The Windows directory and everything below it, except `System32\drivers\<file>.sys` tied to a service being removed in the same request.
- Roots of Program Files, ProgramData, AppData, LocalLow, Start Menu, Desktop and any known folder; user profile roots; drive roots.
- WinSxS, DriverStore, Installer cache (`Windows\Installer`), `Common Files` roots.
- Registry: anything under `Microsoft` or `Windows` branches except the exact per-app values listed in §3.4; `HKLM\SYSTEM` except `Services\<name>` and Event Log sources being removed; `Classes` roots.
- Anything another installed app claims (existing `owned_by_other`).
- Reparse points (links), which are never followed.
- MYLE's own installation and data.

### 7. UI

- **Installed tab**: table with checkbox, icon, name (publisher and version below), size, date, trash icon; select all; sort by name, size and date; search; **Uninstall selected (N)** button; Force uninstall in a row menu where it applies.
- **Confirmation dialog** as in §2.
- **Progress panel**: per app, the current step (Restore point → Uninstalling → Scanning leftovers → Removing leftovers) and a Cancel queue button.
- **Leftover review**: findings grouped as Files, Registry, Services & drivers, Scheduled tasks, Firewall; each with confidence badge, size (files), checkbox and "Open location"; **Remove selected**.
- **History**: as today, plus the new change kinds and their Restore actions.

### 8. Existing code

- **Keep**: `inventory`, `launchers`, `msi_metadata`, `store`, `icons`, `start_menu`, `drivers` (listing), `history` journal, `monitor`.
- **Rewrite**: `sizes` (§1), the date part of `presentation`.
- **Replace**: the scanning in `cleanup.rs` (`scan_directory`, `find`), `related.rs` (becomes actionable) and `rules.rs` (folded into the scanners), under a new `uninstall/leftovers/` module. `cleanup.rs` keeps file identity, the transactional HKCU backup type and the checked recycle.
- **mod.rs**: commands for the new flow (confirm → batch with options → scan → auto-remove → review → apply), keeping the existing ones that History still needs.

## Calls made in this design (not discussed, open to change)

- Restore point defaults to **off**, automatic removal to **on**, as in IObit; both are remembered.
- Only *Very good* findings are removed automatically; *Good* ones are listed **unchecked**, like *Questionable* ones.
- *Bad* findings are hidden, not shown greyed out.
- Kernel drivers and `.sys` files outside the install folder are never removed automatically.
- An item too large for the Recycle Bin always needs a tick before permanent deletion.
- If UAC is declined, the uninstall still runs; only machine-wide leftovers wait.
- The queue continues past a failed app.

## Left to the builder

- Worker counts and time caps for size measurement and scanning.
- Module layout inside `uninstall/leftovers/` and the request types of the elevated helper.
- Exact name-matching implementation and test fixtures (temp folders, test Registry keys under HKCU).
- Visual details within MYLE's existing design language.
