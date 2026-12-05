//! Port of ClientCertificates.swift: a site that asks who you are with a
//! certificate rather than a password — a company's sign-in, a bank's, a
//! government's. The site asks, you pick one of your identities, and nothing
//! of yours is sent unless you chose it here. A private tab asks for itself,
//! whatever was chosen elsewhere, and forgets its choice when it closes.
//!
//! Three things differ from upstream, all of them the platform:
//!
//!  - **Your identities are files, not keychain items.** macOS keeps an
//!    identity (a certificate and its key) in the keychain, and
//!    `SecItemCopyMatching` finds them. Linux has no such store: a person
//!    with a client certificate has a PKCS#12 or a PEM pair, which is what
//!    Firefox and Chrome ask them to import. So Search reads them from a
//!    folder of its own, `certificates/` under its data folder: a `.p12` or
//!    `.pfx` (with no password, or one kept in the keyring beside it), or a
//!    PEM pair named alike (`work.crt` with `work.key`), or one `.pem`
//!    holding both. The folder is read each time a site asks, so a
//!    certificate dropped in is there at once.
//!  - **The site's list of acceptable authorities is not handed over.**
//!    `WebKitAuthenticationRequest` says the scheme, the host and the port
//!    and nothing more, so `matching(issuers:)` cannot narrow the list:
//!    every identity you have is offered, which is what upstream does for a
//!    site that names no authority. An expired one is still left out.
//!  - **An identity preference is a setting, not Keychain Access.** Safari
//!    sends without asking what you set for a site yourself; here that is
//!    the `certificate.<site>` setting, naming a file in the folder, which a
//!    person can write by hand. Nothing writes it for them: what the picker
//!    chooses is kept for this launch only, as upstream's `chosen` is.
//!
//! Upstream also refuses a coding agent's tab outright. There is no agent
//! here (B14 is dropped), so that guard has nothing to guard and is left
//! out.

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use webkit6::prelude::*;

/// One of your identities, as the picker names it.
#[derive(Clone)]
pub struct Identity {
    pub certificate: gio::TlsCertificate,
    /// The file it was read from, which is how a choice names it.
    pub file: String,
    pub name: String,
    pub issuer: String,
    /// Seconds since 1970, when the certificate stops being valid.
    pub expires: Option<i64>,
}

impl Identity {
    /// What the picker's row says, as upstream's `label` reads.
    pub fn label(&self) -> String {
        label(&self.name, &self.issuer, self.expires)
    }
}

/// The row's words, apart from the files so they can be tested.
pub fn label(name: &str, issuer: &str, expires: Option<i64>) -> String {
    let mut text = name.to_string();
    if !issuer.is_empty() {
        text += &format!(" — issued by {issuer}");
    }
    if let Some(expires) = expires
        && let Some(when) = glib::DateTime::from_unix_local(expires).ok()
        && let Some(said) = when.format("%d %b %Y").ok()
    {
        text += &format!(", expires {said}");
    }
    text
}

/// Where your identities are kept, this platform's answer to the keychain.
pub fn folder() -> std::path::PathBuf {
    crate::store::file("certificates")
}

/// A name from a certificate's subject or issuer line: GnuTLS writes it as
/// a comma-separated RDN sequence (`CN=Me,O=Work,C=GB`), and upstream names
/// an identity by its common name, falling back to the organisation.
pub fn common_name(line: &str) -> String {
    // GnuTLS writes these without spaces round the `=`; a certificate
    // printed by hand may have them, so the key is trimmed too.
    let part = |key: &str| {
        line.split(',').find_map(|p| {
            let (k, v) = p.split_once('=')?;
            (k.trim() == key).then(|| v.trim().to_string())
        })
    };
    part("CN")
        .or_else(|| part("O"))
        .unwrap_or_else(|| line.trim().to_string())
}

