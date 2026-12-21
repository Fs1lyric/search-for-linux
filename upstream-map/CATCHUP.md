# Catch-up to upstream 1.0.29 (plan, 2026-12-16)

The port was made from upstream `6d531e9` (2026-11-26, 1.0.21+63). Upstream main is now `408f6139`
(2026-12-15, past Search 1.0.29): **809 commits** that are not in Search for Linux.

| | files | lines |
|---|---|---|
| New in `Sources/Search` | 78 | 18,286 |
| Changed, already ported | 218 | 45,374 lines added or removed |
| Removed | 2 (`HomeStickers`, `HomeWalls`) | |
| Upstream tests changed | 579 | |

**Target is pinned at `408f6139`.** Upstream lands about 50 commits a day, so chasing main would never end.
Once C11 is done, the next catch-up is the same process again, from `408f6139` to whatever main is then.

## Rules (same as the port)

- File by file: each upstream change becomes its Rust counterpart, with that change's upstream tests ported first.
- Changes to files in DROPPED.md are skipped. That covers AI/Agent*, Bench*, ApplePasswords*, Passkeys,
  ICloudSync and the Mac-only importers.
- `Sources/DevToolsFull` and `Sources/DevToolsShared` stay out, as before: the port never took those targets.
- Every batch ends with CI green on its branch, a merge to master, and `./install.sh` from master. Testing happens
  in CI only. Use one session per batch, and keep each session under ~100k tokens.
- Small commits in the repo's own author name, with no AI attribution.

## How to read a change

```
cd ~/claude/search-upstream
git diff port-base catchup-target -- Sources/Search/Tab.swift     # what changed in one file
git log --oneline port-base..catchup-target -- Sources/Search/Tab.swift   # why (issue numbers)
git show catchup-target:Sources/Search/NewFile.swift              # a new file
```

## Batches

**C0 Setup (short). Done 2026-12-16.**
- Tag the two ends in `~/claude/search-upstream`: `git tag port-base 6d531e9` and
  `git tag catchup-target 408f6139`, then `git checkout catchup-target`.
- Add a "Catch-up to 1.0.29" section to FILES.md: one checkbox per new file (each in the batch below) and one per
  changed ported file. `upstream-map/catchup_files.py` writes it from this file's batch lists (78 new, 133 changed;
  changes to dropped files skipped).
- Fresh page scripts from the target are pinned in `upstream-map/js-target/` by `upstream-map/js_target.py`: the
  15 that changed and the 7 that are new. `assets/js/` is left as it is, because five of the changed scripts carry
  `{{placeholders}}` the Rust side does not fill yet (`Curtain.picker`, `ExtensionShims.script`, `Forms.script`,
  `YouTubeAds.page`, `Float.where_`). A batch diffs `assets/js/X` against `js-target/X`, copies the script in with
  its Rust change and tests, and deletes the `js-target` copy. Whatever is left there is still owed.

**C1 Extensions.**
- Changed: `ExtensionShims` (1,592), `Extensions` (1,060), `ExtensionNative` (420), `ExtensionsUI` (150),
  and the smaller `Extension*` changes. These include a content script's connection staying with its own page
  (MetaMask) and keeping extensions separate per profile.
