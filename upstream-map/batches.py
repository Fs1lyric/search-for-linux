#!/usr/bin/env python3
"""Assign every upstream Swift file to a port batch. Run from repo root:
   python3 upstream-map/batches.py ../search-upstream > upstream-map/FILES.md"""
import fnmatch, os, sys
up = sys.argv[1]
B = [
 ("B00 Shell", "App Design Prefs Store StoreRelay Windows OneWindow WindowTitle Closing Dialogs Icons KeyLayout LocalText PerfLog DateOrder"),
 ("B01 Address + omnibox", "Address AddressLine AddressCommands Omnibox Engine EngineSuggest Keyword Fuzzy Registrable Links Launcher Substitutions EmailTypo SiteSearch"),
 ("B02 Tabs core", "Tab Browser Stage Session Sleep Archive Twins Trim Stuck AtRest AtRestLine Hidden"),
 ("B03 Sidebar + tab bar", "Side SideIcons SidePanel TabBar TabDrag TabLift LiquidTab TabShortcutHint TabSwitcher TabOffers TabGroups TabGroup Pins Pin* BrowserPinFolders Fold FoldFrames ColumnMenu Plate Glass Lights Curtain MovePicked StatusLine UnreadBadge"),
 ("B04 Spaces + profiles", "Spaces Space* Profiles Accounts Swipe"),
 ("B05 Split, panes, peek, float", "Split SplitTabItem SplitView PaneStage Peek Little Float PopoverSide PopupGesture"),
 ("B06 Page tools", "Reader Find PageFind PageOutline PageHands PageDrafts PageQuestions KeptScroll AutoScroll Scrollbars WheelGlide SiteStyles Markdown Translate Screenshots Recall Snap ImageMenu LinkChooser LinkChooserPanel Sharing CaptureChoices"),
 ("B07 Shield + privacy", "Shield YouTubeAds CleanLink Privacy Proxy BlockedPopups ClientCertificates SiteCard SiteLocation Webmail Notifications PointerLock RecordingIndicator"),
 ("B08 Media + full screen", "Player VideoKeys MediaKeys NativePiP FullScreen* FrameRate PaceFrames LiveRate"),
 ("B09 History, bookmarks, downloads", "History Bookmarks BookmarksBar BookmarksFile Fetching DownloadsFloat Loot LiveFolders"),
 ("B10 Passwords + forms", "Passwords Forms Vault MeCard Passkeys"),
 ("B11 Import", "Import*"),
 ("B12 Settings + internal pages", "Settings SettingsIndex Shortcuts ShortcutsPage ThemesPage InternalPages About Welcome WhatsNew Home* Dusk* OptIn HotKey Inspector DevMode"),
 ("B13 Extensions", "Extension* Crx"),
 ("B14 AI + agent", "AI* Agent*"),
 ("B15 Mac-only: replace or drop", "ApplePasswords* ICloud* Sync* Handoff IPhoneAsk SafariApps Updater UpdateNotice Scripting Bench BenchSeams DevToolsPackages"),
]
src = os.path.join(up, "Sources/Search")
files = {f[:-6]: sum(1 for _ in open(os.path.join(src, f), errors="ignore")) for f in os.listdir(src) if f.endswith(".swift")}
import re, glob
# A file is ticked when a module's first doc line names it as ported ("//! Port of X.swift and Y.swift: ...").
NOPORT = {"DateOrder"}  # needs no port: Rust has no such bug
ported = set(NOPORT)
for rs in glob.glob(os.path.join(os.path.dirname(__file__), "..", "src", "**", "*.rs"), recursive=True):
    first = open(rs).readline()
    if first.startswith("//! Port of"):
        head = re.split(r"[:(]", first, maxsplit=1)[0]
        ported |= set(re.findall(r"(\w+)\.swift", head))
# Files with no Linux counterpart, each with the reason: upstream-map/DROPPED.md
# lines "- `X.swift`: why". Shown as [-].
dropped = {}
dp = os.path.join(os.path.dirname(__file__), "DROPPED.md")
if os.path.exists(dp):
    for line in open(dp):
        m = re.match(r"- `(\w+)\.swift`", line)
        if m: dropped[m.group(1)] = True
left = dict(files); out = []
for name, pats in B:
    got = sorted({f for f in left for p in pats.split() if fnmatch.fnmatch(f, p)})
    for f in got: left.pop(f, None)
    out.append((name, [(f, files[f]) for f in got]))
if left: out.append(("UNASSIGNED", sorted(left.items())))
print("# Upstream file map\n\nEvery file in upstream `Sources/Search`, the batch that ports it, and its Swift line count.")
print("Tick a file when its Rust module (same name, snake_case, in `src/`) is ported and its upstream tests are ported too.\n")
tot = 0
for name, fl in out:
    n = sum(l for _, l in fl); tot += n
    print(f"## {name} — {len(fl)} files, {n:,} lines\n")
    for f, l in fl: print(f"- [{'x' if f in ported else '-' if f in dropped else ' '}] `{f}.swift` ({l:,})")
    print()
print(f"**Ported: {len(ported & set(files))} of {len(files)} files; dropped (no Linux counterpart, see DROPPED.md): {len(set(dropped) & set(files) - ported)}.**\n")
print(f"**Total: {len(files)} files, {tot:,} lines.** DevTools packages (Sources/DevTools*, ~73k lines) are not ported: Linux uses WebKitGTK's own Web Inspector.")
