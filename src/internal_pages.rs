//! Port of InternalPages.swift: Search's own pages at search://.
//! (Settings, History and Downloads are drawn as pages; their full panes
//! come with B12.)

use webkit6::prelude::*;

/// Search's own pages: search://settings, search://history and the rest.
pub const SCHEME: &str = "search";

/// Which of Search's own pages, and where inside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Settings,
    History,
    Downloads,
    Bookmarks,
    Passwords,
    Archive,
    Importing,
    Notes,
}

impl Kind {
    pub const ALL: [Kind; 8] = [
        Kind::Settings,
        Kind::History,
        Kind::Downloads,
        Kind::Bookmarks,
        Kind::Passwords,
        Kind::Archive,
        Kind::Importing,
        Kind::Notes,
    ];

    pub fn raw(self) -> &'static str {
        match self {
            Kind::Settings => "settings",
            Kind::History => "history",
            Kind::Downloads => "downloads",
            Kind::Bookmarks => "bookmarks",
            Kind::Passwords => "passwords",
            Kind::Archive => "archive",
            Kind::Importing => "import",
            Kind::Notes => "release-notes",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Kind::Settings => "Settings",
            Kind::History => "History",
            Kind::Downloads => "Downloads",
            Kind::Bookmarks => "Bookmarks",
            Kind::Passwords => "Passwords",
            Kind::Archive => "Archived Tabs",
            Kind::Importing => "Bring Things Over",
            Kind::Notes => "What's New",
        }
    }

    /// The page's symbol in its row (InternalPage.symbol), as the icon
    /// name GTK knows it by.
    pub fn icon(self) -> &'static str {
        match self {
            // gearshape
            Kind::Settings => "emblem-system-symbolic",
            // clock
            Kind::History => "document-open-recent-symbolic",
            // arrow.down.circle
            Kind::Downloads => "folder-download-symbolic",
            // book
            Kind::Bookmarks => "user-bookmarks-symbolic",
            // key
            Kind::Passwords => "dialog-password-symbolic",
            // archivebox
            Kind::Archive => "package-x-generic-symbolic",
            // square.and.arrow.down
            Kind::Importing => "document-save-symbolic",
            // sparkles
            Kind::Notes => "starred-symbolic",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InternalPage {
    pub kind: Kind,
    /// Settings' section, or the browser Bring Things Over starts at.
    pub detail: Option<String>,
}

impl InternalPage {
    pub fn new(kind: Kind, detail: Option<&str>) -> InternalPage {
        InternalPage {
            kind,
            detail: detail.filter(|d| !d.is_empty()).map(String::from),
        }
    }

    /// search://settings, search://settings/privacy, search://import/Arc.
    pub fn from_url(url: &str) -> Option<InternalPage> {
        let u = url::Url::parse(url).ok()?;
        if !u.scheme().eq_ignore_ascii_case(SCHEME) {
            return None;
        }
        let host = u.host_str()?.to_lowercase();
        // search://extensions is Settings › Extensions, as chrome://extensions
        // is where people look for it.
        if host == "extensions" {
            return Some(InternalPage::new(Kind::Settings, Some("extensions")));
        }
        let kind = Kind::ALL.into_iter().find(|k| k.raw() == host)?;
        let rest = percent_encoding::percent_decode_str(u.path().trim_matches('/'))
            .decode_utf8_lossy()
            .into_owned();
        Some(InternalPage::new(kind, Some(&rest)))
    }

    pub fn url(&self) -> String {
        let mut text = format!("{SCHEME}://{}", self.kind.raw());
        if let Some(d) = &self.detail {
            const PATH: &percent_encoding::AsciiSet = &percent_encoding::CONTROLS
                .add(b' ')
                .add(b'"')
                .add(b'#')
                .add(b'<')
                .add(b'>')
                .add(b'?')
                .add(b'`')
                .add(b'{')
                .add(b'}');
            text += "/";
            text += &percent_encoding::utf8_percent_encode(d, PATH).to_string();
        }
        text
    }

    pub fn title(&self) -> &'static str {
        self.kind.title()
    }

    /// Drawn as a native panel in its tab, with no web view: so far the
    /// pages ported as upstream draws them (the rest are still HTML, see
    /// PLAN.md's rework list).
    pub fn native(&self) -> bool {
        matches!(
            self.kind,
            Kind::Archive
                | Kind::History
                | Kind::Downloads
                | Kind::Bookmarks
                | Kind::Passwords
                | Kind::Importing
                | Kind::Settings
                | Kind::Notes
        )
    }
}

