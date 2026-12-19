# Discord Quests (shelved)

Shelved in 13.2.0: the page, its engine, the fake-game helper mode and its tests are out of the build.
How it worked: [DEVELOPMENT-section.md](DEVELOPMENT-section.md) (the section of `docs/DEVELOPMENT.md` as it was).

## What is here

| Here | Was at |
|---|---|
| `backend/discord_quests/` | `backend/src/discord_quests/` |
| `frontend/discord-quests/` | `frontend/app/pages/discord-quests/` |
| `frontend/IconDiscordQuests.svelte` | `frontend/lib/icons/IconDiscordQuests.svelte` |
| `tests/discord-quests.test.mjs`, `tests/discord-quests-state.test.mjs` | `scripts/tests/` |

## What was unwired

Backend:

- `backend/src/lib.rs`: `mod discord_quests;`, `run_discord_quest_dummy()`, `.manage(discord_quests::DiscordQuestsState::default())`, `discord_quests::prepare` and `start_pilot_if_wanted` in `setup`, the 19 `discord_quests::discord_quests_*` commands in `generate_handler!`, the `DiscordQuestsState` shutdown on exit, and `--open-discord-quests` in `page_asked`.
- `backend/src/main.rs`: the `run_discord_quest_dummy()` call (the fake game a quest started).
- `backend/src/boot.rs`: the `discord_quests` field of `FeatureReadiness`.
- `backend/src/account/mod.rs`: `crate::discord_quests::account_pulled(...)` in `account_pull`.
- `backend/src/passwords/mod.rs`: `crate::discord_quests::vault_opened(app)` in `vault_opened`.
- Kept with `#[allow(dead_code)]`, because only this page used them: `PasswordsState::{vault_id, seal_secret, open_secret}` and `secret_aad` (`passwords/mod.rs`), `Notice::{quests_done, quests_signed_out}` (`game_saves/notice.rs`). `OPEN_DISCORD_QUESTS_FLAG` and the notice kinds stayed in `game_saves/notice.rs`.

Frontend:

- `frontend/app/pages/registry.ts`: the `discord-quests` entry and its icon import.
- `frontend/lib/sidebar.ts`: `canOpen` lost its third parameter (`showDiscordQuests`) and the `discord-quests` rule; its callers in `App.svelte`, `shell/Sidebar.svelte` and `shell/ContentArea.svelte` pass two arguments.
- `frontend/lib/settings.svelte.ts`: `showDiscordQuests`, `setShowDiscordQuests` and the `myle.discordQuests.show` key.
- `frontend/app/account/snapshot.ts`: `myle.discordQuests.show` in `SYNCED_KEYS`.
- `frontend/app/feature-readiness.svelte.ts`: `discordQuests` and the "Connect" label.
- `frontend/app/App.svelte`: the warm-up branch that preloaded quests and their artwork, `"discord-quests"` in the idle preload list, and the `discord-quests://status` listener.
- `frontend/app/pages/settings/Settings.svelte`: the "Show Discord Quests" switch (Appearance), its search words and CSS.
- `frontend/app/pages/settings/SyncedData.svelte`: the "Discord Quests" row.

Scripts and tests:

- `scripts/check-preload-chunks.mjs`: `discord-quests/DiscordQuests` in `optionalPages`.
- `scripts/tests/sidebar.test.mjs`: page count, the apps group, and the "Discord Quests follows the local setting" test (now an owner-only `canOpen` test).
- `scripts/tests/account-project-sync.test.mjs`: the "page gate travels with the account" test.
- `backend/src/lib.rs` `start_page_tests`: `--open-discord-quests` now opens nothing.

## Bringing it back

1. Move the files back (`git mv`) to the places in the first table.
2. Put back what the list above took out. `git show <shelving commit>` has every removed line; reverting the frontend and backend hunks of that commit that name Discord Quests is the quickest way.
3. Remove the `#[allow(dead_code)]` lines marked "Discord Quests (shelved/discord-quests)".
4. Run `npm run lint`, `npm test` and `npm run check`, then build the frontends and `node scripts/check-preload-chunks.mjs` as CI does.
