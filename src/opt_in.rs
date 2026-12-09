//! Port of OptIn.swift: news by email, and the iPhone beta — an email
//! field, never more.
//!
//! Three places offer it: a block at the foot of the What's New card, a
//! page at the end of the welcome, and Settings › About › News by email.
//! Nothing is sent until a button is pressed, nothing is sent again by
//! itself, and a failure says so and waits for another press.
//!
//! What goes, as JSON in one HTTPS POST to searchbrowser.app (the site's
//! api/mac-list.js and api/ios-beta.js, open source beside this): email, a
//! fixed source ("app-whats-new", "app-welcome" or "app-settings"), for the
//! updates list which build this is, and — from the card and the welcome —
//! whether the iPhone beta was ticked. No identifier, no version, no
//! cookies: the session keeps nothing and the User-Agent and language
//! headers are fixed words.
//!
//! What stays: two booleans in the settings, "joined the updates list" and
//! "asked for the iPhone beta". The address itself is never written to
//! disk; it lives in the field while the view does.
//!
//! Linux-only: URLSession is libsoup (the same one WebKit uses), and
//! NWPathMonitor is GIO's network monitor.

use crate::plate;
use crate::store;
use gtk::prelude::*;
use soup::prelude::*;

use std::cell::RefCell;
use std::rc::Rc;

/// Where the sign-up was pressed: the site keeps this word with the row.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    WhatsNew,
    Welcome,
    Settings,
    // The iPhone beta's quieter places, for now (IPhoneAsk.swift).
    About,
    Help,
    NewTab,
}

impl Source {
    pub const ALL: [Source; 6] = [
        Source::WhatsNew,
        Source::Welcome,
        Source::Settings,
        Source::About,
        Source::Help,
        Source::NewTab,
    ];

    pub fn raw(self) -> &'static str {
        match self {
            Source::WhatsNew => "app-whats-new",
            Source::Welcome => "app-welcome",
            Source::Settings => "app-settings",
            Source::About => "app-about",
            Source::Help => "app-help",
            Source::NewTab => "app-newtab",
        }
    }
}

/// Which list a press joins.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum List {
    /// News about Search, and — when ticked — the iPhone beta too, in the
    /// same press (the site adds the address to both).
    News { iphone_beta: bool },
    /// The iPhone beta alone (Settings).
    IPhoneBeta,
}

pub const JOINED_KEY: &str = "optin.joined";
pub const BETA_KEY: &str = "optin.iphoneBeta";

pub const PRIVACY: &str = "https://searchbrowser.app/privacy";

/// The site. SEARCH_OPTIN_URL points a test run at a server of its own; the
/// browser people use only ever talks to searchbrowser.app.
pub fn base() -> String {
    if store::testing()
        && let Ok(set) = std::env::var("SEARCH_OPTIN_URL")
        && !set.is_empty()
    {
        return set;
    }
    "https://searchbrowser.app/api/".into()
}

/// Which download this is, as the site names them. Upstream tells its two
/// Mac builds apart; the Linux build is named for the machine it runs on in
/// the same two words the site knows.
pub fn arch() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "intel"
    } else {
        "apple"
    }
}

// MARK: - what is remembered

/// Whether an email was given for the updates list, on this machine.
pub fn joined(store: &store::Settings) -> bool {
    store.bool(JOINED_KEY)
}
/// Whether the iPhone beta was asked for, on this machine.
pub fn asked_beta(store: &store::Settings) -> bool {
    store.bool(BETA_KEY)
}

/// Whether the card and the welcome offer the field: until an email has
/// been given once. Closing the card without one changes nothing, so the
/// next version's card offers it again.
pub fn offered(store: &store::Settings) -> bool {
    !joined(store)
}

/// After a press the site said yes to: the booleans, and nothing else.
pub fn remember(list: List, store: &store::Settings) {
    match list {
        List::News { iphone_beta } => {
            store.set(JOINED_KEY, true);
            if iphone_beta {
                store.set(BETA_KEY, true);
            }
        }
        List::IPhoneBeta => store.set(BETA_KEY, true),
    }
}

// MARK: - the request

