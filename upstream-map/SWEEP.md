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
STILL OPEN: `placeBlank`, `frontBlank`, `warmBlank` (this tree's empty tab is the field over an
empty row, see home_grid — decide whether they mean anything here), `replaceNewTab` (B13:
extensionConfiguration), `closePanel` (News and the iPhone sheet, neither ported),
`comeBackIfShut` (a window shut to the dock: one window here).

### A3 — the switcher and the field's lists — part done 2026-12-03
DONE: `switcherRow` (⌃Tab now leaves out a pin put down and a grouped tab put away, and follows
Settings › Tabs › ⌃Tab leaves out pinned tabs, whose pref nothing read before), the switcher's
`current` being a pair's left page, `tabBefore`, `commitTabSwitch` (a moon picked brings its
small window forward instead of selecting a tab), `openPages` and `recentPlaces` — an empty
field now offers what is open, newest first, with three places from history under it, where it
offered nothing at all.
STILL OPEN: `clickTabSwitcher` (a card clicked: commit_tab_switch(Some(id)) is there, nothing
calls it from the grid yet), `searchTabsKey`, `pickTop`, `offerTabs`, `suggestionURL`,
`searchedBefore`, `switcherFallback`, `stopCompleting`, `goFromField`, `askFocus`,
`fieldFocused`, `summon`, `stepSummon`, `landSummon`.

### A4 — opening pages
`openAll`, `pickBookmark`, `openShy`, `openInTabGroup`, `openClicked`, `dropEmpty`, `popupTab`,
`anyTab`, `webViewDidClose`, `toggleSidebar`, `searchURL`.

### A5 — the pages that ask for things
`askedForCapture`, `askedToShareScreen`, `askedForNotifications`, `askedForStorageAccess`,
`allowCapture`, `allowCaptureOnce`, `denyCapture`, `shareScreen`, `shareWindow`, `denyShare`,
`answerDisplay`, `answerCapture`, `cancelDisplay`, `finishDisplay`, `cancelCapture`,
`settleCapture`, `cancelSiteQuestions`, `setSitePermission`, `forgetCaptureChoices`.
(Part 3's branch has the site-permission half under other names: check before porting.)

### A6 — downloads' tail
`downloadDidFinish`, `downloadFolders`, `saveInside`, `markDownloaded`, `canWrite`,
`forgetDownloads`, `relinquish`, `stopDownload`, `continueDownload`, `refuseAgentDownload`.
`pauseDownload` / `resumeDownload` → DROPPED (WebKitGTK can neither pause nor resume).

### A7 — splits, spaces, the window's moods
`startSplit`, `addPaneToSplit`, `setSplitFraction`, `pairPickedTabs`, `closePickedTabs`,
`finishGroupMove`, `leavingSpace`, `returnSpaceVideo`, `arrivedQuietly`, `mapScroll`, `appLeft`,
`appBack`, `outOfSight`, `liftAway`, `stopAwayWatch`, `toggleFloat`, `unpicture`, `ownFloater`,
`armSwipeClose`, `armSwipeCloseEverywhere`.

### A8 — the page's look and sound
`pauseMedia`, `redress`, `canDusk`, `duskLook`, `relook`, `resetZoom` (both files),
`rememberZoom`, `applyRememberedZoom`, `magnify`, `toggleMute`, `adoptIcon`, `playbackChanged`,
`uncover`, `holdForFirstFrame`, `showFirstFrame`.

### A9 — forms, codes and the page's own menu items
`fieldFocused` (Tab), `formSent`, `fillCode`, `callForms`, `fillContact`, `foundSignIn`,
`pickingFailed`, `takeBehind`, `takeBeside`, `takePrivate`, `openLinkBehind`, `openLinkPrivate`,
`copyCleanPage`, `keepPicture`, `searchSelection`, `inspectFromPage`.

### A10 — crashes and reloading
`recoverFromCrash`, `loadAndVerify`, `continueLoadAndVerify`, `revive`,
`setAddressOptimistically`, `useExtensionConfiguration`, `evaluateInSearch`, `whenInWindow`.

### A11 — files and folders (the file:// side)
`readRoot`, `spelledBroad`, `broad`, `sameItem`, `isVolume`, `takeFiles`, `leaveFiles`.

### A12 — waits on an unported file, not on this sweep
`takeBookmarks`, `takePlaces`, `takeFile`, `takeSession`, `takeAsleep`, `adoptIcons`,
`cancelFileImport`, `cancelAllFileImports` (B11: ImportSession + Import.swift's Chromium half),
`keepOffer`, `dropOffer`, `neverOffer`, `relist` (B10: Passwords.swift),
`activateForExtension`, `extensionHost`, `extensionConfiguration`, `extensionScheme`,
`extensionName`, `routeExtensionReturn`, `routeRuleRedirect`, `handOverExtensionReturn` (B13),
`settingsMoved` (ShortcutsPage / the Settings pages still owed).

## B. Mac-only — later, by the user's word (2026-12-03)

Apple Passwords: `hangCodes`, `lookUpCodes`, `lookUpApple`, `connectApplePasswords`,
`useApplePasswords`, `neverOfferApplePasswords`, `testOffer`, `beginApplePairing`,
`endApplePairing`.
Text substitution: `substitutes`, `toggleSubstitution`.
More than one window: `moveToWindow`, `dragOut`, `isPastEdge`, `openInNewWindow`,
`closeEmptyWindow`, `becomePrimary`.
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
