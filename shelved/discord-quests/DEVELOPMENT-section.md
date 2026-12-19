<!-- The Discord Quests section of docs/DEVELOPMENT.md as it was when the page was shelved. Paths are the original ones. -->

### Discord Quests

The page in `frontend/app/pages/discord-quests/`, the engine in `backend/src/discord_quests/`.

- **The sign-in** is a Discord token the user pastes, sealed with DPAPI in `data/internal/discord-quests/token.bin`; no command answers with it. Updates leave it alone. Discord can end it at any time (signing out in the browser it came from does): a 401 is checked once more against the account call, and then the page asks for a new sign-in, with one corner notice when Auto-Pilot was running by itself. A new token starts Auto-Pilot again when it is on.
- **In the MYLE account** (`cloud.rs`): the switches as they are, newest change first. The token only sealed with the key of the user's MYLE Passwords vault, so the account server cannot read it; without an open vault there is no copy. A PC without a working token takes the copy when the vault is unlocked, after Discord accepted it. "Disconnect" removes both.
- **The game list** is Discord's, kept for a day in `games.json` with the Windows programs only.
- **Cached game files.** A game quest runs a hard link to MYLE's own executable at `data/internal/discord-quests/games/<application id>/<executable path>`; a hard link costs no extra disk space, and a `.myle` file beside it marks the link as MYLE's. Links untouched for an hour are removed at start (recursively, using the marker's time) and by **Clear cached game files**; a link in use by a running session is left alone.