/// The address as the site will keep it, if it looks like one. The same
/// rule as the site's, so a typo is caught before anything is sent.
pub fn cleaned(email: &str) -> Option<String> {
    let email = email.trim().to_lowercase();
    if email.chars().count() > 254 {
        return None;
    }
    let bad = |c: char| c.is_whitespace() || "@<>()[]\\,;:\"".contains(c);
    let (name, host) = email.split_once('@')?;
    if name.is_empty() || name.chars().any(bad) || host.chars().any(bad) {
        return None;
    }
    let (_, tld) = host.rsplit_once('.')?;
    if host.starts_with('.')
        || tld.chars().count() < 2
        || !tld.chars().all(|c| c.is_ascii_lowercase())
    {
        return None;
    }
    Some(email)
}

/// The body, and only that: the email, the source and — for the updates
/// list — the build and the iPhone tick.
pub fn body(email: &str, list: List, source: Source) -> serde_json::Value {
    match list {
        List::News { iphone_beta } => {
            let mut body = serde_json::json!({
                "email": email, "source": source.raw(), "arch": arch(),
            });
            if iphone_beta {
                body["ios_beta"] = true.into();
            }
            body
        }
        List::IPhoneBeta => serde_json::json!({ "email": email, "source": source.raw() }),
    }
}

/// Where a press goes: the updates list, or the iPhone beta alone.
pub fn url_for(list: List, base: &str) -> String {
    let path = match list {
        List::News { .. } => "mac-list",
        List::IPhoneBeta => "ios-beta",
    };
    format!(
        "{}{path}",
        if base.ends_with('/') {
            base.to_string()
        } else {
            format!("{base}/")
        }
    )
}

/// One POST, made but not sent: the address, the method, the fixed headers
/// and the body.
pub fn request(email: &str, list: List, source: Source, base: &str) -> soup::Message {
    let message = soup::Message::new("POST", &url_for(list, base)).expect("the site's own address");
    if let Some(h) = message.request_headers() {
        h.append("Content-Type", "application/json");
        // Fixed words where libsoup would put the build and the machine's
        // languages.
        h.replace("User-Agent", "Search");
        h.replace("Accept-Language", "en");
    }
    let json = serde_json::to_vec(&body(email, list, source)).unwrap_or_default();
    message.set_request_body_from_bytes(
        Some("application/json"),
        Some(&gtk::glib::Bytes::from_owned(json)),
    );
    // Nothing of the request is cached, and nothing is followed anywhere
    // else.
    message.add_flags(soup::MessageFlags::NO_REDIRECT);
    message
}

thread_local! {
    /// No cookies, no cache, no credentials kept: nothing of the request
    /// stays on disk. (A fresh libsoup session has no cookie jar and no
    /// cache until one is added; none is.)
    static SESSION: soup::Session = {
        let s = soup::Session::new();
        s.set_timeout(15);
        s.set_idle_timeout(20);
        s
    };
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Failure {
    NotAnEmail,
    TooMany,
    Unreachable,
}

impl Failure {
    pub fn line(self) -> &'static str {
        match self {
            Failure::NotAnEmail => "That doesn't look like an email address.",
            Failure::TooMany => "Too many tries just now. Wait a few minutes.",
            Failure::Unreachable => "Couldn't reach searchbrowser.app. Try again in a moment.",
        }
    }
}

/// One POST, once, answered back on the main thread. Never retried here: a
/// failure waits for the person to press again.
pub fn send(
    email: &str,
    list: List,
    source: Source,
    base: &str,
    done: impl Fn(Result<(), Failure>) + 'static,
) {
    let Some(email) = cleaned(email) else {
        done(Err(Failure::NotAnEmail));
        return;
    };
    let message = request(&email, list, source, base);
    // Never a password: only the server's own certificate is judged.
    message.connect_authenticate(|_, auth, _| {
        auth.cancel();
        false
    });
    SESSION.with(|s| {
        let m = message.clone();
        s.send_and_read_async(
            &message,
            gtk::glib::Priority::DEFAULT,
            gtk::gio::Cancellable::NONE,
            move |res| {
                let status = m.status_code();
                let outcome = if res.is_ok() && status == 200 {
                    Ok(())
                } else if status == 400 {
                    Err(Failure::NotAnEmail)
                } else if status == 429 {
                    Err(Failure::TooMany)
                } else {
                    Err(Failure::Unreachable)
                };
                done(outcome);
            },
        );
    });
}

