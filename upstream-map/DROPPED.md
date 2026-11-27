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
- `ApplePasswords.swift`: Mac-only (iCloud, Apple Passwords, Handoff, AppleScript, Sparkle updater, bench); dropped by the user (2026-11-26).
- `ApplePasswordsOffer.swift`: Mac-only (iCloud, Apple Passwords, Handoff, AppleScript, Sparkle updater, bench); dropped by the user (2026-11-26).
- `ApplePasswordsProtocol.swift`: Mac-only (iCloud, Apple Passwords, Handoff, AppleScript, Sparkle updater, bench); dropped by the user (2026-11-26).
- `ApplePasswordsSettings.swift`: Mac-only (iCloud, Apple Passwords, Handoff, AppleScript, Sparkle updater, bench); dropped by the user (2026-11-26).
- `Bench.swift`: Mac-only (iCloud, Apple Passwords, Handoff, AppleScript, Sparkle updater, bench); dropped by the user (2026-11-26).
- `BenchSeams.swift`: Mac-only (iCloud, Apple Passwords, Handoff, AppleScript, Sparkle updater, bench); dropped by the user (2026-11-26).
- `DevToolsPackages.swift`: Mac-only (iCloud, Apple Passwords, Handoff, AppleScript, Sparkle updater, bench); dropped by the user (2026-11-26).
- `Handoff.swift`: Mac-only (iCloud, Apple Passwords, Handoff, AppleScript, Sparkle updater, bench); dropped by the user (2026-11-26).
- `ICloudStandIn.swift`: Mac-only (iCloud, Apple Passwords, Handoff, AppleScript, Sparkle updater, bench); dropped by the user (2026-11-26).
- `ICloudSync.swift`: Mac-only (iCloud, Apple Passwords, Handoff, AppleScript, Sparkle updater, bench); dropped by the user (2026-11-26).
- `IPhoneAsk.swift`: Mac-only (iCloud, Apple Passwords, Handoff, AppleScript, Sparkle updater, bench); dropped by the user (2026-11-26).
- `SafariApps.swift`: Mac-only (iCloud, Apple Passwords, Handoff, AppleScript, Sparkle updater, bench); dropped by the user (2026-11-26).
- `Scripting.swift`: Mac-only (iCloud, Apple Passwords, Handoff, AppleScript, Sparkle updater, bench); dropped by the user (2026-11-26).
- `Sync.swift`: Mac-only (iCloud, Apple Passwords, Handoff, AppleScript, Sparkle updater, bench); dropped by the user (2026-11-26).
- `SyncDefault.swift`: Mac-only (iCloud, Apple Passwords, Handoff, AppleScript, Sparkle updater, bench); dropped by the user (2026-11-26).
- `SyncMerge.swift`: Mac-only (iCloud, Apple Passwords, Handoff, AppleScript, Sparkle updater, bench); dropped by the user (2026-11-26).
- `UpdateNotice.swift`: Mac-only (iCloud, Apple Passwords, Handoff, AppleScript, Sparkle updater, bench); dropped by the user (2026-11-26).
- `Updater.swift`: Mac-only (iCloud, Apple Passwords, Handoff, AppleScript, Sparkle updater, bench); dropped by the user (2026-11-26).
- `FoldFrames.swift`: a Bench probe ("foldframes") that times ⌘S frame by frame in a window staged off screen through Core Animation's display link; Bench isn't ported and GTK has no off-screen staging of a mapped window.
- `LiquidTab.swift`: macOS 26 Liquid Glass panes (SwiftUI glassEffect) under the live tab; GTK has no glass material to bend what's under it.
- `Sharing.swift`: File › Share… opens NSSharingServicePicker (Mail, Messages, AirDrop, Notes); Linux has no system share picker or portal to hand a URL to.