/// The issuer's common name and the date the certificate stops being valid,
/// as upstream's `describe` reads them off a `SecCertificate`.
fn describe(cert: &gio::TlsCertificate) -> (String, String, Option<i64>) {
    let name = cert
        .subject_name()
        .map(|s| common_name(&s))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Certificate".to_string());
    let issuer = cert
        .issuer_name()
        .map(|s| common_name(&s))
        .unwrap_or_default();
    let expires = cert.not_valid_after().map(|d| d.to_unix());
    (name, issuer, expires)
}

/// Whether a file in the folder is one half of a PEM pair whose certificate
/// is read from the other half: a `.key` is never an identity on its own.
fn is_key(name: &str) -> bool {
    name.ends_with(".key")
}

/// Your identities, still valid today, newest name first as the folder
/// reads them (sorted, so the picker's order never shuffles).
///
/// Upstream narrows this to the authorities the site names; WebKitGTK hands
/// those over nowhere, so every identity is offered. An expired one is left
/// out, as upstream leaves it out.
pub fn matching() -> Vec<Identity> {
    let now = glib::DateTime::now_utc().map(|d| d.to_unix()).unwrap_or(0);
    let Ok(entries) = std::fs::read_dir(folder()) else {
        return Vec::new();
    };
    let mut files: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| !is_key(n))
        .collect();
    files.sort();
    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for file in files {
        let Some(certificate) = read(&file) else {
            continue;
        };
        let Some(pem) = certificate.property::<Option<String>>("certificate-pem") else {
            continue;
        };
        if !seen.insert(pem) {
            continue;
        }
        let (name, issuer, expires) = describe(&certificate);
        if expires.is_some_and(|e| e < now) {
            continue;
        }
        found.push(Identity {
            certificate,
            file,
            name,
            issuer,
            expires,
        });
    }
    found
}

/// One identity, read from its file: a PKCS#12, a PEM pair, or one PEM
/// holding both the certificate and its key. The password of a `.p12` is
/// looked for in the keyring beside the sign-ins, under the file's name;
/// nothing is asked for here, since a question inside a question is one the
/// site's own is waiting on.
pub fn read(file: &str) -> Option<gio::TlsCertificate> {
    let path = folder().join(file);
    let lower = file.to_lowercase();
    if lower.ends_with(".p12") || lower.ends_with(".pfx") {
        let data = std::fs::read(&path).ok()?;
        let word = pkcs12_password(file);
        return gio::TlsCertificate::from_pkcs12(&data, word.as_deref()).ok();
    }
    // A PEM pair: the key beside it, named alike.
    let stem = path.with_extension("key");
    if stem.is_file() {
        return gio::TlsCertificate::from_files(&path, &stem).ok();
    }
    // One file holding both.
    gio::TlsCertificate::from_file(&path).ok()
}

/// A `.p12`'s password, if one was put in the keyring for it.
fn pkcs12_password(file: &str) -> Option<String> {
    if crate::store::testing() {
        return None;
    }
    libsecret::password_lookup_sync(
        Some(&libsecret::Schema::new(
            "app.searchbrowser.Search.Certificate",
            libsecret::SchemaFlags::NONE,
            HashMap::from([("file", libsecret::SchemaAttributeType::String)]),
        )),
        HashMap::from([("file", file)]),
        gio::Cancellable::NONE,
    )
    .ok()
    .flatten()
    .map(|s| s.to_string())
}

/// The site, as a choice is keyed: host and port, as upstream's `site`.
pub fn site(host: &str, port: u32) -> String {
    format!("{}:{port}", host.to_lowercase())
}

/// A choice is kept against the store its tab signs in with as well as the
/// site, so a space signed in apart from the others isn't answered for with
/// what was chosen in another (upstream's `remembered`).
pub fn remembered(site: &str, store: &str) -> String {
    format!("{store} {site}")
}

