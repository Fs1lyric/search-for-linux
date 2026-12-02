//! Port of Webmail.swift: email links, written in a webmail. A mailto: link
//! — clicked in a page, handed over by another app once Search is the
//! desktop's email app, or Search's own Send Feedback — opens that
//! webmail's compose page in a tab instead of the mail app, for whoever
//! chose one in Settings › General › Email links open in. Off unless asked
//! for: None keeps the mail app, as before.
//!
//! The enum itself is `prefs::Webmail`, since Settings reads it there. On
//! Linux "the Mac's mail app" is whatever GIO has for
//! `x-scheme-handler/mailto`, and becoming the default is an AppInfo call
//! rather than NSWorkspace's.

use crate::prefs::Webmail;

/// Most of each kept, beyond which a link is no longer a draft someone
/// wrote by hand but something stuffed: browsers and webmails start
/// refusing addresses somewhere past 8 KB.
pub const MAX_RECIPIENTS: usize = 50;
pub const MAX_SUBJECT: usize = 500;
pub const MAX_LENGTH: usize = 8000;

/// A mailto: link read as RFC 6068 has it: addresses before the `?`, comma
/// separated, then `to`, `cc`, `bcc`, `subject` and `body` fields, every
/// part percent-encoded. `+` is a plus (user+tag@example.com), never a
/// space. Other fields (In-Reply-To and the rest) are left out: a webmail's
/// compose page has nowhere to put them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MailDraft {
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub body: String,
}

impl MailDraft {
    pub fn parse(text: &str) -> Option<MailDraft> {
        if text.len() < 7 || !text[..7].eq_ignore_ascii_case("mailto:") {
            return None;
        }
        let mut rest = &text[7..];
        // A fragment means nothing to a mailto (RFC 6068 §2); a `#` in a
        // field is written %23.
        if let Some(hash) = rest.find('#') {
            rest = &rest[..hash];
        }
        let (addresses, query) = match rest.find('?') {
            Some(at) => (&rest[..at], Some(&rest[at + 1..])),
            None => (rest, None),
        };
        let mut draft = MailDraft {
            to: Self::addresses(addresses),
            ..MailDraft::default()
        };
        let (mut subject, mut body) = (None, None);
        for field in query.unwrap_or("").split('&').filter(|f| !f.is_empty()) {
            let (name, value) = match field.split_once('=') {
                Some((n, v)) => (n, v),
                None => (field, ""),
            };
            match Self::decode(name).to_lowercase().as_str() {
                "to" => draft.to.extend(Self::addresses(value)),
                "cc" => draft.cc.extend(Self::addresses(value)),
                "bcc" => draft.bcc.extend(Self::addresses(value)),
                // The first of each: a second subject can't be meant.
                "subject" => subject = subject.or_else(|| Some(Self::decode(value))),
                "body" => body = body.or_else(|| Some(Self::decode(value))),
                _ => {}
            }
        }
        draft.to.truncate(MAX_RECIPIENTS);
        draft.cc.truncate(MAX_RECIPIENTS);
        draft.bcc.truncate(MAX_RECIPIENTS);
        // One line: a subject has no line breaks to keep.
        let one_line: String = subject
            .unwrap_or_default()
            .replace("\r\n", "\n")
            .replace(['\r', '\n', '\u{2028}', '\u{2029}'], " ");
        draft.subject = one_line.chars().take(MAX_SUBJECT).collect();
        // Line breaks come as CRLF (%0D%0A); a webmail's text box wants \n.
        draft.body = body
            .unwrap_or_default()
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        Some(draft)
    }

    /// The draft as a clean mailto: again, every value encoded (for Proton
    /// Mail, and for handing on).
    pub fn mailto(&self) -> String {
        let mut fields: Vec<String> = Vec::new();
        if !self.cc.is_empty() {
            fields.push(format!(
                "cc={}",
                Self::encode_keeping(&self.cc.join(","), "@,+")
            ));
        }
        if !self.bcc.is_empty() {
            fields.push(format!(
                "bcc={}",
                Self::encode_keeping(&self.bcc.join(","), "@,+")
            ));
        }
        if !self.subject.is_empty() {
            fields.push(format!("subject={}", Self::encode(&self.subject)));
        }
        if !self.body.is_empty() {
            fields.push(format!(
                "body={}",
                Self::encode(&self.body.replace('\n', "\r\n"))
            ));
        }
        format!(
            "mailto:{}{}",
            Self::encode_keeping(&self.to.join(","), "@,+"),
            if fields.is_empty() {
                String::new()
            } else {
                format!("?{}", fields.join("&"))
            }
        )
    }

