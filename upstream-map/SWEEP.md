<!-- Regenerate the measurement with: python3 upstream-map/sweep.py -->

# The Browser.swift / Tab.swift sweep

Rule 6's rework list is cleared (PLAN.md). What is left of it is this: every function of
`Browser.swift` (10,544 lines) and `Tab.swift` (4,000) that has no counterpart in the tree, taken
in batches until only the Mac-only ones are left.

Measured 2026-12-03 after the day's batches, by matching each upstream `func` name against the
whole tree in snake_case (`upstream-map/sweep.py` in the scratchpad; the match is crude, so a
function folded into a differently named piece here can show as missing):

- Browser.swift: 167 of 415 with no counterpart.
- Tab.swift: 68 of 155.

Measured again 2026-12-05, with A3-A10 done and A11 dropped: Browser.swift 105 of 415,
Tab.swift 59 of 155. What the crude match still lists is bucket B (Mac-only), A12's waits on
B10/B11/B13, and functions folded into differently named pieces here — the sweep itself is
finished.

Tick a line when its function is ported **or** written into DROPPED.md with a reason.

## A. Portable, and the order to take them

### A1 — the session's own writers — DONE 2026-12-03
`writeSession`, `writeSessionSoon`, `rememberSession`, `flushSession`, `readRow`, `writeRow`,
`loadRow`, `restoreRow`, `showRow`, `keepBlocks` were already here under other names
(`save_now`, `save_soon`, `shape`, `write_pins`, `restore_row`'s body in `open_space`), which is
what the crude name match missed. Ported now: `settlePinTitle` with Tab.pinTitle (kept in
pins.json under `titled`, and said by Tab.label at the pinned page), `samePin`, `isUntouched`,
`pinnedPairs` (wired into the session restore, so a pair pinned in one window is a pair here),
`closeAll` with Browser.retired, which stops the session being written after the window goes.

### A2 — where a new tab lands — part done 2026-12-03
DONE: `placeForNew`, `placeForFront`, `placeForLink`, `noteLink`, `frontLinksBeside` and the
LinkRun they share — one `new_place` stood for all three before, so links opened behind a page
landed in click order only by accident and a pair counted as two places. `open()` now routes
through them.
Also done: `putsAway` + `putAway` (⌘W on a page open in a group puts it away — the page let go,
the row left in the group, Tab.putAwayAt so going back and pressing again closes it) and
`keepEmpty`/`closeEmptyWindow` (Settings › Tabs › Keep the window when its last tab closes, whose
pref was read by nothing before).
STILL OPEN (and each of them waits on something else, not on this sweep):
`placeBlank`, `frontBlank`, `warmBlank` (this tree's empty tab is the field over an
empty row, see home_grid — decide whether they mean anything here), `replaceNewTab` (B13:
extensionConfiguration), `closePanel` (News and the iPhone sheet, neither ported),
`comeBackIfShut`: DONE 2026-12-12 — the window out of sight here is the one the launcher
makes hidden with none open; Ctrl+T and Ctrl+Shift+N bring it up first
(`windows::come_back_if_shut`), a tucked one excepted.

### A3 — the switcher and the field's lists — DONE 2026-12-05
DONE 2026-12-03: `switcherRow`, the switcher's `current`, `tabBefore`,
`commitTabSwitch`, `openPages`, `recentPlaces`.
DONE 2026-12-05: `offerTabs` (Settings › New Tab › Arc-style tab popup, whose
pref nothing read: the open tabs and pins that answer to what is typed go
above the places, the first picked, with the rest of its address in grey),
`pickTop` (Return takes the top suggestion — and the launcher's own pick-top
now follows `canBePickedWhileTyping`, where it took a search or a command
before), `suggestionURL`/`searchedBefore` (already here as
`searched_offers`), `switcherFallback` (⌘K's last row: Open/Search in this
tab, or in a new one over a page), `stopCompleting` (the grey ending goes
when the question changes, so backspace takes it away), `askFocus` +
`fieldFocused` (the field takes the keyboard where it is asked for, the
space arrived in included), `goFromField` (⌘K's words over a page go to a
new tab, and a typed address that redirects — twitter.com to x.com — is kept
in History under what was typed).
`clickTabSwitcher` needs nothing: each card and the shade behind them carry
their own gestures here (tab_switcher.rs), which is what upstream's one
hit-test does. `holdKey`, `summon`'s own key plumbing: bucket B.

### A4 — opening pages — DONE 2026-12-05
`openAll`, `pickBookmark`, `openShy`, `openInTabGroup` were already here
(bookmarks_bar.rs), `toggleSidebar` is the `sidebar-layout` action and
`searchURL` is `search_url`. Ported now: `webViewDidClose` (a page that
closes itself — a sign-in, once done — closes its tab and lands you on
whoever opened it), `dropEmpty` (a tab opened only to send a file to disk
goes rather than sitting there empty), and `openClicked`'s two halves that
were missing: a ⌃-clicked link opens *behind* its page unless ⇧ is held
(the old code always opened in front), and a link out of a grouped page
joins that group, unfolding it. `popupTab` / `anyTab` are lookups the tree
does with refs.

### A5 — the pages that ask for things — DONE 2026-12-05
The site-permission half was already here under other names
(capture_choices.rs, page_questions.rs, site_notifications.rs).
Ported now: `askedForStorageAccess` (a framed site asking for its own
cookies, with Safari's wording, refused outright when either site is
missing or they are the same), `allowCaptureOnce` with `once`/`keeps` (where
you are is answered for this page alone, with Always allow beside it, and
never kept in a private tab), the half-second before the card takes a click
(a page can time one to land where Allow is about to be), `cancelDisplay` /
`settleCapture` (a page going elsewhere or its tab closing refuses its
question rather than leaving it over another page), and
`forgetCaptureChoices` as Settings › Privacy › Forget choices, whose row was
drawn but ran nothing.
`shareScreen` / `shareWindow` / `answerDisplay`: WebKitGTK puts up its own
picker once a display request is allowed, so the card only asks.

### A6 — downloads' tail — DONE 2026-12-05
`downloadDidFinish` and `relinquish` were already fetching.rs's
`connect_finished`; `stopDownload` / `continueDownload` are
`cancel_download` / `retry_download`. Ported now: `downloadFolders` +
`saveInside` (a suggested name that asks for folders is written in them
under Downloads, made if missing, and never outside it — the old code joined
the whole name, slashes and all), `fileName`, `canWrite` (nothing writable
there falls back to the system's Downloads folder rather than failing
quietly), `markDownloaded` (`user.xdg.origin.url` on the file, as GNOME and
KDE write it, which is this system's quarantine), and the "Saved <name>"
word with the file behind it.
`pauseDownload` / `resumeDownload`, `refuseAgentDownload`: dropped (no pause
in WebKitGTK; no agent tabs here).

### A7 — splits, spaces, the window's moods — DONE 2026-12-05
`startSplit`, `addPaneToSplit`, `setSplitFraction`, `finishGroupMove` were
already here (split.rs, browser_tab_groups.rs). Ported now: `pickedSplit` +
`pairPickedTabs` (two to four tabs picked in the column, side by side, with
"Open N Tabs in Split View" in their menu and ⌥⌘N taking it),
`closePickedTabs` ("Close N Tabs", closed as one act so one ⇧⌘T brings them
back), `appLeft` / `outOfSight` / `liftAway` / `stopAwayWatch` / `appBack`
(Settings › Browsing › Video floats when you leave Search, whose pref
nothing read: lifted once the window is out of sight, not at the first click
away, and put back when you return to the same tab), `leavingSpace` /
`returnSpaceVideo`, `arrivedQuietly`'s other half (the space's name said as
you arrive where nothing else on screen says it), and
`armSwipeClose`/`armSwipeCloseEverywhere` as the back action: back from a
link's first page closes its tab and lands you where the link was.
`mapScroll`, `unpicture`, `ownFloater`, `toggleFloat`'s system half:
DROPPED.md.

### A8 — the page's look and sound — DONE 2026-12-05
`canDusk`, `duskLook`, `relook`, `redress`, `adoptIcon`, `playbackChanged`
were already here (dusk.rs, hidden.rs, icons.rs, tab.rs). Ported now:
`magnify`, `resetZoom`, `rememberZoom`, `applyRememberedZoom` — the size each
site is read at, kept under `zoom.<host>`, applied as its next page comes
in, never kept for a private tab, and Settings › Appearance › Page zoom as
the size every site starts at (⌘+/⌘−/⌘0 set the view's own zoom and
remembered nothing before) — and `pauseMedia`: ⇧⌘M, Stop Sound in Tab, now
pauses what the page plays, as upstream's `pauseAllMediaPlayback` does,
where it toggled mute.
`uncover`, `holdForFirstFrame`, `showFirstFrame`: DROPPED.md.

### A9 — forms, codes and the page's own menu items — DONE 2026-12-05
`fieldFocused` (Tab), `formSent`, `callForms`, `fillContact`, `foundSignIn`,
`pickingFailed` were already here (forms.rs, tab.rs); `keepPicture` is
image_menu.rs's download item. Ported now, in **page_menu.rs**, the shaping
of a page's own right-click menu (Tab.willOpenMenu): WebKit's Open Link goes
(in the top place it took the page you were on), its "new window" item
becomes Open Link in New Tab behind this page, with Open Link in Split View
and Open Link in Private Tab under it, Copy Clean Link under Copy Link — or
under Reload when the page's own address has tracking in it — and "Search
with <your engine>" for words selected, which WebKitGTK has no item of its
own for. `inspectFromPage`: WebKitGTK's own Inspect Element does it.
`fillCode`: DROPPED.md (bucket B's Apple Passwords).

### A10 — crashes and reloading — DONE 2026-12-05
Ported: `CrashCount` + `recoverFromCrash` (WebKitGTK's
`web-process-terminated`: the page is made again, twice in a minute and no
more, and then the failure stands over it instead of a loop of reloads),
`stale` + `revive` (a process that went while nobody was looking is loaded
again when you come back to the tab), and `loadAndVerify` /
`continueLoadAndVerify` (a load that did not take — no error, no navigation,
a view still on about:blank — is asked once more a third of a second later).
`setAddressOptimistically` is what `Tab::go` already does;
`useExtensionConfiguration` is B13's; `evaluateInSearch` is the tree's
`evaluate_javascript` with `web::WORLD`; `whenInWindow` is folded into
`load_and_verify`.

### A11 — files and folders (the file:// side) — DROPPED 2026-12-05
See DROPPED.md: WebKitGTK scopes no read access for a `file://` page, so
there is no read root to work out.

### A12 — waits on an unported file, not on this sweep
`takeBookmarks`, `takePlaces`, `takeFile`, `takeSession`, `takeAsleep`,
`adoptIcons`, `cancelFileImport`, `cancelAllFileImports` (B11: ImportSession
+ Import.swift's Chromium half), `keepOffer`, `dropOffer`, `neverOffer`,
`relist` (B10: Passwords.swift), `activateForExtension`, `extensionHost`,
`extensionConfiguration`, `extensionScheme`, `extensionName`,
`routeExtensionReturn`, `routeRuleRedirect`, `handOverExtensionReturn` (B13),
`settingsMoved`: DONE 2026-12-06 — a nav pill writes
`search://settings/<section>` through `Tab::moved_to` (address, title and the
session entry, with the stage's url moved against the drawn panel so the panel
that moved itself is not drawn again).
`takeFiles` / `leaveFiles`: DONE 2026-12-12 — the oldest window of a profile has the
session files (`Browser::uses_files`), another keeps its rows as its own
(`read_row` / `write_row`); a closing window leaves them and the next of its
profile takes them (`windows::hand_over_files`, `become_primary`). Was in
DROPPED.md while there was one window.

## B. Mac-only — later, by the user's word (2026-12-03)

Apple Passwords: `hangCodes`, `lookUpCodes`, `lookUpApple`, `connectApplePasswords`,
`useApplePasswords`, `neverOfferApplePasswords`, `testOffer`, `beginApplePairing`,
`endApplePairing`.
Text substitution: `substitutes`, `toggleSubstitution`.
More than one window: **DONE 2026-12-06.** `moveToWindow` (+ `receive`), `dragOut`,
`becomePrimary` are ported; `openInNewWindow` and `closeEmptyWindow` already were
(`openInNewWindow` now also closes the blank tab the new window starts with, as upstream does).
`isPastEdge` is **substituted, not ported**: Wayland tells a window neither where it sits on
screen nor where the pointer is outside it, so the question goes to GTK instead — a drag that
ends with `DragCancelReason::NoTarget` was let go where nothing of this application's took it,
which is the same answer by another road (side.rs's `drag-cancel`). A tab let go over another
window's column lands there through that window's own DropTarget.
AppKit printing: `printPage`, `printing`, `printOperationDidRun` (export as PDF is ported; the
print sheet is not).
WebKit/AppKit plumbing with no WebKitGTK counterpart: `websiteConfiguration`, `windowFrame`,
`webViewFullscreenMayReturnToInline`, `littleTab`, `finderCancelled`, `finderCancellation`,
`benchOpen`, `backspaceStays`, `backspaceEverywhere`, `uiDelegate`, `observeValue`.
NSView/NSEvent overrides whose GTK counterparts are controllers elsewhere in this tree:
`mouseDown`, `mouseMoved`, `mouseEntered`, `mouseExited`, `rightMouseDown`, `otherMouseDown`,
`keyDown`, `scrollWheel`, `smartMagnify`, `cursorUpdate`, `updateTrackingAreas`,
`gateTrackingAreas`, `viewDidMoveToWindow`, `didAddSubview`, `becomeFirstResponder`,
`underCover`, `climb`, `leaveSoon`, `afterTheBounce`, `afterNextPresentation`, `peekPinch`,
`didCloseMenu`, `willOpenMenu`, `translateItem`, `translatePage`, `holdKey`.
