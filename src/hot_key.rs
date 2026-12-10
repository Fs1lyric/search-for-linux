//! Port of HotKey.swift: the one key that reaches Search from whichever app
//! is in front — the key that raises the address field over it
//! (launcher.rs).
//!
//! Upstream asks macOS for it with Carbon's RegisterEventHotKey: nothing to
//! grant, no watching every key typed, and the app in front never sees that
//! one combination while it is registered.
//!
//! Linux has no such call. What stands in its place is the desktop's own
//! portal, org.freedesktop.portal.GlobalShortcuts: an app opens a session,
//! asks for shortcuts by name with a trigger it would like, the compositor
//! binds them (KDE and GNOME show them in their keyboard settings, where the
//! user may change ours), and each press arrives as the session's Activated
//! signal. Closing the session gives the keys back, as `clear` does.
//!
//! Where no portal answers — a plain wlroots compositor, Hyprland without
//! xdg-desktop-portal-hyprland — nothing is bound and `refusal` says so;
//! the key is bound in the desktop's own config against
//! `search-for-linux --launcher`, as launcher.rs's note has it.

use crate::shortcuts::KeyCombo;
use gtk::gio;
use gtk::gio::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SHORTCUTS: &str = "org.freedesktop.portal.GlobalShortcuts";
/// The shortcut's name inside our session; upstream's hot key id of 1.
const ID: &str = "launcher";
/// Upstream's "SrcL" signature, telling this key's events from anyone
/// else's: here the portal's session token does the same job.
const TOKEN: &str = "search_launcher";

struct State {
    /// The session the portal opened, while one is open.
    session: Option<String>,
    /// What is bound now, to leave it be when asked for it again.
    current: Option<KeyCombo>,
    /// Why the desktop wouldn't have the key, for Settings to say.
    refusal: Option<String>,
    /// Called on the main thread each time the key is pressed.
    pressed: Option<Rc<dyn Fn()>>,
    /// Signal subscriptions to drop with the session.
    watching: Vec<gio::SignalSubscriptionId>,
    /// Set once the handler is installed, as upstream's `installHandler`.
    handler: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State {
        session: None,
        current: None,
        refusal: None,
        pressed: None,
        watching: vec![],
        handler: false,
    });
}

/// The portal's trigger for a key Settings recorded: its modifiers in the
/// order the spec writes them, then the key as an XKB keysym name.
///
/// Upstream's `modifiers(of:)` makes Carbon's flags; the portal takes the
/// words instead. ⌘ is Ctrl here and ⌥ is Alt, as platform::keys has it
/// throughout, so what Settings shows and what the compositor binds agree.
pub fn trigger(combo: &KeyCombo) -> String {
    let h = crate::platform::keys::held(combo);
    let mut parts: Vec<String> = vec![];
    if h.ctrl {
        parts.push("CTRL".into());
    }
    if h.alt {
        parts.push("ALT".into());
    }
    if h.shift {
        parts.push("SHIFT".into());
    }
    parts.push(keysym(combo));
    parts.join("+")
}

/// The key's own name. `platform::keys::accels` gives GTK's, which is the
/// same keysym with the modifiers written `<Control>`; the first of its
/// names is the one to ask for.
fn keysym(combo: &KeyCombo) -> String {
    let accel = crate::platform::keys::accels(combo)
        .into_iter()
        .next()
        .unwrap_or_default();
    match accel.rfind('>') {
        Some(i) => accel[i + 1..].to_string(),
        None => accel,
    }
}

/// The key, in place of any other. Nothing is asked of the portal again
/// for a key already bound, as upstream leaves a registered key be.
pub fn set(combo: &KeyCombo) {
    let same = STATE.with(|s| {
        let s = s.borrow();
        s.session.is_some() && s.current.as_ref() == Some(combo)
    });
    if same {
        return;
    }
    clear();
    STATE.with(|s| s.borrow_mut().current = Some(combo.clone()));
    let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        refuse("No desktop bus for the key");
        return;
    };
    install_handler(&bus);
    create_session(&bus);
}

/// The key given back to whichever app is in front: the portal's session
/// closed, which unbinds everything it held.
pub fn clear() {
    let (session, watching) = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.current = None;
        (s.session.take(), std::mem::take(&mut s.watching))
    });
    if let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) {
        for id in watching {
            bus.signal_unsubscribe(id);
        }
        if let Some(session) = session {
            bus.call(
                Some(PORTAL),
                &session,
                "org.freedesktop.portal.Session",
                "Close",
                None,
                None,
                gio::DBusCallFlags::NONE,
                2000,
                gio::Cancellable::NONE,
                |_| {},
            );
        }
    }
}

/// A key is bound now.
pub fn is_set() -> bool {
    STATE.with(|s| s.borrow().session.is_some())
}