/// The identity you set for this site yourself, which is sent without
/// asking: the `certificate.<site>` setting, naming a file in the folder.
/// This platform's stand-in for Keychain Access's identity preference.
pub fn preferred_file(host: &str, port: u32) -> Option<String> {
    let settings = crate::store::settings();
    for key in preferred_keys(host, port) {
        if let Some(file) = settings.string(&key)
            && folder().join(&file).is_file()
        {
            return Some(file);
        }
    }
    None
}

/// The two spellings the setting is looked for under, as upstream looks a
/// preference up by the site's URL and then by its host alone.
pub fn preferred_keys(host: &str, port: u32) -> [String; 2] {
    let bare = if port == 443 || port == 0 {
        host.to_lowercase()
    } else {
        format!("{}:{port}", host.to_lowercase())
    };
    [
        format!("certificate.https://{bare}"),
        format!("certificate.{bare}"),
    ]
}

thread_local! {
    /// The identity chosen for each site, this launch only, by file name:
    /// never a private tab's.
    static CHOSEN: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
    /// A private tab's choices: its own, and gone when it closes.
    static IN_PRIVATE: RefCell<HashMap<String, HashMap<String, String>>> =
        RefCell::new(HashMap::new());
    /// Tabs where you cancelled: nothing on that page asks again until you
    /// go somewhere yourself.
    static DECLINED: RefCell<std::collections::HashSet<String>> =
        RefCell::new(std::collections::HashSet::new());
    static ASKS: RefCell<Vec<Rc<Ask>>> = const { RefCell::new(Vec::new()) };
    /// A test run's picker: the identity at this index is chosen, or, None,
    /// the picker is cancelled. Never a window on screen.
    static ANSWER_IN_TEST: RefCell<Option<usize>> = const { RefCell::new(None) };
    /// What a test run's picker would have listed, each time it was asked.
    static ASKED_IN_TEST: RefCell<Vec<Vec<String>>> = const { RefCell::new(Vec::new()) };
}

/// For a test run: the picker answers with the identity at this index, or
/// cancels when it is None. Nothing in the suite drives the picker — it
/// wants a real challenge from a real page — so these three are here for a
/// test world run by hand, as upstream's `answerInTest` is for its bench.
pub fn answer_in_test(index: Option<usize>) {
    ANSWER_IN_TEST.with(|a| *a.borrow_mut() = index);
}

/// What a test run's picker was asked to list, each time.
pub fn asked_in_test() -> Vec<Vec<String>> {
    ASKED_IN_TEST.with(|a| a.borrow().clone())
}

pub fn forget_test_asks() {
    ASKED_IN_TEST.with(|a| a.borrow_mut().clear());
}

/// A certificate question held for one tab and one site. Every challenge
/// from that site while it is open waits on the same answer — a page opens
/// several connections at once, and each asks — and each is answered exactly
/// once, whatever happens: chosen, cancelled, or let go with its tab.
pub struct Ask {
    pub tab: String,
    pub site: String,
    waiting: RefCell<Vec<webkit6::AuthenticationRequest>>,
    /// The picker, once it is up, so a tab going away can take it down.
    window: RefCell<Option<gtk::Window>>,
}

impl Ask {
    fn new(tab: &str, site: &str, request: &webkit6::AuthenticationRequest) -> Rc<Ask> {
        Rc::new(Ask {
            tab: tab.to_string(),
            site: site.to_string(),
            waiting: RefCell::new(vec![request.clone()]),
            window: RefCell::new(None),
        })
    }

    pub fn open(&self) -> bool {
        !self.waiting.borrow().is_empty()
    }

    fn join(&self, request: &webkit6::AuthenticationRequest) {
        self.waiting.borrow_mut().push(request.clone());
    }

    /// Answered with the certificate, or with nothing sent.
    fn answer(&self, certificate: Option<&gio::TlsCertificate>) {
        let waiting: Vec<_> = self.waiting.borrow_mut().drain(..).collect();
        for request in waiting {
            // `for_certificate(None)` is WebKitGTK's "nothing of mine": the
            // connection goes on without a certificate, as upstream's
            // `.useCredential` with no credential does.
            let credential = webkit6::Credential::for_certificate(
                certificate,
                webkit6::CredentialPersistence::None,
            );
            request.authenticate(Some(&credential));
        }
    }

