//! Port of Privacy.swift: the privacy signal (Global Privacy Control), click
//! IDs taken off links (link decoration filtering) and HTTPS first — each the
//! WebKit feature Safari uses, by its WebKitGTK feature identifier.

/// Private tabs always send the signal and filter click IDs.
pub fn apply(settings: &webkit6::Settings, shy: bool) {
    let (gpc, ids, https) = crate::prefs::with(|p| {
        (
            p.sends_privacy_signal(),
            p.removes_click_ids(),
            p.tries_https_first(),
        )
    });
    feature(settings, "GlobalPrivacyControl", gpc || shy);
    feature(settings, "FilterLinkDecorationByDefault", ids || shy);
    feature(settings, "HTTPSByDefault", https);
}

fn feature(settings: &webkit6::Settings, id: &str, on: bool) {
    let Some(list) = webkit6::Settings::all_features() else {
        return;
    };
    for i in 0..list.length() {
        if let Some(f) = list.get(i) {
            if f.identifier().as_deref() == Some(id) {
                settings.set_feature_enabled(&f, on);
                return;
            }
        }
    }
}

/// Hosts where https would only fail: this computer, the local network, a
/// name with no dot.
pub fn local(url: &str) -> bool {
    let Some(host) = url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_lowercase()))
    else {
        return true;
    };
    if host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".test")
        || host.ends_with(".local")
    {
        return true;
    }
    if host.contains(':')
        || host.chars().all(|c| c.is_ascii_digit() || c == '.')
        || host.starts_with('[')
    {
        return true;
    }
    !host.contains('.')
}

#[cfg(test)]
mod tests {
    #[test]
    fn local_hosts() {
        for u in [
            "http://localhost:3000",
            "http://printer.local",
            "http://192.168.1.2",
            "http://intranet",
            "http://app.test",
        ] {
            assert!(super::local(u), "{u}");
        }
        assert!(!super::local("http://example.com"));
    }
}
