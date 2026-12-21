//! Port of YouTubeAds.swift: YouTube's ads taken out of what the page reads,
//! and the few that get through skipped. The scripts are upstream's own
//! (assets/js/YouTubeAds.*.js, copied by upstream-map/js_extract.py).

use serde_json::{Value, json};

pub const HOSTS: [&str; 6] = [
    "youtube.com",
    "www.youtube.com",
    "m.youtube.com",
    "music.youtube.com",
    "youtube-nocookie.com",
    "www.youtube-nocookie.com",
];

pub const PATHS: [&str; 6] = [
    "/api/stats/ads",
    "/pagead/",
    "/ptracking",
    "/get_midroll_info",
    "/youtubei/v1/player/ad_break",
    "/pcs/activeview",
];

pub const STAND_IN_PATTERN: &str = r"/^https?:\/\/(?:googleads\.g\.doubleclick\.net\/pagead\/id|(?:[^\/]+\.)?youtube\.com(?:\/api\/stats\/ads|\/pagead\/|\/ptracking|\/api\/stats\/qoe\?.*adformat=))/";

const PAGE: &str = include_str!("../assets/js/YouTubeAds.page.js");
const SKIPPER: &str = include_str!("../assets/js/YouTubeAds.skipper.js");
const MENUS: &str = include_str!("../assets/js/YouTubeAds.menus.js");
const AMBIENT: &str = include_str!("../assets/js/YouTubeAds.ambient.js");

/// Whether the player is asked for a video with no ad schedule (#2028):
/// on unless `shield.youtubeAsk` says otherwise.
pub fn asks() -> bool {
    crate::store::settings()
        .object("shield.youtubeAsk")
        .and_then(|v| v.as_bool())
        .unwrap_or(true)
}

/// The protobuf fields the player request is given to ask for no ads.
pub const ASK_PARAMS: &str = "oAEBogYBLg";

/// The sponsored tiles and banners in YouTube's own pages (idea 1460).
pub const TILES: [&str; 21] = [
    "ytd-rich-item-renderer:has(> #content > ytd-ad-slot-renderer)",
    "ytd-rich-item-renderer:has(ytd-ad-slot-renderer)",
    "ytd-rich-section-renderer:has(> #content > ytd-statement-banner-renderer)",
    "ytd-ad-slot-renderer",
    "ytd-in-feed-ad-layout-renderer",
    "ytd-display-ad-renderer",
    "ytd-promoted-sparkles-web-renderer",
    "ytd-promoted-video-renderer",
    "ytd-compact-promoted-video-renderer",
    "ytd-search-pyv-renderer",
    "ytd-banner-promo-renderer",
    "ytd-statement-banner-renderer",
    "ytd-video-masthead-ad-v3-renderer",
    "#masthead-ad",
    "ytd-companion-slot-renderer",
    "ytd-action-companion-ad-renderer",
    "ytd-player-legacy-desktop-watch-ads-renderer",
    // m.youtube.com's names for the same.
    "ytm-rich-item-renderer:has(> ad-slot-renderer)",
    "ad-slot-renderer",
    "ytm-promoted-sparkles-web-renderer",
    "ytm-companion-ad-renderer",
];

/// Where the tiles are hidden: YouTube's sites, and in test runs the local
/// stand-ins (`test.youtubeHosts`).
pub fn sites() -> Vec<String> {
    let mut sites = vec!["*youtube.com".to_string()];
    if crate::store::testing() {
        sites.extend(
            crate::store::settings()
                .strings("test.youtubeHosts")
                .into_iter()
                .map(|h| format!("*{h}")),
        );
    }
    sites
}

pub fn hosts_this_run() -> Vec<String> {
    let mut h: Vec<String> = HOSTS.iter().map(|s| s.to_string()).collect();
    if crate::store::testing() {
        h.extend(crate::store::settings().strings("test.youtubeHosts"));
    }
    h
}

pub fn host_list(hosts: &[String]) -> String {
    serde_json::to_string(hosts).unwrap_or_else(|_| "[]".into())
}

pub fn filter(path: &str) -> String {
    format!(
        r"^https?://([^/]+\.)?youtube\.com{}",
        path.replace('.', r"\.")
    )
}

