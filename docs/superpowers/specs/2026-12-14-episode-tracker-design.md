# Episode tracker design

The MYLE Player remembers what was watched and where to go on, keeps it in the user's MYLE account, and shows it like a tracker. Approved on 2026-12-14.

## Why

Progress lived in the web view's local storage under each file's full path. It stayed on one PC, was lost when episodes were renamed, and a watched episode went back to 0% when it was opened again.

## What it does

- An episode is **watched** once playback passes 90% or ends. Watching it again does not undo that. The user can mark it either way by hand.
- **Continue** goes to the episode played last if it is unfinished, else to the next one not watched. It is in the player and on the page.
- The page's episode list shows the same state as the player.
- Speed and auto-play follow the account. Volume and the enhanced/original choice stay on the PC.
- Progress from before is taken over once.

## Signed-in users only

Progress belongs to the signed-in account and is stored and sent for that account only. The Subtitle Translator page is owner-only today, and that does not change.

## Approaches

1. **A section of the account's row (picked).** `user_settings.data.watch`, through `account::change_section`, as Discord Quests does. No database change.
2. A table of its own. Better for thousands of episodes or statistics, but needs a migration.
3. With the general settings. Simplest, but the newest snapshot replaces the older one, so one PC would erase another's progress.

## How

- `backend/src/subtitle_translator/watched.rs` owns the rules, the file on this PC (`watched.json`) and the sync.
- An episode is known by series, season and number (`episodes::watch_key`), so a rename, another folder or its enhanced export is the same episode. A name without a number goes by folder and file name. No full path is sent.
- Each episode has two independently timed parts: the place (position, length) and the watched mark. Merging takes the newer of each, so an old place on one PC never undoes a mark from another.
- It is saved here every few seconds, and sent on pause, episode change, close and once a minute. It is read at start, on "Sync now", when the page opens and when the window gets focus.
- The newest 2000 episodes are kept.

## Not included

Statistics, covers, ratings, and opening the page to everyone.
