//! Port of SoundCloudAds.swift: SoundCloud's ads, which Shield's third-party
//! list never reached (idea 1669).
//!
//! The audio ads between tracks come from SoundCloud's own API: the player asks
//! api-v2.soundcloud.com/audio-ads before a monetized track. Blocked, the
//! request fails and the player takes its no-ad path: the track plays at once.
//! The banners are boxes around slots Shield already empties; the box goes, on
//! SoundCloud alone. Aditude's and AdsWizz's scripts are blocked from
//! SoundCloud's pages only: podcast players elsewhere fetch through AdsWizz.

use serde_json::{Value, json};

pub fn sites() -> Vec<String> {
    let mut sites = vec!["*soundcloud.com".to_string()];
    if crate::store::testing() {
        sites.extend(
            crate::store::settings()
                .strings("test.soundcloudHosts")
                .into_iter()
                .map(|h| format!("*{h}")),
        );
    }
    sites
}

/// The audio ads endpoint, and nothing else of the API.
pub const AUDIO_ADS: &str = r"^https?://api-v2\.soundcloud\.com(:[0-9]+)?/audio-ads";

/// The banner boxes SoundCloud draws around an ad slot.
pub const BOXES: [&str; 1] = [".bannerAd"];

pub fn rules() -> Vec<Value> {
    let sites = sites();
    vec![
        json!({"trigger": {"url-filter": AUDIO_ADS}, "action": {"type": "block"}}),
        json!({"trigger": {"url-filter": crate::shield::network_filter("adswizz.com"), "if-domain": sites}, "action": {"type": "block"}}),
        json!({"trigger": {"url-filter": crate::shield::network_filter("htlbid.com"), "if-domain": sites}, "action": {"type": "block"}}),
        json!({"trigger": {"url-filter": ".*", "if-domain": sites}, "action": {"type": "css-display-none", "selector": BOXES.join(", ")}}),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocks(rule: &Value) -> bool {
        rule["action"]["type"] == "block"
    }

    fn matches(filter: &str, url: &str) -> bool {
        regex::Regex::new(filter).unwrap().is_match(url)
    }

    #[test]
    fn audio_ads_are_blocked_everywhere_and_nothing_else_of_the_api() {
        let r = rules();
        let rule = r
            .iter()
            .find(|r| blocks(r) && r["trigger"].get("if-domain").is_none())
            .unwrap();
        let filter = rule["trigger"]["url-filter"].as_str().unwrap();
        for url in [
            "https://api-v2.soundcloud.com/audio-ads?client_id=x&track_urn=soundcloud%3Atracks%3A1",
            "https://api-v2.soundcloud.com/audio-ads",
        ] {
            assert!(matches(filter, url), "{url}");
        }
        for url in [
            "https://api-v2.soundcloud.com/tracks/123/streams?client_id=x",
            "https://api-v2.soundcloud.com/media/soundcloud:tracks:1/abc/stream/hls",
            "https://cf-hls-media.sndcdn.com/media/0/30000/abc.m4s",
            "https://api-v2.soundcloud.com/stream?promoted_playlist=true",
            "https://api-v2.soundcloud.com/me/play-history",
            "https://api-v2.soundcloud.com/search?q=audio-ads",
            "https://example.com/audio-ads",
            "https://api-v2.soundcloud.com.evil.test/audio-ads",
            "https://api.soundcloud.com/audio-ads",
        ] {
            assert!(!matches(filter, url), "{url}");
        }
    }

    #[test]
    fn ads_wizz_and_banner_boxes_only_on_sound_cloud() {
        let r = rules();
        let scoped: Vec<&Value> = r.iter().filter(|r| r["trigger"].get("if-domain").is_some()).collect();
        assert_eq!(scoped.len(), 3);
        for rule in &scoped {
            assert_eq!(rule["trigger"]["if-domain"], json!(["*soundcloud.com"]));
        }
        let filters: Vec<&str> = scoped
            .iter()
            .filter(|r| blocks(r))
            .filter_map(|r| r["trigger"]["url-filter"].as_str())
            .collect();
        let blocked = |url: &str| filters.iter().any(|f| matches(f, url));
        for url in [
            "https://synchrobox.adswizz.com/register2.php",
            "https://cdn.adswizz.com/adswizz/js/SynchroClient2.js",
            "https://htlbid.com/v3/soundcloud.com/htlbid.js",
        ] {
            assert!(blocked(url), "{url}");
        }
        for url in [
            "https://notadswizz.com/x",
            "https://a-v2.sndcdn.com/assets/0-f09975a1.js",
            "https://api-v2.soundcloud.com/tracks/1/streams",
        ] {
            assert!(!blocked(url), "{url}");
        }
        let hiding = scoped.iter().find(|r| !blocks(r)).unwrap();
        assert_eq!(hiding["action"]["selector"], ".bannerAd");
    }
}
