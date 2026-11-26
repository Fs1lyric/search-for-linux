# Upstream files with no Linux counterpart

Each is read in full before it's listed here. The reason says what Linux lacks.

- `Substitutions.swift`: WebKitGTK has no text substitution (smart quotes, dashes, Text Replacement) to turn on.
- `Stuck.swift`: WebKitGTK gives no view's web process id, so a stuck process can't be matched to its view.
- `KeyLayout.swift`: GTK matches accelerators through every layout group itself (a Russian layout's Ctrl+Ц is Ctrl+W), so there's no layout to read keys through.
- `PerfLog.swift`: logs the Mac run loop's passes for Tests/perf_many_tabs.py, a bench script that isn't ported (Bench.swift is Mac-only); GLib's main loop has no pass observer.
- `AI.swift`: AI features left out by the user's choice (2026-11-26).
- `AIAssist.swift`: AI features left out by the user's choice (2026-11-26).
- `AIClient.swift`: AI features left out by the user's choice (2026-11-26).
- `AIEngine.swift`: AI features left out by the user's choice (2026-11-26).
- `AIPage.swift`: AI features left out by the user's choice (2026-11-26).
- `AISignIn.swift`: AI features left out by the user's choice (2026-11-26).
- `AgentBanner.swift`: AI features left out by the user's choice (2026-11-26).
- `AgentControl.swift`: AI features left out by the user's choice (2026-11-26).
- `AgentTrust.swift`: AI features left out by the user's choice (2026-11-26).