/// The page-world script (strips ad fields from what YouTube parses, and
/// asks the player for a video with no ad schedule unless `asks` is off).
pub fn page(hosts: &[String], asks: bool) -> String {
    let ask = if asks { format!("'{ASK_PARAMS}'") } else { "null".into() };
    PAGE.replace("{{hostList(hosts)}}", &host_list(hosts))
        .replace("{{standInPattern}}", STAND_IN_PATTERN)
        .replace("{{askLiteral}}", &ask)
}

/// YouTube's settings menu scrolled to its end handed the rest of the wheel
/// to the page (idea 1492): its panel says overscroll-behavior: contain, on
/// YouTube's own hosts, Shield on or off. Adopted by the document, as Hide
/// Elements' sheets are, so YouTube's style-src can't refuse it.
pub const MENUS_CSS: &str =
    ".ytp-settings-menu .ytp-panel, .ytp-settings-menu .ytp-panel-menu { overscroll-behavior: contain; }";

pub fn menus(hosts: &[String]) -> String {
    MENUS
        .replace("{{YouTubeAds.hostList(YouTubeAds.hostsThisRun)}}", &host_list(hosts))
        .replace("{{Veiling.sheets}}", crate::curtain::SHEETS)
        .replace("{{css}}", MENUS_CSS)
}

/// Search's own scripts on YouTube, Shield on or off: the menu's stop, and
/// the PREF the page sees told to Search for Shorts' Ambient choice.
pub fn own_scripts() -> Vec<webkit6::UserScript> {
    let hosts = hosts_this_run();
    vec![
        webkit6::UserScript::for_world(
            &menus(&hosts),
            webkit6::UserContentInjectedFrames::AllFrames,
            webkit6::UserScriptInjectionTime::Start,
            crate::web::WORLD,
            &[],
            &[],
        ),
        webkit6::UserScript::for_world(
            &ambient(&hosts),
            webkit6::UserContentInjectedFrames::TopFrame,
            webkit6::UserScriptInjectionTime::Start,
            crate::web::WORLD,
            &[],
            &[],
        ),
    ]
}

/// YouTubeAmbient: YouTube's Shorts menu shows the watch page's Ambient mode
/// choice, but the Shorts player reads its own flags in PREF and can default
/// to on (#1868). Those flags are seeded from an explicit watch-page choice,
/// until Shorts has one of its own, in the cookie store rather than by the
/// page (a cookie set from script lasts 7 days at most).
pub const AMBIENT_NAME: &str = "searchYouTubeAmbient";

pub fn ambient(hosts: &[String]) -> String {
    AMBIENT
        .replace("{{YouTubeAds.hostList(YouTubeAds.hostsThisRun)}}", &host_list(hosts))
        .replace("{{name}}", AMBIENT_NAME)
}

/// PREF's value with the Shorts flags seeded from the watch-page choice, or
/// none when there is no watch-page choice or Shorts has one already.
pub fn with_shorts_choice(pref: &str) -> Option<String> {
    let mut keys: Vec<String> = pref.split('&').map(str::to_string).collect();
    let index = keys.iter().position(|k| k.starts_with("f7="))?;
    let hex = &keys[index][3..];
    if hex.is_empty() || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let flags = u32::from_str_radix(hex, 16).ok()?;
    let (watch_on, watch_chosen, shorts_on, shorts_chosen) = (0x10u32, 0x40u32, 0x8000u32, 0x10000u32);
    if flags & watch_chosen == 0 || flags & shorts_chosen != 0 {
        return None;
    }
    let updated = (flags & !shorts_on) | shorts_chosen | if flags & watch_on != 0 { shorts_on } else { 0 };
    keys[index] = format!("f7={updated:x}");
    Some(keys.join("&"))
}

/// The PREF to store for a page on `host`: the domain cookie over a
/// host-only one, with only f7 changed and the rest kept.
pub fn ambient_update(cookies: &[soup::Cookie], host: &str) -> Option<soup::Cookie> {
    // soup's getters take the cookie mutably: each is read from a copy.
    let read = |c: &soup::Cookie| {
        let mut c = c.clone();
        (c.name().map(|n| n.to_string()), c.domain().map(|d| d.to_string()), c.value().map(|v| v.to_string()))
    };
    let prefs: Vec<(&soup::Cookie, String, String)> = cookies
        .iter()
        .filter_map(|c| {
            let (name, domain, value) = read(c);
            let domain = domain.unwrap_or_default();
            let bare = domain.strip_prefix('.').unwrap_or(&domain);
            (name.as_deref() == Some("PREF") && (host == bare || host.ends_with(&format!(".{bare}"))))
                .then(|| (c, domain.clone(), value.unwrap_or_default()))
        })
        .collect();
    let (pref, _, value) = prefs.iter().find(|(_, d, _)| d.starts_with('.')).or(prefs.first())?;
    let value = with_shorts_choice(value)?;
    let mut copy = (*pref).clone();
    copy.set_value(&value);
    Some(copy)
}