    /// Let go without a choice: nothing is sent, and the picker goes.
    pub fn drop_it(&self) {
        // Answered first, so the picker's own ending finds nothing to answer.
        self.answer(None);
        if let Some(window) = self.window.borrow_mut().take() {
            window.close();
        }
    }
}

/// What a challenge comes to, before anything is sent: upstream's order of
/// checks in `clientCertificate`, apart from WebKit so it can be tested.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Send this identity, by its file name: yours for this site, or what
    /// you chose for it earlier.
    Send(String),
    /// Nothing of yours is sent, and the connection goes on without one.
    Nothing,
    /// Nothing of yours fits: WebKitGTK does what it would have done
    /// (upstream's `performDefaultHandling`).
    Default,
    /// This site is already being asked about in this tab: wait on that
    /// answer.
    Join,
    /// Ask.
    Ask,
}

/// `have` is the file names of the identities you have; `preferred` the one
/// you set for this site yourself; `earlier` what you chose for it this
/// launch; `asking` the site this tab is being asked about, if any.
pub fn plan(
    here: &str,
    have: &[String],
    preferred: Option<&str>,
    earlier: Option<&str>,
    declined: bool,
    asking: Option<&str>,
) -> Answer {
    // Yours, set for this site yourself: no question, as in Safari. Asked
    // before the folder is read, so a site you answered for is answered
    // for even with nothing else of yours there.
    if let Some(preferred) = preferred {
        return Answer::Send(preferred.to_string());
    }
    if have.is_empty() {
        return Answer::Default;
    }
    // Chosen for this site earlier this launch — a private tab: in that tab
    // — and still one you have.
    if let Some(file) = earlier.filter(|f| have.iter().any(|h| h == f)) {
        return Answer::Send(file.to_string());
    }
    // Cancelled on this page already: nothing more on it asks again, from
    // that site or any other.
    if declined {
        return Answer::Nothing;
    }
    // One question per tab at a time. The same site again waits for the same
    // answer; another site gets nothing rather than a second picker.
    match asking {
        Some(site) if site == here => Answer::Join,
        Some(_) => Answer::Nothing,
        None => Answer::Ask,
    }
}

/// A site asked. True when the question was taken: the request is answered
/// here, now or once you have chosen.
///
/// `store` is the name the tab's sign-ins are kept under (`web::key`), or
/// "private" for a private tab's.
pub fn asked(
    request: &webkit6::AuthenticationRequest,
    tab: &str,
    shy: bool,
    store: &str,
    parent: Option<&gtk::Window>,
) -> bool {
    if request.scheme() != webkit6::AuthenticationScheme::ClientCertificateRequested {
        return false;
    }
    let host = request.host().map(|h| h.to_string()).unwrap_or_default();
    let port = request.port();
    let here = site(&host, port);
    let key = remembered(&here, store);

    let preferred = preferred_file(&host, port);
    let found = if preferred.is_some() {
        Vec::new()
    } else {
        matching()
    };
    let have: Vec<String> = found.iter().map(|i| i.file.clone()).collect();
    let earlier = if shy {
        IN_PRIVATE.with(|p| p.borrow().get(tab).and_then(|m| m.get(&here)).cloned())
    } else {
        CHOSEN.with(|c| c.borrow().get(&key).cloned())
    };
    let asking = ASKS.with(|a| {
        a.borrow()
            .iter()
            .find(|x| x.tab == tab && x.open())
            .map(|x| x.site.clone())
    });
    let plan = plan(
        &here,
        &have,
        preferred.as_deref(),
        earlier.as_deref(),
        declined(tab),
        asking.as_deref(),
    );
    match plan {
        Answer::Default => false,
        Answer::Nothing => {
            answer(request, None);
            true
        }
        Answer::Send(file) => {
            answer(request, read(&file).as_ref());
            true
        }
        Answer::Join => {
            ASKS.with(|a| {
                if let Some(ask) = a.borrow().iter().find(|x| x.tab == tab && x.open()) {
                    ask.join(request);
                }
            });
            true
        }
        Answer::Ask => {
            let ask = Ask::new(tab, &here, request);
            ASKS.with(|a| a.borrow_mut().push(ask.clone()));
            pick(ask, &host, found, shy, key, parent);
            true
        }
    }
}

