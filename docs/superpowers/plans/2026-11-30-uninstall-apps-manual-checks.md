# Uninstall Apps: manual checks

Things the tests cannot do: they need the running app, administrator rights or a restart.
Use throwaway fixtures (names containing `MYLE-test`), never real apps or real keys.
Tick each box and note any mismatch.

## A. Overall (plan Task 12, step 5)

- [ ] Wand, Edge and VS Code show sizes of about 1.1 GB. Expected: sizes are read, not blank.
- [ ] Steam, League of Legends and Teamfight Tactics show an install date.
- [ ] Select two small test apps. Expected: the dialog matches the IObit layout.
- [ ] With automatic removal on, uninstall the two. Expected: one UAC prompt, leftovers in AppData and HKCU gone, History lists them with Restore.
- [ ] Uninstall a Steam game that has a shader cache and no other record with its App ID. Expected: the cache folder is an Explicit finding under Files.
- [ ] Uninstall the per-user VS Code entry with `Code.exe` closed. Expected: `%APPDATA%\Code\{Cache,CachedData,GPUCache,Code Cache}` are findings, `User` is not. With `Code.exe` running: no cache findings.

## B. In the page (Task 11)

- [ ] Resize the dialog to narrow widths, down to a 375 px window. Expected: grid columns hold, the list scrolls with many apps, the single-app row layout is intact.
- [ ] Open the row menu in a scrolled table, press Escape. Expected: it closes, and focus returns to the row. After Force uninstall, focus returns too.
- [ ] Watch the progress bar through a queue. Expected: it sweeps during the restore point, then advances per app and step.
- [ ] Turn System Protection off, start an uninstall. Expected: a confirm appears; Cancel runs nothing; Continue uninstalls.
- [ ] Review a real scan. Expected: groups and badges are right; the reasons tooltip shows; "Needs administrator" shows on HKLM/Program Files items; "Open location" works for a file and for a folder.
- [ ] Finish a single uninstall, then a queue. Expected: a toast each time, with sensible "freed" text.
- [ ] In History, restore a service and a firewall rule. Expected: "Restored. Takes effect after Windows restarts."
- [ ] A leftover the Recycle Bin cannot take shows as Kept ("could not be moved to the Recycle Bin"), not "Deleted permanently".

## C. Force uninstall, end to end (Task 10)

- [ ] Force-uninstall a test entry whose uninstaller file is missing, once with an HKCU entry and once with an HKLM entry. Expected: the entry is removed with its backup, History shows it with Restore; the HKLM one asks for UAC.
- [ ] Queue several apps and decline the UAC prompt. Expected: the declined item is cancelled/kept, no more prompts for the rest of the queue.
- [ ] Remove something that needs a restart (a `DeleteOnRestart` file or a scheduled service). Restart Windows, reopen MYLE, re-check the job. Expected: items settle only after the restart.

## D. Elevated helper (Task 9). Run each as an Administrator through the app's UAC prompt

Fixtures: a key `HKLM\SOFTWARE\MYLE-test\...`, a test service, a task under `\MYLE-test\`, a firewall rule named `MYLE-test`.

1. [ ] Remove an HKLM fixture key (subkeys, odd values). Expected: backup owned by Administrators and readable by you; restore brings it back exactly.
2. [ ] Remove, restore and re-remove an HKLM `Run` value. Expected: restore keeps a newer value if one exists.
3. [ ] `sc create MYLEtest binPath= "C:\Program Files\MYLE-test\svc.exe"`, remove it. Expected: stopped within 10 s, deleted, key backup written, restorable after a restart. It is refused while another service depends on it.
4. [ ] A fake kernel driver (`Type`=1, image in `System32\drivers`). Expected: `DeleteService` plus the `.sys` scheduled for deletion; a driver named in a class filter is kept.
5. [ ] `New-NetFirewallRule -Name MYLE-test ...`, remove it. Expected: value gone, restore puts it back (effective after restart).
6. [ ] A task under `\MYLE-test\` with a non-ASCII name and argument. Expected: exported, deleted, recreated from the XML (`schtasks /create` reads the held XML).
7. [ ] Delete a folder in Program Files. Expected: it goes to the elevated account's Recycle Bin; a huge file is reported "too large for the Bin".
8. [ ] `DeleteOnRestart` of a file in an admin-only folder. Expected: Session Manager deletes it at boot; in a user folder it is refused; a reparse point as the last part of the path is refused.
9. [ ] Over-the-shoulder approval (standard user plus another admin's credentials). Expected: the helper answers one request; backups land in `ProgramData\MYLE\uninstall-backups\<your SID>`, readable by you only.
10. [ ] Remove and restore an EventLog source and a service key through `SYSTEM\CurrentControlSet`. Expected: works through the resolved `ControlSet00N`.
11. [ ] The restore point is named "MYLE Uninstall" (Debloat's stays "MYLE Debloat").
12. [ ] (a) Grant a standard user write to `HKLM\SOFTWARE\MYLE-test`, make `SOFTWARE\MYLE-test\L` a link to `...\Windows NT\CurrentVersion`. Expected: `DeleteKey` of `...\L\Winlogon` is refused, and so is a planted-service swap against `SYSTEM\CurrentControlSet\Services`.
13. [ ] (b) Put a junction and an `\RPC Control` link in the old user backups folder, and pre-create `C:\ProgramData\MYLE` as a standard user. Expected: refused or renamed aside, never trusted.
14. [ ] (e) Under both an admin's own approval and another admin's: PowerShell children get `PSModulePath` set and load modules from `$PSHOME` under `Restricted`.
15. [ ] (f) Folders and files the helper makes are `O:BA` and protected (`icacls`, `Get-Acl`).
16. [ ] (g) The helper exits about 5 minutes after its last request. A request line over 1 MiB ends the session.
17. [ ] (h) A machine-wide `DeleteKey` and restore under `SOFTWARE\...` and under `SYSTEM\CurrentControlSet\Services\<x>`. A restore with a dangling link planted at the key's name is refused and creates nothing.
18. [ ] (i) Remove and restore a Registry32 `SOFTWARE\Classes\CLSID\{...}` key and a 32-bit `App Paths\<x>` key. A link you plant under `HKLM\SOFTWARE\WOW6432Node\...` is still refused.
19. [ ] (j) Set `COR_ENABLE_PROFILING=1`, `COR_PROFILER_PATH`, a different `PSModulePath` and `TEMP` in your environment. Expected: the helper's PowerShell children (firewall, restore point) and `schtasks` see only the system's variables. `ProgramData\MYLE\uninstall-backups\temp` is created `O:BA` and protected.
20. [ ] (k) Pre-create `C:\ProgramData\MYLE` as a standard user with a file in it. Expected: the first machine-wide removal renames it to `MYLE.squatted-<uuid>` (untouched) and makes a fresh protected folder. With a junction in its place: refused. A `DeleteOnRestart` folder users can add to: refused.
21. [ ] (l) Restores that must be refused: a service whose `ServiceDll` is a user-writable DLL; a `Run` value `rundll32 C:\Users\...\x.dll,Entry`; a task whose `Arguments` name a user's script. A normal vendor service restore still works.

Clean up afterwards: delete `HKLM\SOFTWARE\MYLE-test`, the test service, task, firewall rule, and any `MYLE.squatted-*` or `MYLE-test-*` folders in `C:\ProgramData`.