/// The page's message: the PREF values it sees. Main frame of YouTube only,
/// never youtube-nocookie.com, which keeps no preferences.
pub fn install_ambient(
    content: &webkit6::UserContentManager,
    view: impl Fn() -> Option<webkit6::WebView> + 'static,
) {
    use webkit6::prelude::*;
    content.register_script_message_handler(AMBIENT_NAME, Some(crate::web::WORLD));
    content.connect_script_message_received(Some(AMBIENT_NAME), move |_, value| {
        let Ok(values) = serde_json::from_str::<Vec<String>>(&value.to_json(0).unwrap_or_default()) else {
            return;
        };
        if !values.iter().any(|v| with_shorts_choice(v).is_some()) {
            return;
        }
        let Some(view) = view() else { return };
        let Some(host) = view
            .uri()
            .and_then(|u| url::Url::parse(&u).ok())
            .and_then(|u| u.host_str().map(str::to_string))
        else {
            return;
        };
        if !hosts_this_run().contains(&host) || host.ends_with("youtube-nocookie.com") {
            return;
        }
        let Some(jar) = view.network_session().and_then(|n| n.cookie_manager()) else { return };
        let address = format!("https://{host}/");
        let j = jar.clone();
        jar.cookies(&address, gtk::gio::Cancellable::NONE, move |r| {
            let Ok(cookies) = r else { return };
            if let Some(pref) = ambient_update(&cookies, &host) {
                j.add_cookie(&pref, gtk::gio::Cancellable::NONE, |_| {});
            }
        });
    });
}

/// Search's own-world script (skips an ad that still plays).
pub fn skipper(hosts: &[String]) -> String {
    SKIPPER.replace("{{hostList(hosts)}}", &host_list(hosts))
}

/// The scripts for a page, unless the shield is off there.
pub fn scripts(site: Option<&str>) -> Vec<webkit6::UserScript> {
    if !crate::shield::enabled() || crate::shield::is_paused(site) {
        return vec![];
    }
    let hosts = hosts_this_run();
    vec![
        webkit6::UserScript::new(
            &page(&hosts, asks()),
            webkit6::UserContentInjectedFrames::AllFrames,
            webkit6::UserScriptInjectionTime::Start,
            &[],
            &[],
        ),
        webkit6::UserScript::for_world(
            &skipper(&hosts),
            webkit6::UserContentInjectedFrames::AllFrames,
            webkit6::UserScriptInjectionTime::Start,
            crate::web::WORLD,
            &[],
            &[],
        ),
    ]
}

pub fn rules() -> Vec<Value> {
    let mut rules: Vec<Value> = PATHS
        .iter()
        .map(|p| json!({"trigger": {"url-filter": filter(p)}, "action": {"type": "block"}}))
        .collect();
    rules.push(json!({"trigger": {"url-filter": r"^https?://([^/]+\.)?youtube\.com/api/stats/qoe\?.*adformat="}, "action": {"type": "block"}}));
    let youtube = ["*youtube.com", "*youtube-nocookie.com"];
    for f in [
        r"^https?://([^/]+\.)?google\.com/pagead/",
        r"^https?://imasdk\.googleapis\.com/",
    ] {
        rules.push(json!({"trigger": {"url-filter": f, "if-domain": youtube}, "action": {"type": "block"}}));
    }
    // YouTube's own blocker test, a one-line script that sets
    // google_ad_status: let through in YouTube's own frames, including
    // embedded players on third-party sites (if-domain only checks the main
    // frame's host, #1752). The host alone: no user name or password before
    // it, and only a port after it.
    let frames = [
        r"^https?://([^/:@?#]+\.)?youtube\.com(:[0-9]+)?/",
        r"^https?://([^/:@?#]+\.)?youtube-nocookie\.com(:[0-9]+)?/",
    ];
    rules.push(json!({"trigger": {"url-filter": r"^https?://static\.doubleclick\.net/instream/ad_status\.js", "if-frame-url": frames}, "action": {"type": "ignore-previous-rules"}}));
    // The sponsored tiles and banners in YouTube's own pages.
    rules.push(json!({"trigger": {"url-filter": ".*", "if-domain": sites()}, "action": {"type": "css-display-none", "selector": TILES.join(", ")}}));
    rules
}