fn answer(request: &webkit6::AuthenticationRequest, certificate: Option<&gio::TlsCertificate>) {
    let credential =
        webkit6::Credential::for_certificate(certificate, webkit6::CredentialPersistence::None);
    request.authenticate(Some(&credential));
}

/// What a choice, or the lack of one, does: remembered where it should be,
/// and the question answered once.
fn settle(ask: &Rc<Ask>, picked: Option<&Identity>, refused: bool, shy: bool, key: &str) {
    if !ask.open() {
        return;
    }
    ASKS.with(|a| a.borrow_mut().retain(|x| !Rc::ptr_eq(x, ask)));
    let Some(picked) = picked else {
        if refused {
            DECLINED.with(|d| {
                d.borrow_mut().insert(ask.tab.clone());
            });
        }
        return ask.answer(None);
    };
    if shy {
        IN_PRIVATE.with(|p| {
            p.borrow_mut()
                .entry(ask.tab.clone())
                .or_default()
                .insert(ask.site.clone(), picked.file.clone());
        });
    } else {
        CHOSEN.with(|c| {
            c.borrow_mut().insert(key.to_string(), picked.file.clone());
        });
    }
    ask.answer(Some(&picked.certificate));
}

/// The picker: the site, the identities, Continue and Cancel. A test run
/// never puts one on screen; what it would have listed is kept instead.
fn pick(
    ask: Rc<Ask>,
    host: &str,
    found: Vec<Identity>,
    shy: bool,
    key: String,
    parent: Option<&gtk::Window>,
) {
    if crate::store::testing() {
        ASKED_IN_TEST.with(|a| {
            a.borrow_mut()
                .push(found.iter().map(|i| i.label()).collect())
        });
        let index = ANSWER_IN_TEST.with(|a| *a.borrow());
        let picked = index.and_then(|i| found.get(i)).cloned();
        return settle(&ask, picked.as_ref(), true, shy, &key);
    }
    let Some(parent) = parent else {
        // Nowhere to ask: nothing is sent, and the next load asks again.
        return settle(&ask, None, false, shy, &key);
    };
    let window = gtk::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(format!("{host} asks for a certificate"))
        .resizable(false)
        .build();
    window.add_css_class("search");
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 12);
    box_.set_margin_top(18);
    box_.set_margin_bottom(18);
    box_.set_margin_start(18);
    box_.set_margin_end(18);
    let head = gtk::Label::new(Some(&format!("{host} asks for a certificate")));
    head.set_xalign(0.0);
    head.add_css_class("failure-head");
    let note = gtk::Label::new(Some(
        "Choose the certificate to identify yourself to this site. It is sent only if you continue.",
    ));
    note.set_xalign(0.0);
    note.set_wrap(true);
    note.set_max_width_chars(46);
    let list = gtk::DropDown::from_strings(
        &found
            .iter()
            .map(|i| i.label())
            .collect::<Vec<_>>()
            .iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>(),
    );
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.set_halign(gtk::Align::End);
    let cancel = gtk::Button::with_label("Cancel");
    let go = gtk::Button::with_label("Continue");
    go.add_css_class("plain-button");
    row.append(&cancel);
    row.append(&go);
    box_.append(&head);
    box_.append(&note);
    box_.append(&list);
    box_.append(&row);
    window.set_child(Some(&box_));
    *ask.window.borrow_mut() = Some(window.clone());

    let answered = Rc::new(std::cell::Cell::new(false));
    let done = {
        let ask = ask.clone();
        let answered = answered.clone();
        let window = window.clone();
        Rc::new(move |picked: Option<Identity>| {
            if answered.replace(true) {
                return;
            }
            *ask.window.borrow_mut() = None;
            settle(&ask, picked.as_ref(), true, shy, &key);
            window.close();
        })
    };
    let (d, l, f) = (done.clone(), list.clone(), found.clone());
    go.connect_clicked(move |_| d(f.get(l.selected() as usize).cloned()));
    let d = done.clone();
    cancel.connect_clicked(move |_| d(None));
    // Closed with no answer: nothing is sent, and it counts as your no, as a
    // cancelled sheet does upstream.
    let d = done.clone();
    window.connect_close_request(move |_| {
        d(None);
        glib::Propagation::Proceed
    });
    window.present();
}

