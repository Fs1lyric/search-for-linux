//! Port of EngineSuggest.swift: Settings › General › Suggestions from your
//! search engine (idea 347): the words your engine thinks you are typing,
//! under the field's own rows. Off unless turned on, because it means what
//! you type leaves the computer as you type it. Never from a private tab, and
//! never for something that looks like an address, a file, an email or a key:
//! those are sent nowhere, whatever the switch says.

use crate::engine::{self, Engine};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// How long typing has to pause before a question goes out.
pub const PAUSE_MS: u64 = 120;
/// An answer later than this is no use to someone typing.
pub const PATIENCE: f64 = 0.8;
/// At most this many rows from the engine.
pub const MOST: usize = 6;
/// Longer than this, it is a paragraph or a paste, not a search.
pub const LONGEST: usize = 80;

/// Where each engine answers, OpenSearch's JSON ["words", ["…", …]]. A custom
/// engine has none we could know unless one is given in Settings › Browsing ›
/// Search with (`custom`), and shows nothing until then.
pub fn endpoint(engine: Engine, custom: &str) -> Option<String> {
    Some(
        match engine {
            Engine::Google => {
                "https://suggestqueries.google.com/complete/search?client=firefox&q=%s"
            }
            Engine::Duckduckgo => "https://duckduckgo.com/ac/?q=%s&type=list",
            Engine::Bing => "https://www.bing.com/osjson.aspx?query=%s",
            Engine::Ecosia => "https://ac.ecosia.org/autocomplete?q=%s&type=list",
            Engine::Startpage => "https://www.startpage.com/osuggestions?q=%s",
            Engine::Kagi => "https://kagi.com/api/autosuggest?q=%s",
            Engine::Brave => "https://search.brave.com/api/suggest?q=%s",
            Engine::Qwant => "https://api.qwant.com/api/suggest/?q=%s&client=opensearch",
            Engine::Custom => return custom_endpoint(custom),
        }
        .to_string(),
    )
}

fn loopback_host(written: &str) -> bool {
    url::Url::parse(&written.replace("%s", "x"))
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_lowercase()))
        .is_some_and(|h| h == "127.0.0.1" || h == "localhost")
}

/// A custom engine's address as given in Settings, when it is one the field
/// may ask: https, and with %s where the words go. Empty, or anything else,
/// and it has no suggestions. In a test run this computer's fake engine on
/// loopback is allowed too, as the test address is.
fn custom_endpoint(custom: &str) -> Option<String> {
    let written = engine::written(custom);
    if !engine::accepts(&written) {
        return None;
    }
    let lower = written.to_lowercase();
    if lower.starts_with("https://") {
        return Some(written);
    }
    if crate::store::testing() && lower.starts_with("http://") && loopback_host(&written) {
        return Some(written);
    }
    None
}

/// The question for these words, or none when there is nowhere to ask. Only
/// ever https — except, in a test run, a fake engine on this computer.
pub fn url(words: &str, engine: Engine, custom: &str, test: Option<&str>) -> Option<String> {
    let template = test
        .map(String::from)
        .or_else(|| endpoint(engine, custom))?;
    let out = engine::url(words, &template)?;
    let u = url::Url::parse(&out).ok()?;
    let scheme = u.scheme().to_lowercase();
    let loopback = matches!(u.host_str(), Some("127.0.0.1") | Some("localhost"));
    if scheme == "https" {
        return Some(out);
    }
    if test.is_some() && scheme == "http" && loopback {
        return Some(out);
    }
    // custom_endpoint has already said this one may be asked.
    if engine == Engine::Custom && crate::store::testing() && scheme == "http" && loopback {
        return Some(out);
    }
    None
}

/// The fake engine a test run asks instead, if it set one. Never read outside
/// a test run.
pub fn test_endpoint() -> Option<String> {
    if !crate::store::testing() {
        return None;
    }
    crate::store::settings()
        .string("suggest.testURL")
        .filter(|t| !t.is_empty())
}

