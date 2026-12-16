# Search for Linux — plan

A straight port of [Search](https://github.com/driceroland/Search) (MIT, Office Commun) from
Swift/AppKit to Rust, so it runs on Linux. **Same code, same screens, same names. Nothing added.**
The old `~/claude/search-linux` port was based on 13 of upstream's files and drifted; this repo
replaces it and shares no code with it.

## Rules

1. **Port, don't design.** Every Rust module maps to one upstream Swift file (same name,
   snake_case: `AddressLine.swift` → `src/address_line.rs`). Keep upstream's types, function names,
   constants, comments and behaviour. If upstream does it, we do it the same way.
2. **Nothing upstream doesn't have.** No extra features, panels or shortcuts. Linux-only code exists
   only where a Mac API has no direct equivalent (see the table below), and it lives in
   `src/platform/`.
3. **Tests come with the code.** For each file, port its upstream tests (`Tests/SearchTests/*`) to
   `#[cfg(test)]` / `tests/` first, watch them fail, then port the code.
4. **Pinned upstream.** `UPSTREAM` holds the commit we port from. Re-sync = bump it and port the diff
   (`git -C ../search-upstream diff <old>..<new> -- Sources/Search`).
5. Small commits, one file or one piece of a file each.
6. **Copy or translate; write new code ONLY when necessary** (2026-11-26). Copy page scripts verbatim.
   Translate Swift function by function, keeping names, order and edge cases. New code is allowed only where
   a Mac API has no Linux equivalent (AppKit/SwiftUI views → GTK widgets, keychain → Secret Service, …), and
   even then it follows upstream's structure. No simplified rewrites, no inventions.

### Rework owed under rule 6 (cleared 2026-12-03, except the first line)
- **STILL OPEN** — browser.rs and tab.rs, function by function against Browser.swift (10.5k) and
  Tab.swift (4k). Measured on 2026-12-03: 190 of Browser.swift's 410 functions have no counterpart
  in the tree, though a good share of those are Mac-only (Apple Passwords, NSPrintOperation, a second
  window, the bench, substitutions) or folded into a differently named piece here. Work through them
  in batches, as the two command batches below did.
- DONE: settings.rs is native GTK widgets (Settings.swift), not an HTML page.
- DONE: history, bookmarks, downloads and passwords are native panels. Only `search://import`
  (ImportPanel, B11) is still HTML and waits on rework, not on an unported file;
  `search://release-notes` became a native page with WhatsNew.swift (2026-12-05).
- DONE: tab_bar.rs view by view (the pill, compact tabs, the signs, the speaker, the cross) and
  TabBar's at-rest room check (title_room/TAB_TITLE_ROOM). side.rs and omnibox.rs went through
  SideIcons/SidePanel and SiteSearch; stage.rs has had no second pass — check it when B05's rest lands.
- DONE: SiteSearch — the field's "Search Reddit" row, Tab's chip and the pages that teach it.
- DONE: archive.rs is per profile (archive.json for Personal, archive-<PROFILE>.json for the rest).

### Not portable (checked 2026-11-26)
- Stuck.swift: WebKitGTK gives no view's web process id, so a stuck process can't be matched to its view.
- Substitutions.swift: WebKitGTK has no text substitution (smart quotes, text replacement).
- Inspector.swift, in part: WebKitGTK's inspector shows and closes, but its page is a
  WebKitWebViewBase, so nothing can be run in it — the coat (Chrome's colors, Keep the Web
  Inspector dark) stays off, and ⌥⌘J's console tab and ⌥⌘C's element picking are the inspector's
  own keys. Upstream's stylesheet is kept whole in assets/css/Inspector.skin.css.
- Translate.swift: no on-device translator on Linux (see DROPPED.md; Bergamot is the way in).

## Motion parity (opened 2026-12-09)

The curves were already upstream's (`design::motion`, `motion_run`), but only 15 of 167 modules
asked for them and `style.rs` tweened colours alone: everything that upstream fades, slides or
scales into place simply appeared. Measured against every `withAnimation`/`.animation`/
`.transition` in the upstream tree.

