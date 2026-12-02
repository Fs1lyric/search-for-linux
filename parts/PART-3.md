# Part 3 status

- 2026-11-27 (1): site_location ← SiteLocation (WebKit's geolocation manager, from the web context,
  answered out of GeoClue2 on the system bus: start/stop/high accuracy, asked only after a page has
  been allowed, "denied" said once at the foot; a test run never touches GeoClue, tests put in their
  own locator). With it, Browser.announce + App.swift's `announcement`: the line that rises from the
  bottom of the page, 1.7 s, or 4 s with a file to show (FileManager1 ShowItems).
- 2026-11-27 (2): popup_gesture ← PopupGesture (**Part 1's list; ported here because PointerLock
  needs it — keep this copy at the merge**): the whole struct with upstream's PopupGestureTests, kept
  per tab id beside the tabs (`popup_gesture::with`), the relay script copied verbatim and wrapped so
  the message carries its frame (WebKitGTK gives a script message no WKFrameInfo), the main-frame
  navigation clearing it through leavesDocument. pointer_lock ← PointerLock: the permission request
  answered only for the front tab, right after its own real input; the "Press Esc to show your
  pointer" pill over the page for 3 s; Escape with the pointer held goes to the page ahead of
  Search's own Escape jobs; a test run answers but never locks. The page's own pointerlockchange
  stands in for upstream's private _webViewDidLosePointerLock.
  Headless: the pill checked by screenshot (up, and gone after 3 s). WebKitGTK refuses a real lock
  under Xvfb ("Pointer lock requires the window to have focus": no window manager), so the real
  click → lock → Escape path is unchecked; tools/xin.py gained `focus`.
- 2026-11-27 (3): blocked_popups ← BlockedPopups (upstream's BlockedPopupsTests): openable/site/allows/
  noting/label, Tab.blockedPopups + popupSites (a private tab's own, cleared when a new page commits),
  Browser.popupsAllowed/openBlocked/allowPopups, the sign beside the tab's title with its menu (each
  refused window to open, Always Allow for the site), and PopupSiteList in Settings › Privacy with
  Remove. connect_create now gates on the click (PopupGesture.take → spent → popupsAllowed → noteBlocked)
  and tells the gesture which tab it opened. Headless: a page opening two windows off a timer is refused,
  the sign appears, and its menu lists both, newest first.
  Owed (Part 5's browser.rs rework): WebKitGTK hands connect_create no asking frame, so an iframe's
  window is matched against the page's own site, not the frame's; upstream's `middle`, `behind`,
  peek/little/popup-window paths of createWebViewWith are still not ported.
