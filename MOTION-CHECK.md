# Motion check against the Mac demo (2026-12-12)

Recorded headless (`tools/headless.sh`, Xvfb 1440x900, `ffmpeg -f x11grab -framerate 60`, 660
frames in 11 s, no padded frames inside a motion). The probe page has a coloured bar on each
edge, so each frame gives the page's left/right/top/bottom edges; a "gap" is a band past the
page's edge in the web view's own ground (white or black), not the page's colour. Curves are
fitted to upstream's springs (Design.swift: glide 0.34/0.82, fold out 0.14/0.86, fold in 0.13/1).
Recordings and scripts: `.motion/` (git-excluded; `rec.sh`, `an.py`, `probe.html`).

| motion | demo | port before | port now | verdict |
|---|---|---|---|---|
| Fold away (side) | ~200 ms, page widens, no bar | 11 frames of dark bar (fixed in 05b950d), then **1 frame of white bar** at the far edge (cover added a frame late) | cover in the page's colour from the first frame; column slides 11 frames (~183 ms), 0 gap frames | **matches** (fixed: 5a086eb) |
| Unfold (side) | page narrows with the slide | column slid over the page, page narrowed in one jump at the end | page's left edge goes with the column 10→242 over 7 frames, no jump at release, 0 gaps; fits fold-out spring | **matches** (8319566) |
| Side → top | ~430 ms, page reflows as it goes | dark gaps ~280 ms, then a snap | page edges glide (left 242→10, top 13→57) over ~10 frames, 0 gaps, 0 held frames; fits glide spring at 5% RMS. **Was jumping 8 px up on the first frame** (card gap set at once) | **matches** (fixed: ef600ef) |
| Top → side | ~370 ms | same as above | left 10→242, top 57→13, 0 gaps, 0 held; **was jumping 8 px down on the first frame** | **matches** (fixed: ef600ef) |
| Strip hide (top layout) | (fold, as above) | page jumped up at once, strip slid over it | page top glides 57→5 over 7 frames, 0 gaps; fits fold-in spring at 0.5% RMS | **matches** (8319566) |
| Strip show (top layout) | (fold) | page snapped down at the end | page top glides 5→57 over 7 frames, 0 gaps; fits fold-out spring at 0.5% RMS; bottom edge clipped until it lands, then the page takes its size (not visible as a jump) | **matches** (8319566) |
| Split open | ~350 ms: opens at once, left page blank ~10 frames, then fades in (WebKit redrawing; startSplit has no animation) | opens at once, both panes blank 6 frames, left page 1 frame at its old width | unchanged | **matches** (no animation upstream to port) |

Notes
- The demo's longer layout times (370–430 ms) are the spring's tail (232 px settles within
  1 px at ~400 ms) plus WKWebView's reflow; the port's edges follow the same spring and are
  within 2 px by ~170 ms.
- One run of unfold had a single held frame mid-slide; two repeat runs had none. Treat as
  Xvfb jitter.
- The 9/8 px "gap" on side-layout frames at rest is the card's own 8 px margin, not a gap.
