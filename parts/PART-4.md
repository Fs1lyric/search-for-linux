# Part 4 status

## 2026-11-27 (1)
- Loot (downloads.json, the kept list), BookmarksFile, ImportFile (file/folder/ZIP via bsdtar, Safari history) ported with upstream's tests.
- Fetching gained the downloads coming in (FetchEntry; WebKitGTK can't pause/resume, so only cancel and retry).
- History and Downloads are native panels on InternalPage.native (src/recall_panels.rs: Recall.swift's When,
  HistoryPanel, DownloadsPanel). The side panel's Downloads is the compact panel. Headless-checked.
- **For Part 2 / the merge:** Recall.swift's HistoryPanel/DownloadsPanel/When live in recall_panels.rs, which
  doesn't say "Port of" so FILES.md leaves Recall.swift to Part 2. Port only Recall.swift's other pieces.
- History's Clear… has one history to clear until Spaces.history (Part 1) gives spaces their own; history_scopes() is empty.
