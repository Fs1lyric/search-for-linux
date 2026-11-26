//! Port of CleanLink.swift: Copy Clean Link, an address without the tracking
//! in it — and never a signed link's signature.

use std::collections::HashSet;

pub const TRACKING: [&str; 15] = [
    "fbclid", "gclid", "dclid", "gbraid", "wbraid", "msclkid", "yclid", "twclid", "ttclid",
    "mc_eid", "igshid", "igsh", "_hsenc", "_hsmi", "mkt_tok",
];
pub const TRACKING_ON: [(&str, &[&str]); 1] = [("si", &["youtube.com", "youtu.be", "spotify.com"])];
pub const SIGNATURES: [&str; 4] = ["x-amz-signature", "x-goog-signature", "signature", "sig"];

pub fn tracks(name: &str, host: &str) -> bool {
    if name.starts_with("utm_") || TRACKING.contains(&name) {
        return true;
    }
    TRACKING_ON
        .iter()
        .find(|(n, _)| *n == name)
        .is_some_and(|(_, sites)| {
            sites
                .iter()
                .any(|s| host == *s || host.ends_with(&format!(".{s}")))
        })
}

pub fn clean(url: &str) -> String {
    let Ok(u) = url::Url::parse(url) else {
        return url.to_string();
    };
    if !matches!(u.scheme(), "http" | "https") {
        return url.to_string();
    }
    let Some(query) = u.query().filter(|q| !q.is_empty()) else {
        return url.to_string();
    };
    let host = u.host_str().unwrap_or("").to_lowercase();
    let pieces: Vec<&str> = query.split('&').collect();
    let names: Vec<String> = pieces
        .iter()
        .map(|p| {
            let raw = p.split('=').next().unwrap_or("").replace('+', " ");
            percent_encoding::percent_decode_str(&raw)
                .decode_utf8_lossy()
                .to_lowercase()
        })
        .collect();
    let sigs: HashSet<&str> = SIGNATURES.into_iter().collect();
    if names.iter().any(|n| sigs.contains(n.as_str())) {
        return url.to_string();
    }
    let kept: Vec<&str> = pieces
        .iter()
        .zip(&names)
        .filter(|(_, n)| !tracks(n, &host))
        .map(|(p, _)| *p)
        .collect();
    if kept.len() == pieces.len() {
        return url.to_string();
    }
    let qstart = url.find('?').unwrap_or(url.len());
    let after = &url[qstart + 1..];
    let frag = after.find('#').map(|i| &after[i..]).unwrap_or("");
    let base = &url[..qstart];
    if kept.is_empty() {
        format!("{base}{frag}")
    } else {
        format!("{base}?{}{frag}", kept.join("&"))
    }
}

#[cfg(test)]
mod tests {
    use super::clean;

    #[test]
    fn tracking_comes_off_and_nothing_else() {
        assert_eq!(
            clean("https://a.com/x?utm_source=n&id=4&fbclid=Z#top"),
            "https://a.com/x?id=4#top"
        );
        assert_eq!(clean("https://a.com/x?utm_source=n"), "https://a.com/x");
        assert_eq!(
            clean("https://youtu.be/abc?si=XYZ&t=4"),
            "https://youtu.be/abc?t=4"
        );
        assert_eq!(
            clean("https://example.com/?si=keep"),
            "https://example.com/?si=keep"
        );
        assert_eq!(
            clean("https://s3.aws/x?utm_x=1&X-Amz-Signature=abc"),
            "https://s3.aws/x?utm_x=1&X-Amz-Signature=abc"
        );
        assert_eq!(clean("mailto:a@b.c?utm_x=1"), "mailto:a@b.c?utm_x=1");
    }
}