/// Whether these words may leave the computer at all. Only plain words do:
/// nothing with a scheme, nothing shaped like a host, a path or an email,
/// nothing long, and nothing that reads like a password or a key.
pub fn sendable(typed: &str) -> bool {
    let text = typed.trim();
    if text.is_empty() || text.chars().count() > LONGEST {
        return false;
    }
    if text.contains(['\n', '\r']) {
        return false;
    }
    // An address the field would go to: a scheme, a host, localhost, an IP.
    if crate::address::url(text).is_some() {
        return false;
    }
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let first = tokens.first().copied().unwrap_or(text);
    // A scheme, of any kind: mailto:x, javascript:…, localhost:3000.
    if first.chars().next().is_some_and(char::is_alphabetic)
        && let Some(colon) = first.find(':')
        && colon + 1 < first.len()
        && first[..colon]
            .chars()
            .all(|c| c.is_alphanumeric() || "+.-".contains(c))
    {
        return false;
    }
    // A path on this computer, or one of a project's files.
    if first.starts_with('/')
        || first.starts_with('~')
        || first.starts_with("./")
        || first.starts_with("../")
        || text.contains('\\')
    {
        return false;
    }
    for token in &tokens {
        // Host-like (a dot and no space within it) or a path (a slash).
        if tokens.len() == 1 && (token.contains('.') || token.contains('/')) {
            return false;
        }
        // An email address, anywhere in it.
        if token.contains('@') && token.contains('.') {
            return false;
        }
        if secret_like(token) {
            return false;
        }
    }
    true
}

/// A long run with no space that mixes letters and digits, or reads as a
/// key's encoding: a password, a token, a card or account number.
pub fn secret_like(token: &str) -> bool {
    let count = token.chars().count();
    let letters = token.chars().any(char::is_alphabetic);
    let digits = token.chars().any(char::is_numeric);
    if count >= 12 && letters && digits {
        return true;
    }
    // A long number: a card, a phone, an account.
    if count >= 9 && digits && token.chars().all(|c| c.is_numeric() || c == '-') {
        return true;
    }
    // Long and unbroken, in the alphabet keys are written in.
    count >= 24
        && token
            .chars()
            .all(|c| c.is_ascii() && (c.is_alphanumeric() || "+/=_-".contains(c)))
}

/// The words in an OpenSearch answer, ["what was asked", ["one", "two"]]:
/// trimmed, each once, none the same as what was typed, at most `MOST`.
pub fn parse(data: &[u8], asked: &str) -> Vec<String> {
    let Ok(serde_json::Value::Array(top)) = serde_json::from_slice::<serde_json::Value>(data)
    else {
        return vec![];
    };
    let Some(serde_json::Value::Array(words)) = top.get(1).filter(|_| top.len() >= 2) else {
        return vec![];
    };
    let typed = asked.trim().to_lowercase();
    let mut seen = std::collections::HashSet::from([typed]);
    let mut out = vec![];
    for word in words {
        let Some(word) = word.as_str() else { continue };
        let clean = word.trim();
        if clean.is_empty()
            || clean.chars().count() > 200
            || clean.contains(['\n', '\r'])
            || !seen.insert(clean.to_lowercase())
        {
            continue;
        }
        out.push(clean.to_string());
        if out.len() == MOST {
            break;
        }
    }
    out
}

/// One session for every question: nothing kept on disk, no cookies
/// either way, no credentials, no cache, and a short timeout. Kept by
/// `proxy::kept`, so a proxy turned on mid-run is fetched through rather
/// than ignored until the browser is started again (Proxy.swift).
fn session() -> soup::Session {
    crate::proxy::kept("suggest", || {
        use soup::prelude::*;
        let s = soup::Session::builder().max_conns_per_host(2).build();
        s.set_timeout(PATIENCE.ceil() as u32);
        s.set_idle_timeout(30);
        s
    })
}

/// One question at a time: each new one waits out the pause and cancels the
/// one before, so an answer to "coff" never lands on "coffee".
#[derive(Default)]
pub struct EngineSuggester {
    cancel: RefCell<Option<soup::gio::Cancellable>>,
    timer: RefCell<Option<gtk::glib::SourceId>>,
    round: Cell<u64>,
    pub asked: Cell<u32>,
    pub cancelled: Cell<u32>,
    pub too_slow: Cell<u32>,
}

