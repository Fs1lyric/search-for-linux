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
    /// What the site card's Site Permissions rows call it.
    pub fn title(self) -> &'static str {
        match self {
            Kind::Camera => "Camera",
            Kind::Microphone => "Microphone",
            Kind::CameraAndMicrophone => "Camera and Microphone",
            Kind::Location => "Location",
            Kind::Notifications => "Notifications",
        }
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

/// What the site card's Site Permissions rows say a site was told
/// (upstream's `CaptureChoices.Choice`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Ask,
    Allow,
    Refuse,
    /// Kept under both spellings of the origin, and they disagree: the card
    /// says so and asks you to pick one.
    Different,
}

impl Choice {
    pub fn title(self) -> &'static str {
        match self {
            Choice::Ask => "Ask",
            Choice::Allow => "Allow",
            Choice::Refuse => "Refuse",
            Choice::Different => "Saved two ways",
        }
    }
}

/// What a site was told for one kind, as the card draws it.
pub fn choice(kind: Kind, origin: &str) -> Choice {
    let s = crate::store::settings();
    let answers: Vec<bool> = keys(kind, origin)
        .iter()
        .filter_map(|k| s.object(k).and_then(|v| v.as_bool()))
        .collect();
    match (answers.contains(&true), answers.contains(&false)) {
        (true, true) => Choice::Different,
        (true, false) => Choice::Allow,
        (false, true) => Choice::Refuse,
        (false, false) => Choice::Ask,
    }
}

/// Settings › Privacy › Forget choices: every site's camera, microphone,
/// location and notification answer taken back, and the sites whose videos
/// were kept out of the floating window with them
/// (Browser.forgetCaptureChoices).
pub fn forget_all() -> usize {
    let s = crate::store::settings();
    let gone: Vec<String> = s
        .keys()
        .into_iter()
        .filter(|k| k.starts_with("capture.") || k.starts_with("nofloat."))
        .collect();
    for k in &gone {
        s.remove(k);
    }
    gone.len()
}

/// A row of the card's Site Permissions: Ask takes the answer back, Allow
/// and Refuse write it under every spelling (upstream's
/// `Browser.setSitePermission`).
pub fn set_site_permission(allowed: Option<bool>, kind: Kind, origin: &str) {
    match allowed {
        Some(allowed) => remember(kind, origin, allowed),
        None => forget(kind, origin),
    }
}

/// Every key this kind is kept under for this site, taken back.
pub fn forget(kind: Kind, origin: &str) {
    let s = crate::store::settings();
    for k in keys(kind, origin) {
        s.remove(&k);
    }
    if kind == Kind::CameraAndMicrophone {
        forget(Kind::Camera, origin);
        forget(Kind::Microphone, origin);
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

/// A framed site asking for its own cookies on the page it is framed in:
/// Safari's question, in fewer words — a yes lets the framed site know you
/// were on this one (CaptureQuestion's "cookies" wording).
pub fn cookies_question(host: &str, under: &str) -> String {
    format!(
        "{host} wants to use its cookies and website data on {under}, \
         which also lets it see you were there"
    )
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
    fn what_a_site_was_told() {
        let origin = "https://choice.example";
        assert_eq!(choice(Kind::Location, origin), Choice::Ask);
        set_site_permission(Some(true), Kind::Location, origin);
        assert_eq!(choice(Kind::Location, origin), Choice::Allow);
        set_site_permission(Some(false), Kind::Location, origin);
        assert_eq!(choice(Kind::Location, origin), Choice::Refuse);
        set_site_permission(None, Kind::Location, origin);
        assert_eq!(choice(Kind::Location, origin), Choice::Ask);
    }

    #[test]
    fn a_site_saved_two_ways_says_so() {
        // Camera is kept under both spellings of a standard-port origin;
        // one written by hand the other way round disagrees.
        let origin = "https://two.example";
        let both = keys(Kind::Camera, origin);
        assert_eq!(both.len(), 2);
        crate::store::settings().set(&both[0], true);
        crate::store::settings().set(&both[1], false);
        assert_eq!(choice(Kind::Camera, origin), Choice::Different);
        // Picking one to keep clears both and writes it afresh.
        set_site_permission(Some(true), Kind::Camera, origin);
        assert_eq!(choice(Kind::Camera, origin), Choice::Allow);
        forget(Kind::Camera, origin);
    }

    #[test]
    fn every_choice_has_words() {
        for c in [
            Choice::Ask,
            Choice::Allow,
            Choice::Refuse,
            Choice::Different,
        ] {
            assert!(!c.title().is_empty());
        }
    }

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

    #[test]
    fn a_framed_site_asking_for_its_cookies_says_what_a_yes_means() {
        let said = cookies_question("ads.example", "news.example");
        assert!(said.starts_with("ads.example wants to use its cookies"));
        assert!(said.contains("on news.example"));
        assert!(
            said.contains("see you were there"),
            "a yes also lets it know you were on this page"
        );
    }

    // Forgetting takes back *every* site's answer, so it must not run beside
    // the other tests that keep one: the webkit thread serialises them
    // (see move_picked::tests::on_webkit).
    #[test]
    fn forget_choices_takes_back_every_site_answer_and_leaves_the_rest() {
        crate::move_picked::tests::on_webkit(|| {
            forget_choices();
        });
    }

    fn forget_choices() {
        let s = crate::store::settings();
        remember(Kind::Camera, "https://one.example", true);
        remember(Kind::Notifications, "https://two.example", false);
        crate::float::grounded::set(true, "three.example");
        let other = format!("kept.{}", crate::ids::uuid());
        s.set(&other, "1");
        assert!(forget_all() >= 3);
        assert_eq!(choice(Kind::Camera, "https://one.example"), Choice::Ask);
        assert_eq!(
            choice(Kind::Notifications, "https://two.example"),
            Choice::Ask
        );
        assert!(!crate::float::grounded::holds("three.example"));
        assert!(
            s.object(&other).is_some(),
            "nothing else in settings is touched"
        );
        s.remove(&other);
    }
}