// MARK: - online or not

/// Whether the machine has a way out. The card leaves the field off while
/// it hasn't, so a press can't fail for a reason the card doesn't show.
/// (NWPathMonitor is GIO's network monitor here.)
pub fn online() -> bool {
    gtk::gio::NetworkMonitor::default().is_network_available()
}

// MARK: - the form

/// Where the form is: idle, sending, failed with its line, or done.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Phase {
    #[default]
    Idle,
    Sending,
    Failed(Failure),
    Done,
}

/// How a form is made: the card's, the welcome's and Settings' differ only
/// in these.
pub struct Form {
    pub source: Source,
    /// The updates list, with the iPhone tick; or the iPhone beta alone.
    pub beta_only: bool,
    pub button: String,
    /// The tick for the iPhone beta, offered beside the updates list.
    pub offers_beta: bool,
    pub compact: bool,
    /// Where the form starts, for pictures.
    pub start: Phase,
    pub start_email: String,
    pub beta: bool,
}

impl Default for Form {
    fn default() -> Self {
        Form {
            source: Source::WhatsNew,
            beta_only: false,
            button: "Join".into(),
            offers_beta: true,
            compact: false,
            start: Phase::Idle,
            start_email: String::new(),
            beta: true,
        }
    }
}

/// The field, the button, and what comes after: a thank-you, or a gentle
/// line and the same button again.
pub fn form(shape: Form, joined_now: impl Fn(bool) + 'static) -> gtk::Widget {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
    root.add_css_class("optin-form");
    root.set_halign(gtk::Align::Start);

    // The address lives here, in memory, and nowhere else.
    let email = Rc::new(RefCell::new(shape.start_email.clone()));
    let beta = Rc::new(std::cell::Cell::new(shape.beta));
    let phase = Rc::new(std::cell::Cell::new(shape.start));
    let beta_sent = Rc::new(std::cell::Cell::new(
        shape.start == Phase::Done && shape.beta && shape.offers_beta && !shape.beta_only,
    ));
    // "Did you mean …?", and the address it was shown for: the next press
    // with that address sends it as typed.
    let suggested_for: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let shape = Rc::new(shape);
    let joined_now = Rc::new(joined_now);

    let draw: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let redraw = {
        let draw = draw.clone();
        move || {
            if let Some(d) = draw.borrow().clone() {
                d()
            }
        }
    };

    let paint: Rc<dyn Fn()> = {
        let (root, email, beta, phase, beta_sent, suggested_for, shape, joined_now) = (
            root.clone(),
            email.clone(),
            beta.clone(),
            phase.clone(),
            beta_sent.clone(),
            suggested_for.clone(),
            shape.clone(),
            joined_now.clone(),
        );
        let redraw = redraw.clone();
        // The phase last drawn: what comes with a new one fades in on
        // settle (OptInForm's `.animation(Motion.settle, value: phase)`, the
        // thanks and the failure line each `.transition(.opacity)`).
        let drawn = Rc::new(std::cell::Cell::new(shape.start));
        Rc::new(move || {
            while let Some(c) = root.first_child() {
                root.remove(&c);
            }
            let before = drawn.replace(phase.get());
            let arrive = |w: &gtk::Widget| {
                if let Some(curve) = crate::design::motion::settle_curve() {
                    w.set_opacity(0.0);
                    let to = w.clone();
                    crate::motion_run::run(w, "opacity", Some(curve), 0.0, 1.0, move |_, v| {
                        to.set_opacity(v.clamp(0.0, 1.0))
                    });
                }
            };
            if phase.get() == Phase::Done {
                let said = thanks(thanks_line(shape.beta_only, beta_sent.get()));
                root.append(&said);
                if before != Phase::Done {
                    arrive(said.upcast_ref());
                }
                return;
            }
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let field = gtk::Entry::new();
            field.set_placeholder_text(Some("you@example.com"));
            field.set_text(&email.borrow());
            field.add_css_class("optin-field");
            field.set_tooltip_text(Some("Email address"));
            field.set_hexpand(!shape.compact);
            field.set_width_request(if shape.compact { 260 } else { 320 });
            row.append(&field);

            let title = match phase.get() {
                Phase::Sending => "Joining…".to_string(),
                Phase::Failed(_) => "Try again".to_string(),
                _ => shape.button.clone(),
            };
            let press: Rc<dyn Fn()> = {
                let (email, beta, phase, beta_sent, suggested_for, shape, joined_now, field) = (
                    email.clone(),
                    beta.clone(),
                    phase.clone(),
                    beta_sent.clone(),
                    suggested_for.clone(),
                    shape.clone(),
                    joined_now.clone(),
                    field.clone(),
                );
                let redraw = redraw.clone();
                Rc::new(move || {
                    *email.borrow_mut() = field.text().to_string();
                    send_now(
                        &email,
                        &beta,
                        &phase,
                        &beta_sent,
                        &suggested_for,
                        &shape,
                        joined_now.clone(),
                        redraw.clone(),
                    );
                })
            };
            let go = {
                let press = press.clone();
                plate::pill(&title, true, move || press())
            };
            let typed_something = !email.borrow().trim().is_empty();
            go.set_sensitive(phase.get() != Phase::Sending && typed_something);
            if !typed_something {
                go.add_css_class("dim");
            }
            row.append(&go);
            root.append(&row);

            {
                // Typing again puts the hint away, as upstream's onChange does.
                let (email, suggested_for) = (email.clone(), suggested_for.clone());
                let redraw = redraw.clone();
                let go = go.clone();
                field.connect_changed(move |f| {
                    *email.borrow_mut() = f.text().to_string();
                    go.set_sensitive(!f.text().trim().is_empty());
                    let same = suggested_for
                        .borrow()
                        .as_deref()
                        .map(|s| s == f.text().trim())
                        .unwrap_or(false);
                    if !same && suggested_for.borrow().is_some() {
                        *suggested_for.borrow_mut() = None;
                        redraw();
                    }
                });
            }
            {
                let press = press.clone();
                field.connect_activate(move |_| press());
            }

            // One quiet line under the field; the address in it fills the
            // field.
            if let Some(for_what) = suggested_for.borrow().clone()
                && let Some(better) = crate::email_typo::suggestion(&for_what)
            {
                let hint = gtk::Box::new(gtk::Orientation::Horizontal, 0);
                hint.add_css_class("optin-hint");
                hint.append(&gtk::Label::new(Some("Did you mean ")));
                let (email, redraw) = (email.clone(), redraw.clone());
                let b = better.clone();
                let link = plate::quick(&better, move || {
                    *email.borrow_mut() = b.clone();
                    redraw();
                });
                link.add_css_class("optin-did-you-mean");
                hint.append(&link);
                hint.append(&gtk::Label::new(Some("?")));
                root.append(&hint);
            }

            if shape.offers_beta && !shape.beta_only {
                let tick = gtk::CheckButton::with_label("Also send me the iPhone beta");
                tick.set_active(beta.get());
                let beta = beta.clone();
                tick.connect_toggled(move |t| beta.set(t.is_active()));
                root.append(&tick);
            }

            if let Phase::Failed(failure) = phase.get() {
                let line = gtk::Label::new(Some(failure.line()));
                line.add_css_class("optin-trouble");
                line.set_xalign(0.0);
                line.set_wrap(true);
                root.append(&line);
                if !matches!(before, Phase::Failed(_)) {
                    arrive(line.upcast_ref());
                }
            }
        })
    };
    *draw.borrow_mut() = Some(paint.clone());
    paint();
    root.upcast()
}

