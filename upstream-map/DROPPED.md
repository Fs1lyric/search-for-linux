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
- `Passkeys.swift`: the whole file is AuthenticationServices — the Mac's credential agent asked for platform credentials, its sheet, Touch ID, iCloud Keychain, an iPhone over a QR code, and a security key through `ASAuthorizationController`. WebKitGTK exposes no WebAuthn API at all (no `WKWebAuthn`, no way to answer a page's `navigator.credentials` request from outside the engine, and nothing to ask which passkeys a site has), and Linux has no platform authenticator to ask. The engine's own WebAuthn feature is a build flag with no public entry point, so even the ceremony upstream carries itself cannot be carried here. Read in full 2026-12-04. What survives: the list under a name field keeps its passkey rows (`accounts.rs`'s `PasskeyOffered` and `Choice::Passkey`), always empty, so a passkey row is drawn the day an engine offers one; and `Forms.withoutPasskeys`, the page script that hides passkey autofill from a page, is ported and in use.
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
- `PageHands.swift`: everything in it (PageScripts, PageHands, PageRoom, SwitchMark) exists for
  Bench.swift and AgentControl.swift alone — the bench is Mac-only and B14's agent was dropped by
  the user, so nothing here would call it. Its three halves are Mac-shaped anyway: NSEvent-synthesised
  clicks and keys handed straight to a WKWebView (headless checks here press real keys through XTEST,
  tools/xin.py), an off-screen borderless NSWindow to lay a page out in, and a keychain mark in the
  data-protection keychain under the app's access group, which the Secret Service has no equal of.
  Port it with the agent, if the agent is ever wanted (2026-12-02).
- `PageOutline.swift`: a second PageScripts extension (outline_page, read_section, find_in_page) for
  bench-mcp, which Bench.swift alone calls; the bench is Mac-only and dropped, so as with
  `PageHands.swift` nothing here would run it (2026-12-02).
- `Translate.swift`: Translate Page runs Apple's Translation framework — models downloaded once and
  run on the Mac, with NaturalLanguage telling each block's language — and upstream's promise is that
  nothing in this path touches the network. Linux ships no such translator: WebKitGTK has none, and
  the only offline equivalent is Firefox's Bergamot (marian models, ~40 MB a language pair), which
  would have to be bundled, downloaded and run by us. The half that could be ported — the page-reading
  script, the slices, the marks, Show Original, the sign and the menu — does nothing without an
  engine, so the whole file waits for one. To pick it up: port the script and PageTranslator as they
  are, and put Bergamot (or another local model runner) where TranslationSession is (2026-12-02).
- `FullScreenReturn.swift`: macOS lends a full-screen page to WebKit's own window in a Space of its own, and this brings that window back after ⌘Tab. WebKitGTK fills the browser's own window instead, and Wayland has no Spaces and no window to raise, so there is nothing to come back to.
- `FullScreenReveal.swift`: pushes the tab strip down by however far macOS's menu bar and title bar have slid over the window in full screen. There is no menu bar over a full-screen window on Linux, and GTK slides nothing down.
- `NativePiP.swift`: hands the playing video to WebKit's own picture-in-picture window, the one Safari uses. WebKitGTK has no such window; Search's own floating window (float ← Float.swift, ported) is the only one on Linux, so the Settings choice between them has one side.
- `LiveRate.swift`: works around CoreMedia tearing the sound down and building it again whenever a live player's speed crosses exactly 1. That is a macOS media stack bug; GStreamer, which WebKitGTK plays through, changes rate without it.
- `PaceFrames.swift`: times every display frame of a swipe or scroll in a window drawn but never seen, for the bench. It is test-run-only, driven by Bench.swift (Mac-only, dropped) through FoldFrames.stage (dropped already).
- `FrameRate.swift`: lets a page animate at 120 Hz on a screen that can, where WebKit holds it to 60. WebKitGTK has no setting for a page's animation rate — it follows the GdkFrameClock of the monitor it is on — so there is nothing to choose between.
