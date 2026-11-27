//! Port of PageFind.swift: the page-side part of ⌘F. A count and the range
//! selected by Next always come from the same list, built in Search's own
//! world, which the page cannot see into. The script is upstream's own
//! (assets/js/PageFind.script.js), called with its arguments, never with the
//! query written into its source.

use std::cell::Cell;
use std::rc::Rc;
use webkit6::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FindResult {
    pub count: Option<i64>,
    /// One-based, as shown in the find bar.
    pub index: Option<i64>,
    /// More matches than `count` may follow: the list stops at `LIMIT`
    /// until Next goes past its end.
    pub more: bool,
    pub found: bool,
    pub native_fallback: bool,
    pub whole_words_available: bool,
    pub available: bool,
    pub stale: bool,
}

/// Matches measured at a time; Safari stops counting at the same number.
pub const LIMIT: i64 = 1000;

const SCRIPT: &str = include_str!("../assets/js/PageFind.script.js");

pub const EMPTY: FindResult = FindResult {
    count: Some(0),
    index: None,
    more: false,
    found: false,
    native_fallback: false,
    whole_words_available: true,
    available: true,
    stale: false,
};
pub const UNAVAILABLE: FindResult = FindResult {
    count: None,
    index: None,
    more: false,
    found: false,
    native_fallback: false,
    whole_words_available: true,
    available: false,
    stale: false,
};
pub const STALE: FindResult = FindResult {
    count: None,
    index: None,
    more: false,
    found: false,
    native_fallback: false,
    whole_words_available: true,
    available: false,
    stale: true,
};

/// What the script answered, read as upstream's `update` reads it. None for
/// "pdf" and "cut": WebKit's own find looks there.
pub fn read(value: &serde_json::Value) -> Option<FindResult> {
    let Some(status) = value.get("status").and_then(|s| s.as_str()) else {
        return Some(UNAVAILABLE);
    };
    match status {
        "stale" => Some(STALE),
        "pdf" | "cut" => None,
        "ok" => {
            let (Some(count), Some(index)) = (
                value.get("count").and_then(|c| c.as_i64()),
                value.get("index").and_then(|i| i.as_i64()),
            ) else {
                return Some(UNAVAILABLE);
            };
            Some(FindResult {
                count: Some(count),
                index: if index == 0 { None } else { Some(index) },
                more: value.get("more").and_then(|m| m.as_bool()).unwrap_or(false),
                found: count > 0,
                native_fallback: false,
                whole_words_available: true,
                available: true,
                stale: false,
            })
        }
        _ => Some(UNAVAILABLE),
    }
}

#[derive(Default)]
pub struct PageFind {
    newest_generation: Rc<Cell<u64>>,
}

impl PageFind {
    /// `steps` is how far to move: on a new search, from the first match
    /// (0 lands on it); otherwise from the current one, negative for back.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &self,
        web: &webkit6::WebView,
        query: &str,
        match_case: bool,
        whole_words: bool,
        steps: i64,
        generation: u64,
        done: impl FnOnce(FindResult) + 'static,
    ) {
        if generation < self.newest_generation.get() {
            return done(STALE);
        }
        self.newest_generation
            .set(self.newest_generation.get().max(generation));
        if query.trim().is_empty() {
            return self.clear(web, generation, done);
        }
        let newest = self.newest_generation.clone();
        let web2 = web.clone();
        let query2 = query.to_string();
        evaluate(
            web,
            query,
            match_case,
            whole_words,
            steps,
            generation,
            move |value| {
                if generation < newest.get() {
                    return done(STALE);
                }
                let Some(value) = value else {
                    return done(UNAVAILABLE);
                };
                match read(&value) {
                    Some(r) => done(r),
                    None if whole_words => done(FindResult {
                        count: None,
                        index: None,
                        more: false,
                        found: false,
                        native_fallback: true,
                        whole_words_available: false,
                        available: true,
                        stale: false,
                    }),
                    None => native_find(&web2, &query2, match_case, steps >= 0, move |found| {
                        if generation < newest.get() {
                            return done(STALE);
                        }
                        done(FindResult {
                            count: None,
                            index: None,
                            more: false,
                            found,
                            native_fallback: true,
                            whole_words_available: false,
                            available: true,
                            stale: false,
                        })
                    }),
                }
            },
        );
    }

    pub fn clear(
        &self,
        web: &webkit6::WebView,
        generation: u64,
        done: impl FnOnce(FindResult) + 'static,
    ) {
        self.newest_generation
            .set(self.newest_generation.get().max(generation));
        let newest = self.newest_generation.clone();
        // A page may have gone away between the clear and WebKit's reply.
        if let Some(c) = web.find_controller() {
            c.search_finish();
        }
        evaluate(web, "", false, false, 0, generation, move |_| {
            done(if generation >= newest.get() {
                EMPTY
            } else {
                STALE
            })
        });
    }
}