/// The panel a native page's tab shows.
pub fn panel(page: &InternalPage, browser: &crate::browser::BrowserRef) -> gtk::Widget {
    use gtk::prelude::*;
    match page.kind {
        Kind::Archive => crate::archive::panel(browser),
        Kind::History => crate::recall::history_panel(browser),
        Kind::Downloads => crate::recall::downloads_panel(false, None),
        Kind::Bookmarks => crate::bookmarks_panel::panel(browser),
        Kind::Passwords => crate::passwords_panel::panel(browser),
        Kind::Importing => crate::import_panel::panel(browser, page.detail.as_deref()),
        // Every version's notes (WhatsNew.swift's ReleaseNotesPanel).
        Kind::Notes => crate::whats_new::release_notes_page(),
        Kind::Settings => crate::settings_panel::panel(
            browser,
            page.detail
                .as_deref()
                .and_then(crate::settings::Page::named),
        ),
        _ => gtk::Box::new(gtk::Orientation::Vertical, 0).upcast(),
    }
}

pub fn register() {
    // Search's own context, not WebContext::default(): see web::context.
    let ctx = crate::web::context();
    ctx.register_uri_scheme(SCHEME, |req| {
        let path = req.uri().map(|u| u.to_string()).unwrap_or_default();
        let page = path
            .trim_start_matches("search://")
            .trim_end_matches('/')
            .to_string();
        let html = crate::internal_pages::page(&page);
        let bytes = gtk::glib::Bytes::from_owned(html.into_bytes());
        let stream = gtk::gio::MemoryInputStream::from_bytes(&bytes);
        req.finish(&stream, bytes.len() as i64, Some("text/html"));
    });
    if let Some(sec) = ctx.security_manager() {
        sec.register_uri_scheme_as_secure(SCHEME);
        sec.register_uri_scheme_as_local(SCHEME);
    }
}

#[cfg(test)]
mod page_tests {
    use super::*;

    /// InternalPage.symbol: each page's own symbol in the row, never a
    /// letter; Settings is the gear.
    #[test]
    fn every_page_has_its_symbol() {
        assert_eq!(Kind::Settings.icon(), "emblem-system-symbolic");
        for k in Kind::ALL {
            assert!(k.icon().ends_with("-symbolic"), "{k:?}");
        }
    }

