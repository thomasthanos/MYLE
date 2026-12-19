# Uninstall engine: what was compared, changed and measured

13 December 2026, on top of MYLE 13.1.1 (`016e0fd7`). How the engine works day to day is in [DEVELOPMENT.md](DEVELOPMENT.md#uninstall-apps); this page is the record of the review.

## The seven projects

Each was cloned and its source read. Nothing in them was built or run, and **no code, rule or text was copied** into MYLE: only documented Windows behaviour and ideas, written again from scratch. MYLE is proprietary, so GPL and CC BY-SA material could not have been included anyway.

| Project | Commit | Licence | Use in MYLE |
| --- | --- | --- | --- |
| [Bulk-Crap-Uninstaller](https://github.com/Klocman/Bulk-Crap-Uninstaller) | `30da609` (2026-09-08) | Apache-2.0 | ideas only |
| [DeepUninstall](https://github.com/zimba7768/DeepUninstall) | `bf0336a` (2026-10-19) | MIT | ideas only |
| [HOTS-Uninstaller](https://github.com/darsono6/HOTS-Uninstaller) | `deeb94b` (2026-12-09) | GPL-3.0 | read for behaviour only |
| [zidimi-uninstaller](https://github.com/zidimi-software/zidimi-uninstaller) | `67886e8` (2026-09-03) | MIT, protected name | ideas only |
| [unravel-uninstaller](https://github.com/Mahdi-hasan-shuvo/unravel-uninstaller) | `0587275` (2026-11-10) | MIT | ideas only |
| [Winapp2](https://github.com/MoscaDotTo/Winapp2) | `f967330` (2026-11-21) | CC BY-SA 4.0 | rule format read, no entries used |
| [BleachBit](https://github.com/bleachbit/bleachbit) | `341161a` (2026-12-13) | GPL-3.0 | rule format read, no cleaners used |

### What each does, and what MYLE took from it

| Project | Where | Worth having | What MYLE does |
| --- | --- | --- | --- |
| BCUninstaller | `Junk/Confidence/ConfidenceGenerators.cs` | points for and against, summed into a confidence | had it already; names are now matched by whole words, and partial matches are far fewer |
| | `Factory/DirectoryFactory.cs`, `Junk/ProgramFilesOrphans.cs` | programs on disk without an entry; more than 40 programs is a collection | new: `unlisted.rs` |
| | `Junk/Finders` (Tracing scanner) | `Microsoft\Tracing\<program>_RASAPI32` | new |
| DeepUninstall | `Safety/SafetyGuard.cs`, `Matching/NameMatcher.cs` | a deny list ahead of every deletion | had a stricter one (`guard.rs`, `reg_guard.rs`) that looks again right before removal |
| HOTS | `core_uninstall.py` | Windows Installer's component list; "Open with" entries of removed file types | component list had; it now also says where the app is installed, and "Open with" entries are new |
| Zidimi | `DeepClean/DeepCleanService.cs`, `RecoveryVault/RecoveryVaultService.cs` | a score with its evidence; a vault for everything removed | had both; the reasons can now be opened from the list |
| | `InstallMonitor/InstallMonitorService.cs` | file watchers and Registry snapshots before and after an install | not needed: MYLE's monitor follows the installer itself through Windows' event tracing |
| Unravel | `Files/OrphanFinder.cs` | a folder a service uses is not an orphan | used in `unlisted.rs` |
| | `Leftovers/LeftoverScanner.cs` | `StartupApproved`, `Classes\Applications` | new |
| Winapp2 | `Winapp2.ini` | one text file for many programs | own file, own format. Winapp2's entry for Chrome's caches also takes service workers, `File System` and databases; MYLE's rules can only name folders called a cache |
| BleachBit | `cleaners/*.xml` | do not clean a program that is running | same rule, and the result names what to close |

## What was wrong, and what changed

**Wrong things were offered.** Every one of these came up on a real PC and is gone:

- Photoshop 2026 would have removed the settings of Photoshop 2021 *automatically*.
- Google Drive was given `ProgramData\Dell\drivers`; a Store runtime was given `Windows Defender\Platform`; a small file-sharing app was given `.minecraft\versions`.
- Rockstar's launcher was given data of Ubisoft's and Epic's; Wallpaper Engine was given Unreal Engine's and BlueStacks'.

Names are now compared by whole words, words such as "launcher" or "engine" say nothing on their own, a digit is never a typo, and a folder or key named like another installed app is left to that app.

**Right things were missed.** The install folder was recognised for 71 of 138 desktop apps. Many register none. MYLE now also asks where the app's own uninstaller runs and where Windows Installer put its files, and keeps that as proof next to the folder.

**Safety added**

- An install folder that does not have the app's name, and did not hold its uninstaller, is never removed automatically. Several SDK parts share such folders.
- Reading an empty Registry value could end the whole program in debug builds, through a conversion in `winreg`. MYLE reads the bytes itself.

**New**

- Programs without a Windows entry are listed, and their folder can be moved to the Recycle Bin.
- Leftovers of startup settings, "Open with" lists, default-app registrations and network log settings.
- Four cache categories in the System Cleaner, from `cache-rules.json`.
- The review shows size and confidence for each kind, opens the reasons, ticks a whole kind at once, and draws long lists a hundred rows at a time.

**Removed**: the first-word and "version" exceptions for install folders, the second list of publisher names, and the one-by-one listing of installer files that fill a folder.

## Measurements

One PC with 205 removable apps, each scanned as if it had just been uninstalled; nothing was changed. Debug build, eight scans at a time.

| | Before | After |
| --- | --- | --- |
| Install folder recognised | 71 of 138 | 104 of 138 |
| Data folders named after an installed app that are found | 55 of 69 | 68 of 69 |
| The same item offered for two apps | 5 | 2 (both Apple Application Support, which shares it) |
| Uncertain findings ("good" and "questionable") | 7,960 | 893 |
| Rows for files and folders | 8,035 | 996 (whole folders instead of their files) |
| Whole run | 233 s | 140 s |
| Median scan of one app | 7.0 s | 3.6 s |
| Slowest look at an app before its uninstall | 9.9 s | 2.4 s |
| Review with 9,075 items | every row drawn | 100 rows per kind, drawn in 56 ms |

`cargo test -p make-your-life-easier --lib audit_of_this_pc -- --ignored` with `MYLE_AUDIT_OUT` set writes such a measurement; it only reads.

## Limits

- 34 desktop apps still have no recognised folder. Most are runtimes and SDK parts that have none of their own; MSYS2 and Rustup live in folders that also hold the user's work.
- `PATH` entries of a removed app are not edited: that would mean changing one value that belongs to every program.
- Programs without an entry are looked for in Program Files and `%LOCALAPPDATA%\Programs` only, not on whole drives.
- Removal itself was tested on folders and Registry keys made for the tests, never by uninstalling real programs.
