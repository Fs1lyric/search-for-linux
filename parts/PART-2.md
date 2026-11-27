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