/// Why the desktop wouldn't have the key, or nothing: Settings' own line
/// under the key (upstream's Launcher.refusal, said by `say`).
pub fn refusal() -> Option<String> {
    STATE.with(|s| s.borrow().refusal.clone())
}

fn refuse(why: &str) {
    STATE.with(|s| s.borrow_mut().refusal = Some(why.into()));
}

/// What to do each time the key is pressed, as upstream's `HotKey.pressed`.
pub fn on_press<F: Fn() + 'static>(f: F) {
    STATE.with(|s| s.borrow_mut().pressed = Some(Rc::new(f)));
}

fn fire() {
    let f = STATE.with(|s| s.borrow().pressed.clone());
    if let Some(f) = f {
        f();
    }
}

/// Once, for as long as the app runs: the presses come as the session's
/// Activated signal, and are answered on the main thread.
fn install_handler(bus: &gio::DBusConnection) {
    if STATE.with(|s| s.borrow().handler) {
        return;
    }
    STATE.with(|s| s.borrow_mut().handler = true);
    bus.signal_subscribe(
        Some(PORTAL),
        Some(SHORTCUTS),
        Some("Activated"),
        Some(PATH),
        None,
        gio::DBusSignalFlags::NONE,
        |_, _, _, _, _, args| {
            // (session, shortcut_id, timestamp, options)
            let id: Option<String> = args.try_child_get(1).ok().flatten();
            if id.as_deref() == Some(ID) {
                fire();
            }
        },
    );
}

/// Where Search's own app id goes in the portal's handle, so its Response
/// signal can be told from another app's.
fn handle_token(what: &str) -> String {
    format!("{TOKEN}_{what}")
}

