<!-- The Uninstall Apps section of docs/DEVELOPMENT.md as it was when the page was shelved. Paths are the original ones. -->

### Uninstall Apps

Lists installed programs, runs their own uninstaller and finds what it left behind (`backend/src/uninstall/`, page in `frontend/app/pages/uninstall-apps/`). Design: [2026-11-30-uninstall-apps-design.md](../../../docs/superpowers/specs/2026-11-30-uninstall-apps-design.md). Comparison with other uninstallers and measurements: [uninstall-engine-review.md](uninstall-engine-review.md).

- **The list** (`inventory.rs`, `store.rs`, `launchers.rs`) comes from the three Uninstall keys, the Store and Steam, never from `Win32_Product`, which makes Windows Installer check and repair every product. `unlisted.rs` adds programs on disk that Windows does not list: one folder of Program Files or `%LOCALAPPDATA%\Programs` with one clear program in it, that no installed app, service or Windows Installer product uses. Their folder goes to the Recycle Bin. They are for the list only and never decide whose a leftover is.
- **Before the uninstaller runs**, `Evidence::capture` notes what is the app's: its install folder and what proves it (`Proof`), programs, Windows Installer's files and keys, services, tasks and firewall rules.
- **Afterwards** the disk, the Registry and Windows' own lists are searched side by side (`leftovers/{files,registry,system}.rs`). Each finding collects reasons with points (`score.rs`). Only "very good" is removed by itself; a limit keeps some things below it however many points they have: personal files, drivers, shared installer files, a folder without the app's name.
- **Names** (`AppName`) match as whole words. A name made only of words like "launcher" or "studio" counts only inside the publisher's folder, and whatever is named like another installed app is left to it.
- **Removing** goes through the deny lists (`guard.rs`, `reg_guard.rs`), which look again right before the change. Files go to the Recycle Bin, and Registry entries are backed up first and can be restored from History.
- **Checking a change to the scan:** `audit_of_this_pc` (ignored test, reads only) scans every installed app as if it had been uninstalled and writes what it found to `MYLE_AUDIT_OUT`. Compare the file with one from before the change, and read every "very good" folder.