Done:
- `motion_run`: `show_moved` (SwiftUI's `.move(edge:)` with opacity), `show_scaled`
  (`.scale(scale:anchor:)` with opacity), `Curve::EaseInOut` for keyframes, `fade_out_then`.
- **An animation started after a quiet moment landed finished**: `run` read the frame clock's
  time before the first tick, and on a window that had been sitting still that time is long
  past. The first tick is the start now. This alone made most motion snap in ordinary use.
- The column slides in and out beside the page (its pane's position on glide) and the strip
  moves off the window's top; the announcement rises from the foot.
- The failure page fades; the stage's said line rises.
- The downloads button grows from 0.6 and pulses once per download (`pulse_shape`, with its test).
- The field comes on its spring and goes quickly, with its card of offers, its site chip
  (from the leading edge) and its "Search …" row.
- The sheets over the page: the dim fades, the card grows from 0.97 (What's New, the hidden
  panel from its top, the style panel from its top corner).
- `src/style.rs` pins the interface face and upstream's 13px body, so labels the sheet does not
  name no longer wear the desktop's own font.

Done since (2026-12-09, the "not smooth and sexy" pass):
- `src/chosen.rs`: SwiftUI's `matchedGeometryEffect(id: "chosen")` by hand — one mark behind a
  row of buttons, moved to the chosen one on the control's curve. `when_laid_out` waits a paint
  for a row built this frame. Use it wherever upstream slides a background between siblings.
- Settings has the sliding rail, ⌘F, page counts, grouped results, a 1.4 s highlight and ⓘ
  details (Settings.swift:165–238,411–435,1320–1365). Chrome preferences use Motion.glide.
- ⌃Tab's pick is the faint rectangle behind the cards, sliding on glide, on a panel that is
  opaque as upstream's is.

Done in the third pass (2026-12-09): upstream's Segmented (`segmented.rs`, keyed `Chosen`) for
Settings › Tabs show and Welcome; the space row keeps its buttons; History's foot cross-fades;
the unread badge, the pop-up sign, SiteCard's deeper page, Little's note, OptIn's phases. See
HANDOFF-MOTION.md.

Left, by how much upstream animates and how often it is seen:
| Module | Upstream animations | What is missing |
|---|---:|---|
| `settings.rs` | 28 | Find, ⓘ, pictures, ticks and pref glides including Arc setup/undo (Settings.swift:619–744,824–834,1185–1189). Extensions door awaits B13. |
| `spaces.rs`, `space_swipe.rs` | 16 | done 2026-12-10 (dot, swipe, ⌃1–⌃9 via goToSpace); upstream's pageAhead (the next space's page shown, fading, before the column takes it) isn't ported |
| `split.rs`, `split_tab_item.rs` | 14 | done 2026-12-10 (hint and preview fade, hairlines and cross on quick, whose on quick); SplitView's pane question card and OpenTabs on an empty pane aren't ported at all |
| `import_panel.rs` | 12 | done 2026-12-10 (ring on settle, Switch, results fade); the foot doesn't become Show bookmarks / Show passwords after a bring, and there is no Arc offer, so their fades have nothing to move |
| `bookmarks.rs`, `bookmarks_bar.rs` | 11 | only drag cases animate upstream: needs drag and drop ported first |
| `player.rs`, `little.rs`, `opt_in.rs`, `blocked_popups.rs`, `pane_stage.rs`, `site_card.rs`, `unread_badge.rs` | 2–4 each | done |
| not ported at all | — | settled: AgentBanner, Bench, IPhoneAsk, UpdateNotice dropped (DROPPED.md); SplitView, SideIcons, Passwords, AtRestLine live in other modules (FILES.md); ExtensionPopup, ExtensionsUI wait on B13 |

Testing it: the probe takes `pref:sidebar=true` (the step after it follows at once) and
`say:chrome`, which prints the column's width and the column's and strip's opacity, so a slide
can be told from a jump without looking at a picture:

```
SEARCH_PROBE=w1 SEARCH_OPEN='url:https://example.com;wait:8;pref:sidebar=true;wait:0.05;say:chrome;quit' tools/headless.sh ./target/release/search
say chrome: column=74 side=true/1.000 strip=true/0.678 reduced=false
```

## Stack

| Mac (upstream)             | Linux (this port)                                   |
|----------------------------|-----------------------------------------------------|
| Swift, AppKit              | Rust, gtk4-rs (GTK 4.24)                            |
| WKWebView (WebKit)         | webkit6 crate (WebKitGTK 6.0, same engine)          |
| WKContentRuleList          | WebKit content filters (same JSON rule format)      |
| WKUserScript               | WebKitUserContentManager scripts (same JS)          |
| UserDefaults / files       | `~/.config/search/` + `~/.local/share/search/`      |
| Keychain                   | Secret Service (libsecret, via `oo7`)               |
| NSVisualEffectView (glass) | GTK CSS + Hyprland blur (compositor does the blur)  |
| NSPanel floating PiP       | separate always-on-top GTK window                   |
| MPNowPlaying / media keys  | MPRIS over D-Bus                                    |
| Global hot key             | XDG GlobalShortcuts portal                          |
| UNUserNotification         | org.freedesktop.Notifications                       |
| WKWebExtension             | **none in WebKitGTK**: own runtime on top of upstream's ExtensionShims (B13) |
| Web Inspector (DevTools pkg) | WebKitGTK's built-in inspector                    |
| Sparkle-style Updater      | dropped: pacman/AUR package + GitHub release        |
| iCloud sync, Apple Passwords, Handoff, iPhone, Safari web apps, AppleScript | dropped or replaced in B15 |

## Batches

`upstream-map/FILES.md` lists every one of the 220 upstream files under its batch with a checkbox.
Regenerate it with `python3 upstream-map/batches.py ../search-upstream`.

| Batch | What | Files | Swift lines |
|-------|------|------:|------------:|
| B00 | Shell: app, window, design tokens, prefs, store | 15 | 8,466 |
| B01 | Address line + omnibox | 14 | 4,062 |
| B02 | Tabs core (`Browser.swift` alone is 10.5k) | 12 | 18,284 |
| B03 | Sidebar + tab bar, pins, folders | 29 | 14,080 |
| B04 | Spaces + profiles | 8 | 4,997 |
| B05 | Split view, panes, peek, Little, float | 9 | 5,638 |
| B06 | Page tools: reader, find, hide, translate… | 22 | 8,601 |
| B07 | Shield + privacy | 13 | 4,286 |
| B08 | Media + full screen | 10 | 1,493 |
| B09 | History, bookmarks, downloads | 8 | 4,977 |
| B10 | Passwords + forms | 5 | 3,496 |
| B11 | Import (Arc, Zen, Gecko, Chrome…) | 10 | 5,000 |
| B12 | Settings + internal pages, themes, home | 19 | 10,560 |
| B13 | Chrome extensions (hardest: no WebExtension engine in WebKitGTK) | 19 | 15,792 |
| B14 | AI + agent | 9 | 4,544 |
| B15 | Mac-only: replace or drop | 18 | 13,989 |

Order: B00 → B01 → B02 gives a usable browser (one window, address line, tabs). B03 makes it look
like Search. Then B04–B12 in order, B13 last of the big ones.

**B07, B09, B11 and B12 are all done (B11 2026-12-04, B09, B12 and B07 2026-12-05). B13
extensions is last (decided 2026-12-03).** The part3 branch turned out to be in master
already (`git log origin/part3 ^master` is empty), so B07's tail was its five open files, all
ported on 2026-12-05: proxy ← Proxy, client_certificates ← ClientCertificates,
site_notifications ← Notifications, recording_indicator ← RecordingIndicator, site_card ← SiteCard.
So what is left is the Browser.swift/Tab.swift sweep (upstream-map/SWEEP.md: A4–A11 untouched) and
B13. B02's Twins waits on more than one window, B14 and B15 are dropped.

B07's own leftovers, all noted where they are: a client certificate's identities are files in
`certificates/` rather than keychain items, and the site's list of acceptable authorities is not
handed over by WebKitGTK, so every identity of yours is offered (client_certificates.rs);
a service worker's `getNotifications()` and `clients.openWindow()`, and the whole of
`PageNotifications`, have no WebKitGTK way in (DROPPED.md); the pill's lending half went with
upstream's offscreen documents (DROPPED.md), and where the pill sits is the compositor's to say;
the site card's extension lines wait on B13, as does `ExtensionCapture` feeding the pill.

B12's own leftovers, all noted where they are: the welcome's iCloud/Handoff card and What's New's
two leading switches went with the Mac (DROPPED.md); the Web Inspector's coat and its console and
pick calls have no WebKitGTK way in (above); `search://release-notes` is now a native page, so
`search://import` is the last HTML stand-in.

## Owed, folded in from the parts (2026-12-04)

The five-part split is over: parts 1-5 are all merged into master, their branches and worktrees are
gone, and `parts/` with `PARTS.md` went with them. What was left in their status files and is still
owed:

- **From Part 1 (Spaces/panes):** `makingSpace`'s inline card in the strip across the top
  (`NewSpaceCard(inline:)`) — the port draws the column's card only; Ask.sure before a group moves to
  a space with other sign-ins and a page has unsaved entries; ProfileList's Settings rows; upstream's
  SettingsIndex.find half of OneWindowTests.testOffByDefaultAndFindable.
- **From Part 3 (Shield):** WebKitGTK hands `connect_create` no asking frame, so an iframe's window is
  matched against the page's own site, not the frame's; `middle`, `behind` and the peek/little/popup-window
  paths of `createWebViewWith` are still not ported. Both belong to the browser.rs sweep.
  A real pointer lock stays unchecked: WebKitGTK refuses one under Xvfb (no window manager).
- **From Part 4 (History):** Recall.swift's HistoryPanel/DownloadsPanel/When live in `recall_panels.rs`,
  which carries no "Port of" line, so FILES.md still leaves Recall.swift open — port only its other
  pieces. History's Clear... has one history to clear and `history_scopes()` is empty until
  Spaces.history gives spaces their own.
- **From Part 5 (Extensions):** the engine's shape, below, is the design B13's remaining 13 files
  (4,820 lines) stand on. ExtensionRuleRedirectTests' "/../blocked.html" case is dropped: the url
  crate, like WebKit, has already made it "/blocked.html".

### The extension engine (WKWebExtension has no WebKitGTK equivalent)
Upstream's files are the browser's half; WebKit is the engine's half. The engine is new code under
`src/platform/web_extension/` (Linux-only, rule 2), shaped after WKWebExtension / WKWebExtensionContext /
WKWebExtensionController so upstream's files translate onto it call for call:
- `WebExtension`: manifest.json read with `__MSG_…__` from _locales, display name/version, icons, permissions,
  host permissions, content scripts, background, action, options page, overrides, errors.
- `Context`: one per loaded extension: base URL chrome-extension://<id>/, granted permissions and match patterns,
  the background page (a hidden WebView loading a generated page with the worker's script, as WebKit does), its
  extension pages (tabs, popup, options), storage, ports.
- `Controller`: the scheme handler for chrome-extension:// (package files, web-accessible checks), content
  scripts as WebKit UserScripts in a ScriptWorld per extension, put on each tab's UserContentManager, and the
  message routing between pages, workers and content scripts.
- `runtime.js` (assets/extension-runtime/): the `browser`/`chrome` objects WebKit would put in an extension's
  pages, worker and content scripts, calling the controller through a script message handler with reply.
  `runtime.sendNativeMessage("search", …)` goes to ExtensionShims::answer as upstream's shim expects.

## How it's checked

- `cargo test` (ported upstream tests), `cargo clippy -- -D warnings`, `cargo fmt --check`.
- Screenshots headless only (Xvfb + its own D-Bus, never on the live screen), compared against
  upstream's own `.github/screenshot.png` and the screens in thirty's video.
- GitHub Actions builds and tests every push once the repo is on GitHub.

## Setup (one time)

```
sudo pacman -S webkitgtk-6.0
```

## Status

Installed for this user: `./install.sh` → `search-for-linux` (+ desktop entry "Search").
Headless check: `SEARCH_OPEN="url:…;wait:2;cmd:new-tab;type:git;shot:/tmp/x.png;quit" tools/headless.sh ./target/debug/search`.
A run from `target/` is a test run (its own folders, `search (test)`), as upstream's `.build/` rule.

Ported (module ← upstream file), each with upstream's tests where it has them:

- B00: design ← Design, store ← Store, prefs ← Prefs (every key/default), window_title ← WindowTitle,
  local_text ← LocalText, dialogs ← Dialogs (rename sheet only), app ← App (launch, open, headless script),
  windows ← Windows (one window, its commands and keys). DateOrder needs no port (Rust has no such bug).
- B01: address ← Address, engine ← Engine, keyword ← Keyword, fuzzy ← Fuzzy, registrable ← Registrable,
  email_typo ← EmailTypo, omnibox ← Omnibox (field, rows, inline completion; no site chip yet).
- B02: tab ← Tab (lazy page, label, monogram, go, restore, rest, sleep), browser ← Browser (tabs, pins,
  ghosts, destination, commit, session), session ← Session (same JSON), web ← Tab.swift's `Web`.
- B03: side ← Side (column, pin squares, rows, New tab, tab menu, drag to reorder).
- B06: page_find ← PageFind (find bar).
- B13 (19 of 19, 2026-12-16): extensions ← Extensions (+ extensions_manager), extensions_ui ← ExtensionsUI and
  ExtensionPopup, extension_api ← WKWebExtensionController's delegate and the APIs WebKit answers on a Mac,
  extension_dnr ← declarativeNetRequest as WebKit content filters, offscreen documents ← ExtensionOffscreen.
  CI proves a test extension's message chain and network rule, and uBlock Origin Lite from the store loading
  with its rulesets. extension_site_access ← ExtensionSiteAccess ("Runs on" as one site list on the context
  that has_access, the CORS allowlist and content-script matches read; grants never touched), extension_fetch ←
  ExtensionFetch (the shim's `search.fetch` port: libsoup, WebKit's cookie store, the cookie and header-rule
  checks; no deadlines, the regex crate can't backtrack), extension_capture ← ExtensionCapture (`searchCapture`
  on extension pages, display capture allowed only during Search's own call, pill lines).
- B09: history ← History (same history.json, frecency, suggestions, completion), fetching ← Fetching
  (downloads to the folder, free names).
- B12: settings ← Settings + SettingsIndex (every row from upstream's index; switches live),
  internal_pages ← InternalPages (search://settings, history, downloads).

- B07: shield ← Shield, you_tube_ads ← YouTubeAds (content filter + scripts verbatim), privacy ← Privacy
  (GPC, click IDs, HTTPS first as WebKit features), clean_link ← CleanLink.
- B06: curtain ← Curtain (⇧⌘H picker, hidden.json, veils before first frame), reader ← Reader (⇧⌘R).
- B10: vault ← Vault (Secret Service; a test run uses test-vault.json, never the keyring), forms ← Forms
  (upstream's script), page_questions ← PageQuestions (save/update question, accounts under the box),
  passwords_panel ← Passwords (every password by site, Show for fifteen seconds), me_card ← MeCard (your
  card's details under a form's boxes, from `me.vcf`). Passkeys: DROPPED.md.
- B11: import ← Import's Mozilla half + ImportZen (history, bookmarks, passwords via NSS, Zen's pins),
  import_chromium ← Import's Chromium half (bookmarks, history, extensions, passwords from the Secret
  Service), import_session ← ImportSession (SNSS), import_gecko_tabs ← ImportGeckoTabs,
  import_file ← ImportFile, import_record ← ImportRecord, import_panel ← ImportPanel
  (`search://import`, native). `search --import-check` prints every browser's counts. ImportArc,
  ImportSidebars and ImportWebKit: DROPPED.md (no Linux build of any of their browsers).

- B09: bookmarks ← Bookmarks (bookmarks.json tree, merge, Ctrl+D, search://bookmarks, field rows).
- B02: sleep ← Sleep + Closing (idle tabs sleep by Settings' pace, left-alone tabs close).
- B04: spaces ← Spaces (spaces.json, parked rows, buttons + menus at the foot, colour wash, own sign-ins).
- B07: capture_choices ← CaptureChoices (+ PageQuestions' permission bar): camera, mic, screen, location,
  notifications, remembered under upstream's keys.
- B08: float ← Float (page lifted into "Picture in Picture" window, Isolate scripts verbatim, Ctrl+Shift+P,
  floats on leaving a playing tab). Wayland can't pin it on top: a Hyprland rule can.
- B05: split ← Split/SplitView (Ctrl+Alt+N splits/unsplits, up to 4 panes, sizes, saved with the session).

- B03: tab_bar ← TabBar (strip across the top, 186-wide tabs shrinking to fit); Ctrl+K switcher (field mode).
- Keys follow upstream's Shortcuts.swift defaults with ⌘→Ctrl, ⌥→Alt: Ctrl+T/L/W, Ctrl+Shift+T, Ctrl+D
  duplicate, Ctrl+Shift+B bookmark, Ctrl+S hide column, Ctrl+Shift+S side/top, Ctrl+K search tabs,
  Ctrl+Shift+R reader, Ctrl+Shift+P float, Ctrl+Shift+H hide, Ctrl+Alt+N split, Ctrl+Y history,
  Ctrl+Shift+J downloads, Ctrl+Alt+L passwords, Ctrl+Alt+I inspector, Ctrl+Alt+1…9 / Ctrl+Alt+←→ spaces.

- B12: dusk ← Dusk + DuskColours (Ctrl+Shift+D, dusk.sites). PARTLY WORKING: the script runs without
  errors and recolours links, but a white background stayed white in the headless check. Look again.
- Pages follow Search's look through gtk-interface-color-scheme (GTK 4.20+).

- B05: peek ← Peek (Shift-click a link: panel over the page, Escape/beside/× closes, keep → tab).
- B03: status_line ← StatusLine (hovered link at the foot). B06: Hidden on This Site (Ctrl+Shift+U page).

Page scripts: `python3 upstream-map/js_extract.py ../search-upstream <File>` copies a file's Swift string
scripts verbatim to assets/js/<File>.<name>.js ({{expr}} marks an interpolation to fill in Rust; raw
#""" strings are copied as written).
Headless input: SEARCH_OPEN steps `x:click X Y`, `x:type TEXT` (tools/xin.py), `js:CODE` (page),
newline-separated when a step has `;` in it. SEARCH_TRACE=1 prints form messages.

- 2026-11-26 (2): trim ← Trim (malloc_trim on going to the background), plate ← Plate (panel pieces as
  GTK widgets), archive ← Archive (+ native Archived Tabs panel, `cmd:archive`), at_rest ← AtRest +
  AtRestLine (site at rest on the tab you're on, upstream's Punycode + look-alike rules, libsoup suffixes),
  engine_suggest ← EngineSuggest (engine's words under the field, libsoup), site_search ← SiteSearch.
  Whole tree formatted with cargo fmt. FILES.md now ticks itself from each module's "Port of" line.

- 2026-11-26 (3): shortcuts ← Shortcuts (KeyCombo, Command.all with upstream's ids/titles/keys/order,
  ShortcutStore under "shortcuts"; the window's accelerators come from it now, and follow changes).
  platform/keys.rs puts ⌘⌥⇧⌃ on a PC keyboard (⌘→Ctrl, ⌥→Alt, ⌃→Ctrl+Alt, ⌃Tab→Ctrl+Tab) plus the
  usual Linux extras (F5, F6, Alt+arrows, Ctrl+PgUp/PgDn, F12); `said()` rewrites upstream's ⌘ words.
  address_commands ← AddressCommands (words, near misses, menu commands + Settings pages in the field,
  Return runs a command on top). Commands whose action isn't ported (Run::NotYet) aren't offered.
  Owed: tabs.recent steps to the next tab until TabSwitcher is ported; private tabs (newPrivateTab);
  Settings › Shortcuts editor (ShortcutsPage); upstream's texts still say ⌘ (run them through `said`).
  tools/xin.py `key Control_L+t` presses combos in headless checks.

- 2026-11-26 (4): links ← Links (open/command-line links wait for the window; crash.log; xdg-settings default
  browser; quit confirm), address_line ← AddressLine (click raises ⌘L's field; inline editing + site card owed),
  launcher ← Launcher (`search --launcher`, bound by the desktop; window "Search Launcher"), icons ← Icons
  (WebKitGTK favicons kept on disk under pages.json, restored tabs wear theirs), column_menu ← ColumnMenu,
  unread_badge ← UnreadBadge, tab_group ← TabGroup, tab_shortcut_hint ← TabShortcutHint, tab_lift ← TabLift
  (drag icon), pin_icon_home ← PinIconHome (double-click home), pins ← Pins (pins.json + shared pins),
  pin_folders ← PinFolders, browser_pin_folders ← BrowserPinFolders, pin_folder_views ← PinFolderViews,
  tab_switcher ← TabSwitcher (no moons until Little). DROPPED.md lists files with no Linux counterpart.
  Headless steps added: pref:, act:, space:, launcher, screen: (whole Xvfb screen), xin.py rightclick/down/up.

- 2026-11-26 (5): fold ← Fold (Ctrl+S, edge peek). glass ← Glass and lights ← Lights built but UNCHECKED:
  Lights' buttons didn't show under Xvfb's default layout (end controls just added to the side band; check
  with the `decor:` step). FoldFrames (bench) and LiquidTab (macOS 26 glass) go in DROPPED.md.
  HAND-OFF, next in order: B03 rest (MovePicked selection, PinDrop, PinPreview, SideIcons, SidePanel,
  TabDrag, TabGroups, TabOffers), then B04 → B15 as the table says, skipping B14 (AI) and B15 (Mac-only), both dropped. Use upstream-map/FILES.md for what's open.

- 2026-11-26 (6): FoldFrames + LiquidTab in DROPPED.md. tab_groups ← TabGroups (drop geometry with upstream's
  test, heading: click folds, double-click/Rename edits in place, menu with New Tab in Group, Colour, Ungroup,
  Close Group; headings drag onto each other; tabs drop onto headings and grouped rows), browser_tab_groups ←
  Browser.swift's group + pick section (groups saved under the session's "groups"), move_picked ← MovePicked
  (Ctrl/Shift-click picks, Move to Group › New Group / a group / Remove from Group carries the picked ones,
  Ctrl+Z undoes the move; upstream's MovePickedTests + TabSelectionTests ported). Fold All / Unfold All
  (Alt+Ctrl+[ / ]) run now. Tests making tabs take turns (WebKit can't build on two threads at once).
  Owed: Move Group to Space; Close Group's one-step reopen; the group band across the top (GroupBand);
  commandClickPin. Headless `act:` takes `@group` (the first group's id).
  LINT DEBT: Rust 1.100's clippy fails HEAD with ~184 errors that predate this (dead code from partial ports,
  complex types); `--fix` ones went in as their own commit. Clear the rest before relying on clippy in CI.
  HAND-OFF, next in order: TabDrag (uses tab_groups::resolve/leaving, now marked dead until then), TabOffers,
  PinDrop, PinPreview, SideIcons, SidePanel, then B04 → B13.

- 2026-11-26 (7): tab_drag ← TabDrag (logic only, with SplitZonesTests + PairSeparateTests ported: edge
  bands, settle, preview, pair separation, finish), split.rs gains Browser.canSplit/canJoin/pair/leaveSplit/
  dropTabIntoStrip/joins. Each test passes alone; run together they abort/hang (looks like the shared
  WebKit-threads problem; check with `--test-threads=1` and compare move_picked). NOT WIRED YET: side.rs
  drag-begin → tab_drag::shared().start, drag-cancel/end → call_off; a DropControllerMotion on the window
  content → moved(); stage panes + single page register_widget(Kind::Stage), side rows + column
  register_widget(Kind::Strip); stage DropTarget (capture phase) → finish → pair; row drop → Strip → 
  drop_tab_into_strip; split.rs drop layer (SplitDropHint bands + SplitDropPreview halves) watching
  shared(); rows of a parting pair at 0.35 opacity. putAway/bringBack owed until TabPress.
  HAND-OFF: finish that wiring, then TabOffers, PinDrop, PinPreview, SideIcons, SidePanel, then B04 → B13.

- 2026-12-04 (2): **B11 is done.** Seven files ported, three dropped; 141 of 220 files ported.
  609/609 pass, and the panel was checked headless end to end against made-up profiles.
  - **import_chromium ← Import.swift's Chromium half.** Browsers under `~/.config` and Flatpak's
    `~/.var/app/<id>/config`, their profiles, Local State names, bookmarks, history, store
    extensions, and the counting that prompts for nothing. The key is Linux's, not the Mac's: one
    word in the Secret Service under the browser's own `application` attribute, AES-128-CBC under a
    key stretched from it — **one PBKDF2 round here where the Mac does 1,003**, and `v10` meaning
    Chromium's fallback word "peanuts" with no keyring to ask. Getting either wrong decrypts nothing.
  - **import_session ← ImportSession.swift**, the SNSS reader field for field, with six of upstream's
    SessionImportTests written the same way (vectors by hand, so a wrong offset fails in the test and
    not in someone's browser). **import_gecko_tabs ← ImportGeckoTabs.swift**: the session store into
    the same snapshot, Zen's pins left behind for its spaces.
  - **import_panel ← ImportPanel.swift**: `search://import` is a native plate now, not HTML — the
    browsers found, what each holds, the profile picker, switches per kind, Bring them in, and what
    came of it. The menu item opens it instead of importing blind. **File… works** (GTK's chooser in
    place of NSOpenPanel), from here and from the passwords panel, which closes B10's owed item.
    Extensions are left out of the switches until B13 can install one.
  - **A test run now reads only its own made-up profiles.** Upstream's `Chromium.base` switches under
    `Store.testing`; the Mozilla sources here never did, so a headless check read the real Zen
    profile's counts. Both families go through `import_chromium::base()` now.
  - Dropped, each read in full: ImportArc, ImportSidebars (Ardia, Yab, Dia) and ImportWebKit (Safari,
    Orion) — none of those browsers has a Linux build. **Idea, not a port:** GNOME Web (Epiphany) is
    Linux's WebKit browser; its bookmarks are a GVDB file and its history `ephy-history.db`, so
    reading them would be new code and belongs in its own module if it is ever wanted.
  - New dependencies: aes, cbc, pbkdf2, sha1 (Chromium's seal). **WebKitGTK's async-function
    arguments take no boolean** — already learnt in B10, and `fill_contact` and the panel both pass
    numbers.

- 2026-12-04: **B10 is done.** me_card ← MeCard (your own details under a form's boxes) and Passkeys in
  DROPPED.md; Passwords.swift was already ported (passwords_panel.rs) and FILES.md only hadn't been
  regenerated. 592/592 pass; 137 of 220 files ported, 44 dropped.
  - **There is no Contacts on Linux and no card "marked Make This My Card".** `CNContactStore`, its
    permission question and its change notification have no counterpart — Evolution Data Server would be
    the way in, and it is neither installed everywhere nor the one address book a desktop agrees on. So
    the card is a vCard of your own, `me.vcf` in Search's own folder, which Contacts, GNOME Contacts and
    every phone export. It is read when the switch goes on and whenever it is read again, held in memory,
    written nowhere. Two smaller differences, both vCard's: a country's ISO code is only there when the
    file carries RFC 6350's `CC` parameter, and a label is the vCard `TYPE` ("home", "cell"), shown as
    Contacts shows it ("Home", "Mobile"). Settings › Passwords › Fill in your contact details says where
    to put the file instead of asking macOS for permission, and the list's foot says "From your card".
  - The flash the filled boxes take is the desktop's accent colour: GNOME's `accent-color`, mapped to
    Adwaita's palette, in place of NSColor.controlAccentColor — read through GSettings rather than the
    deprecated `lookup_color`, and Adwaita's blue when the desktop names none.
  - Wired through: Forms' focus message now carries the box's kind and the page's number for it
    (forms.rs), tab.rs keeps them (`field_contact`), says `__officeContacts` to a page when the switch is
    on and has `fill_contact`, accounts.rs's `hang` puts the rows up and `choose_contact` fills the form
    (Shift-click: that box alone), and me_card::follow tells the pages already up when the switch changes.
    **WebKitGTK's async-function arguments take no boolean** — `alone` goes as a number, which cost an
    hour; the error is "Invalid parameter alone passed as argument of async function call".
  - Checked headless over a local checkout page (`say:contacts`, a new step): the box is read as
    "email", both of the card's emails come up with "Ada Lovelace · Home/Work" under them, and ↓ then
    Return fills name, email, phone, address, city and postcode from the one pick. Screenshots taken.
  - **Owed, and not B10's:** the passwords panel's foot still has no File…, because `Browser.importFile`
    / `takeFile` are unported (B11's, put off), and Passkeys' rows stay empty for good.

- 2026-12-02 (lighter): what a run weighs, and the three things that changed it. `tools/mem.py` prints a
  run's process tree from /proc (rss, pss, private — pss and private are what compare, since most of the
  rss is WebKitGTK's own text counted again per process); `tools/weigh.sh N [binary] [url]` opens N tabs
  off-screen and prints it. Measured, release build, one blank tab: **341 MB rss, 129 MB pss, 108 MB
  private** over 3 processes; binary 5.9 MiB.
  - `[profile.release]`: lto fat, one codegen unit, panic=abort, stripped. rusqlite stays `bundled` so one
    binary runs on a machine with an old sqlite.
  - web::context — Search's own WebContext (search:// registered on it, not the default one) with
    MemoryPressureSettings: limit half the machine's memory (512 MiB…8 GiB), conservative at a third,
    strict at half, kill off. NetworkSession told the same once. A Mac is told when memory runs short;
    nothing tells a Linux process, so WebKitGTK had no limit at all before this.
  - sleep.rs: the two pieces of Sleep.swift that had no counterpart. /proc/pressure/memory stands in for
    DispatchSource.makeMemoryPressureSource (some avg10 ≥ 10 is .warning → idle 5 min sleeps; full avg10
    ≥ 5 is .critical → every idle tab now), and the platform profile / battery stands in for
    Motion.savingPower. sleep_idle now takes `within`, counts other spaces' parked rows, takes the
    longest-left first, and sleeps them one at a time with upstream's 3-second fallback.
  - NOT done, and why: making every page beside the last (`related-view`) does not save a process.
    Measured both ways — five loaded tabs are five web processes, because WebKitGTK moves a page to its own
    process as it navigates, as WebKit on a Mac does. It would also put every tab in one browsing context
    group, where a page's `window.open(…, "name")` could reach an unrelated tab. web::view says so.
  - **The real win left is the rework list's internal pages.** Measured: three `search://history` tabs cost
    30 processes / 317 MB pss / 215 MB private; three `search://archive` tabs, the one native panel, cost
    12 / 148 / 105. So every HTML stand-in page open costs **a web process and ~32 MB pss** that a
    plate.rs panel costs nothing. Settings, History, Downloads, Bookmarks and Passwords are still HTML.
    That is now a memory job as well as a fidelity one.

- 2026-12-02 (2): the first native page, and B08 read through. loot ← Loot.swift + recall ← Recall.swift's
  When and DownloadsPanel: `search://downloads` is GTK widgets in its tab now, not an HTML page, and three
  of those tabs are 12 processes where they were 30. downloads.json is upstream's own file. Owed on it:
  FetchRow and the "Current downloads" card, which wait on FetchEntry (Fetching.swift's second half), and
  Recall.swift's HistoryPanel, which is the same job for `search://history` — the Row, the day captions
  and the Clear… foot, all of it in the file already read for this.
  **B08 is mostly not portable, which the line counts hid.** Read in full: FullScreenReturn (macOS Spaces
  and ⌘Tab), FullScreenReveal (the menu bar sliding over a full-screen window), NativePiP (WebKit's own
  PiP window; our float ← Float.swift is the only one on Linux), LiveRate (a CoreMedia bug GStreamer
  doesn't have), PaceFrames (bench-only, and FoldFrames is dropped) and FrameRate (WebKitGTK has no
  page animation-rate setting) are all in DROPPED.md now. What is left of the batch and worth porting:
  **FullScreenEscape** (422, Esc twice to leave a page's full screen, with the reminder over the video),
  **MediaKeys** (153, a paused tab giving the keys back — MPRIS here, not Now Playing) and **Player**
  (164, what plays in another tab at the foot of the column, with its pause). video_keys ← VideoKeys is
  done, and so is the thing the batch was really for: full_screen.rs, the Linux side of App.swift's
  immersing — a page going full screen left the strip of tabs across the top, because WebKitGTK fills the
  view and fullscreens the browser's own window rather than lending the page a window as a Mac does.
  HAND-OFF for B08: FullScreenEscape, MediaKeys (MPRIS), Player — in that order of worth.

- 2026-12-02 (3): **B08 is done.** full_screen_escape ← FullScreenEscape, media_keys ← MediaKeys,
  player ← Player. B08 is now 4 ported and 6 dropped: nothing of it is left.
  - **full_screen_escape**: Settings › Videos › Press Esc twice to leave full screen. The watcher is a
    Capture-phase EventControllerLegacy on the page's own view, which is where upstream's order falls out
    of GTK by itself: the capture walk runs the window's and every panel's controllers first (a find bar,
    the address field, a peek: those still go at one press), then ours, then WebKitGTK's own at the
    target phase. A held key is known by its missing key-up — GDK asks X for detectable auto-repeat, so a
    held Escape sends presses with no release between them, which stands in for NSEvent.isARepeat. The
    kept press keeps its key-up from the page too. The reminder is a layer of the stage, not a child
    window, so it rides the page's full screen without one; it fades on a CSS transition and the clock,
    as upstream's does. Upstream's second case is here too, and goes further: Escape in a window the
    desktop holds in full screen with no page in it counts the same way, and the second press calls
    `unfullscreen()`, since nothing else on Linux leaves it on a key. Not ported: `handOver`/`cameBack`
    (AppKit's second pass at a key WebKit didn't use) and the `exitingFullscreen` branch — WebKitGTK has
    no fullscreen-state property, so `full_screen::when_it_changes` ends the wait instead.
    Headless-checked with real XTEST keys over a page in full screen: one press keeps the full screen and
    puts the pill up, the second leaves, the pill fades after the two seconds, and with the switch off one
    press leaves as before.
  - **media_keys**: upstream's script verbatim (assets/js/MediaKeys.watch.js), the ten seconds of quiet
    counted off WebKitGTK's `is-playing-audio`, and `hush` run in the page. WebKitGTK puts an MPRIS player
    on the session bus per web process (`org.mpris.MediaPlayer2.webkit.instance…`), which is Linux's Now
    Playing, so the file is about the same thing here. Two limits, both written in the module: script
    messages carry no frame and only the main frame can be run in, so, as in page_drafts, a frame below
    the page that played is a count and keeps its own keys; and whether muting the last playing element
    really takes that MPRIS name off the bus is **unmeasured**. The other half of the file came with it:
    the page's own document says whether a video of its own plays, which is `tab.playing_video`.
  - **player**: the row above the doors at the foot of the column — the tab's mark, its title, its pause,
    the cross under the pointer, a click to go there — with `Browser::sounding`/`heard`/`player` and
    Tab's `still`/`play_again`/`hand_pause`. Upstream's pause has two halves and only one is portable:
    WebKitGTK has neither `setAllMediaPlaybackSuspended` nor `pauseAllMediaPlayback`, so the script pauses
    what it can reach and a player in a shadow root or never put in the page keeps playing. The row then
    says nothing it can't do: `still` only takes the pause when the script actually paused something.
  - **Sound can't be played in the headless box.** A real clip (ffmpeg, vp8+vorbis, the codecs are
    installed) stays `paused` in the page under Xvfb with no audio sink, controls and all, so
    `is-playing-audio` never fires there. The player's row was checked by screenshot through a new
    headless step, `media:noisy|quiet|still|play|away ID` (upstream's Bench has the same hooks), and the
    rest of both modules is covered by unit tests. A machine with sound should check: the keys handed
    back after ten seconds quiet, and the pause and play of the row on a real video. 434/434 pass.
- 2026-12-02 (4): **parts 3, 4 and 5 merged into master.** 524/524 pass; 130 of 220 files ported.
  - part3 (B07, partly): site_location, popup_gesture, pointer_lock, blocked_popups. Conflicts were
    additive only (tab.rs's Change, its fields, the installs; main.rs's mod lines).
  - part4 (B09 + the native panels): bookmarks_file, import_file, live_folders, Fetching's FetchEntry,
    and Recall's panels. **Both sides had ported Loot.swift and Recall.swift**, master's in the B08
    session (downloads only) and part 4's in full (HistoryPanel beside DownloadsPanel, live rows,
    drag-out, Clear… with its three sweeps). Part 4's stand: its loot.rs and recall_panels.rs went in,
    master's recall.rs is gone, and recall_panels.rs is named recall.rs again so FILES.md ticks the
    file. `search://history` is a native panel now as well as `search://downloads` — that is two of the
    five HTML pages the "lighter" note counted, off the web-process bill. Both checked by screenshot.
  - part5 (B13, the start): extension_files, crx, extension_sandbox, extension_redirect_policy,
    extension_shims (upstream's 5,175-line script verbatim) and the engine under
    `platform/web_extension/` (manifest, context, controller, storage, permissions, match patterns,
    runtime.js). Conflicts were Cargo.toml's deps (libc was in twice) and platform/mod.rs.
    **extensions.rs is 180 lines against upstream's 2,950** and its doc line said "Port of", which
    ticked the file in FILES.md; it says "in progress" now, so the count tells the truth.
  - The worktrees `../sfl-part3|4|5` and the branches are **not** cleaned up: auto mode still refuses
    `git worktree remove` and `git push origin --delete` (RULES.md). Nothing depends on them.
  - `git push origin master` was refused today too, so all of this is on local master only.

- 2026-12-02 (5): five of the 33 files left after the merges, with tests and headless checks.
  import_record ← ImportRecord (what each browser brought and when; its tests run on the shared
  thread, since every test shares the one settings map and two read-modify-writes raced).
  home_grid ← HomeGrid (the Home folder's sites under the field on a blank page; `below_the_field`
  places it off the page's height each frame, GTK having no GeometryReader; the empty page with no
  tab at all counts as blank here, which upstream never has). about ← About (the mark drawn from
  design::logomark, the version line, `win.about`); **owed**: the What's New button, which waits on
  WhatsNew.swift. dev_mode ← DevMode (the whole of it: hosts, the local rule, by-site choices, a
  private tab's in memory, the cache switch, the bar over the page's corner, ⇧⌥⌘I bound to
  `view.developerMode`, which was NotYet). webmail ← Webmail (MailDraft read and written as
  RFC 6068 has it, the four compose pages, the body cut to fit 8 KB; `links::arrive_in`, the page's
  own decide-policy and Send Feedback all go through it; the desktop's mail app and becoming the
  default are GIO AppInfo rather than NSWorkspace). 544/544 pass; 135 of 220 ported.
  **HAND-OFF for the rest of the 33** (28 left, about 10k Swift lines), in the order I would take
  them: B07's tail — RecordingIndicator (249, with side_icons' owed dot), ClientCertificates (322),
  Proxy (395), Notifications (503, org.freedesktop.Notifications), SiteCard (987, with
  address_line's owed card). B09 and B10 are done (B10 2026-12-04, B09 2026-12-05). B12 — HotKey (100, the XDG GlobalShortcuts portal: CreateSession/BindShortcuts/
  Activated over gio's D-Bus, as platform/files.rs does), ShortcutsPage (256), ThemesPage (325),
  Inspector (400), HomeStickers (444), HomeTheme (446), OptIn (507), Welcome (603), HomeWalls (598),
  WhatsNew (1,022; mostly data — filter out ICloudSync, AI and Updater, which are dropped here), and
  then Settings as native widgets. B11 — ImportSession (347) first, since ImportGeckoTabs (98),
  ImportWebKit (317), ImportArc (354), ImportSidebars (641) and ImportPanel (680) all stand on its
  Snapshot/Token/Group; **ImportSession also wants the Chromium half of Import.swift, which
  src/import.rs does not have** (it says "the Mozilla half"; upstream's file is 1,653 lines against
  our 645), so that groundwork comes first. B02 — Twins (485), still waiting on more than one window.

  HAND-OFF, next in order: B04 is Part 1's and done; what is left of the rework list and the batches
  nobody has taken — B07's rest (SiteCard, Notifications, Proxy, ClientCertificates, Webmail,
  RecordingIndicator, SiteLocation, PointerLock, BlockedPopups are Part 3's branch, unmerged), B09's rest
  (FetchEntry → the downloads panel's "Current downloads" card and FetchRow, then Recall.swift's
  HistoryPanel so `search://history` is native too — a memory job as well as a fidelity one, see the
  "lighter" note), B10 passwords, B11 import, B13 extensions.

Next, in order: B01 rest (Links, Launcher, AddressLine, the site chip), B03 rest (TabBar strip across the top, Fold, pins' folders), B02 rest (Sleep, Closing,
Archive, Twins), B04 Spaces, B05 Split/Peek/Little, B06 rest (Reader, Hidden picker, Translate…), B07 Shield
(content filters from upstream's rules), B08 media, B10 passwords (libsecret), B11 import, B13 extensions.

- 2026-11-26 (8): TabDrag test hang narrowed down. Every tab_drag test passes alone (`--exact`), and
  any pair passes together, but the full set hangs on test 2 right after `at_an_edge_the_split_takes_over`
  (the one that calls `b.pair`), even with `--test-threads=1`. It's not save_soon's timer (skipping it under
  cfg!(test) changed nothing) and not look_again (already skipped). The core dump (`timeout -s ABRT`, then
  `coredumpctl info`) only showed WebKit's network process, so get the test binary's own stack next:
  ptrace attach is blocked, so launch it under `gdb --args` with a breakpoint, or add eprintln around
  `pair`/`select`. Suspect `select()` loading a WebView left on test 1's thread.
  Test binary: `cargo test --bin search --no-run` prints its path.
  HAND-OFF unchanged: fix this hang, then the GTK wiring listed in (7), then TabOffers, PinDrop, PinPreview,
  SideIcons, SidePanel, then B04 → B13.
- 2026-11-26 (9): hang FIXED: WebKit ties its main run loop to the first thread that touches it, so a page
  made on a later test thread waited forever in NetworkSession::new. Tests that make tabs now go through
  `move_picked::tests::on_webkit(|| …)` (one long-lived thread; replaces `turn()`). 195/195 pass.
  TabDrag WIRED (headless-checked with a real XTEST drag): window DropControllerMotion → moved; column
  rows + ground are Strip markers, drag-begin → start, cancel/end → call_off, row/ground drop → Strip →
  drop_tab_into_strip, staying half at 0.35; stage card + panes are Stage markers, capture-phase
  DropTarget → Stage → pair; split::drop_layer draws SplitDropHint + SplitDropPreview. Headless drags:
  `x:press X Y;x:glide X0 Y0 X1 Y1;wait:1.5;…;x:release` (glide runs async so XDND works).
  Not checked: Escape cancel mid-drag, pair parting in the column (needs a pair in the test world).
  The hint and preview crossfade on Motion.quick. Pins/SideIcons markers wait for those batches.
  HAND-OFF: TabOffers, PinDrop, PinPreview, SideIcons, SidePanel, then B04 → B13.
- 2026-11-26 (10): tab_offers ← TabOffers (address typed in the tab itself, column row + strip tab, list
  under it as a popover; Rename in place). pin_drop ← PinDrop (+ Browser's pin/unpin translated, replacing
  toggle_pin's rewrite; pinDropped/unpinDropped/moveDisplayedTab/move(within:)); column carries squares
  (PinCarried), DropControllerMotion → Side.cross/target, PinGhost/RowGhost, drops land first in every column
  drop handler. pin_preview ← PinPreview (card beside a resting pin; no tooltip while on). Headless-checked:
  row→grid, square→rows, hover card. Tests: on_webkit inits GTK; a test changing a pref must put it back
  (the test world's settings.json is shared with headless runs). 208/208.
  HAND-OFF: SideIcons, SidePanel, then B04 → B13 per FILES.md.
- 2026-11-26 (11): side_icons ← SideIcons (inside side.rs: lay_out() switches the column on "sidebar.icons";
  icon_tile, icon_tip, compact group heading; lights::stacked() since GtkWindowControls can't stack;
  prefs.column_width). Owed: IconPair (a split as one tile of two marks; halves are separate tiles now),
  the recording dot and PeekBadge corner. Headless-checked. 210/210.
  HAND-OFF: SidePanel, then B04 → B13 per FILES.md.
- 2026-11-26 (12): side_panel ← SidePanel (site + Downloads panels, Beside with its drag edge; the extension
  page case answers NoPanel until B13 ports extensions; the Downloads panel shows search://downloads until
  DownloadsPanel is native). B03 is DONE (FILES.md: 85 ported). 214/214.
  HAND-OFF, B04 next in this order: SpaceRoutes (277), Accounts (323), SpacesExport (383), Profiles (446),
  SpaceGradient (923), SpaceSwipe (1,060; trackpad swipes → GTK GestureSwipe/scroll), then B05.

- 2026-12-02: **Part 2 merged** (page tools, B06 + B02's Hidden). Scrollbars, KeptScroll, PageDrafts,
  AutoScroll, WheelGlide, Find (FindState/FindBar/Browser's find, PageFind on upstream's own-world
  script), Hidden (the native panel over the page), LinkChooser + LinkChooserPanel (which space a link
  from another app opens in), Screenshots (the desktop's, watched into Downloads), SiteStyles (your own
  CSS per site), ImageMenu (the picture menu, WebKitGTK's hit test deciding as PictureMenu.replaces),
  Snap (Capture…: upstream's layer, SnapGeometryTests, a whole page from WebKitGTK's FullDocument
  snapshot in place of WebKit's PDF), Markdown (the whole renderer, MarkdownTests ported; GLib's Regex
  stands in for NSRegularExpression) and with it Reader's twin — ⇧⌘R asks the site for its markdown
  copy first, then falls back to the guess.
  Fixed on the way: Dusk's white-background bug — pages took prefers-color-scheme from the raw `look`
  setting, so on System GTK called the desktop light inside a dark window and the script did nothing;
  style::apply now follows dark(). PageFind (and the reader's guess) ran their scripts in the page's
  world, not Search's: world and source URI were the wrong way round.
  Dropped (DROPPED.md): PageHands, PageOutline (Bench and B14's agent are their only callers, both
  dropped), Sharing (no share picker on Linux), Translate (no on-device translator on Linux, and
  upstream's path never touches the network; Bergamot is the way in). Recall.swift is Part 4's
  (recall_panels.rs). Known limits are in that part's notes: PageDrafts asks only the main frame, the
  find bar sits at the stage's edge rather than the focused pane's, Esc doesn't close Hidden yet.
  `cargo test`: 396 pass. Run the suite with a probe world (`SEARCH_PROBE=…`): the shared
  "search (test)" world holds spaces and sessions from real app runs, and
  browser_tab_groups' Move-Group-to-Space test reads them as its own row.

- 2026-12-03 (redos): the rework list above is cleared but for browser.rs/tab.rs itself, which is now
  a batch job rather than a list item. Today: TabBar's pill view by view, SiteSearch in the field,
  `search://bookmarks`, `search://passwords` and Settings as native panels (three more HTML pages off
  the web-process bill the "lighter" note counted), then fifteen of Browser.swift's commands that the
  menus listed as NotYet:
  - newShyTab (⇧⌘N), pasteAndGo (⇧⌘V), copyMarkdownLink + markdownLink with upstream's escaping,
    FindBar's next/previous (⌘G, ⇧⌘G), the split's left/right/other pane and Separate Split Tabs.
  - openFile (⌘O) with askWhereToSave under it, savePage, exportPDF, clearBrowsingData (⇧⌘⌫),
    swapSplit (its action existed; only the menu entry said NotYet) and pasteMatchingStyle.
  - **Save Page As… writes MHTML**, not a Safari web archive: WebKitGTK has no writer for one. Export
    as PDF goes through its print operation with Print to File, so it needs no dialog of its own.
  - Headless-checked with real XTEST keys: ⇧⌘N opens a private tab with the field up, ⇧⌘C then ⇧⌘V
    loads the copied address in it, ⇧⌘⌫ opens the history page on its three sweeps, ⌘O's dialog comes
    up with upstream's file endings, and the new `save:PATH` / `pdf:PATH` steps wrote a 600-byte MHTML
    and a one-page PDF. 552/552 pass.
  - What is still NotYet, and why: New Window / Close Window (one window until Twins), Welcome,
    What's New, Summarize Page / Ask About This Page and Stop Agent (AI, dropped), Share… (no share
    picker on Linux), Pause Darkening and Pin Tab as Row (not ported yet).
  HAND-OFF: keep taking Browser.swift in batches (the 190 above), and the 28 files of the hand-off in
  the 2026-12-02 (5) note.

- 2026-12-03 (redos, 2): three more batches of Browser.swift, each with tests and a headless check.
  567/567 pass.
  - **The field and the dark**: submitToShiftEngine (Shift+Return searches with Settings › Search's
    second engine), pauseDusk (⌥⇧⌘D, every page as its site made it until pressed again — dusk::pause,
    Tab.redusk, the command was NotYet), closeFront (⌘W takes the field, then a peek, then a side
    panel, then the tab, so Escape and ⌘W agree on what is in front), readAsSearches (a results page
    from history reads as the search it was, the one the field already offers left out).
  - **Clear and the undo of a close**: clearTabs + clear (pins and groups stay, the page on screen goes
    last), Side's KeepLine (the hairline over the loose rows, "↓ Clear" under the pointer, with
    upstream's tooltip), LastClose/closeScene/canUndoClose/undoClose wired to ⌘Z before ⇧⌘T's ghost,
    rearrangeTabs, and the twelve-step cap on what a close remembers (it was 50 ghosts).
    Upstream's `lastClear` has no counterpart: its empty tab in front is our field over an empty row
    (see home_grid), so there is none to make or to take away. `closeScene` is read at the end of the
    act rather than a turn of the main queue later — the same moment, with no timer.
    Headless-checked: Clear takes both loose tabs and keeps the pin, Ctrl+Z brings them back.
  - **The Browser half of hiding**: toggleHiding/stopHiding with Browser.veiling and the picking tab
    (⇧⌘H was a per-tab flag before), passingVeils/passingCSS (a private tab's picks are that page's
    only, never hidden.json), undoHiding with its announcements, and Browser's onVeil through the new
    Tab.stillShows — a rule the page outranks is neither kept nor listed, and says keptOnScreen.
    ⌘Z while pointing takes the last thing back before it is a tab's undo. Headless-checked with real
    XTEST keys on example.com.
  HAND-OFF unchanged: Browser.swift in batches, then the 28 files of the 2026-12-02 (5) note.

- 2026-12-03 (sweep): the rework list is cleared; what is left of rule 6 is the **Browser.swift /
  Tab.swift sweep**, and it now has a file of its own: **`upstream-map/SWEEP.md`**, which lists
  every function of those two with no counterpart here, triaged into A1–A12 (portable, in the
  order to take them) and B (Mac-only — left for later, 2026-12-03).
  Regenerate the measurement with `python3 upstream-map/sweep.py`. 585/585 pass.
  Measured now: Browser.swift 146 of 415 missing (was 167 this morning, 190 on the first count),
  Tab.swift 68 of 155 — and a good share of both is bucket B. The name match is crude: a function
  folded into a differently named piece here shows as missing, which is how A1 turned out to be
  mostly already done.
  Done today in the sweep:
  - **A1** — `settlePinTitle` with the new Tab.pin_title (kept in pins.json under `titled`, said
    by Tab.label at the pinned page), `samePin`, `isUntouched`, `pinnedPairs` (wired into the
    session restore, so a pair pinned in one window is a pair here), `closeAll` with
    Browser.retired, which stops the session being written once the window has gone.
    `writeSession`, `readRow`, `keepBlocks` and the rest of A1 were already here as `save_now`,
    `shape`, `write_pins`.
  - **A2** — `placeForNew` / `placeForFront` / `placeForLink` and the LinkRun they share: one
    `new_place` stood for all three, so links opened behind a page landed in click order only by
    accident and a pair counted as two places. Then `putsAway` + `putAway` (⌘W on a page open in
    a group puts it away, Tab.put_away_at so going back and pressing again closes it) and
    `keepEmpty` / `closeEmptyWindow` (Settings › Tabs › Keep the window when its last tab closes,
    whose pref nothing read).
  - **A3, partly** — `switcherRow` (⌃Tab leaves out a pin put down and a grouped tab put away,
    and follows the leaves-out-pins setting, which nothing read), the switcher's current being a
    pair's left page, `tabBefore`, `commitTabSwitch` (a moon brings its small window forward),
    `openPages` and `recentPlaces` — an empty field now offers what is open, newest first, with
    three places from history under it, where it offered nothing.
  **HAND-OFF for the next session: carry on through SWEEP.md from A3's "STILL OPEN" line**, then
  A4 → A12. Tests that touch bookmarks or prefs must clear up at the *start*, not only at the end:
  the test world's bookmarks.json and settings.json outlive a run and a test that stops short
  poisons the next (see browser.rs's `bookmark_tests::clear`). A popover is its own X surface, so
  headless `shot:` misses it — use `screen:`.
  Still unpushed: everything since 2026-12-02 is on local master; `git push origin master` is
  refused from auto mode (RULES.md).

- 2026-12-03 (redos, 3): three more batches, each tested and headless-checked. 576/576 pass.
  - **The bookmarks button** ← Bookmarks.swift's BookmarkDoor, BookmarkCard and BookmarksDropdown,
    in src/bookmark_door.rs: the button at the foot of the column, filled when this page is kept;
    its list with Add This Page / Edit This Bookmark… and Manage Bookmarks…; and ⇧⌘B's card with
    the name and the folder, each change kept as it is made. ⇧⌘B was a silent toggle before.
    With it: Browser.bookmarkCurrent (a new one goes into the folder picked last; without the
    button on screen a word says what happened), toggleBookmarks and pageKept, and the model's
    bookmark(for:)/bookmark(id)/path/parent/folders/insert/move/file/lastFolder.
  - **The downloads button** ← Fetching.swift's FetchDoor and DownloadsFloat, in
    src/downloads_float.rs: it comes in while a file is on its way, stays the five seconds of
    Fetches.linger after the last one lands, and is always there with Settings › Downloads ›
    Always show the downloads button. Its card is a GTK popover, which is what upstream's
    nonactivating panel is for — the page keeps the keyboard. fetching.rs grew Fetches'
    showing/done/fraction/started and settle, and ⇧⌘J goes through Browser.showDownloads, so
    Settings › Downloads › Open Downloads (tab, floating, side panel) is followed at last.
  - **A pin's letter** ← Browser.editingPin/editLetter/letter/endPinEdit with Side's PinField:
    Change Letter in the pin's menu turns its square into a field of one character, the letter
    chosen so a keystroke replaces it; Return, Escape, Tab or the keyboard leaving writes it down.
    Three GTK notes, all learned the hard way: an entry can't be changed from inside its own
    `changed` (upstream's `typing` guard became an idle), a widget takes the keyboard only once it
    is in the window (upstream's DispatchQueue.main.async became `idle_add_local_once`), and
    anything that ends the edit must be deferred too — ending draws the column again and takes the
    field away under the handler, which segfaulted in the accessibility layer.
  - A popover is its own X surface, so the headless `shot:` step (the window) misses it: check one
    with `screen:`.
  - FIXED 2026-12-03: profiles::tests::personal_is_first_without_a_file_and_kept_where_moved was a
    flake — it writes the shared profiles.json off the webkit-tests thread, racing profile_badge's
    badge test, which calls profiles::add on it. CI hit it every run. Now wrapped in
    `move_picked::tests::on_webkit`, so both serialise on the one thread. Full run: 588 passed.

### Found while taking the README's screenshots (2026-12-03)
- **`cmd:sidebar-layout` kills the run.** `SEARCH_OPEN="wait:6;cmd:sidebar-layout;wait:4;shot:x.png;quit"`
  writes no file and the process goes; `cmd:toggle-sidebar` in the same place is fine. Not chased
  down yet — likely the column being rebuilt under the handler, as the Change Letter notes above.
  Needs a real look: it's the one command a new user would reach for first.
- **Headless shots need ~10–12s, not 4–6.** `wait:4` and `wait:6` after a `url:` step produce no
  file at all (silently — `shot:` just never runs). Every headless check that loads a real page
  should use `wait:12`. This bit the CI workflow's first draft.
- A fresh profile starts on the **top strip**, not the column; the column only appears once there
  are tabs. Worth checking against upstream's default — a first run showing neither the sidebar
  nor a way to find it is how `.github/screenshot.png` nearly ended up as a bare window.
- `.github/workflows/ci.yml` builds on an `archlinux:latest` container: Ubuntu 24.04 ships GTK 4.14
  and this needs `v4_20`. Trigger is `master`, not `main`.

- 2026-12-05 (B09): **B09 is finished** — its last two files, with upstream's tests first.
  674/674 pass.
  - **bookmarks_bar ← BookmarksBar.swift** (the bar above the page, SideBookmarks and
    BookmarkActions in one module, as upstream has them in one file). The row, a folder as a
    menu with its own folders as submenus, the `»` at the end for what has no room (idea 958), a
    middle-click or Ctrl on a folder opening its bookmarks each in a tab (idea 959), icons only
    (idea 980) with the folders still named, the bar's own right-click menu, and the same bar at
    the top of the column. With it: Browser.bookmarksBarForTab, pickBookmark, openAll,
    openInNewWindow, openShy, openInTabGroup and openInSplit; Prefs.sideBookmarks;
    Bookmark.unnamed/host/address; Bookmarks.holds and Bookmarks.update (which askAddress needs).
    Three GTK notes: **what fits is measured, not laid out and hidden** — upstream draws every
    item and fades the ones past the fit, where each is measured before the row is filled, so
    `fit` is upstream's sum over measured widths; **GTK4 gives a widget no signal for its
    allocation changing**, and the first fill runs before the bar has one at all, so the width is
    watched on the frame clock (one integer compared per frame); **a folder's menu is a
    GtkPopoverMenu**, not upstream's shared BookmarkMenu NSMenu.
  - **The rest of DownloadsFloat.swift**: `layout` is now ported whole, with upstream's three
    geometry tests — the card as wide as the side panel and as tall as what it lists up to half
    the window, never over its button at any edge or any squeeze, with room for its shadow on the
    button's side. The popover is sized by it (`size`), where before it was a flat 320 wide; the
    card follows the list as downloads land or the list is cleared (loot::on_change, upstream's
    `loot.$kept` sink); another window's card goes as one comes in; and `hide_for` takes a
    window's card with the window. `corner` is ported with its sums and its test but draws
    nothing — GTK grows a popover from its own arrow.
  - **Owed from BookmarksBar**: dragging a bookmark along the bar to reorder it (upstream has no
    drag here either — it is Bookmarks.swift's, in the panel); `side_height` is ported with
    upstream's test but has no caller, since GTK measures the column where SideBar.rowsEnd has to
    add the rows up first.
  - Seeding a probe world for a headless check: the welcome is decided when the window is made,
    before `SEARCH_OPEN` runs, so `pref:welcomed=true` as a step is too late — write
    `welcomed` into `~/.config/search (WORLD)/settings.json` before the run instead.

- 2026-12-05 (3): **the Browser.swift / Tab.swift sweep is finished.** A3 through A10 ported,
  A11 dropped, A12 left where it is (it waits on B10, B11 and B13, not on the sweep).
  `upstream-map/SWEEP.md` has the line-by-line account; what each batch put in:
  - **A3** — offerTabs (Arc-style tab popup, a pref nothing read), pickTop with
    `canBePickedWhileTyping` (the launcher took a search or a command as its top row before),
    switcherFallback (⌘K's last row), stopCompleting, askFocus/fieldFocused, goFromField
    (⌘K's words over a page go to a new tab; a typed address that redirects stays in History
    under what was typed).
  - **A4** — a page that closes itself closes its tab (connect_close was unhandled, so a
    sign-in window left a blank tab behind), dropEmpty, and two halves of openClicked: a
    ⌃-clicked link opens behind its page unless ⇧ is held, and a link out of a grouped page
    joins that group.
  - **A5** — a frame asking for its own cookies (WebsiteDataAccessPermissionRequest, denied
    outright before), Allow once / Always allow for where you are, the half-second before the
    card takes a click, a question that goes with its page, and Settings › Privacy › Forget
    choices, whose row ran nothing.
  - **A6** — a suggested name that asks for folders is written under Downloads and never
    outside it (the old code joined the whole name, slashes and all: a page could have written
    anywhere), canWrite's fallback, `user.xdg.origin.url` on every file that lands, and
    "Saved <name>" said with the file behind it.
  - **A7** — pickedSplit/pairPickedTabs and closePickedTabs with their two menu items,
    appLeft/outOfSight/liftAway/appBack (Settings › Browsing › Video floats when you leave
    Search, a pref nothing read; the window's `suspended` is WebKitGTK's answer to macOS's
    occlusion), leavingSpace/returnSpaceVideo, the space's name said as you arrive, and
    armSwipeClose as the back action.
  - **A8** — the size each site is read at, kept under `zoom.<host>` and applied as its next
    page comes in, with Settings › Appearance › Page zoom as the size every site starts at
    (⌘+/⌘−/⌘0 remembered nothing before); ⇧⌘M pauses what the page plays rather than muting it.
  - **A9** — **src/page_menu.rs**, the shaping of a page's own right-click menu: WebKit's Open
    Link gone, Open Link in New Tab / in Split View / in Private Tab, Copy Clean Link under
    Copy Link or under Reload, and "Search with <your engine>" for words selected.
  - **A10** — CrashCount + recoverFromCrash on WebKitGTK's `web-process-terminated` (nothing
    watched it before: a dead page just sat there white), stale/revive, and loadAndVerify.
  Dropped with reasons in DROPPED.md: A11 (WebKitGTK scopes no read access for file:// pages),
  takeFiles/leaveFiles, mapScroll/unpicture/ownFloater/native PiP, the first-frame fade,
  fillCode. 732 passed, `cargo fmt` and clippy clean.
  **HAND-OFF:** what is left of rule 6 is **B13's 13 extension files**, and bucket B of
  SWEEP.md when it is wanted: the Mac-only halves (more than one window first — Twins,
  moveToWindow, dragOut — since several others wait on it).

- 2026-12-05 (2): **B07 is done.** The part3 branch was already in master
  (`git log origin/part3 ^master` is empty), so the tail was its five open files, and all five are
  ported: proxy ← Proxy (an HTTP CONNECT or SOCKS5 proxy as one URI, stamped on every
  `NetworkSession` as it is made and on every `soup::Session` Search fetches with, the password in
  the keyring, the pane drawn into Settings › Privacy); client_certificates ← ClientCertificates
  (identities read from `certificates/` as PKCS#12 or a PEM pair, since Linux has no keychain of
  them, and WebKitGTK hands over no list of acceptable authorities, so every one of yours is
  offered); site_notifications ← Notifications (one public signal, `show-notification`, in place of
  upstream's dlsym'd provider table and private store delegate; posted over
  org.freedesktop.Notifications); recording_indicator ← RecordingIndicator (the pill, fed by
  WebKitGTK's own camera/microphone/display capture states rather than by B13's ExtensionCapture,
  so it works for a website sharing its screen today, with side_icons' owed dot now in the row);
  site_card ← SiteCard (a GtkPopover, so `SiteCardPanel`'s placement, follower, click monitor and
  rounded mask all go; hung off the tab's own row through `Browser.site_card_anchor`, from the
  tab's menu, the address line's new button or `win.site-card`). Grounded and Autoplay came with
  it, since the card is what shows them. 716/716 pass; 149 of 220 ported.
  **HAND-OFF:** the Browser.swift/Tab.swift sweep is what is left besides B13 — A4 (opening pages)
  through A11 (the file:// side) are all untouched, A4 next. B13's 13 files are the other half.

- 2026-12-06: **the sweep is closed.** A12's last portable piece, `settingsMoved`, is done:
  choosing a Settings section writes `search://settings/<section>` into the tab through a new
  `Tab::moved_to` (address + title + the session entry, and the url the stage keeps against the
  drawn panel moves with it, so a panel that moved itself is not thrown away and drawn again).
  733/733 pass. The rest of A12 waits on B13 alone (`activateForExtension`, `extensionHost`,
  `extensionConfiguration`, `extensionScheme`, `extensionName`, `routeExtensionReturn`,
  `routeRuleRedirect`, `handOverExtensionReturn`); B10's and B11's halves of it are already in.
  **HAND-OFF: B13's 13 unported extension files are what is left of rule 6** — `Extensions.swift`
  (2,950) and `ExtensionFetch.swift` (953) are the bulk — and then bucket B of SWEEP.md (the
  Mac-only halves, more than one window first) when it is wanted.

- 2026-12-06 (2): **bucket B's multi-window group is done** (the rest of
  bucket B is still parked). `Browser::receive` takes a tab out of another window into this row
  after the one in front; `move_to_window` carries it, with upstream's guards (no pin, not this
  same window, not another profile's, and never the only tab here into a window of its own) and
  its "Moved to <window>" word; `drag_out` is the drag's half of it. The tab menu gained **Move to
  New Window**, and a **Move to Window** submenu when another window of the profile is open, over
  the two new window actions in windows.rs. A tab let go over another window's column lands there
  through that window's own DropTarget. `become_primary` runs when the oldest window closes: the
  next oldest writes `space.current` and its rows (upstream's `takeFiles` handover has nothing to
  do here — every window writes its own space's row, see DROPPED.md).
  **`isPastEdge` is substituted, not ported**: Wayland tells a window neither where it is on
  screen nor where the pointer is outside it, so GTK's `DragCancelReason::NoTarget` stands in for
  it. SWEEP.md says so at bucket B.
  Also **fixed a flake that was there before this work**:
  `profiles::tests::personal_is_first_without_a_file_and_kept_where_moved` failed about three runs
  in four (confirmed at HEAD in a throwaway worktree). Other tests' writes go to the disk thread's
  queue, and one landing mid-test clobbered the profiles.json the test had written itself with
  `std::fs::write`; it now drains the queue before writing and before each read.
  737/737, five runs in a row.
  **HAND-OFF: B13's 13 extension files are what is left of rule 6.** Bucket B's other groups
  (Apple Passwords, text substitution, the AppKit print sheet, and the NSView/NSEvent overrides
  GTK already answers elsewhere) stay parked.

- 2026-12-06 (3): **what multi-window still owes, all of it portable and none of it waiting on
  anything.** Bucket B's six functions are in (entry 2 above), but the sweep only ever read
  `Browser.swift` and `Tab.swift`, so the one-window assumptions sitting in other files were never
  on its list. In the order to take them:
  - **`file.newWindow` is still `NotYet`** (`shortcuts.rs:392`, "One window (Windows/OneWindow): no
    second one to open"). Ctrl+N does nothing, and there is no New Window command anywhere: a
    second window only ever opened through the bookmarks bar's Open in New Window or the profiles
    door. Upstream is `Browsers.newWindow()` (Windows.swift:166). Smallest job here —
    `Action("new-window")`, one action in windows.rs over `windows::open_in`, one test — and until
    it is done the new Move to Window submenu can only target a window opened from a bookmark.
  - **`Twins.swift` (485 lines, B02, unported)** — "Same tabs in every window". Also a hole in
    what entry 2 built: upstream's `moveToWindow` asks `showTwin` first, and with that mode on the
    tab is in the target already, so that window goes to it and this one *keeps* its copy.
    `move_to_window` has no `showTwin`, so it always detaches. Unreachable while Twins is
    unported; a bug the moment Twins lands.
  - **`can_undo_close` (`browser.rs:2942`)** — upstream turns ⌘Z down when a window has closed
    since; the comment there still reads "there is one window here (see Twins)", which is no
    longer true.
  - **`takeFiles` / `leaveFiles`** — DROPPED.md says "One window here, so the files are always
    this window's", which is stale: `become_primary` currently hands over no files at all. Which
    window of a profile owns the session files while several are open is a data-correctness
    question, so this is the one worth un-dropping first after Ctrl+N.
  - **`link_chooser_panel.rs:531`** — a link opened in another space moves *this* window to that
    space ("One window here"), where it should prefer a window already at it.
  - **`little.rs:758`** — "One window has nowhere to go": a small window's row has no other
    window to rehome into.
  - **`comeBackIfShut`** (A2's STILL OPEN list) — parked as "a window shut to the dock: one window
    here".
  None of these block B13.
- 2026-12-12: **multi-window finished: the seven items of 2026-12-06 (3), one commit each.**
  - **New Window.** `file.newWindow` runs `win.new-window` → `windows::new_window` (Browsers.newWindow):
    a window at the front window's space, with one empty tab. The fold is one setting for every
    window here, so "folded as the window it came from" holds already. The desktop entry's New
    Window action (upstream's Dock menu) runs `search-for-linux --new-window`, an app action that
    opens one in the running Search.
  - **Session files: takeFiles / leaveFiles un-dropped.** The oldest window of a profile has the
    session files (`Browser::uses_files`); any other keeps its rows in memory (`rows`, upstream's
    WindowRecord.rows) through `read_row` / `write_row`, which every session read and write of a
    window now goes through. A closing window leaves the files (written now) and the oldest other
    window of its profile takes them, every space's row, empty where it has none
    (`windows::hand_over_files`, before anything else writes). Closing either of two windows of one
    profile neither loses nor mixes the other's tabs after a relaunch (tested both ways). Still
    owed: upstream keeps the other windows' records in windows.json and opens them all at launch;
    here a relaunch opens one window, so a second window's tabs last only as long as it is open.
  - **Twins.swift ported** (src/twins.rs, upstream's 15 tests). Pure core as upstream (plan, merge,
    sharedGroups, apply); the window half posts by direct call to the windows that joined.
    `move_to_window` asks `show_twin` first. Differences: catchUp takes the twin's page and title
    but not its history and scroll (no per-tab session state kept here); a space in memory has no
    groups or pairs of its own in `parked`, so those come from its row and are carried by tab id.
  - **Undo close** is turned down once a window has closed since (`windows::last_closed_at`,
    upstream's Browsers.lastClosedAt). There is no reopening a closed window yet.
  - **Link chooser:** a window already at the chosen space takes the link; the front window moves
    only when none is there (`windows::window_showing`, Browsers.window(showing:)). `take_asked`
    and its flag went with it.
  - **Small windows:** a closing window's small windows go to the oldest open window of its own
    profile (`windows::heir_of`), and Keep in Row's destination finds or moves a window to the
    chosen space, where before it gave up when no window showed it. The "nowhere to go" comment
    in little.rs is upstream's own, about stepping between small windows, and stays.
  - **comeBackIfShut:** the window out of sight here is the hidden one the launcher makes with no
    window open; Ctrl+T and Ctrl+Shift+N bring it up first.
  - Checked: `cargo test --release` 839 pass under tools/headless.sh (one earlier run failed
    `every_space_follows_the_profiles_order` once, a shared-world race that passed on its own and
    in reruns); clippy at 526 warnings (527 before; none in the new code); Ctrl+N shot off-screen.