/// A tab closed, put away or on another page: what it was asked is taken
/// down and answered with nothing sent.
pub fn drop_asks(tab: &str) {
    let dropping: Vec<Rc<Ask>> = ASKS.with(|a| {
        a.borrow()
            .iter()
            .filter(|x| x.tab == tab)
            .cloned()
            .collect()
    });
    if dropping.is_empty() {
        return;
    }
    ASKS.with(|a| a.borrow_mut().retain(|x| x.tab != tab));
    for ask in dropping {
        ask.drop_it();
    }
}

/// What a tab cancelled stays cancelled until you go somewhere yourself
/// (Tab.go, reload): a page sending itself on to another could otherwise ask
/// again and again. A tab gone for good: what it cancelled, and a private
/// tab's choices.
pub fn forget(tab: &str) {
    DECLINED.with(|d| {
        d.borrow_mut().remove(tab);
    });
    IN_PRIVATE.with(|p| {
        p.borrow_mut().remove(tab);
    });
}

/// You went somewhere yourself: the page before's no is let go of, so this
/// page's site may ask. Upstream's `forgetCertificates` does this from
/// Tab.go and reload.
pub fn declined_no_more(tab: &str) {
    DECLINED.with(|d| {
        d.borrow_mut().remove(tab);
    });
}

/// Whether a tab has said no to a certificate on the page it is on.
pub fn declined(tab: &str) -> bool {
    DECLINED.with(|d| d.borrow().contains(tab))
}