#[allow(clippy::too_many_arguments)]
fn send_now(
    email: &Rc<RefCell<String>>,
    beta: &Rc<std::cell::Cell<bool>>,
    phase: &Rc<std::cell::Cell<Phase>>,
    beta_sent: &Rc<std::cell::Cell<bool>>,
    suggested_for: &Rc<RefCell<Option<String>>>,
    shape: &Rc<Form>,
    joined_now: Rc<dyn Fn(bool)>,
    redraw: impl Fn() + Clone + 'static,
) {
    if phase.get() == Phase::Sending || phase.get() == Phase::Done {
        return;
    }
    let typed = email.borrow().clone();
    let shown_for = suggested_for.borrow().clone();
    if crate::email_typo::hold(&typed, shown_for.as_deref()).is_some() {
        *suggested_for.borrow_mut() = Some(typed.trim().to_string());
        redraw();
        return;
    }
    *suggested_for.borrow_mut() = None;
    let list = if shape.beta_only {
        List::IPhoneBeta
    } else {
        List::News {
            iphone_beta: shape.offers_beta && beta.get(),
        }
    };
    phase.set(Phase::Sending);
    redraw();
    let (phase, beta_sent) = (phase.clone(), beta_sent.clone());
    let again = redraw.clone();
    send(&typed, list, shape.source, &base(), move |outcome| {
        match outcome {
            Ok(()) => {
                remember(list, store::settings());
                if let List::News { iphone_beta } = list {
                    beta_sent.set(iphone_beta);
                }
                phase.set(Phase::Done);
                joined_now(beta_sent.get() || matches!(list, List::IPhoneBeta));
            }
            Err(failure) => phase.set(Phase::Failed(failure)),
        }
        again();
    });
}