    #[test]
    fn addresses_go_both_ways() {
        let p = InternalPage::from_url("search://settings/privacy").unwrap();
        assert_eq!(p.kind, Kind::Settings);
        assert_eq!(p.detail.as_deref(), Some("privacy"));
        assert_eq!(p.url(), "search://settings/privacy");
        assert_eq!(
            InternalPage::from_url("search://archive").unwrap().url(),
            "search://archive"
        );
        assert_eq!(
            InternalPage::from_url("search://import/Arc")
                .unwrap()
                .detail
                .as_deref(),
            Some("Arc")
        );
        assert_eq!(
            InternalPage::from_url("search://release-notes")
                .unwrap()
                .kind,
            Kind::Notes
        );
        assert!(InternalPage::from_url("search://nowhere").is_none());
        assert!(InternalPage::from_url("https://settings").is_none());
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn shell(title: &str, body: &str) -> String {
    let dark = crate::style::dark();
    let (ground, ink, muted, hair, hover) = if dark {
        ("#1c1c1c", "#ededed", "#949494", "#333", "#262626")
    } else {
        ("#fff", "#171717", "#8c8c8c", "#e8e8e8", "#f6f6f6")
    };
    format!(
        r#"<!doctype html><html><head><meta charset=utf-8><title>{t}</title><style>
body{{margin:0;background:{ground};color:{ink};font:13px/1.5 system-ui,sans-serif}}
main{{max-width:720px;margin:56px auto;padding:0 24px}}
h1{{font-size:15px;font-weight:500;margin:0 0 18px}}
a{{color:inherit;text-decoration:none}}
.row{{display:flex;gap:12px;padding:7px 10px;border-radius:9px}}
.row:hover{{background:{hover}}}
.addr{{color:{muted};white-space:nowrap;overflow:hidden;text-overflow:ellipsis}}
.when{{color:{muted};margin-left:auto;white-space:nowrap}}
.empty{{color:{muted}}}
hr{{border:0;border-top:1px solid {hair};margin:18px 0}}
</style></head><body><main><h1>{t}</h1>{body}</main></body></html>"#,
        t = esc(title)
    )
}

pub fn page(name: &str) -> String {
    match name {
        "history" => {
            let rows = crate::history::with(|h| h.everything(""));
            let body = if rows.is_empty() {
                "<p class=empty>Nothing yet.</p>".to_string()
            } else {
                rows.iter()
                    .take(500)
                    .map(|r| {
                        let title = if r.title.is_empty() { r.address.clone() } else { r.title.clone() };
                        format!(r#"<a class=row href="{u}"><span>{t}</span><span class=addr>{a}</span></a>"#, u = esc(&r.url), t = esc(&title), a = esc(&r.address))
                    })
                    .collect::<String>()
            };
            shell("History", &body)
        }
        "downloads" => {
            let rows = crate::fetching::RECENT.with(|r| r.borrow().clone());
            let body = if rows.is_empty() {
                format!(
                    "<p class=empty>Nothing downloaded yet. Downloads go to {}.</p>",
                    esc(&crate::prefs::with(|p| p.downloads()).to_string_lossy())
                )
            } else {
                rows.iter()
                    .map(|(dest, url)| format!(r#"<a class=row href="{d}"><span>{n}</span><span class=addr>{u}</span></a>"#, d = esc(dest), n = esc(dest.rsplit('/').next().unwrap_or(dest)), u = esc(url)))
                    .collect()
            };
            shell("Downloads", &body)
        }
        "bookmarks" => {
            fn rows(nodes: &[crate::bookmarks::Bookmark], depth: usize, out: &mut String) {
                for n in nodes {
                    let pad = depth * 18 + 10;
                    if n.is_folder() {
                        out.push_str(&format!(r#"<div class=row style="padding-left:{pad}px;font-weight:500">{}</div>"#, esc(&n.title)));
                        rows(n.children.as_deref().unwrap_or_default(), depth + 1, out);
                    } else if let Some(u) = &n.url {
                        out.push_str(&format!(r#"<a class=row style="padding-left:{pad}px" href="{u}"><span>{t}</span><span class=addr>{a}</span></a>"#, u = esc(u), t = esc(&n.label()), a = esc(&crate::address::pretty(u))));
                    }
                }
            }
            let mut body = String::new();
            crate::bookmarks::with(|b| rows(&b.roots, 0, &mut body));
            if body.is_empty() {
                body = "<p class=empty>No bookmarks yet. Ctrl+D bookmarks the page in front.</p>"
                    .into();
            }
            shell("Bookmarks", &body)
        }
        "passwords" => {
            let kept = crate::vault::all();
            let body = if kept.is_empty() {
                "<p class=empty>No saved passwords. Search offers to save one once a sign-in has worked, or Settings › General › Bring things over brings them in.</p>".to_string()
            } else {
                kept.iter()
                    .map(|k| {
                        format!(
                            r#"<div class=row><span>{h}</span><span class=addr>{u}</span></div>"#,
                            h = esc(&k.host),
                            u = esc(if k.user.is_empty() {
                                "(no user name)"
                            } else {
                                &k.user
                            })
                        )
                    })
                    .collect()
            };
            shell("Passwords", &body)
        }
        n if n.starts_with("hidden") => {
            // Hidden.swift: what is hidden on one site, each to show again.
            let host = n.strip_prefix("hidden/").unwrap_or("").to_string();
            let veils = crate::curtain::with(|c| c.veils(Some(&host)));
            let body = if veils.is_empty() {
                format!(
                    "<p class=empty>Nothing is hidden on {}. Ctrl+Shift+H, then click what should go.</p>",
                    esc(&host)
                )
            } else {
                veils.iter()
                    .map(|v| format!(r#"<div class=row><span>{l}</span><span class=addr>{s}</span><button onclick="window.webkit.messageHandlers.searchSettings.postMessage(JSON.stringify({{key:'unhide',value:'{h}|' + {sel}}}));this.closest('.row').remove()">Show again</button></div>"#,
                        l = esc(&v.label), s = esc(&v.selector), h = esc(&host), sel = esc(&serde_json::to_string(&v.selector).unwrap_or_default())))
                    .collect()
            };
            shell(&format!("Hidden on {host}"), &body)
        }
        _ => crate::settings::page(),
    }
}
