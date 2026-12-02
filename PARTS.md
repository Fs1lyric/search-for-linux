# Finishing the port in 5 parallel parts

What's left after B03 (2026-11-27): 102 unticked files in `upstream-map/FILES.md`, minus B14 (AI) and
B15 (Mac-only), which the user dropped. That's about 45k Swift lines plus the "Rework owed" list in PLAN.md.
They're split into 5 parts of about the same size, cut so each part mostly owns its own new modules.

## Setup (run once, from `~/claude/search-for-linux` on master)

```
for n in 1 2 3 4 5; do git worktree add ../sfl-part$n -b part$n; done
```

Each agent works only in its own `../sfl-partN` folder, on branch `partN`.

## Rules for every part (on top of PLAN.md's Rules and RULES.md)

1. **Stay in your own worktree.** Never touch `~/claude/search-for-linux` or another part's folder.
2. **Your own test world:** prefix every `cargo test` and `tools/headless.sh` run with `SEARCH_PROBE=partN`,
   so the five parts never share settings.json or session files.
3. **The box has 7 GiB of RAM and 5 builds run at once:** `export CARGO_BUILD_JOBS=2` before building.
   If a build gets OOM-killed, wait and run it again. Don't delete anyone's `target/`.
4. **Shared files: add to them, don't rewrite them.** `main.rs` (mod lines), `windows.rs`, `browser.rs`, `tab.rs`,
   `prefs.rs`, `shortcuts.rs`, `settings.rs` are touched by every part. Add new functions/arms/lines, keep
   existing code where it is, and don't reformat or reorder it. Run `cargo fmt` only on files you created.
5. **Write status in `parts/PART-N.md`, not PLAN.md**, using PLAN.md's dated-entry style. FILES.md ticks
   itself from each module's "Port of" line, so don't edit it by hand. Each part's merge folds its file into PLAN.md (see "The merge" below).
6. Small commits as you go, authored by the repo's configured user, with no AI co-author lines.
   The repo is on GitHub now (`origin`, github.com/Fs1lyric/search-for-linux). Push your own branch
   (`git push -u origin partN`) when the part is done, never master and never another part's branch —
   master is the merge's, and only what lands there counts as a contribution. When your part is
   done, do its merge yourself: master takes the parts oldest first and does not wait for Part 5.
7. **Done means:** every file in your list is ported or added to `upstream-map/DROPPED.md` with the reason,
   `SEARCH_PROBE=partN cargo test` is green, and each UI piece has a headless screenshot check.
8. "Just finish": do every file in your part in order. Don't stop early or ask questions. If a file really
   can't be ported, put it in DROPPED.md / PLAN.md's "Not portable" with the reason and move on.

---

## Part 1: Spaces, profiles, panes (B04 + B05 + B00 rest), about 7.0k lines

Order: `SpaceRoutes` (277), `Accounts` (323), `SpacesExport` (383), `Profiles` (446): wire `archive.rs`'s
`Archive.of(profile)` to it, `SpaceGradient` (923), `Swipe` (211), `SpaceSwipe` (1,060: trackpad swipes →
GtkGestureSwipe/scroll), then B05: `PopupGesture` (206), `PopoverSide` (255), `SplitTabItem` (394, plus
side_icons' owed IconPair), `PaneStage` (1,348), `Little` (669, plus tab_switcher's moons). Last, B00:
`StoreRelay` (193), `OneWindow` (320). Also from PLAN.md's owed list: Move Group to Space.

## Part 2: Page tools (B06 + B02's Hidden), about 6.9k lines

Order: `Scrollbars` (47), `KeptScroll` (36), `Sharing` (23), `PageDrafts` (73), `AutoScroll` (107),
`WheelGlide` (137), `Find` (155), `Hidden` (154, the native HiddenPanel/HiddenPanelPlace on
InternalPage.native, replacing the Ctrl+Shift+U HTML page), `LinkChooser` (116), `LinkChooserPanel` (418),
`Screenshots` (215), `SiteStyles` (301), `ImageMenu` (388), `PageHands` (588), `Snap` (618),
`PageOutline` (657), `Recall` (661), `Markdown` (1,074), `Translate` (1,154). Copy every page script
verbatim with `upstream-map/js_extract.py`. Also: Dusk's white-background bug (PLAN.md, B12 dusk).

## Part 3: Shield, media, passwords (B07 + B08 + B10), about 6.6k lines