impl EngineSuggester {
    pub fn ask(self: &Rc<Self>, url: &str, words: &str, answer: impl Fn(Vec<String>) + 'static) {
        use soup::prelude::*;
        self.stop();
        self.round.set(self.round.get() + 1);
        let mine = self.round.get();
        let me = Rc::downgrade(self);
        let (url, words) = (url.to_string(), words.to_string());
        let id = gtk::glib::timeout_add_local_once(
            std::time::Duration::from_millis(PAUSE_MS),
            move || {
                let Some(me) = me.upgrade() else { return };
                *me.timer.borrow_mut() = None;
                if me.round.get() != mine {
                    return;
                }
                me.asked.set(me.asked.get() + 1);
                let Some(message) = soup::Message::new("GET", &url).ok() else {
                    return;
                };
                // An engine that answers by sending us somewhere else isn't
                // followed there: the words would go to a host nobody picked.
                message.add_flags(soup::MessageFlags::NO_REDIRECT);
                if let Some(h) = message.request_headers() {
                    h.append("Accept", "application/json, text/javascript;q=0.9");
                }
                // Never a password: only the server's own certificate is judged.
                message.connect_authenticate(|_, auth, _| {
                    auth.cancel();
                    false
                });
                let cancel = soup::gio::Cancellable::new();
                *me.cancel.borrow_mut() = Some(cancel.clone());
                let started = std::time::Instant::now();
                let weak = Rc::downgrade(&me);
                {
                    let s = session();
                    let m2 = message.clone();
                    s.send_and_read_async(
                        &message,
                        gtk::glib::Priority::DEFAULT,
                        Some(&cancel),
                        move |res| {
                            let Some(me) = weak.upgrade() else { return };
                            if me.round.get() != mine {
                                return;
                            }
                            *me.cancel.borrow_mut() = None;
                            match res {
                                Ok(bytes) if m2.status() == soup::Status::Ok => {
                                    if started.elapsed().as_secs_f64() > PATIENCE {
                                        me.too_slow.set(me.too_slow.get() + 1);
                                        return;
                                    }
                                    answer(parse(&bytes, &words));
                                }
                                Err(e) if e.matches(soup::gio::IOErrorEnum::TimedOut) => {
                                    me.too_slow.set(me.too_slow.get() + 1)
                                }
                                _ => {}
                            }
                        },
                    );
                }
            },
        );
        *self.timer.borrow_mut() = Some(id);
    }

