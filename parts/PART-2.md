# Part 2 status

## 2026-11-27 (1)
- Ported: Scrollbars (gtk-overlay-scrolling while Fade is on; WebKitGTK watches it), KeptScroll, PageDrafts,
  AutoScroll, WheelGlide (WebKitGTK's own smooth scrolling, followed live), Find (FindState, FindBar, Browser's
  find), Hidden (HiddenPanel/HiddenPanelPlace over the page, as upstream; View › Hidden on This Site… toggles it).
- PageFind redone on upstream's own-world script (assets/js/PageFind.script.js) with WebKit's FindController for
  PDFs: page_find.rs had been a FindController sketch.
- Dropped: Sharing (no share picker on Linux).
- Limits: PageDrafts asks only the main frame (WebKitGTK can't run a script in one subframe or say which frame
  posted), so a draft in an embedded frame keeps the tab awake until the next document. The find bar sits at the
  stage's right edge, not the focused pane's (PaneStage is Part 1). Browser.announce isn't ported, so Restore all
  says nothing. Esc doesn't close Hidden yet (App's keyDown chain isn't ported).
- For Part 4: the `search://hidden/<host>` HTML page in internal_pages.rs is no longer opened; delete it.
- Headless checks: AutoScroll badge + scroll, Find "2 of 400" with highlights, Hidden panel with peek.

## 2026-12-02 (2)
- Ported: ImageMenu (image_menu.rs: the picture menu — Open Image in New Tab, Open Image in Split
  View, Copy Image, Download Image, Copy Image Address — with PictureMenu.replaces as WebKitGTK's
  hit test: a picture that is also a link keeps WebKitGTK's own menu, with Copy/Download Image
  retargeted; Copy Image fetched with no cookies and written to the clipboard as real bytes, a
  `blob:` read in the page in Search's world, a `data:` decoded here; Browser.openLinkBeside added
  to split.rs). Snap (snap.rs: Capture…, upstream's layer verbatim, SnapGeometryTests ported,
  View › Capture… runs now). Markdown (markdown.rs: the whole renderer with MarkdownTests ported;
  NSRegularExpression is GLib's Regex, so upstream's lookarounds hold) and Reader's twin: ⇧⌘R now
  asks the site for its markdown copy first (Reader.twin → markdown::page → Reader.show) and falls
  back to the guess, as upstream.
- Fixed: Dusk's white-background bug (PLAN.md's B12 note). Pages took prefers-color-scheme from the
  raw `look` setting: on System, GTK read the desktop as light while the frame drew itself dark, so
  Dusk's script measured `scheme.matches === false` and did nothing. style::apply now sets the
  interface colour scheme from dark(), what the frame is actually drawing. A white page darkens.
- Also fixed: PageFind called its script with world and source URI the wrong way round, so the find
  script ran in the page's world; the reader's guess ran there too. Both are in Search's world now.
- Dropped (upstream-map/DROPPED.md): PageHands and PageOutline — both exist for Bench.swift and
  AgentControl.swift only, and the bench (Mac-only) and the agent (B14) are dropped; Translate —
  Apple's on-device Translation framework has no Linux counterpart and upstream's path never
  touches the network (Bergamot is the way in if it is ever wanted).
- Not ported here: Recall.swift. Part 4 ported it on its own branch (recall_panels.rs, commit
  f1b931c), which also owns the native History/Downloads panels; porting it twice would only
  collide at the merge.
- Headless checks: the picture menu over a `data:` image (its five items, no Split View for a
  non-http address), Capture…'s layer with the bar and the element outline, a whole-page capture
  (1270×6840 PNG from WebKitGTK's FullDocument region) and an area drag (400×300, the layer not in
  it), the markdown twin in reading mode off a local server, a white page darkened by Dusk.
- `SEARCH_PROBE=part2 cargo test`: 396 passed, 0 failed.
- Part 2's list is finished: every file in it is ported, dropped with a reason, or owned by Part 4.