Order, B07: `SiteLocation` (228), `PointerLock` (213), `BlockedPopups` (249), `RecordingIndicator` (249,
plus side_icons' recording dot), `Webmail` (260), `ClientCertificates` (322), `Proxy` (395),
`Notifications` (503, org.freedesktop.Notifications), `SiteCard` (987, plus address_line's owed site card).
B08: `VideoKeys`, `LiveRate`, `FullScreenReturn`, `NativePiP`, `FullScreenReveal`, `MediaKeys` (MPRIS),
`FrameRate`, `PaceFrames`, `Player`, `FullScreenEscape`. B10: `MeCard` (184), `Passwords` (286, the native
panel replacing the HTML page), `Passkeys` (1,262; if WebKitGTK has no WebAuthn hook, port the data side
and say what's missing in PLAN.md's "Not portable").

## Part 4: History, import, settings, internal pages (B09 + B11 + B12 + native panels), about 9.8k lines

Order, B09: `Loot`, `BookmarksFile`, `DownloadsFloat`, `LiveFolders`, `BookmarksBar`; then rebuild History,
Downloads and Bookmarks as native panels on InternalPage.native, built from plate.rs (side_panel's Downloads
panel switches to it). B11: `ImportRecord`, `ImportGeckoTabs`, `ImportWebKit`, `ImportSession`, `ImportArc`,
`ImportFile`, `ImportSidebars`, `ImportZen` (finish against the existing import.rs), `ImportPanel`; bookmarks
from import now land in the Bookmarks store. B12: `HomeGrid`, `About`, `HotKey` (XDG GlobalShortcuts portal),
`DevMode`, `Inspector`, `ThemesPage`, `ShortcutsPage` (the owed Shortcuts editor; run upstream's texts
through `said`), `HomeStickers`, `HomeTheme`, `OptIn`, `HomeWalls`, `Welcome`, `WhatsNew`; then rebuild
Settings as native GTK widgets following Settings.swift (PLAN.md's owed list) and move it onto
InternalPage.native. Part 4 owns `settings.rs` and `internal_pages.rs` outright: other parts only add rows.

## Part 5: Extensions (B13), about 15.8k lines

WebKitGTK has no WebExtension engine: upstream gets `WKWebExtension` from the system, so this part
isn't a translation, it's writing the engine under upstream's own files. Split in two, so the half
people actually install can land without waiting for the rest.

### 5a — a working extension (the half worth having)

`ExtensionFiles`, `Crx`, `ExtensionSandbox`, `ExtensionRedirectPolicy` (all four done 2026-11), then
`ExtensionShims` (7,434: copy the JS verbatim; it's the runtime WebKitGTK lacks), `Extensions` (2,950),
`ExtensionPageScript` (271), `ExtensionSiteAccess` (336), `ExtensionPopup` (541), `ExtensionWatch` (313),
`ExtensionsUI` (545), then side_panel's extension case (it answers NoPanel today). That is: an
extension installed from a .crx or a folder, its content scripts, its storage, its popup and its
site permissions — uBlock Origin Lite, a password manager's helper, a theme.

Done means a real extension installs and works, headless-checked.

### 5b — the tail, after 5a has landed

`ExtensionFetch` (953), `ExtensionCapture` (498), `ExtensionNative` (460), `ExtensionOffscreen` (285),
`ExtensionWorkerRecovery` (197), `ExtensionSocket` (187), `ExtensionExternal` (128),
`ExtensionReturnNavigation` (106): declarativeNetRequest's fetch side, tab capture, native messaging,
offscreen documents, the worker and socket plumbing. Nothing most extensions ask for. Each one that
turns out to need more of the runtime than it is worth goes to `upstream-map/DROPPED.md` as "waits
for the runtime to grow", with what it would take, as Translate did.

---

## The merge: its own step, not Part 5's

Master is merged as each part finishes, oldest first — it does **not** wait for extensions. Part 1 is
in already; part 2 is next, then 3 and 4 as they land, then 5a and 5b whenever they are ready. Whoever
finishes a part does its merge.

Each merge:
1. On master: `git merge partN`, fixing conflicts in the shared files (keep both sides).
2. `cargo test`, `python3 upstream-map/batches.py ../search-upstream > upstream-map/FILES.md`, then
   headless smoke checks of that part's screens.
3. Fold `parts/PART-N.md` into PLAN.md's Status, drop that part's file, and
   `git worktree remove ../sfl-partN`.

Once parts 1–4 are in (extensions need not be):
4. The rework owed in PLAN.md that touches everything: redo `browser.rs` and `tab.rs` function by
   function against Browser.swift / Tab.swift, plus the remaining side/tab_bar/omnibox/stage
   view-by-view checks, TabBar's room check, and SiteSearch's chip with `learn()`.
5. Clear the clippy debt until `cargo clippy -- -D warnings` and `cargo fmt --check` pass.
6. When the last part is in, delete `parts/` and this file.