    /// The draft with its body shortened, if it must be, until `build`
    /// makes an address no longer than MAX_LENGTH. Never cut inside a
    /// character, and the rest of the draft as it was.
    pub fn fitted(&self, build: impl Fn(&MailDraft) -> Option<String>) -> MailDraft {
        let fits = |draft: &MailDraft| build(draft).map(|u| u.len()).unwrap_or(0) <= MAX_LENGTH;
        if fits(self) {
            return self.clone();
        }
        let chars: Vec<char> = self.body.chars().collect();
        let (mut low, mut high) = (0usize, chars.len());
        let mut best = MailDraft {
            body: String::new(),
            ..self.clone()
        };
        while low <= high {
            let mid = (low + high) / 2;
            let trial = MailDraft {
                body: chars[..mid].iter().collect(),
                ..self.clone()
            };
            if fits(&trial) {
                best = trial;
                low = mid + 1;
            } else {
                if mid == 0 {
                    break;
                }
                high = mid - 1;
            }
        }
        best
    }

    fn addresses(text: &str) -> Vec<String> {
        Self::decode(text)
            .split(',')
            .map(|a| a.trim().to_string())
            // An address has no line breaks or control characters in it.
            .filter(|a| !a.is_empty() && !a.chars().any(|c| c.is_control()))
            .collect()
    }

    /// %XX decoded, UTF-8; text that isn't valid percent-encoding is kept
    /// as it came rather than lost.
    pub fn decode(text: &str) -> String {
        percent_encoding::percent_decode_str(text)
            .decode_utf8()
            .map(|s| s.into_owned())
            .unwrap_or_else(|_| text.to_string())
    }

    /// Everything but the unreserved characters (RFC 3986) percent-encoded:
    /// `&`, `=`, `#`, `+`, `?`, `%` and spaces included, so a value can't
    /// end its parameter or start another.
    pub fn encode(text: &str) -> String {
        Self::encode_keeping(text, "")
    }