    /// Nothing is waiting any more: the field emptied, or went away, or what
    /// is in it isn't to be sent.
    pub fn stop(&self) {
        let timer = self.timer.borrow_mut().take();
        let cancel = self.cancel.borrow_mut().take();
        if timer.is_none() && cancel.is_none() {
            return;
        }
        if let Some(t) = timer {
            t.remove();
        }
        if let Some(c) = cancel {
            use soup::gio::prelude::*;
            c.cancel();
        }
        self.cancelled.set(self.cancelled.get() + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_token() -> String {
        ["gh", "p_", "0000Fake1111Token2222Shape3333Only44"].concat()
    }

    #[test]
    fn open_search_answers_are_read() {
        let google = r#"["coffee",["coffee shop","coffee shop nantes","Coffee","coffee pot"],[],{"google:suggestsubtypes":[[512]]}]"#;
        assert_eq!(
            parse(google.as_bytes(), "coffee"),
            ["coffee shop", "coffee shop nantes", "coffee pot"]
        );
        let plain = r#"["café",["café","café del mar"," café au lait ","café del mar"]]"#;
        assert_eq!(
            parse(plain.as_bytes(), "Café "),
            ["café del mar", "café au lait"]
        );
    }

    #[test]
    fn answers_are_capped_at_six() {
        assert_eq!(
            parse(br#"["a",["a1","a2","a3","a4","a5","a6","a7","a8"]]"#, "a").len(),
            6
        );
    }

    #[test]
    fn anything_else_is_nothing() {
        for junk in [
            "",
            "null",
            "{}",
            r#"{"query":"x","suggestions":["y"]}"#,
            r#"["x"]"#,
            r#"["x","y"]"#,
            r#"["x",[1,2,{"a":1}]]"#,
            "<html>nope</html>",
            r#"["x",["","  ","line\nbreak"]]"#,
        ] {
            assert!(parse(junk.as_bytes(), "x").is_empty(), "{junk}");
        }
        let long = "x".repeat(300);
        assert!(parse(format!(r#"["x",["{long}"]]"#).as_bytes(), "x").is_empty());
    }

    #[test]
    fn every_engine_but_custom_has_an_https_address() {
        for e in Engine::ALL {
            if e == Engine::Custom {
                assert!(endpoint(e, "").is_none());
                assert!(url("coffee", e, "", None).is_none());
                continue;
            }
            let u = url("café crème", e, "", None).unwrap();
            assert!(u.starts_with("https://"), "{}", e.title());
            assert!(u.contains("caf%C3%A9%20cr%C3%A8me"), "{u}");
        }
        assert_eq!(
            url("a&b", Engine::Google, "", None).unwrap(),
            "https://suggestqueries.google.com/complete/search?client=firefox&q=a%26b"
        );
        assert_eq!(
            url("x y", Engine::Qwant, "", None).unwrap(),
            "https://api.qwant.com/api/suggest/?q=x%20y&client=opensearch"
        );
    }

    #[test]
    fn a_custom_engine_can_be_given_its_own_address() {
        assert!(endpoint(Engine::Custom, "").is_none(), "none unless given");
        assert!(endpoint(Engine::Custom, "  ").is_none());
        for bad in [
            "http://suggest.example/?q=%s",
            "ftp://suggest.example/?q=%s",
            "file:///tmp/%s",
            "https://suggest.example/",
            "not a url",
            "javascript://alert(%s)",
        ] {
            assert!(endpoint(Engine::Custom, bad).is_none(), "{bad}");
            assert!(url("a", Engine::Custom, bad, None).is_none(), "{bad}");
        }
        let template = "https://suggest.example/complete?q=%s";
        assert_eq!(
            endpoint(Engine::Custom, template).as_deref(),
            Some(template)
        );
        let u = url("café crème", Engine::Custom, template, None).unwrap();
        assert!(u.starts_with("https://suggest.example/"));
        assert!(u.contains("caf%C3%A9%20cr%C3%A8me"), "{u}");
        assert_eq!(
            endpoint(Engine::Custom, "https://x.example/?q={searchTerms}").as_deref(),
            Some("https://x.example/?q=%s")
        );
        assert_eq!(
            endpoint(Engine::Custom, "x.example/?q=%s").as_deref(),
            Some("https://x.example/?q=%s")
        );
        assert!(url("a", Engine::Custom, "http://127.0.0.1:9/s?q=%s", None).is_some());
        assert!(url("a", Engine::Custom, "http://suggest.example/?q=%s", None).is_none());
    }

    #[test]
    fn only_https_or_a_test_runs_loopback() {
        assert!(url("a", Engine::Google, "", Some("http://127.0.0.1:9/s?q=%s")).is_some());
        assert!(url("a", Engine::Google, "", Some("http://localhost:9/s?q=%s")).is_some());
        assert!(url("a", Engine::Google, "", Some("http://example.com/s?q=%s")).is_none());
        assert!(url("a", Engine::Google, "", Some("ftp://127.0.0.1/s?q=%s")).is_none());
        assert!(url("a", Engine::Google, "", Some("file:///tmp/%s")).is_none());
    }

    #[test]
    fn plain_words_are_sent() {
        for w in [
            "coffee",
            "coffee shop near me",
            "café crème",
            "iphone 15 pro",
            "how to tie a tie",
            "what is node.js",
            "c++ tutorial",
            "東京 天気",
            "re: meeting notes",
            "10:30 train",
        ] {
            assert!(sendable(w), "{w}");
        }
    }

    #[test]
    fn addresses_are_never_sent() {
        for a in [
            "https://example.com",
            "http://x",
            "example.com",
            "www.apple.com/mac",
            "localhost",
            "localhost:3000",
            "127.0.0.1",
            "192.168.1.1:8080",
            "[::1]:3000",
            "mailto:me@x.com",
            "javascript:alert(1)",
            "about:blank",
            "data:text/html,x",
            "file:///etc/hosts",
            "node.js",
            "a/b",
            "foo.bar",
            "ftp://files",
            "chrome-extension://abc",
        ] {
            assert!(!sendable(a), "{a}");
        }
    }

    #[test]
    fn paths_are_never_sent() {
        for p in [
            "/Users/drice/Documents/taxes.pdf",
            "~/Desktop",
            "./build.sh",
            "../secret",
            "C:\\Users\\x",
            "src/main.swift",
        ] {
            assert!(!sendable(p), "{p}");
        }
    }

    #[test]
    fn secrets_and_personal_details_are_never_sent() {
        let many = "word ".repeat(17);
        let token = fake_token();
        for s in [
            "hunter2hunter2x",
            "sk-proj-4f9aX2kQ7",
            &token,
            "AKIAIOSFODNN7EXAMPLE",
            "correcthorsebatterystaplecorrecthorse",
            "4111111111111111",
            "4111-1111-1111-1111",
            "my password is Tr0ub4dor&3xyzzy",
            "drice@officecommun.com",
            "write to me@example.org",
            "line one\nline two",
            &many,
        ] {
            assert!(!sendable(s), "{s}");
        }
    }

    #[test]
    fn empty_is_never_sent() {
        for b in ["", " ", "\n", "\t "] {
            assert!(!sendable(b));
        }
    }
}