#[cfg(test)]
mod tests {
    use super::*;

    use webkit6::javascriptcore;

    #[test]
    fn scripts_are_filled_in() {
        let h = vec!["youtube.com".to_string()];
        let p = page(&h, true);
        assert!(!p.contains("{{"), "every hole filled");
        assert!(p.contains(r#"["youtube.com"]"#));
        assert!(p.contains(&format!("var ask = '{ASK_PARAMS}'")));
        assert!(page(&h, false).contains("var ask = null"));
        assert!(!skipper(&h).contains("{{"));
        assert!(!menus(&h).contains("{{") && menus(&h).contains("overscroll-behavior: contain"));
        assert!(!ambient(&h).contains("{{") && ambient(&h).contains("messageHandlers.searchYouTubeAmbient"));
        assert_eq!(
            filter("/pagead/"),
            r"^https?://([^/]+\.)?youtube\.com/pagead/"
        );
        assert_eq!(rules().len(), 11);
    }

    fn rule_filters(kind: &str) -> Vec<regex::Regex> {
        rules()
            .iter()
            .filter(|r| r["action"]["type"] == kind)
            .filter_map(|r| r["trigger"]["url-filter"].as_str().map(|f| regex::Regex::new(f).unwrap()))
            .collect()
    }

    #[test]
    fn rules_block_ad_paths_and_never_the_video() {
        let p = rule_filters("block");
        let blocked = |url: &str| p.iter().any(|r| r.is_match(url));
        for url in [
            "https://www.youtube.com/api/stats/ads?ver=2",
            "https://www.youtube.com/pagead/adview?x",
            "https://www.youtube.com/ptracking?pltype=adhost",
            "https://www.youtube.com/get_midroll_info?ei=1",
            "https://www.youtube.com/youtubei/v1/player/ad_break?key=1",
            "https://www.youtube.com/pcs/activeview?x",
            "https://s.youtube.com/api/stats/qoe?event=streamingstats&adformat=15_2",
            "https://www.google.com/pagead/lvz?x",
            "https://imasdk.googleapis.com/js/sdkloader/ima3.js",
        ] {
            assert!(blocked(url), "{url}");
        }
        for url in [
            "https://rr1---sn-abc.googlevideo.com/videoplayback?expire=1&itag=18",
            "https://www.youtube.com/youtubei/v1/player?key=1",
            "https://www.youtube.com/youtubei/v1/next?key=1",
            "https://www.youtube.com/api/stats/watchtime?x",
            "https://www.youtube.com/api/stats/playback?x",
            "https://s.youtube.com/api/stats/qoe?event=streamingstats&fmt=18",
            "https://www.youtube.com/watch?v=pagead",
            "https://i.ytimg.com/vi/x/hqdefault.jpg",
            "https://example.com/api/stats/ads",
            "https://notyoutube.com/pagead/x",
        ] {
            assert!(!blocked(url), "{url}");
        }
    }

    #[test]
    fn sponsored_tiles_are_hidden_only_on_you_tube() {
        let r = rules();
        let hiding: Vec<&Value> = r.iter().filter(|r| r["action"]["type"] == "css-display-none").collect();
        assert_eq!(hiding.len(), 1);
        let sites = hiding[0]["trigger"]["if-domain"].as_array().unwrap();
        assert!(sites.iter().any(|s| s == "*youtube.com"));
        let selector = hiding[0]["action"]["selector"].as_str().unwrap();
        assert!(selector.contains("ytd-rich-item-renderer:has(> #content > ytd-ad-slot-renderer)"));
        // A regular tile is never hidden by its name alone.
        for part in selector.split(", ").filter(|p| p.starts_with("ytd-rich-item-renderer")) {
            assert!(part.contains(":has("), "{part}");
        }
    }

    #[test]
    fn ad_status_exception_matches_you_tube_frames_including_embeds() {
        let r = rules();
        let rule = r.iter().find(|r| r["action"]["type"] == "ignore-previous-rules").unwrap();
        let trigger = &rule["trigger"];
        assert_eq!(trigger["url-filter"], r"^https?://static\.doubleclick\.net/instream/ad_status\.js");
        assert!(trigger.get("if-domain").is_none(), "if-domain checks the main frame and misses embedded players (#1752)");
        let frames: Vec<regex::Regex> = trigger["if-frame-url"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| regex::Regex::new(p.as_str().unwrap()).unwrap())
            .collect();
        let frame = |url: &str| frames.iter().any(|r| r.is_match(url));
        for url in [
            "https://www.youtube.com/watch?v=iNSki_etMhI",
            "https://youtube.com/watch?v=iNSki_etMhI",
            "https://m.youtube.com/watch?v=iNSki_etMhI",
            "https://www.youtube.com/embed/iNSki_etMhI",
            "https://www.youtube-nocookie.com/embed/iNSki_etMhI",
            "https://youtube-nocookie.com/embed/iNSki_etMhI",
            "https://www.youtube.com:443/embed/iNSki_etMhI",
        ] {
            assert!(frame(url), "{url}");
        }
        for url in [
            "https://channel.panasonic.com/contents/24168",
            "https://channel.panasonic.com/?url=https://www.youtube.com/embed/iNSki_etMhI",
            "https://notyoutube.com/embed/iNSki_etMhI",
            "https://youtube.com.example.com/embed/iNSki_etMhI",
            "https://youtube-nocookie.com.example.com/embed/iNSki_etMhI",
            "https://youtube.com:x@example.com/embed/iNSki_etMhI",
            "https://www.youtube.com:1@example.com/embed/iNSki_etMhI",
            "https://youtube-nocookie.com:x@example.com/embed/iNSki_etMhI",
            "https://youtube.com.example.com:443/embed/iNSki_etMhI",
            "https://example.com/?.youtube.com/embed/iNSki_etMhI",
            "https://example.com/#.youtube.com/",
            "https://example.com/youtube.com/embed/iNSki_etMhI",
        ] {
            assert!(!frame(url), "{url}");
        }
    }

    // MARK: Shorts' Ambient choice (YouTubeAmbientTests)

    #[test]
    fn ambient_copies_the_watch_choice_and_keeps_the_rest() {
        assert_eq!(
            with_shorts_choice("tz=UTC&f6=400&f7=140&f4=8&f5=10").as_deref(),
            Some("tz=UTC&f6=400&f7=10140&f4=8&f5=10")
        );
        assert_eq!(with_shorts_choice("f7=8140").as_deref(), Some("f7=10140"));
        assert_eq!(with_shorts_choice("f7=150").as_deref(), Some("f7=18150"));
        for flags in ["10140", "18140", "10150"] {
            assert_eq!(with_shorts_choice(&format!("f7={flags}")), None, "{flags}");
        }
        for pref in ["f7=100", "f7=110", "tz=UTC&f6=400", "f7=140junk", "f7=+140", "f7=", ""] {
            assert_eq!(with_shorts_choice(pref), None, "{pref}");
        }
    }

    #[test]
    fn ambient_picks_the_domain_cookie_and_changes_only_f7() {
        let host_only = soup::Cookie::new("PREF", "f7=150", "www.youtube.com", "/", 400 * 86400);
        let mut domain = soup::Cookie::new("PREF", "tz=UTC&f7=140", ".youtube.com", "/", 400 * 86400);
        domain.set_secure(true);
        let other = soup::Cookie::new("PREF", "f7=140", ".example.com", "/", 400 * 86400);
        let mut got = ambient_update(&[host_only, domain, other.clone()], "www.youtube.com").unwrap();
        assert_eq!(got.domain().as_deref(), Some(".youtube.com"));
        assert_eq!(got.value().as_deref(), Some("tz=UTC&f7=10140"));
        assert!(got.is_secure());
        assert!(ambient_update(&[other], "www.youtube.com").is_none());
    }

    // MARK: The player asked for a video with no ad schedule (#2028),
    // upstream's page script run in JavaScriptCore over its stand-in window.

    const CONTEXT: &str = r##"var window = this;
var location = { hostname: "{{host}}" };
function Response(text) { this.text_ = text; }
Response.prototype.json = function () { var t = this.text_; return Promise.resolve().then(function () { return JSON.parse.call(JSON, t); }); };
var nativeParse = JSON.parse;
"##;
    const ASKING: &str = r##"function URL(u, base) {
  var s = String(u), at = s.indexOf('://');
  if (at < 0) { this.hostname = String(base).split('/')[2]; this.pathname = s.split('?')[0]; return; }
  var rest = s.slice(at + 3), slash = rest.indexOf('/');
  this.hostname = slash < 0 ? rest : rest.slice(0, slash);
  this.pathname = slash < 0 ? '/' : rest.slice(slash).split('?')[0];
}
var B = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
window.btoa = function (s) {
  var out = '';
  for (var i = 0; i < s.length; i += 3) {
    var a = s.charCodeAt(i), b = s.charCodeAt(i + 1), c = s.charCodeAt(i + 2);
    out += B[a >> 2] + B[((a & 3) << 4) | (isNaN(b) ? 0 : b >> 4)]
      + (isNaN(b) ? '=' : B[((b & 15) << 2) | (isNaN(c) ? 0 : c >> 6)]) + (isNaN(c) ? '=' : B[c & 63]);
  }
  return out;
};
window.atob = function (s) {
  var out = '', bits = 0, n = 0;
  for (var i = 0; i < s.length && s[i] !== '='; i++) {
    var v = B.indexOf(s[i]); if (v < 0) throw new Error('bad');
    bits = (bits << 6) | v; n += 6;
    if (n >= 8) { n -= 8; out += String.fromCharCode((bits >> n) & 255); }
  }
  return out;
};
location.href = 'https://www.youtube.com/watch?v=a';
var sent = [], answers = [];
function reply(status, playability) {
  var text = JSON.stringify({ responseContext: {}, playabilityStatus: { status: playability } });
  return { status: status, ok: status >= 200 && status < 300, text_: text,
           clone: function () { var t = this.text_; return { text: function () { return Promise.resolve(t); } }; } };
}
window.fetch = function (input, init) {
  sent.push({ url: input, body: init && init.body, method: init && init.method, signal: init && init.signal });
  return Promise.resolve(answers.length ? answers.shift() : reply(200, 'OK'));
};
var got;
function ask(body) { got = undefined; window.fetch('/youtubei/v1/player?prettyPrint=false', { method: 'POST', body: body, signal: 's' }).then(function (r) { got = r; }); }
function request(client, id, params) {
  var o = { context: { client: { clientName: client, clientVersion: '2.2' }, user: { lockedSafetyMode: false } },
    videoId: id, racyCheckOk: true,
    playbackContext: { contentPlaybackContext: { referer: 'https://www.youtube.com/watch?v=a', html5Preference: 'HTML5_PREF_WANTS' } } };
  if (params !== undefined) o.params = params;
  return JSON.stringify(o);
}
"##;

    fn asking(asks: bool) -> javascriptcore::Context {
        let c = javascriptcore::Context::new();
        c.evaluate(&CONTEXT.replace("{{host}}", "www.youtube.com"));
        c.evaluate(ASKING);
        let hosts: Vec<String> = HOSTS.iter().map(|s| s.to_string()).collect();
        c.evaluate(&page(&hosts, asks));
        assert!(c.exception().is_none(), "{:?}", c.exception().map(|e| e.message()));
        c
    }

    fn run(c: &javascriptcore::Context, js: &str) -> String {
        let v = c.evaluate(js).map(|v| v.to_str().to_string()).unwrap_or_default();
        assert!(c.exception().is_none(), "{js}: {:?}", c.exception().map(|e| e.message()));
        v
    }

    #[test]
    fn player_request_asks_for_the_video_with_no_ads() {
        let c = asking(true);
        run(&c, "ask(request('WEB', 'v1'));");
        assert_eq!(run(&c, "sent.length"), "1");
        run(&c, "var body = JSON.parse(sent[0].body);");
        assert_eq!(run(&c, "body.params"), ASK_PARAMS);
        assert_eq!(run(&c, "body.playbackContext.contentPlaybackContext.referer"), "https://www.youtube.com/watch?v=a#reloadxhr");
        assert_eq!(
            run(&c, "body.videoId + ',' + body.context.client.clientName + ',' + body.racyCheckOk + ',' + body.playbackContext.contentPlaybackContext.html5Preference"),
            "v1,WEB,true,HTML5_PREF_WANTS"
        );
        assert_eq!(run(&c, "sent[0].method + ',' + sent[0].signal"), "POST,s", "init's other fields kept");
        assert_eq!(run(&c, "got.status"), "200");
        // Not the website's player, or not the player's path: as it came.
        run(&c, "var music = request('WEB_REMIX', 'm'), embed = request('WEB_EMBEDDED_PLAYER', 'e'), next = request('WEB', 'n');
fetch('https://music.youtube.com/youtubei/v1/player', { method: 'POST', body: music });
fetch('/youtubei/v1/player', { method: 'POST', body: embed });
fetch('/youtubei/v1/next', { method: 'POST', body: next });
fetch('https://example.com/youtubei/v1/player', { method: 'POST', body: next });");
        assert_eq!(run(&c, "sent.length"), "5");
        assert_eq!(
            run(&c, "sent.slice(1).map(function (r) { return r.body === music ? 'm' : r.body === embed ? 'e' : r.body === next ? 'n' : '?'; }).sort().join('')"),
            "emnn"
        );
    }

    /// A clip's, a Short's or a preview's own params are kept: the ask's
    /// protobuf fields are appended to them, in the same alphabet.
    #[test]
    fn own_params_kept_with_the_ask_appended() {
        let c = asking(true);
        run(&c, "ask(request('WEB', 'clip', '8gEDYWJj'));");
        assert_eq!(run(&c, "JSON.parse(sent[0].body).params"), "8gEDYWJjoAEBogYBLg");
        run(&c, "ask(request('WEB', 'p', '8gEBYQ=='));");
        assert_eq!(run(&c, "JSON.parse(sent[1].body).params"), "8gEBYaABAaIGAS4=");
        run(&c, "ask(request('MWEB', 'u', '-_8B'));");
        assert_eq!(run(&c, "JSON.parse(sent[2].body).params"), "-_8BoAEBogYBLg");
        // Params that aren't base64: the request goes as it came.
        run(&c, "var odd = request('WEB', 'o', '%%%'); ask(odd);");
        assert_eq!(run(&c, "sent[3].body === odd"), "true");
    }

    /// Not OK for this video: that request is sent again as it came and its
    /// answer is the page's; the next is asked again.
    #[test]
    fn unplayable_answer_resends_that_request_as_it_came() {
        let c = asking(true);
        run(&c, "answers = [reply(200, 'LOGIN_REQUIRED'), reply(200, 'LOGIN_REQUIRED')]; var gated = request('WEB', 'g'); ask(gated);");
        assert_eq!(run(&c, "sent.length"), "2");
        assert_eq!(run(&c, "JSON.parse(sent[0].body).params"), ASK_PARAMS);
        assert_eq!(run(&c, "sent[1].body === gated"), "true");
        assert_eq!(run(&c, "JSON.parse(got.text_).playabilityStatus.status"), "LOGIN_REQUIRED");
        run(&c, "ask(request('WEB', 'v'));");
        assert_eq!(run(&c, "JSON.parse(sent[2].body).params"), ASK_PARAMS, "per request, not per page");
        assert_eq!(run(&c, "sent.length"), "3");
    }

    /// An HTTP 4xx: sent again as it came, and asked the ordinary way from
    /// then on in the page.
    #[test]
    fn client_error_resends_and_stops_asking() {
        let c = asking(true);
        run(&c, "answers = [reply(400, 'OK')]; var first = request('WEB', 'x'); ask(first);");
        assert_eq!(run(&c, "sent.length"), "2");
        assert_eq!(run(&c, "sent[1].body === first && got.status === 200"), "true");
        run(&c, "var later = request('WEB', 'y'); ask(later);");
        assert_eq!(run(&c, "sent[2].body === later"), "true");
    }

    #[test]
    fn asking_turned_off_sends_the_request_as_it_came() {
        let c = asking(false);
        run(&c, "var plain = request('WEB', 'v3'); ask(plain);");
        assert_eq!(run(&c, "sent[0].body === plain"), "true");
    }
}