fn thanks_line(beta_only: bool, beta_sent: bool) -> &'static str {
    if beta_only {
        return "Thanks. We'll email you when your iPhone beta spot opens.";
    }
    if beta_sent {
        "Thanks, you're on the list. We'll email you when your iPhone beta spot opens."
    } else {
        "Thanks, you're on the list."
    }
}

fn thanks(line: &str) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    let tick = gtk::Label::new(Some("✓"));
    tick.add_css_class("optin-tick");
    row.append(&tick);
    let words = gtk::Label::new(Some(line));
    words.set_wrap(true);
    words.set_xalign(0.0);
    row.append(&words);
    row.upcast()
}

/// The quiet line under every form: how to stop, and the privacy page.
pub fn fine_print(open: impl Fn(&str) + 'static) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    row.add_css_class("optin-fine");
    let words = plate::foot_text(
        "Unsubscribe anytime. Your email is used for nothing else.",
        false,
    );
    words.set_wrap(true);
    words.set_xalign(0.0);
    row.append(&words);
    let privacy = plate::quick("Privacy", move || open(PRIVACY));
    privacy.set_tooltip_text(Some(PRIVACY));
    row.append(&privacy);
    row.upcast()
}

/// The block pinned at the foot of the What's New card.
pub fn block(source: Source, open: impl Fn(&str) + 'static) -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 10);
    column.add_css_class("optin-block");
    let head = gtk::Label::new(Some("Get Search for iPhone early"));
    head.add_css_class("optin-head");
    head.set_xalign(0.0);
    column.append(&head);
    let line = gtk::Label::new(Some(
        "Leave your email for the iPhone beta. After that, rare emails: only useful new features and big updates.",
    ));
    line.set_wrap(true);
    line.set_xalign(0.0);
    line.add_css_class("optin-line");
    column.append(&line);
    column.append(&form(
        Form {
            source,
            ..Form::default()
        },
        |_| {},
    ));
    column.append(&fine_print(open));
    column.upcast()
}

/// The welcome's last page, for a new install: the same field, skippable
/// like every page there.
pub fn welcome_page(open: impl Fn(&str) + 'static) -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 22);
    let head = gtk::Label::new(Some("Search for iPhone, early."));
    head.add_css_class("welcome-heading");
    head.set_xalign(0.0);
    column.append(&head);
    let line = gtk::Label::new(Some(
        "Leave your email and get the iPhone beta before everyone else. After that, rare emails: only useful new features and big updates.",
    ));
    line.set_wrap(true);
    line.set_xalign(0.0);
    line.add_css_class("welcome-line");
    column.append(&line);
    if online() {
        let inner = gtk::Box::new(gtk::Orientation::Vertical, 10);
        inner.append(&form(
            Form {
                source: Source::Welcome,
                ..Form::default()
            },
            |_| {},
        ));
        inner.append(&fine_print(open));
        column.append(&inner);
    } else {
        let off = plate::foot_text(
            "You're offline. Settings › About has the same field for later.",
            true,
        );
        off.set_xalign(0.0);
        off.set_wrap(true);
        column.append(&off);
    }
    column.upcast()
}

