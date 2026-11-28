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

## 2026-11-28 (5) — Part 1 is DONE

Every file in Part 1's list is ported and ticked in `upstream-map/FILES.md`
(`PopupGesture` is Part 3's). `SEARCH_PROBE=part1 cargo test`: **303 pass**.

- `spaces_export.rs` was already in (906dac0, an earlier run).
- **OneWindow** (36cec30): siblings/head/tidy/untuck/closing, Browsers.join(space:)/
  join(profile:)/sibling/bring/unmerge, Browser.merges/everySpace/profileBeyond/spaceBeyond/
  drawsPage; the column lists every profile's spaces profile by profile and ⌃1–⌃9 count through
  them; the switch off brings the tucked windows out. Not ported, with the reason at the top of
  the module: `swap`/`onActiveSpace`/`joiningActiveSpace` and OneWindowFullScreenTests (GTK4 can
  neither read nor set a window's place, and there is no macOS Space to keep), `isPopup` (no popup
  window in the port yet), and handing the fold over (one Fold for the app, not one per window).
- **Profiles finished** (same commit): the per-profile store (`web::session` keys a shared store
  by profile now, so each profile keeps its own sign-ins), `history::of`/`bookmarks::of` in files
  of their own with `flush_all`/`retire`, `delete`, `spaces_of`, `go`/`step` — so Next/Previous
  Profile and Profile 1–9 run instead of `NotYet` — and `open`'s merged-window branch.
  **Browser.spaces is its profile's spaces now**, as upstream's is; it was every space.
- **ProfileBadge/ProfileMenu** (e074bcd): the letter in a circle at the foot of the column, its
  list, and New Profile…. ProfileList (Settings › Spaces & Pins) waits on Part 4's native
  Settings, as space_routes' list does; everything it calls is ported.
- **StoreRelay** (9225dc4, earlier run), **Swipe** (8170a3d): the page asked whether a sideways
  swipe is the page's, upstream's script verbatim, answered under officeScroll and kept beside the
  tab's id. `followsTheMac` follows Settings (no such system switch on Linux) and `calm`/`bounces`
  are dropped (WebKitGTK does not rubber-band). The disc a `Pull` draws is PageView's: tab.rs's rework.
- **SpaceSwipe** (f74c125): the gesture, number for number, on a capture-phase GtkEventControllerScroll;
  wheel notches and the mouse's back/forward buttons; SwipeGlide's spring on the window's frame clock;
  the card for a new space. The map draws the space on screen and the one coming in, not every
  space's rows — the rest is side.rs's own rework.
- **Move Group to Space** (42e6dd5), PLAN.md's owed item: move(group:toSpace:)/finishMove/Tab.rehome
  and the heading's menu. Upstream's "unsaved form entries" question is owed with Ask.sure.

### Shared files touched — merge notes
- `browser.rs`: new fields (`space_swipe`, `swipe_side`, `space_coming`, `coming_slot`,
  `space_step`, `making_space`, `space_heading`, `merge_id`, `tucked`), `set_space_swipe`,
  `Event::Swipe`, and **Browser::new now reads its profile first and takes that profile's spaces**.
- `tab.rs`: `space` is a RefCell now (Tab.rehome moves a tab between spaces); the swipe script and
  its `officeScroll` handler (`hear_scroll`).
- `windows.rs`: `space_swipe::watch`, `one_window::closing`/`tidy`, the profile actions
  (`profile-open`, `profile-new`, `next-profile`, `previous-profile`, `profile-1…9`) and
  `group-to-space`.
- `side.rs`: the column's scroller rides in `space_swipe::Map`; the space row lists every
  profile's spaces and carries the badge.
- `history.rs` / `bookmarks.rs`: one store per profile behind the same `with`.
- `shortcuts.rs`: the Profiles commands have actions now.
- `app.rs`: new headless steps `profile:NAME`, `swipe:WHAT N`.
- `tab_groups.rs`: `group_menu` is its own function (as side::space_menu), plus its new section.

### Still owed by Part 1 (small, written in the code where they belong)
- `makingSpace`'s inline card in the strip across the top (`NewSpaceCard(inline:)`): the port
  draws the column's card only.
- Ask.sure before a group moves to a space with other sign-ins and a page has unsaved entries.
- ProfileList's Settings rows (Part 4 owns Settings).
- Upstream's SettingsIndex.find half of OneWindowTests.testOffByDefaultAndFindable (Part 4).

Rules: `SEARCH_PROBE=part1` on every `cargo test` / `tools/headless.sh`
(screenshot runs use their own world, `part1-shotN`, or they trample the tests' settings),
add to shared files without rewriting them, a headless screenshot check per UI piece,
small commits, no push.
