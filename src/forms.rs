//! Port of Forms.swift: sign-in boxes found, what was sent kept for the save
//! offer, and saved accounts filled when asked. The page side is upstream's
//! script, verbatim (assets/js/Forms.*.js), talking through `officeForms`.

pub const NAME: &str = "officeForms";
pub const SCRIPT: &str = include_str!("../assets/js/Forms.script.js");
pub const WITHOUT_PASSKEYS: &str = include_str!("../assets/js/Forms.withoutPasskeys.js");

/// What the page said.
#[derive(Debug, PartialEq)]
pub enum Said {
    Form,
    Submit {
        user: String,
        password: String,
    },
    Name(String),
    Settled,
    /// A box took the caret: where it is on the page, and what it wants.
    Focus {
        rect: Option<(f64, f64, f64, f64)>,
        typing: bool,
        passwords: bool,
        code: bool,
        /// A first step's name box: a pick puts in the name alone.
        name: bool,
        /// Clearly a sign-in's: the site's other hosts' accounts too.
        wide: bool,
        /// Not a sign-in's, but something on your own card (me_card.rs):
        /// what it takes, as autocomplete names it ("email", "postal-code").
        contact: Option<String>,
        /// For that: the page's own number for the box, which a pick has to
        /// find the caret still in.
        box_: Option<i64>,
    },
    Fullscreen(bool),
}

pub fn read(body: &serde_json::Value) -> Option<Said> {
    let s = |k: &str| {
        body.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let b = |k: &str, d: bool| body.get(k).and_then(|v| v.as_bool()).unwrap_or(d);
    Some(match body.get("kind")?.as_str()? {
        "form" => Said::Form,
        "submit" => Said::Submit {
            user: s("user"),
            password: s("password"),
        },
        "name" => Said::Name(s("user")),
        "settled" => Said::Settled,
        "focus" => {
            let rect = body.get("rect").and_then(|r| {
                let n = |k: &str| r.get(k).and_then(|v| v.as_f64());
                Some((n("x")?, n("y")?, n("w")?, n("h")?))
            });
            Said::Focus {
                rect,
                typing: b("typing", false),
                passwords: b("passwords", true),
                code: b("code", false),
                name: b("name", false),
                wide: b("wide", true),
                contact: body
                    .get("contact")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                box_: body.get("box").and_then(|v| v.as_i64()),
            }
        }
        "fullscreen" => Said::Fullscreen(b("on", false)),
        _ => return None,
    })
}

/// Whether a frame is the page's own origin (scheme, host and port).
pub fn same_origin(scheme: &str, host: &str, port: Option<u16>, page: Option<&str>) -> bool {
    let Some(u) = page.and_then(|p| url::Url::parse(p).ok()) else {
        return false;
    };
    let Some(ph) = u
        .host_str()
        .map(|h| h.to_lowercase())
        .filter(|h| !h.is_empty())
    else {
        return false;
    };
    let scheme = scheme.to_lowercase();
    scheme == u.scheme()
        && host.to_lowercase() == ph
        && port.or(u.port_or_known_default()) == u.port_or_known_default()
}

/// The question after a sign-in worked (PageQuestions' SaveOffer).
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub login: crate::vault::Login,
    pub changed: bool,
}

impl Offer {
    pub fn question(&self) -> String {
        let l = &self.login;
        if self.changed {
            format!("Update the password for {} on {}?", l.user, l.host)
        } else if l.user.is_empty() {
            format!("Save this password for {}?", l.host)
        } else {
            format!("Save the password for {} on {}?", l.user, l.host)
        }
    }
}

/// The offer for what was just sent: none when it is already kept as it is,
/// or the site is never asked about; "changed" when only the password is new.
pub fn offer_for(host: &str, user: &str, password: &str, clear: bool) -> Option<Offer> {
    if !crate::prefs::with(|p| p.saves_passwords())
        || crate::vault::is_never(host)
        || password.is_empty()
    {
        return None;
    }
    let kept = crate::vault::kept_for(host)
        .into_iter()
        .find(|k| k.user == user);
    let changed = match &kept {
        Some(k) => {
            if crate::vault::secret(&k.host, &k.user).as_deref() == Some(password) {
                return None;
            }
            true
        }
        None => false,
    };
    Some(Offer {
        login: crate::vault::Login {
            host: host.into(),
            user: user.into(),
            password: password.into(),
            used: None,
            clear,
        },
        changed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn messages() {
        assert_eq!(
            read(&json!({"kind": "submit", "user": "me", "password": "pw"})),
            Some(Said::Submit {
                user: "me".into(),
                password: "pw".into()
            })
        );
        assert_eq!(
            read(
                &json!({"kind": "focus", "typing": true, "rect": {"x": 1.0, "y": 2.0, "w": 3.0, "h": 4.0}})
            ),
            Some(Said::Focus {
                rect: Some((1.0, 2.0, 3.0, 4.0)),
                typing: true,
                passwords: true,
                code: false,
                name: false,
                wide: true,
                contact: None,
                box_: None
            })
        );
        // A box for a detail of your own card: its kind and the page's
        // number for it come with the message.
        assert_eq!(
            read(&json!({"kind": "focus", "typing": true, "contact": "postal-code", "box": 7})),
            Some(Said::Focus {
                rect: None,
                typing: true,
                passwords: true,
                code: false,
                name: false,
                wide: true,
                contact: Some("postal-code".into()),
                box_: Some(7)
            })
        );
        assert_eq!(read(&json!({"kind": "nope"})), None);
        assert!(same_origin("https", "a.com", None, Some("https://a.com/x")));
        assert!(!same_origin(
            "https",
            "b.com",
            None,
            Some("https://a.com/x")
        ));
    }

    #[test]
    fn questions_in_upstreams_words() {
        let l = crate::vault::Login {
            host: "a.com".into(),
            user: "me".into(),
            password: "x".into(),
            used: None,
            clear: false,
        };
        assert_eq!(
            Offer {
                login: l.clone(),
                changed: false
            }
            .question(),
            "Save the password for me on a.com?"
        );
        assert_eq!(
            Offer {
                login: l.clone(),
                changed: true
            }
            .question(),
            "Update the password for me on a.com?"
        );
        let mut n = l;
        n.user.clear();
        assert_eq!(
            Offer {
                login: n,
                changed: false
            }
            .question(),
            "Save this password for a.com?"
        );
    }
}