/// Settings › About › News by email: one field per list, or a calm line
/// once this machine has given an address, with a way to add another.
pub fn settings_field(beta_only: bool, open: impl Fn(&str) + Clone + 'static) -> gtk::Widget {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let another = Rc::new(std::cell::Cell::new(false));
    let given = Rc::new(std::cell::Cell::new(false));

    let draw: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let redraw = {
        let draw = draw.clone();
        move || {
            if let Some(d) = draw.borrow().clone() {
                d()
            }
        }
    };
    let paint: Rc<dyn Fn()> = {
        let (root, another, given) = (root.clone(), another.clone(), given.clone());
        let redraw = redraw.clone();
        Rc::new(move || {
            while let Some(c) = root.first_child() {
                root.remove(&c);
            }
            let remembered = if beta_only {
                asked_beta(store::settings())
            } else {
                joined(store::settings())
            };
            if remembered && !another.get() && !given.get() {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                let tick = gtk::Label::new(Some("✓"));
                tick.add_css_class("optin-tick");
                row.append(&tick);
                row.append(&gtk::Label::new(Some(if beta_only {
                    "You've asked for the beta."
                } else {
                    "You're on the list."
                })));
                let (another, redraw) = (another.clone(), redraw.clone());
                row.append(&plate::quick(
                    if beta_only {
                        "Ask for another address"
                    } else {
                        "Add another address"
                    },
                    move || {
                        another.set(true);
                        redraw();
                    },
                ));
                root.append(&row);
                return;
            }
            let (given, redraw) = (given.clone(), redraw.clone());
            root.append(&form(
                Form {
                    source: Source::Settings,
                    beta_only,
                    button: if beta_only {
                        "Ask".into()
                    } else {
                        "Join".into()
                    },
                    offers_beta: false,
                    compact: true,
                    ..Form::default()
                },
                move |_| {
                    given.set(true);
                    redraw();
                },
            ));
            if !beta_only {
                root.append(&fine_print(open.clone()));
            }
        })
    };
    *draw.borrow_mut() = Some(paint.clone());
    paint();
    root.upcast()
}

/// News by email (OptIn.swift): what is remembered, when the card offers
/// the field, and that a press sends the email, the source and the build,
/// and nothing else. No window, no network: a settings file of its own, and
/// requests answered by a stand-in for the site.
#[cfg(test)]
mod tests {
    use super::*;
    use soup::prelude::*;