/// Set on a page as it is made: a site asking who you are is answered here.
pub fn watch(view: &webkit6::WebView, tab: &Rc<crate::tab::Tab>, space: String) {
    let id = tab.id.clone();
    let shy = tab.shy;
    view.connect_authenticate(move |v, request| {
        let store = if shy {
            "private".to_string()
        } else {
            crate::web::key(&space)
        };
        let parent = v.root().and_downcast::<gtk::Window>();
        asked(request, &id, shy, &store, parent.as_ref())
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rdn_sequence_is_named_by_its_common_name() {
        assert_eq!(common_name("CN=Me,O=Work,C=GB"), "Me");
        // Failing a common name, the organisation, as upstream falls back.
        assert_eq!(common_name("O=Work,C=GB"), "Work");
        // Neither: the line as it stands, rather than nothing at all.
        assert_eq!(common_name("C=GB"), "C=GB");
        assert_eq!(common_name(" CN = spaced "), "spaced");
    }

    #[test]
    fn the_row_says_who_issued_it_and_when_it_ends() {
        assert_eq!(label("Me", "", None), "Me");
        assert_eq!(label("Me", "Work CA", None), "Me — issued by Work CA");
        let said = label("Me", "Work CA", Some(1_767_225_600));
        assert!(
            said.starts_with("Me — issued by Work CA, expires "),
            "{said}"
        );
        assert!(said.contains("2026"), "{said}");
    }

    #[test]
    fn a_site_is_its_host_and_port() {
        assert_eq!(site("Example.COM", 443), "example.com:443");
        assert_eq!(site("example.com", 8443), "example.com:8443");
    }

    #[test]
    fn a_choice_is_held_against_the_store_as_well() {
        assert_eq!(
            remembered(&site("example.com", 443), "shared"),
            "shared example.com:443"
        );
        // Another space's sign-ins are another key, so a choice made in one
        // never answers for the other.
        assert_ne!(
            remembered(&site("example.com", 443), "shared"),
            remembered(&site("example.com", 443), "work")
        );
    }

    fn have(files: &[&str]) -> Vec<String> {
        files.iter().map(|f| f.to_string()).collect()
    }

    #[test]
    fn what_you_set_yourself_is_sent_without_asking() {
        // Even with nothing else of yours there, and even on a page where
        // you cancelled: it is not a question.
        assert_eq!(
            plan("a.com:443", &[], Some("work.p12"), None, true, None),
            Answer::Send("work.p12".into())
        );
    }

    #[test]
    fn nothing_of_yours_leaves_webkit_to_it() {
        assert_eq!(
            plan("a.com:443", &[], None, None, false, None),
            Answer::Default
        );
    }

    #[test]
    fn what_you_chose_earlier_is_sent_again() {
        assert_eq!(
            plan(
                "a.com:443",
                &have(&["work.crt", "home.crt"]),
                None,
                Some("home.crt"),
                false,
                None
            ),
            Answer::Send("home.crt".into())
        );
        // Chosen earlier, but no longer one you have: it is asked again.
        assert_eq!(
            plan(
                "a.com:443",
                &have(&["work.crt"]),
                None,
                Some("gone.crt"),
                false,
                None
            ),
            Answer::Ask
        );
    }

    #[test]
    fn cancelled_on_this_page_asks_no_more() {
        // From that site or any other, until you go somewhere yourself.
        assert_eq!(
            plan("a.com:443", &have(&["work.crt"]), None, None, true, None),
            Answer::Nothing
        );
        assert_eq!(
            plan("b.com:443", &have(&["work.crt"]), None, None, true, None),
            Answer::Nothing
        );
    }

    #[test]
    fn one_question_per_tab_at_a_time() {
        let files = have(&["work.crt"]);
        // The same site again waits on the answer already being asked for:
        // a page opens several connections and each one asks.
        assert_eq!(
            plan("a.com:443", &files, None, None, false, Some("a.com:443")),
            Answer::Join
        );
        // Another site gets nothing rather than a second picker.
        assert_eq!(
            plan("b.com:443", &files, None, None, false, Some("a.com:443")),
            Answer::Nothing
        );
        // The same host on another port is another site.
        assert_eq!(
            plan("a.com:8443", &files, None, None, false, Some("a.com:443")),
            Answer::Nothing
        );
        // Nothing being asked: ask.
        assert_eq!(
            plan("a.com:443", &files, None, None, false, None),
            Answer::Ask
        );
    }

    #[test]
    fn the_two_spellings_a_preference_is_looked_for_under() {
        assert_eq!(
            preferred_keys("Example.com", 443),
            [
                "certificate.https://example.com".to_string(),
                "certificate.example.com".to_string()
            ]
        );
        // A port that isn't the standard one is part of the name.
        assert_eq!(
            preferred_keys("example.com", 8443),
            [
                "certificate.https://example.com:8443".to_string(),
                "certificate.example.com:8443".to_string()
            ]
        );
        // Nothing said: the standard port, as upstream reads port 0.
        assert_eq!(
            preferred_keys("example.com", 0)[1],
            "certificate.example.com"
        );
    }

    #[test]
    fn a_key_is_never_an_identity_of_its_own() {
        assert!(is_key("work.key"));
        assert!(!is_key("work.crt"));
        assert!(!is_key("work.p12"));
    }
}
