# Part 5 status

### 2026-11-27: B13 started
- Ported with upstream's tests: ExtensionFiles (renameat2), Crx (CRX3 + RSA proof via the `rsa`/`sha2` crates,
  bsdtar for ditto), ExtensionRedirectPolicy, ExtensionSandbox (chrome-extension-sandbox:// on the web context:
  WebKitGTK has no per-view scheme handlers, so attach() records the extension and one handler serves by host),
  Extensions' Installed/folders/scheme/unlinkOutside. ExtensionShims: file names and inside().
- Test change: ExtensionRuleRedirectTests' "/../blocked.html" case is dropped: the url crate (like WebKit) has
  already made it "/blocked.html", the same file.

### The engine (WKWebExtension has no WebKitGTK equivalent)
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
