# Shelved features

Features taken out of MYLE but kept here, as they were, to bring back later.
Nothing in this folder is built, bundled or tested:

- Cargo builds only `backend/` (and its workspace members), so the Rust here is never compiled.
- Vite and svelte-check read only `frontend/` (`tsconfig.app.json` includes `frontend/**`), so the pages here are never bundled or checked.
- `npm test` runs `scripts/tests/*.test.mjs` only, so the tests kept here never run.

| Feature | Folder | Shelved in |
|---|---|---|
| Discord Quests | [`discord-quests/`](discord-quests/README.md) | 13.2.0 |
| Uninstall Apps (with Install Monitor) | [`uninstall-apps/`](uninstall-apps/README.md) | 13.2.0 |

Each folder's README lists what was moved, what was unwired, and the steps to put it back.
The files were moved with `git mv`, so `git log --follow` still shows their history.

The users' own data was left where it was (`%LOCALAPPDATA%\ThomasThanos\MakeYourLifeEasier\data\internal\discord-quests` and `...\uninstall-apps`, and `%ProgramData%\MYLE\uninstall-backups`); `backend/src/storage.rs` still knows both folders, so a feature that comes back finds its data again.