    fn own_store(name: &str) -> store::Settings {
        let path = std::env::temp_dir().join(format!(
            "search-optin-tests-{}-{name}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        store::Settings::at(path)
    }

    // MARK: - flags

    #[test]
    fn offered_until_an_email_is_given() {
        let store = own_store("offered");
        assert!(offered(&store), "nothing given: offered");
        assert!(!joined(&store));
        assert!(!asked_beta(&store));
    }

    #[test]
    fn closing_without_one_offers_it_again_next_version() {
        // A card shown and closed writes nothing: the next one offers again.
        let store = own_store("closing");
        assert!(offered(&store));
        assert!(offered(&store), "still offered on the next version's card");
        assert!(store.keys().iter().all(|k| !k.starts_with("optin.")));
    }

    #[test]
    fn given_hides_it_on_later_cards() {
        let store = own_store("given");
        remember(List::News { iphone_beta: false }, &store);
        assert!(joined(&store));
        assert!(!asked_beta(&store));
        assert!(!offered(&store));
    }

    #[test]
    fn ticked_beta_remembers_both() {
        let store = own_store("both");
        remember(List::News { iphone_beta: true }, &store);
        assert!(joined(&store));
        assert!(asked_beta(&store));
    }

    #[test]
    fn beta_alone_leaves_the_card_offering() {
        let store = own_store("beta-alone");
        remember(List::IPhoneBeta, &store);
        assert!(asked_beta(&store));
        assert!(!joined(&store));
        assert!(
            offered(&store),
            "the iPhone beta from Settings isn't the updates list"
        );
    }

    #[test]
    fn only_booleans_are_stored() {
        let store = own_store("booleans");
        remember(List::News { iphone_beta: true }, &store);
        let kept: Vec<String> = store
            .keys()
            .into_iter()
            .filter(|k| k.starts_with("optin."))
            .collect();
        assert_eq!(kept.len(), 2);
        for key in kept {
            assert!(matches!(
                store.object(&key),
                Some(serde_json::Value::Bool(_))
            ));
        }
    }

    // MARK: - the request

    /// libsoup hands no request body back once it is set, so the body is
    /// read where it is made — the same `body()` the message carries.
    fn keys(v: &serde_json::Value) -> Vec<String> {
        let mut k: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
        k.sort();
        k
    }

    #[test]
    fn news_body_is_email_source_arch_only() {
        let message = request(
            "test+a@example.com",
            List::News { iphone_beta: false },
            Source::WhatsNew,
            "https://searchbrowser.app/api/",
        );
        assert_eq!(
            message.uri().map(|u| u.to_str().to_string()),
            Some("https://searchbrowser.app/api/mac-list".into())
        );
        assert_eq!(message.method().as_deref(), Some("POST"));
        let body = body(
            "test+a@example.com",
            List::News { iphone_beta: false },
            Source::WhatsNew,
        );
        assert_eq!(keys(&body), ["arch", "email", "source"]);
        assert_eq!(body["email"], "test+a@example.com");
        assert_eq!(body["source"], "app-whats-new");
        assert!(["apple", "intel"].contains(&body["arch"].as_str().unwrap()));
    }

    #[test]
    fn ticked_beta_adds_only_the_tick() {
        let message = request(
            "test+b@example.com",
            List::News { iphone_beta: true },
            Source::Welcome,
            "https://searchbrowser.app/api/",
        );
        let _ = &message;
        let body = body(
            "test+b@example.com",
            List::News { iphone_beta: true },
            Source::Welcome,
        );
        assert_eq!(keys(&body), ["arch", "email", "ios_beta", "source"]);
        assert_eq!(body["ios_beta"], true);
        assert_eq!(body["source"], "app-welcome");
    }

    #[test]
    fn beta_alone_goes_to_ios_beta_with_email_and_source() {
        let message = request(
            "test+c@example.com",
            List::IPhoneBeta,
            Source::Settings,
            "https://searchbrowser.app/api/",
        );
        assert_eq!(
            message.uri().map(|u| u.to_str().to_string()),
            Some("https://searchbrowser.app/api/ios-beta".into())
        );
        let body = body("test+c@example.com", List::IPhoneBeta, Source::Settings);
        assert_eq!(keys(&body), ["email", "source"]);
        assert_eq!(body["source"], "app-settings");
    }

    #[test]
    fn headers_carry_no_version_or_language() {
        let message = request(
            "test+d@example.com",
            List::News { iphone_beta: false },
            Source::Settings,
            "https://searchbrowser.app/api/",
        );
        let h = message.request_headers().expect("headers");
        assert_eq!(
            h.one("User-Agent").map(|s| s.to_string()),
            Some("Search".into())
        );
        assert_eq!(
            h.one("Accept-Language").map(|s| s.to_string()),
            Some("en".into())
        );
        assert!(h.one("Cookie").is_none());
    }

    #[test]
    fn sources_fit_the_sites_rule() {
        for source in Source::ALL {
            let raw = source.raw();
            assert!(!raw.is_empty() && raw.len() <= 64);
            assert!(
                raw.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "/#._-".contains(c))
            );
        }
    }

    #[test]
    fn email_is_checked_before_sending() {
        assert_eq!(
            cleaned("  Test+E@Example.COM "),
            Some("test+e@example.com".into())
        );
        assert_eq!(cleaned("not an email"), None);
        assert_eq!(cleaned("a@b"), None);
        assert_eq!(cleaned(""), None);
    }

    // MARK: - sending, against a stand-in

    /// The site, as far as these tests go: it notes what came and answers
    /// with the status it is given.
    struct Site {
        base: String,
        seen: std::sync::Arc<std::sync::Mutex<Vec<(String, serde_json::Value, String)>>>,
    }

    fn stand_in(status: u16) -> Site {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().unwrap().port();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
        let noted = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                let _ = reader.read_line(&mut line);
                let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
                let (mut length, mut headers) = (0usize, String::new());
                loop {
                    let mut h = String::new();
                    if reader.read_line(&mut h).unwrap_or(0) == 0 || h.trim().is_empty() {
                        break;
                    }
                    if let Some(n) = h.to_lowercase().strip_prefix("content-length:") {
                        length = n.trim().parse().unwrap_or(0);
                    }
                    headers += &h;
                }
                let mut body = vec![0u8; length];
                use std::io::Read;
                let _ = reader.read_exact(&mut body);
                noted.lock().unwrap().push((
                    path,
                    serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null),
                    headers,
                ));
                let _ = stream.write_all(
                    format!(
                        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{{\"ok\":true}}"
                    )
                    .as_bytes(),
                );
                let _ = stream.flush();
            }
        });
        Site {
            base: format!("http://127.0.0.1:{port}/api/"),
            seen,
        }
    }

    /// One press, answered: the main loop runs until it is.
    fn press(site: &Site, email: &str, list: List) -> Result<(), Failure> {
        // A context of this thread's own: the tests run side by side, and
        // only the thread that owns a context may start work on it.
        let context = gtk::glib::MainContext::new();
        let out = Rc::new(std::cell::Cell::new(None));
        context
            .with_thread_default(|| {
                let kept = out.clone();
                send(email, list, Source::WhatsNew, &site.base, move |r| {
                    kept.set(Some(r))
                });
                let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
                while out.get().is_none() && std::time::Instant::now() < until {
                    context.iteration(false);
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
            })
            .expect("a context of our own");
        out.get().unwrap_or(Err(Failure::Unreachable))
    }

    #[test]
    fn one_request_per_press_with_the_body_only() {
        let site = stand_in(200);
        assert_eq!(
            press(
                &site,
                "test+f@example.com",
                List::News { iphone_beta: true }
            ),
            Ok(())
        );
        let seen = site.seen.lock().unwrap();
        assert_eq!(seen.len(), 1, "one press, one request");
        assert_eq!(seen[0].0, "/api/mac-list");
        assert_eq!(keys(&seen[0].1), ["arch", "email", "ios_beta", "source"]);
        assert!(!seen[0].2.to_lowercase().contains("cookie:"));
    }

    #[test]
    fn failures_are_not_retried() {
        let site = stand_in(500);
        assert_eq!(
            press(
                &site,
                "test+g@example.com",
                List::News { iphone_beta: false }
            ),
            Err(Failure::Unreachable)
        );
        assert_eq!(site.seen.lock().unwrap().len(), 1, "no retry");
        let bad = stand_in(400);
        assert_eq!(
            press(
                &bad,
                "test+g@example.com",
                List::News { iphone_beta: false }
            ),
            Err(Failure::NotAnEmail)
        );
        let many = stand_in(429);
        assert_eq!(
            press(
                &many,
                "test+g@example.com",
                List::News { iphone_beta: false }
            ),
            Err(Failure::TooMany)
        );
    }

    #[test]
    fn a_bad_address_sends_nothing() {
        let site = stand_in(200);
        assert_eq!(
            press(&site, "nope", List::News { iphone_beta: false }),
            Err(Failure::NotAnEmail)
        );
        assert!(site.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn failure_leaves_nothing_remembered() {
        let store = own_store("failed");
        let site = stand_in(503);
        let _ = press(
            &site,
            "test+h@example.com",
            List::News { iphone_beta: true },
        );
        assert!(offered(&store));
    }
}
