# Part 1 status

## 2026-11-27 (1) — first run, stopped mid-step
Committed: Profiles core (Profile, profiles.json read/write, add/rename/move/rehome,
Browsers.open(profile:), lastSpace; Browser.profile, Space.profileID), SpaceRoutes (rules, most
specific site, other links, routed links from other apps, sendToSpace, the Settings list as GTK
rows), Accounts (AccountList as GTK rows in Suggesting.choices order, Other accounts on …, footer,
above/below by room, scrolls to the lit row; Browser.hang/chooseLogin/moveChoice/takeLitChoice,
↓↑Return before the page; Focus carries name/wide; fillName).

## Start here (next run)
1. **`src/spaces_export.rs` is uncommitted and unwired.** 702 lines, 6 tests, written against
   SpacesExport.swift but `mod spaces_export;` is missing from `main.rs` and it has never been
   compiled. Add the mod line (keep main.rs's order), make it build, run its tests, wire
   File › Export Spaces… and Settings › Bring Things Over, then commit it on its own.
2. Then the rest of Part 1 in this order, with `SpaceSwipe` moved to last:
   `SpaceGradient` (923), `PopoverSide` (255), `SplitTabItem` (394, plus side_icons' owed IconPair),
   `PaneStage` (1,348), `Little` (669, plus tab_switcher's moons), `StoreRelay` (193),
   `OneWindow` (320), `Swipe` (211), `SpaceSwipe` (1,060).
   `PopupGesture` is **not** ours any more: Part 3 ported it (popup_gesture.rs) because PointerLock
   needed it. Leave it out and keep Part 3's copy at the merge.
3. Owed from PLAN.md once Profiles is in: wire `archive.rs`'s `Archive.of(profile)` (it runs one
   archive, Personal, today) and Move Group to Space.
4. Other parts are waiting on this one: Part 2's find bar wants PaneStage's focused pane, Part 4's
   History Clear… wants Spaces.history for its scopes. Note in here when each lands.

## How to spend the run
- **Commit `spaces_export.rs` first.** Those 702 lines are already written; wiring and committing
  them is minutes of work and recovers the whole file if the run stops again. Nothing new starts
  before it is in.
- **Protect `PaneStage`.** It's the biggest file left (1,348) and the one the rest of the port and
  the other parts want most. If the budget looks thin, PaneStage finished with `Swipe`/`SpaceSwipe`
  untouched beats everything half-wired — that's why SpaceSwipe sits last.
- **`CARGO_BUILD_JOBS=2` is for five parallel builds on a 7 GiB box.** Part 1 running alone can use
  4 and build about twice as fast for the same tokens. Raise it while this is the only part running;
  put it back to 2 if the other four are restarted.

Rules: `SEARCH_PROBE=part1` on every `cargo test` / `tools/headless.sh`,
add to shared files (main.rs, windows.rs, browser.rs, tab.rs, prefs.rs, shortcuts.rs, settings.rs)
without rewriting them, a headless screenshot check per UI piece, small commits, no push.
