// The `chrome` object WebKit puts in an extension's pages, worker and content
// scripts, and which WebKitGTK has none of. Served from the extension's own
// origin as /search-runtime.js, and put before any of its code; a content
// script gets it inside its own world with __searchExtensionContent set.
//
// Everything beyond what WebKit itself gives is upstream's own shim
// (ExtensionShims.swift), which runs after this and looks for `chrome.runtime`
// to decide it is in an extension. So this file has to provide at least:
// runtime (id, getURL, getManifest, sendMessage, connect, onMessage,
// onConnect, sendNativeMessage), storage, i18n, extension, and the event
// objects the shim fills in around. The rest of each API is answered natively
// (Controller.called → ExtensionShims::answer), the same way upstream's shim
// asks for what WebKit lacks.
//
// `__searchExtensionID`, `__searchExtensionManifest` and
// `__searchExtensionContent` are set by the controller around this file.

const root = globalThis;
if (!root.__searchExtensionRuntime) {
  Object.defineProperty(root, "__searchExtensionRuntime", { value: true });

  const id = __searchExtensionID;
  const manifest = __searchExtensionManifest;
  const inContent = typeof __searchExtensionContent !== "undefined" && __searchExtensionContent;
  const base = "chrome-extension://" + id + "/";

  // The one way out to the browser: the handler the controller registered,
  // in this world. Its answer is {value} or an error.
  let calls = 0;
  const frame = Math.random().toString(36).slice(2) + Date.now().toString(36);
  const handler = () => {
    const handlers = root.webkit && root.webkit.messageHandlers;
    return handlers && handlers.searchExtension;
  };
  const call = (api, args) => {
    const reach = handler();
    if (!reach) return Promise.reject(new Error("Search isn't there to ask"));
    return reach
      .postMessage({
        id,
        api,
        args: args === undefined ? [] : args,
        call: ++calls,
        // Who asks: this frame's own token (so a message isn't handed back to
        // the frame that sent it), its address, and whether it is the top.
        frame,
        secret: typeof __searchExtensionSecret === "string" ? __searchExtensionSecret : undefined,
        url: String((root.location && root.location.href) || ""),
        top: (() => {
          try {
            return root.top === root;
          } catch (e) {
            return false;
          }
        })(),
      })
      .then((answer) => (answer && typeof answer === "object" && "value" in answer ? answer.value : answer));
  };

  // Chrome's shape: every call takes an optional callback as its last
  // argument and returns a promise otherwise, and a failure shows up in
  // chrome.runtime.lastError for the length of the callback.
  const lastError = { message: undefined };
  const shaped = (api) =>
    function (...args) {
      let callback;
      if (typeof args[args.length - 1] === "function") callback = args.pop();
      const sent = call(api, args);
      if (!callback) return sent;
      sent.then(
        (value) => callback(value),
        (error) => {
          chrome.runtime.lastError = { message: String((error && error.message) || error) };
          try {
            callback();
          } finally {
            delete chrome.runtime.lastError;
          }
        }
      );
      return undefined;
    };

  // An event, as Chrome shapes one. The browser delivers to
  // __searchExtensionDeliver, which finds the event by name.
  const events = new Map();
  const event = (name) => {
    if (events.has(name)) return events.get(name);
    const listeners = new Set();
    const rules = [];
    const made = {
      addListener(f, ...filter) {
        if (typeof f === "function") {
          listeners.add(f);
          if (filter.length) call("events.filter", [name, filter]).catch(() => {});
        }
      },
      removeListener(f) {
        listeners.delete(f);
      },
      hasListener(f) {
        return listeners.has(f);
      },
      hasListeners() {
        return listeners.size > 0;
      },
      // declarativeContent and the like, which nothing here carries out.
      addRules(add, callback) {
        rules.push(...add);
        if (callback) callback(add);
      },
      getRules(_, callback) {
        if (callback) callback(rules.slice());
      },
      removeRules(_, callback) {
        rules.length = 0;
        if (callback) callback();
      },
      __listeners: listeners,
    };
    events.set(name, made);
    return made;
  };

  /// What the browser sends: an event's name and its arguments. An answer
  /// from a listener (runtime.onMessage's sendResponse) goes back by its
  /// own call, since a handler's reply can't be waited on from here.
  Object.defineProperty(root, "__searchExtensionDeliver", {
    value: (name, payload) => {
      const made = events.get(name);
      // runtime.onMessage: {message, sender, reply, from}. Each listener gets
      // a sendResponse; the first answer goes back by the reply token. The
      // value said is whether an answer is coming (1) or none will (0).
      if (payload && typeof payload === "object" && !Array.isArray(payload) && "reply" in payload) {
        if (payload.from === frame || !made || !made.__listeners.size) return 0;
        let done = false;
        let waiting = false;
        const respond = (value) => {
          if (done) return;
          done = true;
          call("runtime.respond", [payload.reply, value === undefined ? null : value, true]).catch(() => {});
        };
        for (const listener of Array.from(made.__listeners)) {
          try {
            const given = listener(payload.message, payload.sender, respond);
            if (given === true) waiting = true;
            else if (given && typeof given.then === "function") {
              waiting = true;
              given.then(respond, (e) => {
                if (done) return;
                done = true;
                call("runtime.respond", [payload.reply, null, false, String((e && e.message) || e)]).catch(() => {});
              });
            }
          } catch (e) {
            call("debug.error", [String((e && e.stack) || e)]).catch(() => {});
          }
        }
        return done || waiting ? 1 : 0;
      }
      if (!made) return undefined;
      const args = Array.isArray(payload) ? payload : [payload];
      let answered;
      for (const listener of Array.from(made.__listeners)) {
        try {
          const given = listener(...args);
          if (given !== undefined && answered === undefined) answered = given;
        } catch (e) {
          call("debug.error", [String((e && e.stack) || e)]).catch(() => {});
        }
      }
      return answered;
    },
  });

  // A message to the extension, which the browser passes to every other page
  // of it and to the tab's content scripts. A listener's sendResponse is
  // waited for: the answer comes back as the value of this call.
  const sendMessage = function (...args) {
    let callback;
    if (typeof args[args.length - 1] === "function") callback = args.pop();
    // sendMessage(id, message, options) or sendMessage(message, options).
    let target = id,
      message,
      options;
    if (typeof args[0] === "string" && args.length > 1) {
      target = args[0];
      message = args[1];
      options = args[2];
    } else {
      message = args[0];
      options = args[1];
    }
    const sent = call("runtime.sendMessage", [target, message, options || null]);
    if (!callback) return sent;
    sent.then(
      (value) => callback(value),
      (error) => {
        chrome.runtime.lastError = { message: String((error && error.message) || error) };
        try {
          callback();
        } finally {
          delete chrome.runtime.lastError;
        }
      }
    );
    return undefined;
  };

  // runtime.connect: a named line to the extension, each message of which is
  // a call. The other end's messages arrive as the ports.message event.
  // Each end has a key of its own, which the browser delivers its messages
  // by: the opener's is made here, before the browser has numbered the line,
  // so listeners added at once are the ones that hear.
  const ports = new Map();
  const port = (key, name, sender, number) => {
    const made = {
      name,
      sender,
      postMessage(value) {
        Promise.resolve(number)
          .then((n) => call("ports.post", [n, value === undefined ? null : value]))
          .catch(() => {});
      },
      disconnect() {
        ports.delete(key);
        Promise.resolve(number)
          .then((n) => call("ports.disconnect", [n]))
          .catch(() => {});
      },
      onMessage: event("ports.message." + key),
      onDisconnect: event("ports.disconnect." + key),
    };
    ports.set(key, made);
    return made;
  };

  const connect = function (...args) {
    let target = id,
      info;
    if (typeof args[0] === "string") {
      target = args[0];
      info = args[1];
    } else {
      info = args[0];
    }
    const name = (info && info.name) || "";
    const key = "c" + Math.random().toString(36).slice(2);
    const opened = call("ports.connect", [target, name, (info && info.includeTlsChannelId) || false, key]);
    opened.catch(() => {
      ports.delete(key);
      setTimeout(() => root.__searchExtensionDeliver("ports.disconnect." + key, [made]), 0);
    });
    const made = port(key, name, undefined, opened);
    return made;
  };

  // A port the browser opened to us (another page's runtime.connect): the
  // port's line number is its key here.
  Object.defineProperty(root, "__searchExtensionPort", {
    value: (number, name, sender) => {
      const made = port(String(number), name, sender, number);
      root.__searchExtensionDeliver("runtime.onConnect", [made]);
      return true;
    },
  });

  // A message or a disconnect for a port, by its key: the port is the
  // listener's second argument (Chrome passes it).
  Object.defineProperty(root, "__searchExtensionPortEvent", {
    value: (key, kind, value) => {
      const made = ports.get(String(key));
      if (!made) return false;
      if (kind === "disconnect") ports.delete(String(key));
      root.__searchExtensionDeliver("ports." + kind + "." + key, kind === "disconnect" ? [made] : [value, made]);
      return true;
    },
  });

  // chrome.storage: each area asked of the browser, with its own onChanged.
  const area = (which) => ({
    get: shaped("storage." + which + ".get"),
    getBytesInUse: shaped("storage." + which + ".getBytesInUse"),
    getKeys: shaped("storage." + which + ".getKeys"),
    set: shaped("storage." + which + ".set"),
    remove: shaped("storage." + which + ".remove"),
    clear: shaped("storage." + which + ".clear"),
    setAccessLevel: shaped("storage." + which + ".setAccessLevel"),
    onChanged: event("storage." + which + ".onChanged"),
    QUOTA_BYTES: which === "sync" ? 102400 : 10485760,
    QUOTA_BYTES_PER_ITEM: which === "sync" ? 8192 : undefined,
    MAX_ITEMS: which === "sync" ? 512 : undefined,
    MAX_WRITE_OPERATIONS_PER_HOUR: which === "sync" ? 1800 : undefined,
    MAX_WRITE_OPERATIONS_PER_MINUTE: which === "sync" ? 120 : undefined,
  });

  const getURL = (path) => {
    const name = String(path === undefined || path === null ? "" : path);
    if (!name) return base;
    try {
      return new URL(name, base).href;
    } catch (e) {
      return base + name.replace(/^\/+/, "");
    }
  };

  const runtime = {
    id,
    lastError: undefined,
    getURL,
    getManifest: () => JSON.parse(JSON.stringify(manifest)),
    getPlatformInfo: shaped("runtime.getPlatformInfo"),
    getPackageDirectoryEntry: shaped("runtime.getPackageDirectoryEntry"),
    getContexts: shaped("runtime.getContexts"),
    sendMessage,
    sendNativeMessage: (application, message, callback) => {
      const sent = call("native.send", [application, message]);
      if (!callback) return sent;
      sent.then(
        (value) => callback(value),
        (error) => {
          chrome.runtime.lastError = { message: String((error && error.message) || error) };
          try {
            callback();
          } finally {
            delete chrome.runtime.lastError;
          }
        }
      );
      return undefined;
    },
    connect,
    connectNative: (application) => {
      const made = connect(id, { name: "native:" + application });
      return made;
    },
    reload: shaped("runtime.reload"),
    requestUpdateCheck: shaped("runtime.requestUpdateCheck"),
    openOptionsPage: shaped("runtime.openOptionsPage"),
    setUninstallURL: shaped("runtime.setUninstallURL"),
    restart: shaped("runtime.restart"),
    onMessage: event("runtime.onMessage"),
    onMessageExternal: event("runtime.onMessageExternal"),
    onConnect: event("runtime.onConnect"),
    onConnectExternal: event("runtime.onConnectExternal"),
    onInstalled: event("runtime.onInstalled"),
    onStartup: event("runtime.onStartup"),
    onSuspend: event("runtime.onSuspend"),
    onSuspendCanceled: event("runtime.onSuspendCanceled"),
    onUpdateAvailable: event("runtime.onUpdateAvailable"),
    onUserScriptMessage: event("runtime.onUserScriptMessage"),
    onUserScriptConnect: event("runtime.onUserScriptConnect"),
    OnInstalledReason: { INSTALL: "install", UPDATE: "update", CHROME_UPDATE: "chrome_update", SHARED_MODULE_UPDATE: "shared_module_update" },
    PlatformOs: { MAC: "mac", WIN: "win", ANDROID: "android", CROS: "cros", LINUX: "linux", OPENBSD: "openbsd" },
    ContextType: { TAB: "TAB", POPUP: "POPUP", BACKGROUND: "BACKGROUND", OFFSCREEN_DOCUMENT: "OFFSCREEN_DOCUMENT", SIDE_PANEL: "SIDE_PANEL" },
  };

  // A service worker is run here as a page (WebKitGTK has no extension
  // workers): importScripts loads each file at once, as a worker's does.
  if (!inContent && typeof root.importScripts !== "function" && root.location &&
      root.location.pathname === "/_generated_background_page.html") {
    root.importScripts = (...urls) => {
      for (const one of urls) {
        const url = new URL(String(one), root.location.href);
        const asked = new XMLHttpRequest();
        asked.open("GET", url.href, false);
        asked.send();
        if (asked.status && asked.status !== 200) throw new Error("importScripts: " + url.href + " didn't load");
        (0, eval)(asked.responseText + "\n//# sourceURL=" + url.href);
      }
    };
  }

  // The APIs by name, each call going to the browser, each event an event
  // object. A content script gets only what Chrome gives one.
  const family = (name, calls, eventNames) => {
    const made = {};
    for (const one of calls) made[one] = shaped(name + "." + one);
    for (const one of eventNames || []) made[one] = event(name + "." + one);
    return made;
  };

  const chrome = {
    runtime,
    storage: Object.assign(
      {
        local: area("local"),
        sync: area("sync"),
        session: area("session"),
        managed: area("managed"),
        onChanged: event("storage.onChanged"),
        AccessLevel: { TRUSTED_CONTEXTS: "TRUSTED_CONTEXTS", TRUSTED_AND_UNTRUSTED_CONTEXTS: "TRUSTED_AND_UNTRUSTED_CONTEXTS" },
      },
      {}
    ),
    i18n: {
      getMessage: (name, substitutions) => {
        const given = substitutions === undefined ? [] : Array.isArray(substitutions) ? substitutions : [substitutions];
        return root.__searchExtensionMessages ? root.__searchExtensionMessages(name, given) : "";
      },
      getUILanguage: () => root.__searchExtensionLanguage || "en-US",
      getAcceptLanguages: shaped("i18n.getAcceptLanguages"),
      detectLanguage: shaped("i18n.detectLanguage"),
    },
    extension: {
      getURL,
      getBackgroundPage: () => undefined,
      getViews: () => [],
      isAllowedIncognitoAccess: shaped("extension.isAllowedIncognitoAccess"),
      isAllowedFileSchemeAccess: shaped("extension.isAllowedFileSchemeAccess"),
      inIncognitoContext: false,
      ViewType: { TAB: "tab", POPUP: "popup" },
    },
  };

  if (!inContent) {
    Object.assign(chrome, {
      tabs: family(
        "tabs",
        ["get", "getCurrent", "query", "create", "update", "remove", "reload", "duplicate", "move", "goBack", "goForward",
         "sendMessage", "connect", "captureVisibleTab", "detectLanguage", "discard", "group", "ungroup", "highlight",
         "setZoom", "getZoom", "setZoomSettings", "getZoomSettings", "insertCSS", "removeCSS", "executeScript"],
        ["onCreated", "onUpdated", "onRemoved", "onActivated", "onMoved", "onAttached", "onDetached", "onReplaced",
         "onHighlighted", "onZoomChange"]
      ),
      windows: family(
        "windows",
        ["get", "getCurrent", "getLastFocused", "getAll", "create", "update", "remove"],
        ["onCreated", "onRemoved", "onFocusChanged", "onBoundsChanged"]
      ),
      action: family(
        "action",
        ["setTitle", "getTitle", "setIcon", "setPopup", "getPopup", "setBadgeText", "getBadgeText", "setBadgeBackgroundColor",
         "getBadgeBackgroundColor", "setBadgeTextColor", "getBadgeTextColor", "enable", "disable", "isEnabled", "getUserSettings", "openPopup"],
        ["onClicked", "onUserSettingsChanged"]
      ),
      permissions: family("permissions", ["getAll", "contains", "request", "remove"], ["onAdded", "onRemoved"]),
      alarms: family("alarms", ["create", "get", "getAll", "clear", "clearAll"], ["onAlarm"]),
      scripting: family(
        "scripting",
        ["executeScript", "insertCSS", "removeCSS", "registerContentScripts", "getRegisteredContentScripts",
         "unregisterContentScripts", "updateContentScripts"],
        []
      ),
      declarativeNetRequest: family(
        "declarativeNetRequest",
        ["updateDynamicRules", "getDynamicRules", "updateSessionRules", "getSessionRules", "updateEnabledRulesets",
         "getEnabledRulesets", "getAvailableStaticRuleCount", "getMatchedRules", "isRegexSupported", "setExtensionActionOptions",
         "testMatchOutcome", "getDisabledRuleIds", "updateStaticRules"],
        ["onRuleMatchedDebug"]
      ),
      webNavigation: family(
        "webNavigation",
        ["getFrame", "getAllFrames"],
        ["onBeforeNavigate", "onCommitted", "onCompleted", "onCreatedNavigationTarget", "onDOMContentLoaded",
         "onErrorOccurred", "onHistoryStateUpdated", "onReferenceFragmentUpdated", "onTabReplaced"]
      ),
      webRequest: family(
        "webRequest",
        ["handlerBehaviorChanged"],
        ["onBeforeRequest", "onBeforeSendHeaders", "onSendHeaders", "onHeadersReceived", "onResponseStarted",
         "onBeforeRedirect", "onCompleted", "onErrorOccurred", "onAuthRequired", "onActionIgnored"]
      ),
      cookies: family("cookies", ["get", "getAll", "set", "remove", "getAllCookieStores"], ["onChanged"]),
      contextMenus: family("contextMenus", ["create", "update", "remove", "removeAll"], ["onClicked"]),
      notifications: family("notifications", ["create", "update", "clear", "getAll", "getPermissionLevel"],
        ["onClicked", "onClosed", "onButtonClicked", "onPermissionLevelChanged"]),
      idle: family("idle", ["queryState", "setDetectionInterval", "getAutoLockDelay"], ["onStateChanged"]),
      management: family("management", ["getSelf", "get", "getAll", "setEnabled", "uninstallSelf", "getPermissionWarningsById",
        "getPermissionWarningsByManifest", "createAppShortcut", "launchApp"], ["onInstalled", "onUninstalled", "onEnabled", "onDisabled"]),
      offscreen: family("offscreen", ["createDocument", "closeDocument", "hasDocument"], []),
      sidePanel: family("sidePanel", ["setOptions", "getOptions", "setPanelBehavior", "getPanelBehavior", "open"], []),
      userScripts: family("userScripts", ["register", "unregister", "update", "getScripts", "configureWorld",
        "getWorldConfigurations", "resetWorldConfiguration", "execute"], ["onUserScriptMessage"]),
      tabGroups: family("tabGroups", ["get", "query", "update", "move"], ["onCreated", "onUpdated", "onRemoved", "onMoved"]),
      commands: family("commands", ["getAll"], ["onCommand"]),
      omnibox: family("omnibox", ["setDefaultSuggestion"], ["onInputStarted", "onInputChanged", "onInputEntered", "onInputCancelled", "onDeleteSuggestion"]),
      privacy: { network: {}, services: {}, websites: {} },
      dom: { openOrClosedShadowRoot: (element) => (element && element.shadowRoot) || null },
      // The rest upstream's shim fills in on its own (bookmarks, history,
      // downloads, sessions, topSites, browsingData, search, fontSettings,
      // power, system, identity, tts, readingList, pageAction, devtools).
    });
  }

  // tabs.sendMessage and tabs.connect reach a tab's content scripts, so even
  // a content script is given them — Chrome gives it neither, and upstream's
  // shim refuses them there, so they stay out.

  // scripting.executeScript's func goes to the browser as its source text,
  // and tabs.connect opens a line as runtime.connect does.
  if (chrome.scripting) {
    const execute = chrome.scripting.executeScript;
    chrome.scripting.executeScript = function (injection, ...rest) {
      if (injection && (typeof injection.func === "function" || typeof injection.function === "function")) {
        const f = injection.func || injection.function;
        injection = Object.assign({}, injection, { func: f.toString() });
        delete injection.function;
      }
      return execute.call(this, injection, ...rest);
    };
  }
  if (chrome.tabs) {
    chrome.tabs.connect = (tabId, info) => {
      const name = (info && info.name) || "";
      const key = "c" + Math.random().toString(36).slice(2);
      const opened = call("ports.connectTab", [tabId, name, key]);
      const made = port(key, name, undefined, opened);
      opened.catch(() => {
        ports.delete(key);
        setTimeout(() => root.__searchExtensionDeliver("ports.disconnect." + key, [made]), 0);
      });
      return made;
    };
  }

  chrome.browserAction = chrome.action;
  chrome.pageAction = chrome.action;
  // A page's language and its messages, from the browser once, as
  // i18n.getMessage can't wait for an answer.
  // The table comes with this script (controller::runtime_for), so the
  // answer is there at once; Chrome's rules for placeholders and $1–$9.
  const table = typeof __searchExtensionTable === "object" && __searchExtensionTable ? __searchExtensionTable : {};
  if (!root.__searchExtensionMessages) {
    Object.defineProperty(root, "__searchExtensionMessages", {
      value: (name, substitutions) => {
        const key = String(name || "").toLowerCase();
        if (key === "@@extension_id") return id;
        if (key === "@@ui_locale") return (root.__searchExtensionLanguage || "en-US").replace("-", "_");
        if (key === "@@bidi_dir") return "ltr";
        if (key === "@@bidi_reversed_dir") return "rtl";
        if (key === "@@bidi_start_edge") return "left";
        if (key === "@@bidi_end_edge") return "right";
        const entry = table[key];
        if (!entry || typeof entry.message !== "string") return "";
        const given = substitutions.map((s) => String(s));
        const fill = (text) => text.replace(/\$(\d)/g, (_, n) => given[Number(n) - 1] ?? "");
        const holders = {};
        for (const [k, v] of Object.entries(entry.placeholders || {})) holders[k.toLowerCase()] = fill(String((v && v.content) || ""));
        return entry.message
          .replace(/\$([A-Za-z0-9_@]+)\$/g, (whole, n) => (n.toLowerCase() in holders ? holders[n.toLowerCase()] : whole))
          .replace(/\$\$/g, "\u0000")
          .replace(/\$(\d)/g, (_, n) => given[Number(n) - 1] ?? "")
          .replace(/\u0000/g, "$");
      },
    });
  }

  // `browser` is the same object, as WebKit has it; both are left
  // configurable so an extension's own polyfill can replace them (the shim
  // then keeps them from being taken away).
  for (const name of ["chrome", "browser"]) {
    try {
      Object.defineProperty(root, name, { value: chrome, configurable: true, writable: true, enumerable: false });
    } catch (e) {}
  }

  // What the browser asks of a page: its messages, its language, its
  // i18n table, all filled in before any of the extension's code runs.
  call("runtime.ready", [inContent ? "content" : "page", String(root.location && root.location.pathname)]).catch(() => {});
}
