//! Port of AdWalls.swift: ad-blocker walls, part of Shield.
//!
//! Some sites test whether their ads got through and, when Shield stopped
//! them, put a wall over the page or send it elsewhere. On the few sites
//! listed here, and only while Shield is on and not paused for the site, a
//! small script in the page's world makes the test come out as it would
//! without a blocker, while the ads stay blocked:
//!
//! - a request the site sends to an ad server only to see whether it fails is
//!   answered in the page with an empty 200 before it leaves; nothing is sent;
//! - `googletag` gets the `getVersion` a loaded gpt.js would give it, and
//!   `adsbygoogle` exists, as an empty queue. Nothing in either runs an ad.
//!
//! What each site tests, read from its own scripts upstream (29 Nov 2026):
//! youmath.it sends three GETs to casalemedia.com's and rubiconproject.com's
//! bidding endpoints and leaves for its adblocker page when all fail;
//! chimica-online.it checks googletag.getVersion and adsbygoogle. The script
//! carries no handler, no message and no Search name.

pub struct Site {
    /// Registrable names; their subdomains are covered too.
    pub hosts: Vec<String>,
    /// Requests answered with an empty 200 in the page: whole-URL prefixes.
    pub answered: Vec<String>,
    /// googletag.getVersion and adsbygoogle, as the blocked scripts would
    /// have left them.
    pub google: bool,
}

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

pub fn sites() -> Vec<Site> {
    vec![
        Site {
            hosts: strings(&["youmath.it"]),
            answered: strings(&[
                "https://htlb.casalemedia.com/openrtb/pbjs",
                "https://fastlane.rubiconproject.com/a/api/fastlane.json",
                "https://eus.rubiconproject.com/usync.html",
            ]),
            google: true,
        },
        Site { hosts: strings(&["chimica-online.it"]), answered: vec![], google: true },
    ]
}

/// Test runs can make a local host one of the listed sites, with every
/// neutraliser of the first entry (`test.adWallHosts`).
pub fn sites_this_run() -> Vec<Site> {
    let mut sites = sites();
    if crate::store::testing() {
        let extra = crate::store::settings().strings("test.adWallHosts");
        if !extra.is_empty() {
            let answered = sites[0].answered.clone();
            sites.push(Site { hosts: extra, answered, google: true });
        }
    }
    sites
}

pub fn site(host: Option<&str>) -> Option<Site> {
    let host = host?.to_lowercase();
    sites_this_run()
        .into_iter()
        .find(|s| s.hosts.iter().any(|h| host == *h || host.ends_with(&format!(".{h}"))))
}

/// The script for the next document of a tab on `host`: none while Shield
/// is off or paused there, or for a site not listed.
pub fn scripts(host: Option<&str>) -> Vec<webkit6::UserScript> {
    if !crate::shield::enabled() || crate::shield::is_paused(host) {
        return vec![];
    }
    let Some(site) = site(host) else { return vec![] };
    vec![webkit6::UserScript::new(
        &page(&site),
        webkit6::UserContentInjectedFrames::TopFrame,
        webkit6::UserScriptInjectionTime::Start,
        &[],
        &[],
    )]
}

/// In the page's own world, before any of its scripts.
pub fn page(site: &Site) -> String {
    PAGE.replace("{{hosts}}", &serde_json::to_string(&site.hosts).unwrap_or_else(|_| "[]".into()))
        .replace("{{answered}}", &serde_json::to_string(&site.answered).unwrap_or_else(|_| "[]".into()))
        .replace("{{google}}", if site.google { "true" } else { "false" })
}

const PAGE: &str = r#"(function () {
  'use strict';
  var hosts = {{hosts}}, here = location.hostname;
  if (!hosts.some(function (h) { return here === h || here.slice(-h.length - 1) === '.' + h; })) return;
  var apply = Reflect.apply, define = Object.defineProperty;
  var answered = {{answered}};
  function tested(u) {
    try {
      var url = String(new URL(u, location.href));
      return answered.some(function (a) { return url.indexOf(a) === 0; });
    } catch (e) { return false; }
  }
  if (answered.length) {
    try {
      var fetch = window.fetch;
      if (typeof fetch === 'function') {
        window.fetch = ({ fetch(input, init) {
          var u = typeof input === 'string' || input instanceof URL ? input : input && input.url;
          if (u && tested(u)) return Promise.resolve(new Response('', { status: 200, statusText: 'OK' }));
          return apply(fetch, this, arguments);
        } }).fetch;
      }
    } catch (e) {}
    try {
      var X = XMLHttpRequest.prototype, open = X.open, send = X.send, asked = new WeakMap();
      X.open = ({ open(method, u) {
        if (tested(u)) asked.set(this, String(new URL(u, location.href))); else asked.delete(this);
        return apply(open, this, arguments);
      } }).open;
      X.send = ({ send() {
        var u = asked.get(this);
        if (!u) return apply(send, this, arguments);
        var request = this;
        define(request, 'readyState', { value: 4 });
        define(request, 'status', { value: 200 });
        define(request, 'statusText', { value: 'OK' });
        define(request, 'responseText', { value: '' });
        define(request, 'response', { value: '' });
        define(request, 'responseURL', { value: u });
        setTimeout(function () {
          request.dispatchEvent(new Event('readystatechange'));
          request.dispatchEvent(new ProgressEvent('load'));
          request.dispatchEvent(new ProgressEvent('loadend'));
        }, 0);
      } }).send;
    } catch (e) {}
  }
  if ({{google}}) {
    // googletag as gpt.js leaves it, whoever sets it and when.
    try {
      if (!Object.prototype.hasOwnProperty.call(window, 'googletag')) {
        var tag;
        var version = ({ getVersion() { return ''; } }).getVersion;
        var fill = function (v) {
          try { if (v && typeof v === 'object' && typeof v.getVersion !== 'function') v.getVersion = version; } catch (e) {}
          return v;
        };
        define(window, 'googletag', {
          get: function () { return tag; },
          set: function (v) { tag = fill(v); },
          enumerable: true, configurable: true
        });
      }
    } catch (e) {}
    // adsbygoogle as an empty queue: pushed to, never read.
    try { if (window.adsbygoogle === undefined) window.adsbygoogle = []; } catch (e) {}
  }
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_sites_get_nothing() {
        assert!(site(Some("example.com")).is_none());
        assert!(site(Some("notyoumath.it")).is_none());
        assert!(site(None).is_none());
        assert!(site(Some("youmath.it")).is_some());
        assert!(site(Some("www.youmath.it")).is_some());
        // The script itself checks the frame it runs in, too.
        let p = page(&sites()[0]);
        assert!(p.contains("here.slice(-h.length - 1) === '.' + h"));
    }

    #[test]
    fn the_script_names_nothing_of_search() {
        for site in sites() {
            let source = page(&site);
            assert!(!source.contains("{{"));
            for word in ["eval", "Function(", "webkit", "postMessage"] {
                assert!(!source.contains(word), "{word}");
            }
        }
    }

    #[test]
    fn answered_requests_are_only_the_tests_and_every_one_is_an_ad_server_shield_blocks() {
        let filters: Vec<regex::Regex> = ["casalemedia.com", "rubiconproject.com"]
            .iter()
            .map(|d| regex::Regex::new(&crate::shield::network_filter(d)).unwrap())
            .collect();
        for site in sites() {
            for url in &site.answered {
                assert!(url.starts_with("https://"), "{url}");
                assert!(filters.iter().any(|f| f.is_match(url)), "{url} is answered only because Shield blocks it");
            }
        }
    }
}
