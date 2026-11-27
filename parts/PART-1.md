# Part 1 status

## 2026-11-27 (1) — first run, stopped mid-step
Committed: Profiles core (Profile, profiles.json read/write, add/rename/move/rehome,
Browsers.open(profile:), lastSpace; Browser.profile, Space.profileID), SpaceRoutes (rules, most
specific site, other links, routed links from other apps, sendToSpace, the Settings list as GTK
rows), Accounts (AccountList as GTK rows in Suggesting.choices order, Other accounts on …, footer,
above/below by room, scrolls to the lit row; Browser.hang/chooseLogin/moveChoice/takeLitChoice,
↓↑Return before the page; Focus carries name/wide; fillName).

## 2026-11-27 (2)
- `spaces_export.rs` wired and committed (906dac0), `Archive.of(profileID)` (ca79a26), SpaceGradient
  core (026865d). SpaceGradient finished: the wash across the window (column, strip, ground round the
  page as one line), the grain tile, and the Colour… picker (preview, colours, ready-made gradients,
  Subtle/Rich/Vivid, custom gradient).
- Tests: upstream's SpaceGradientTests has 24. 21 are ported and green. The 4 sync ones
  (`testAGradientSyncsAsAnItemOfItsOwn`, `testAStrengthSyncsAsAnItemOfItsOwn`, the two
  `AnOlderSearchCarries…`) have nothing to run against: Sync.swift/SyncMerge.swift/ICloudSync.swift are
  in DROPPED.md as Mac-only. `testFoundInSettings` waits on `SettingsIndex.find`, which is Part 4's
  Settings rebuild — space_routes.rs defers its own row the same way.
- `side::space_menu(id, first)` extracted from the column's right-click handler, body unchanged, so the
  ported test can ask what the menu holds (Colour… is an item, never a submenu). **Merge note: this moves
  ~22 lines in side.rs; keep both sides and call the builder.**
- Port differences, both written where they belong in the code:
  - `makingSpace` (a new space's card wears no wash) has no counterpart: the column makes a space in a
    dialog (windows.rs), not an inline card. Owed with SpaceSwipe's `spaceHeading`.
  - Upstream's SpaceLookPopover refuses to open under SEARCH_PROBE ("a probe's window is never shown").
    The port opens it, because the headless screenshot check needs it; GTK popovers are fine under Xvfb.
- Fixed while checking: an un-anchored picker (`look:picker`, no icon right-clicked) parented itself to
  the window and GTK dropped it off the foot of the screen. It now hangs from a spot 24 in from the foot
  of the content, pointing out of the column's side, as SpaceLookPopover.show does.
- New headless step `shotx:PATH` in app.rs: the whole X screen through ImageMagick. A GTK popover or menu
  is a surface of its own, so the window's own snapshot can never see it — every part needs this to check
  a popover.
- Headless: the wash (column → ground carrying one gradient across the window, preset 3 at Rich) and the
  picker open on it (preview "Dusk", the ring on the chosen gradient, the strength row).

## 2026-11-27 (3)
- popover_side.rs ← PopoverSide.swift: the clearance (52), `shift`, `placement`, `strays`, `kept`, and
  `show` for a GtkPopover. The Colour… picker now hangs through it, anchored or not.
- 9 of upstream's 16 PopoverSideTests, green. Two things GTK decides differently, both written at the
  top of the module:
  - **The room is the window, not the screen.** GTK4 tells an app nothing about where its window sits
    (`gdk_surface_get_position` is gone, Wayland never had it), so a popover is kept clear of the
    window's edges. That is what its arrow actually meets: GTK slides a popover to fit the surface and
    the compositor keeps the surface on screen.
  - **`holder(of:in:edge:)` is not ported** — it walks up the view tree because NSPopover shows nothing
    when its rect lies wholly off the view. GtkPopover clamps a `pointing_to` outside its parent, so
    there is nothing to work around. Its four tests go with it: testTheFirstButtonInTheCornerIsShown…,
    testARectStillOnItsButton…, testARectMovedOffItsButton…, testARectOffEveryViewHasNoHolder.
    testAViewThatCountsTheOtherWayTurnsTheSideOver goes too: GTK counts y down everywhere, so there is
    no flipped view to turn over. testAPopoverFromTheFirstButtonInTheCornerComesUp and
    testAButtonInAWindowAtTheScreensCorner need a screen placed under a window, which GTK won't tell us.
- Headless: the picker asked for with nothing right-clicked now turns **above** the spot at the column's
  foot and stands wholly on screen, where before GTK dropped it off the bottom edge.
- `compute_point` in place of `translate_coordinates` (deprecated since GTK 4.12): no new clippy debt.

## 2026-11-27 (4)
- `SplitTabItem` (9de3351), then **PaneStage** (a33e5fa): the one stage for every page on screen,
  its own layout manager, its dividers, their menu through the window's actions, and SplitView's
  `whose` (the other page says whose it is, under the pointer or while the tabs are folded away).
  `prefs::told` (df09470) lets a setting written straight to the store reach the watchers, which is
  how the fold reaches `whose`. 9 tests; headless shots of a pair and of the capsule.
  - Not ported, written in the module: the glide between layouts (WebKitGTK only snapshots a page
    asynchronously), backPages (a private WebKit selector), and the stage's hosts for the find bar,
    the accounts and the pairing card — the port already draws those over the page card
    (page_find.rs, page_questions.rs), and ApplePasswordsSettings.swift is in DROPPED.md.
  - **Merge note:** stage.rs's `show_split` now feeds the one PaneStage instead of building Paneds;
    `split.rs` gained TabSplit.clamp/least and Browser.setSplitSizes/swap/even/close; windows.rs
    gained the four `split-*` actions.
- **Little** (1dd2aee) with tab_switcher's moons, Preferences.settleLittleLinks, and
  Browser.liftable/detach/openInLittleWindow/rememberLifted/dropLifted/bringForward. Headless shot of
  a small window (its line, the site, Open in Search).
  - Port differences at the top of little.rs: no cascade and no kept place, only a kept size; the
    stack is the order they were last in front; its keys are the window's own controller.
  - `front()` shows the window on a test run (and still notes `fronted`), as space_gradient's picker
    does, so a headless check can see it.
  - **Merge note:** tab_switcher.rs gained moons (fields, ring, `step_with_moons`,
    `step_from_moon`, `Action::Keep`, the moons panel beside the grid, `moon_overlay`); browser.rs
    gained `switcher_planet`/`switcher_partners` and ⌃Tab now carries the moons.

## Start here (next run)
1. **`src/spaces_export.rs` is uncommitted and unwired.** 702 lines, 6 tests, written against
   SpacesExport.swift but `mod spaces_export;` is missing from `main.rs` and it has never been
   compiled. Add the mod line (keep main.rs's order), make it build, run its tests, wire
   File › Export Spaces… and Settings › Bring Things Over, then commit it on its own.
2. Then the rest of Part 1 in this order, with `SpaceSwipe` moved to last.
   **Done: `SpaceGradient`, `PopoverSide`, `SplitTabItem`, `PaneStage`, `Little`.** Next up:
   `StoreRelay` (193), `OneWindow` (320), `Swipe` (211), `SpaceSwipe` (1,060).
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