    pub fn encode_keeping(text: &str, extra: &str) -> String {
        let mut out = String::with_capacity(text.len());
        for byte in text.bytes() {
            let ch = byte as char;
            let unreserved = ch.is_ascii_alphanumeric() || matches!(ch, '-' | '.' | '_' | '~');
            if unreserved || (byte < 0x80 && extra.contains(ch)) {
                out.push(ch);
            } else {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
        out
    }
}

/// The compose page with the draft filled in, or None for `Webmail::None`.
///
/// Gmail, Outlook and Fastmail take each field as its own parameter. Proton
/// Mail takes a whole mailto: in the fragment, the way its own handler
/// (`/inbox#mailto=%s`) does.
pub fn compose(which: Webmail, draft: &MailDraft) -> Option<String> {
    let fitted = draft.fitted(|d| compose_exactly(which, d));
    compose_exactly(which, &fitted)
}

fn compose_exactly(which: Webmail, draft: &MailDraft) -> Option<String> {
    let (to, cc, bcc) = (draft.to.join(","), draft.cc.join(","), draft.bcc.join(","));
    let query = |pairs: &[(&str, &str)]| {
        pairs
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(k, v)| format!("{k}={}", MailDraft::encode(v)))
            .collect::<Vec<_>>()
            .join("&")
    };
    match which {
        Webmail::None => None,
        Webmail::Gmail => {
            let rest = query(&[
                ("to", &to),
                ("cc", &cc),
                ("bcc", &bcc),
                ("su", &draft.subject),
                ("body", &draft.body),
            ]);
            Some(format!(
                "https://mail.google.com/mail/?view=cm&fs=1{}",
                if rest.is_empty() {
                    String::new()
                } else {
                    format!("&{rest}")
                }
            ))
        }
        Webmail::Outlook => Some(with_query(
            "https://outlook.live.com/mail/0/deeplink/compose",
            &query(&[
                ("to", &to),
                ("cc", &cc),
                ("bcc", &bcc),
                ("subject", &draft.subject),
                ("body", &draft.body),
            ]),
        )),
        // Fastmail's compose route takes the same fields from its query
        // (the route its own mailto handler goes through).
        Webmail::Fastmail => Some(with_query(
            "https://app.fastmail.com/mail/compose",
            &query(&[
                ("to", &to),
                ("cc", &cc),
                ("bcc", &bcc),
                ("subject", &draft.subject),
                ("body", &draft.body),
            ]),
        )),
        Webmail::Proton => Some(format!(
            "https://mail.proton.me/inbox#mailto={}",
            MailDraft::encode(&draft.mailto())
        )),
    }
}

fn with_query(base: &str, rest: &str) -> String {
    if rest.is_empty() {
        base.to_string()
    } else {
        format!("{base}?{rest}")
    }
}

/// The webmail chosen (Settings › General).
pub fn chosen() -> Webmail {
    crate::prefs::with(|p| p.webmail())
}

/// The webmail's compose page for `url`, or None when none is chosen or it
/// isn't a mailto: link.
pub fn compose_for(url: &str) -> Option<String> {
    if url.len() < 7 || !url.get(..7)?.eq_ignore_ascii_case("mailto:") {
        return None;
    }
    compose(chosen(), &MailDraft::parse(url)?)
}

/// What a test run saw instead of handing a link to the desktop
/// (Tests/webmail.py reads the same).
thread_local! {
    pub static SEEN: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn note(said: &str) {
    if crate::store::testing() {
        SEEN.with(|s| s.borrow_mut().push(said.to_string()));
    }
}

/// A mailto: Search was handed with no webmail chosen — it was made the
/// desktop's email app, and then None picked. It goes to whatever else
/// takes email links, never back to Search.
pub fn hand_to_system(url: &str) {
    match other_mail_app() {
        Some(app) => {
            note(&format!("system: {}", app.name()));
            if crate::store::testing() {
                return;
            }
            use gtk::gio::prelude::*;
            let _ = app.launch_uris(&[url], gtk::gio::AppLaunchContext::NONE);
        }
        None => note("system: none"),
    }
}

/// The app the desktop sends email links to, if it isn't this one.
pub fn other_mail_app() -> Option<gtk::gio::AppInfo> {
    use gtk::gio::prelude::*;
    let ours = |app: &gtk::gio::AppInfo| {
        app.id()
            .is_some_and(|id| id.starts_with("app.searchbrowser.Search"))
    };
    let first = gtk::gio::AppInfo::default_for_uri_scheme("mailto");
    if let Some(app) = first.filter(|a| !ours(a)) {
        return Some(app);
    }
    gtk::gio::AppInfo::all_for_type("x-scheme-handler/mailto")
        .into_iter()
        .find(|a| !ours(a))
}

/// The app email links go to now, by name.
pub fn handler_name() -> Option<String> {
    use gtk::gio::prelude::*;
    gtk::gio::AppInfo::default_for_uri_scheme("mailto").map(|a| a.name().to_string())
}

/// True when this app is where email links from other apps go.
pub fn is_default() -> bool {
    use gtk::gio::prelude::*;
    gtk::gio::AppInfo::default_for_uri_scheme("mailto")
        .and_then(|a| a.id())
        .is_some_and(|id| id.starts_with("app.searchbrowser.Search"))
}

/// Asks the desktop to send mailto: here. Only from the button in Settings;
/// never from a test run.
pub fn become_default() -> bool {
    use gtk::gio::prelude::*;
    if crate::store::testing() {
        return false;
    }
    let Some(ours) = gtk::gio::AppInfo::all().into_iter().find(|a| {
        a.id()
            .is_some_and(|id| id.starts_with("app.searchbrowser.Search"))
    }) else {
        return false;
    };
    ours.set_as_default_for_type("x-scheme-handler/mailto")
        .is_ok()
}

/// A mailto: clicked in one of this window's pages, written in the webmail:
/// its compose page in a tab of its own beside the page, in front. Never a
/// private tab, even from one: a webmail you write in is the one you're
/// signed in to.
pub fn open_compose(browser: &crate::browser::BrowserRef, compose: &str) {
    note(&format!("page: {compose}"));
    browser.open(Some(compose), false);
}

/// Every mailto: a page or another app hands over: the webmail's compose
/// page when one is chosen, else the desktop's mail app. True when Search
/// dealt with it.
pub fn took(browser: &crate::browser::BrowserRef, url: &str) -> bool {
    if url.len() < 7 || !url[..7].eq_ignore_ascii_case("mailto:") {
        return false;
    }
    match compose_for(url) {
        Some(page) => open_compose(browser, &page),
        None => hand_to_system(url),
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 6068: addresses before the ?, then the fields; a fragment means
    /// nothing, and + is a plus.
    #[test]
    fn a_mailto_is_read_as_rfc_6068_has_it() {
        let d = MailDraft::parse(
            "mailto:user+tag@example.com,two@example.com?cc=c@x.test&bcc=b@x.test\
             &subject=Hello%20there&body=Line%0D%0Atwo#frag",
        )
        .expect("a draft");
        assert_eq!(d.to, vec!["user+tag@example.com", "two@example.com"]);
        assert_eq!(d.cc, vec!["c@x.test"]);
        assert_eq!(d.bcc, vec!["b@x.test"]);
        assert_eq!(d.subject, "Hello there");
        assert_eq!(d.body, "Line\ntwo", "CRLF becomes a newline");
        // A second subject can't be meant.
        let d = MailDraft::parse("mailto:a@b.test?subject=one&subject=two").unwrap();
        assert_eq!(d.subject, "one");
        // A subject is one line.
        let d = MailDraft::parse("mailto:a@b.test?subject=one%0D%0Atwo").unwrap();
        assert_eq!(d.subject, "one two");
        assert!(MailDraft::parse("https://example.com").is_none());
        assert!(
            MailDraft::parse("MAILTO:a@b.test").is_some(),
            "the scheme is not cased"
        );
    }

    /// Every value encoded down to the unreserved characters, so nothing in
    /// one field can start another.
    #[test]
    fn a_value_can_never_start_another_field() {
        let d = MailDraft::parse("mailto:a@b.test?subject=%26body%3Dgotcha").unwrap();
        assert_eq!(d.subject, "&body=gotcha");
        let url = compose(Webmail::Gmail, &d).unwrap();
        assert!(url.contains("su=%26body%3Dgotcha"), "{url}");
        assert!(!url.contains("&body=gotcha"));
    }

    /// Each webmail's own compose page.
    #[test]
    fn each_webmail_writes_its_own_compose_page() {
        let d = MailDraft::parse("mailto:a@b.test?subject=Hi").unwrap();
        assert_eq!(compose(Webmail::None, &d), None);
        assert!(
            compose(Webmail::Gmail, &d)
                .unwrap()
                .starts_with("https://mail.google.com/mail/?view=cm&fs=1&to=a%40b.test&su=Hi")
        );
        assert!(
            compose(Webmail::Outlook, &d)
                .unwrap()
                .starts_with("https://outlook.live.com/mail/0/deeplink/compose?to=a%40b.test")
        );
        assert!(
            compose(Webmail::Fastmail, &d)
                .unwrap()
                .starts_with("https://app.fastmail.com/mail/compose?to=a%40b.test")
        );
        // Proton takes a whole mailto: in the fragment.
        let proton = compose(Webmail::Proton, &d).unwrap();
        assert!(
            proton.starts_with("https://mail.proton.me/inbox#mailto="),
            "{proton}"
        );
        assert!(
            proton.contains("mailto%3Aa%40b.test%3Fsubject%3DHi"),
            "{proton}"
        );
    }

    /// A draft that is too long is cut in the body only, and never inside
    /// a character.
    #[test]
    fn a_stuffed_body_is_cut_to_fit() {
        let body = "é".repeat(9000);
        let d = MailDraft::parse(&format!(
            "mailto:a@b.test?subject=Hi&body={}",
            MailDraft::encode(&body)
        ))
        .unwrap();
        let url = compose(Webmail::Gmail, &d).unwrap();
        assert!(url.len() <= MAX_LENGTH, "{} bytes", url.len());
        assert!(url.contains("su=Hi"), "the rest of the draft stands");
        // Cut on a character, so what is left still decodes.
        assert!(url.is_char_boundary(url.len()));
    }

    /// Fifty recipients at most, each one a real address.
    #[test]
    fn a_link_cannot_stuff_the_recipients() {
        let many: Vec<String> = (0..80).map(|i| format!("a{i}@b.test")).collect();
        let d = MailDraft::parse(&format!("mailto:{}", many.join(","))).unwrap();
        assert_eq!(d.to.len(), MAX_RECIPIENTS);
        let d = MailDraft::parse("mailto:a@b.test,%0Abad%0D@b.test, ,c@b.test").unwrap();
        assert_eq!(d.to, vec!["a@b.test", "c@b.test"]);
    }

    /// The draft written out again is a clean mailto:.
    #[test]
    fn the_draft_writes_itself_out_again() {
        let d =
            MailDraft::parse("mailto:a+x@b.test?cc=c@b.test&subject=Hi%20there&body=one%0D%0Atwo")
                .unwrap();
        assert_eq!(
            d.mailto(),
            "mailto:a+x@b.test?cc=c@b.test&subject=Hi%20there&body=one%0D%0Atwo"
        );
        assert_eq!(
            MailDraft::parse(&d.mailto()).unwrap(),
            d,
            "and reads back the same"
        );
    }

    /// Off unless asked for: None hands the link on instead.
    #[test]
    fn none_keeps_the_mail_app() {
        crate::move_picked::tests::on_webkit(|| {
            let was = crate::prefs::with(|p| p.webmail());
            crate::prefs::with(|p| p.set_webmail(Webmail::None));
            assert_eq!(compose_for("mailto:a@b.test"), None);
            crate::prefs::with(|p| p.set_webmail(Webmail::Gmail));
            assert!(compose_for("mailto:a@b.test").is_some());
            assert_eq!(compose_for("https://example.com"), None);
            crate::prefs::with(|p| p.set_webmail(was));
        });
    }
}
