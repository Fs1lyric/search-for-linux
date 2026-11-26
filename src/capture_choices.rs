//! Port of CaptureChoices.swift and the permission half of PageQuestions:
//! what a site may use — camera, microphone, location, notifications — asked
//! once and remembered per site under upstream's keys
//! (`capture.<origin>|<kind>`, true for allowed, false for refused).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Camera,
    Microphone,
    CameraAndMicrophone,
    Location,
    Notifications,
}

impl Kind {
    /// WKMediaCaptureType's raw values (0 camera, 1 microphone, 2 both), as
    /// upstream's keys carry them.
    pub fn suffix(self) -> &'static str {
        match self {
            Kind::Camera => "0",
            Kind::Microphone => "1",
            Kind::CameraAndMicrophone => "2",
            Kind::Location => "location",
            Kind::Notifications => "notifications",
        }
    }
    pub fn media(self) -> bool {
        matches!(
            self,
            Kind::Camera | Kind::Microphone | Kind::CameraAndMicrophone
        )
    }
    pub fn wants(self) -> &'static str {
        match self {
            Kind::Camera => "camera",
            Kind::Microphone => "microphone",
            Kind::CameraAndMicrophone => "camera and microphone",
            Kind::Location => "location",
            Kind::Notifications => "notifications",
        }
    }
}

/// The keys a choice is kept under: for media on the standard port, with and
/// without it, so either spelling of the origin finds it.
pub fn keys(kind: Kind, origin: &str) -> Vec<String> {
    let original = format!("capture.{origin}|{}", kind.suffix());
    let Ok(u) = url::Url::parse(origin) else {
        return vec![original];
    };
    if !kind.media() || !matches!(u.scheme(), "http" | "https") {
        return vec![original];
    }
    let standard = if u.scheme() == "https" { 443 } else { 80 };
    if u.port().is_some_and(|p| p != standard) {
        return vec![original];
    }
    let host = u.host_str().unwrap_or("");
    vec![
        format!("capture.{}://{host}|{}", u.scheme(), kind.suffix()),
        format!(
            "capture.{}://{host}:{standard}|{}",
            u.scheme(),
            kind.suffix()
        ),
    ]
}

pub fn decision(kind: Kind, origin: &str) -> Option<bool> {
    let s = crate::store::settings();
    let answers: Vec<bool> = keys(kind, origin)
        .iter()
        .filter_map(|k| s.object(k).and_then(|v| v.as_bool()))
        .collect();
    if answers.contains(&false) {
        return Some(false);
    }
    answers.contains(&true).then_some(true)
}

pub fn remember(kind: Kind, origin: &str, allowed: bool) {
    let s = crate::store::settings();
    for k in keys(kind, origin) {
        s.set(&k, allowed);
    }
    if kind == Kind::CameraAndMicrophone {
        remember(Kind::Camera, origin, allowed);
        remember(Kind::Microphone, origin, allowed);
    }
}

/// What the question says (PageQuestions' words).
pub fn question(host: &str, wants: &str, screen: bool) -> String {
    if screen {
        return format!("{host} wants to share your screen");
    }
    match wants {
        "location" => format!("{host} wants to know your location"),
        "notifications" => format!("{host} wants to send you notifications"),
        w => format!("{host} wants to use your {w}"),
    }
}

/// The site's origin as the keys spell it: scheme://host[:port].
pub fn origin(url: &str) -> String {
    let Ok(u) = url::Url::parse(url) else {
        return url.to_string();
    };
    let host = u.host_str().unwrap_or("");
    match u.port() {
        Some(p) => format!("{}://{host}:{p}", u.scheme()),
        None => format!("{}://{host}", u.scheme()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_cover_both_spellings() {
        assert_eq!(
            keys(Kind::Camera, "https://meet.example.com"),
            vec![
                "capture.https://meet.example.com|0",
                "capture.https://meet.example.com:443|0"
            ]
        );
        assert_eq!(
            keys(Kind::Camera, "https://a.com:8443"),
            vec!["capture.https://a.com:8443|0"]
        );
        assert_eq!(
            keys(Kind::Notifications, "https://a.com"),
            vec!["capture.https://a.com|notifications"]
        );
    }

    #[test]
    fn remembered_and_refusal_wins() {
        let o = format!("https://{}.example", crate::ids::uuid().to_lowercase());
        assert_eq!(decision(Kind::Microphone, &o), None);
        remember(Kind::CameraAndMicrophone, &o, true);
        assert_eq!(decision(Kind::Camera, &o), Some(true));
        crate::store::settings().set(&keys(Kind::Camera, &o)[1], false);
        assert_eq!(decision(Kind::Camera, &o), Some(false));
        assert_eq!(
            question("meet.example.com", "camera and microphone", false),
            "meet.example.com wants to use your camera and microphone"
        );
    }
}