- New: `ExtensionOptionalGrants` (146), `ExtensionProxy` (726, extensions' fixed proxies),
  `ExtensionDevtools` (635; check first whether it needs the DevTools targets).

C1 notes (2026-12-16), what the port does differently:
- `ExtensionProxy`'s relay isn't ported. WebKitGTK's network session takes a default proxy, one per scheme, and
  hosts that go direct, which is what `fixed_servers` says, so `extension_proxy::Plan` is handed to the sessions.
  A private tab gets a refusing proxy while an extension that isn't let into private tabs holds the proxy.
- `ExtensionDevtools` is in DROPPED.md (it needs Developer Tools Full).
- Moot here, because the port's background pages are never suspended: the offscreen document keeping its worker
  awake (#2169), the worker-retirement sentinel, an empty reply retried after a lost worker (#2230), and
  `scripting.repeat` (#2066).
- Moot here, because extensions load before the first tab: listed pages waiting for their extension at launch
  (#1788, `ExtensionExternal.lists`, `pendingExternalIDs`).
- Moot here, because WebKitGTK doesn't mask extension script addresses: `ExtensionPageScript.unmask` (#1727).
- Left for the batch that brings its feature: the peek as an extension's active tab (C10 `Peek`), a tab an
  extension pins is no saved pin (C5 `Tab`), pinned extensions in the column and at the address (C6),
  `chrome.storage.session` across a restart Search makes (C10 `Relaunch`), and the mic/camera answer from
  `permissions.query` on extension pages (#2122, WIP upstream).
- Mac-only: Safari apps (`SafariApps`, the "From Safari apps" list).

**C2 Blocking.**
- Changed: `Shield` (170), `YouTubeAds` (613).
- New: `AdWalls`, `PopUnders`, `SoundCloudAds`, `YouTubePiPSkip`, `CustomFilters` (428), `FilterRules` (296),
  `FilterResponses` (268), `ShieldSettings`.

C2 notes (2026-12-21), what the port does differently:
- `PopUnders`: WebKitGTK says whether a window was given a size only through the new view's window properties at
  `ready-to-show`, so a suspect tab is made and closed again there (a flash of a tab, then the refused pop-up in
  the sign). It hands no asking frame over either: the page's own site stands for the frame's.
- `YouTubePiPSkip`: GTK can't hand a made-up key to a page (PageHands is dropped), so the float's Skip Ad clicks
  the floated player's button from Search's world; the access-key script is kept and tested for parity.
- `CustomFilters`: downloads through libsoup (no redirect but to another HTTPS list address, 50 MB cap, the
  proxy Search uses); the manifest is JSON in settings.json, the fingerprint uses the cache file's inode.
- Brought forward from C10 because PopUnders needs it: `PopupGesture`'s keys, mouse and link from the relay
  (#1888's ⌘ goes behind, Ctrl here), and the hand-off after a click on the page itself (idea 1315).
- The Settings row for `float.youtubeSkipAd` is added to assets/settings.json by hand; C8's regeneration from
  SettingsIndex keeps it. The "shield" row's text is still the old one until then.

**C3 Sign-ins and passwords.**
- Changed: `Forms` (773), `Vault`.
- New: `SharedSignIns` (677), `SharedSignInsSettings` (477), `SessionCookies` (778), `TypedPassword`,
  `SecureInput`, `HTTPAuthentication`, `MessageCodeTarget`, `TrustAnswers`. These include passwords inside
  same-site sign-in frames, passkey-first ordering (rows only, as now) and the fill-order fixes.

**C4 `Browser.swift` alone** (4,328 lines changed). It is the hub: do it before the batches that hook into it.

**C5 Tabs and pages.**
- Changed: `Tab` (2,266), `Sleep`, `TabDrag`, `TabSwitcher`.
- New: `TabMemory`, `TabJumps`, `ScrollKept`, `ScrollFrames` (324), `LoadTurns`, `StayBehind`, `TidyTitles`,
  `DNSRetry`, `CaptivePortal` + `CaptivePortalBar`, `InternationalDomain`, `WebProcess`, `SiteDataReload`.

**C6 The column, tab bar and split.**
- Changed: `Side` (2,129), `SideIcons`, `TabBar` (1,054), `LiquidTab`, `Split`, `SplitView`, `SplitTabItem`.
- New: `ColumnCarry`, `RowPlacement`, `IconBackdrop`, `ImageBackdrop`, `FolderPeek`, `MergeHint`, `Toolbar`,
  `SplitControls`. These include the drag ghost, icons-only pills, pinned tiles and squares, and kept-awake rings.

**C7 Spaces.**
- Changed: `Spaces` (1,333), `SpaceSwipe`.
- New: `SpacesSpread` (1,339), `SpaceWheel`, `SpaceSettings`, `PeekBeyond`, `WashMix`.

**C8 Settings.**
- Changed: `Prefs` (1,188), `SettingsIndex` (1,111), `Settings` (884), `WhatsNew` (721).
- New: `SettingsTransfer`.

**C9 Home and new pages.**
- New: `HomeTiles` (974), `Cards` (935) + `CardsUI`, `DataPages`, `AppSites`, `MarkdownDocument`,
  `LocalMarkdownPreview`, `LocalMarkdownView`, `RemoteMarkdown`, `MarkdownProbe`, `PullRequestStatus`,
  `Octicons`, `BookmarksExport`, `HistoryExport`, `UserScripts` (606).
- Changed: `Markdown`.
- Removed: `home_stickers` and `home_walls` go if upstream dropped them.

**C10 Windows and the long tail.**
- Changed: `App`, `Windows`, `Little`, `Fold`, `PaneStage`, `Peek`, `PageFind`, `Float`, `Stage`, `Omnibox`,
  `Store`, `Fetching`, `Bookmarks`, `BookmarksBar`, `Design`, `Glass`, `Dialogs`, `Curtain`, `OneWindow`,
  `Links`, `Recall`, `AddressLine`, `PageHands`, `Shortcuts`, `Proxy`, `SiteCard`, `Sync`, and every changed file
  under 150 lines.
- New: `FindIndicator`, `DownloadFlight`, `GoToSelection`, `ModernKeys`, `WheelZoom`, `FrameZoom`, `PDFUnclip`,
  `CompositionReturn`, `CaptureSign`, `MenuImages`, `WindowCorners`, `Relaunch`.

**C11 Mac-only decisions and wrap-up.**
- Read each of these in full and decide: port it, or add it to DROPPED.md with the reason.
  - `AppleKeeper` (727)
  - `FullScreenLights`, `FullScreenTitle`, `FullScreenTransition`
  - `MeetPiP` (687): picture-in-picture for Meet. Check what WebKitGTK offers before dropping it.
- Then tick everything, add a PLAN.md Status entry and a CHANGELOG entry, install, and move
  memory/HANDOFF to "caught up to `408f6139`".

## Order and size

Do C0 first, C4 before C5–C10, and the rest in the order above. C1 comes first because extensions were just
finished and their shims change most. Expect 12 sessions or more: Browser, Tab, Side and the Home batch are each
a full session.

## Also owed (from B13, not upstream)

- A CI probe for each of the last three B13 files: a signed-in fetch, a restricted extension kept off a site,
  and a mock display capture.
- CI screenshots: close the Welcome sheet first.