/// CreateSession, then BindShortcuts once the portal answers with the
/// session it opened. Both answers come as a Request's Response signal, so
/// neither blocks the main loop.
fn create_session(bus: &gio::DBusConnection) {
    let options = gtk::glib::VariantDict::new(None);
    options.insert("handle_token", handle_token("create"));
    options.insert("session_handle_token", TOKEN);
    let bus2 = bus.clone();
    let id = bus.signal_subscribe(
        Some(PORTAL),
        Some("org.freedesktop.portal.Request"),
        Some("Response"),
        None,
        None,
        gio::DBusSignalFlags::NONE,
        move |_, _, path, _, _, args| {
            if !path.ends_with(&handle_token("create")) {
                return;
            }
            let code: Option<u32> = args.try_child_get(0).ok().flatten();
            if code != Some(0) {
                refuse("The desktop wouldn’t give Search the key");
                return;
            }
            let results: Option<gtk::glib::Variant> = args.try_child_get(1).ok().flatten();
            let session = results
                .map(|r| gtk::glib::VariantDict::new(Some(&r)))
                .and_then(|d| d.lookup_value("session_handle", None))
                .and_then(|v| v.str().map(str::to_string));
            match session {
                Some(session) => {
                    STATE.with(|s| s.borrow_mut().session = Some(session.clone()));
                    STATE.with(|s| s.borrow_mut().refusal = None);
                    bind(&bus2, &session);
                }
                None => refuse("The desktop wouldn’t give Search the key"),
            }
        },
    );
    STATE.with(|s| s.borrow_mut().watching.push(id));
    // Asked without waiting: the portal can take seconds to answer, and a
    // window that waits on it is one Hyprland calls not responding.
    bus.call(
        Some(PORTAL),
        PATH,
        SHORTCUTS,
        "CreateSession",
        Some(&(options.to_variant(),).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        5000,
        gio::Cancellable::NONE,
        |answer| {
            if answer.is_err() {
                refuse("This desktop has no key to give (no GlobalShortcuts portal)");
            }
        },
    );
}

/// The shortcuts this session asks for: one, named `launcher`, with the
/// trigger Settings recorded. The compositor may bind another instead, and
/// then its own keyboard settings are where it is changed.
fn shortcuts(combo: &KeyCombo) -> gtk::glib::Variant {
    let one = gtk::glib::VariantDict::new(None);
    one.insert("description", "Raise Search’s address field");
    one.insert("preferred_trigger", trigger(combo));
    gtk::glib::Variant::array_from_iter_with_type(
        &gtk::glib::VariantTy::new("(sa{sv})").unwrap(),
        [(ID.to_string(), one.to_variant()).to_variant()],
    )
}

fn bind(bus: &gio::DBusConnection, session: &str) {
    let Some(combo) = STATE.with(|s| s.borrow().current.clone()) else {
        return;
    };
    let options = gtk::glib::VariantDict::new(None);
    options.insert("handle_token", handle_token("bind"));
    let session_path = gtk::glib::Variant::from(
        gtk::glib::variant::ObjectPath::try_from(session.to_string())
            .unwrap_or_else(|_| gtk::glib::variant::ObjectPath::try_from("/").unwrap()),
    );
    // Without waiting, as CreateSession: a portal that asks the user
    // first answers only when they have.
    bus.call(
        Some(PORTAL),
        PATH,
        SHORTCUTS,
        "BindShortcuts",
        Some(&(session_path, shortcuts(&combo), "", options.to_variant()).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        60_000,
        gio::Cancellable::NONE,
        |answer| {
            if answer.is_err() {
                refuse("The desktop wouldn’t bind the key");
            }
        },
    );
}

/// Once, at launch: the key follows the switch and the key chosen
/// (upstream's Launcher.start, which wires `HotKey.pressed` and refreshes).
pub fn start() {
    on_press(|| {
        if let Some(app) = gio::Application::default() {
            app.activate_action("launcher", None);
        }
    });
    refresh();
}

/// The key asked of the desktop, or given back, as things are now: the
/// switch off or no key chosen means no key held (upstream's
/// Launcher.refresh).
pub fn refresh() {
    let key = crate::prefs::with(|p| p.launcher_key());
    let on = crate::prefs::with(|p| p.launcher());
    let combo = if on { from_text(&key) } else { None };
    match combo {
        Some(combo) => set(&combo),
        None => {
            clear();
            STATE.with(|s| s.borrow_mut().refusal = None);
        }
    }
}

/// A key as the pref holds it: how `platform::keys::display` writes one,
/// "Ctrl+Shift+Space", read back into the combo it came from.
pub fn from_text(text: &str) -> Option<KeyCombo> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let mut key = "";
    let (mut ctrl, mut alt, mut shift) = (false, false, false);
    for part in text.split('+') {
        match part.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" => ctrl = true,
            "alt" | "option" => alt = true,
            "shift" => shift = true,
            "" => key = "+",
            _ => key = part.trim(),
        }
    }
    if key.is_empty() || !(ctrl || alt || shift) {
        return None;
    }
    let key = match key.to_ascii_lowercase().as_str() {
        "enter" => "return".to_string(),
        "backspace" => "delete".to_string(),
        "esc" => "escape".to_string(),
        k => k.to_string(),
    };
    // Written as this keyboard says it: Ctrl is ⌘'s place (keys::held),
    // Alt is ⌥'s, Shift is ⇧'s.
    Some(KeyCombo::new(&key, ctrl, shift, alt, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The trigger the portal is asked for, written as the spec has it.
    #[test]
    fn the_trigger_says_the_modifiers_then_the_key() {
        assert_eq!(trigger(&KeyCombo::cmd("space").shift()), "CTRL+SHIFT+space");
        assert_eq!(trigger(&KeyCombo::cmd("l")), "CTRL+l");
        assert_eq!(
            trigger(&KeyCombo::new("space", false, true, true, false)),
            "ALT+SHIFT+space"
        );
        // ⌃ away from Tab is Ctrl+Alt here, as platform::keys has it.
        assert_eq!(trigger(&KeyCombo::ctl("1")), "CTRL+ALT+1");
        // A key with no character of its own keeps its keysym name.
        assert_eq!(trigger(&KeyCombo::cmd("return")), "CTRL+Return");
        assert_eq!(trigger(&KeyCombo::cmd("f5")), "CTRL+F5");
    }

    /// The pref's text read back, and what won't do: a key with no
    /// modifier held is no key at all (upstream's `combo.isUsable`).
    #[test]
    fn a_key_is_read_back_from_what_settings_wrote() {
        let combo = from_text("Ctrl+Shift+Space").unwrap();
        assert_eq!(combo.key, "space");
        assert!(combo.command && combo.shift);
        assert_eq!(crate::platform::keys::display(&combo), "Ctrl+Shift+Space");
        // ⇧ alone is a key the compositor will take, and what Settings
        // offers in one click (launcher::SUGGESTED).
        assert_eq!(trigger(&from_text("Shift+Space").unwrap()), "SHIFT+space");
        assert!(from_text("Space").is_none(), "no modifier, no key");
        assert!(from_text("").is_none());
        assert!(from_text("   ").is_none());
    }

    /// What Settings offers in one click is a key the portal can be asked
    /// for (launcher::SUGGESTED).
    #[test]
    fn the_suggested_key_round_trips() {
        let combo = from_text(crate::launcher::SUGGESTED).unwrap();
        assert_eq!(trigger(&combo), "SHIFT+space");
    }

    /// Nothing is bound with the switch off or no key chosen, and no
    /// refusal is left over from an earlier key.
    #[test]
    fn no_key_without_the_switch() {
        crate::prefs::with(|p| p.set_launcher(false));
        refresh();
        assert!(!is_set());
        assert!(refusal().is_none());
    }
}