fn evaluate(
    web: &webkit6::WebView,
    query: &str,
    match_case: bool,
    whole_words: bool,
    steps: i64,
    generation: u64,
    done: impl FnOnce(Option<serde_json::Value>) + 'static,
) {
    let args = gtk::glib::VariantDict::new(None);
    args.insert("query", query);
    // WebKitGTK takes strings and numbers here, not booleans: the script
    // reads both switches through Boolean().
    args.insert("matchCase", if match_case { 1.0 } else { 0.0 });
    args.insert("wholeWords", if whole_words { 1.0 } else { 0.0 });
    args.insert("steps", steps as f64);
    args.insert("limit", LIMIT as f64);
    args.insert("generation", generation as f64);
    web.call_async_javascript_function(
        SCRIPT,
        Some(&args.end()),
        None,
        Some(crate::web::WORLD),
        gtk::gio::Cancellable::NONE,
        move |r| {
            done(r.ok().and_then(|v| {
                v.to_json(0)
                    .and_then(|s| serde_json::from_str(s.as_str()).ok())
            }))
        },
    );
}

/// WebKit's own find (WKFindConfiguration: backwards, caseSensitive, wraps).
fn native_find(
    web: &webkit6::WebView,
    query: &str,
    match_case: bool,
    forward: bool,
    done: impl FnOnce(bool) + 'static,
) {
    let Some(c) = web.find_controller() else {
        return done(false);
    };
    let mut opts = webkit6::FindOptions::WRAP_AROUND;
    if !match_case {
        opts |= webkit6::FindOptions::CASE_INSENSITIVE;
    }
    if !forward {
        opts |= webkit6::FindOptions::BACKWARDS;
    }
    let done = Rc::new(Cell::new(Some(Box::new(done) as Box<dyn FnOnce(bool)>)));
    let (d1, d2) = (done.clone(), done.clone());
    let ids = Rc::new(Cell::new(
        None::<(gtk::glib::SignalHandlerId, gtk::glib::SignalHandlerId)>,
    ));
    let (i1, i2) = (ids.clone(), ids.clone());
    let (c1, c2) = (c.clone(), c.clone());
    let found = c.connect_found_text(move |_, _| {
        if let Some(d) = d1.take() {
            d(true);
        }
        if let Some((a, b)) = i1.take() {
            c1.disconnect(a);
            c1.disconnect(b);
        }
    });
    let failed = c.connect_failed_to_find_text(move |_| {
        if let Some(d) = d2.take() {
            d(false);
        }
        if let Some((a, b)) = i2.take() {
            c2.disconnect(a);
            c2.disconnect(b);
        }
    });
    ids.set(Some((found, failed)));
    c.search(query, opts.bits(), 1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn answers_read_as_upstream() {
        assert_eq!(read(&json!({"status": "stale"})), Some(STALE));
        assert_eq!(read(&json!({"status": "pdf"})), None);
        assert_eq!(read(&json!({"status": "cut"})), None);
        assert_eq!(read(&json!({})), Some(UNAVAILABLE));
        let r = read(&json!({"status": "ok", "count": 17, "index": 3, "more": true})).unwrap();
        assert_eq!(
            (r.count, r.index, r.more, r.found),
            (Some(17), Some(3), true, true)
        );
        let none = read(&json!({"status": "ok", "count": 0, "index": 0})).unwrap();
        assert_eq!((none.index, none.found), (None, false));
    }

    #[test]
    fn script_is_upstreams() {
        assert!(SCRIPT.starts_with("const needle = String(query ?? \"\");"));
        assert!(SCRIPT.contains("__searchPageFindState_v2"));
    }

    #[test]
    fn finds_and_counts_on_a_page() {
        crate::move_picked::tests::on_webkit(|| {
            let v = webkit6::WebView::new();
            v.load_html(
                "<p>one apple, two apples, an Apple</p>",
                Some("https://find.example/"),
            );
            let ctx = gtk::glib::MainContext::default();
            let t = std::time::Instant::now();
            while v.is_loading() && t.elapsed().as_secs() < 10 {
                ctx.iteration(true);
            }
            let pf = PageFind::default();
            let got = Rc::new(Cell::new(None));
            let g = got.clone();
            pf.update(&v, "apple", false, false, 0, 1, move |r| g.set(Some(r)));
            while got.get().is_none() && t.elapsed().as_secs() < 10 {
                ctx.iteration(true);
            }
            let r = got.get().expect("answered");
            assert_eq!((r.count, r.index), (Some(3), Some(1)));
            let g = got.clone();
            got.set(None);
            pf.update(&v, "apple", true, true, 0, 2, move |r| g.set(Some(r)));
            while got.get().is_none() && t.elapsed().as_secs() < 10 {
                ctx.iteration(true);
            }
            assert_eq!(
                got.get().unwrap().count,
                Some(1),
                "Match case and whole words"
            );
        });
    }
}
