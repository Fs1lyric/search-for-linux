//! A question from a page of the pair on screen — alert(), confirm() or
//! prompt() — drawn over that page alone (SplitView's PaneQuestionCard), so
//! the other page goes on working. Port of Dialogs.swift's PaneQuestion and
//! Browser's paneAsking/askInPane/answer/dropQuestions.
//!
//! Answered exactly once, whatever happens to it: WebKit wants every one
//! answered. Let go unanswered — the page closed, gone elsewhere, Split
//! View turned off — it answers as dismissed.

use std::cell::RefCell;
use std::time::Instant;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Alert,
    Confirm,
    /// The text it starts with.
    Prompt(String),
}

type Reply = Box<dyn FnOnce(bool, Option<String>)>;

pub struct PaneQuestion {
    pub id: u64,
    pub tab: String,
    /// The site asking. WebKitGTK names no frame for a script dialog, so
    /// this is the page's own host where upstream has the frame's origin.
    pub host: String,
    pub message: String,
    pub kind: Kind,
    pub asked: Instant,
    reply: RefCell<Option<Reply>>,
}

thread_local! {
    static NEXT: std::cell::Cell<u64> = const { std::cell::Cell::new(1) };
}

impl PaneQuestion {
    pub fn new(
        tab: &str,
        host: &str,
        message: &str,
        kind: Kind,
        reply: impl FnOnce(bool, Option<String>) + 'static,
    ) -> PaneQuestion {
        let id = NEXT.with(|n| {
            let id = n.get();
            n.set(id + 1);
            id
        });
        PaneQuestion {
            id,
            tab: tab.to_string(),
            host: host.to_string(),
            message: message.to_string(),
            kind,
            asked: Instant::now(),
            reply: RefCell::new(Some(Box::new(reply))),
        }
    }

    pub fn prompting(&self) -> bool {
        matches!(self.kind, Kind::Prompt(_))
    }

    /// The card's heading: the site, or "This page says" without one.
    pub fn heading(&self) -> &str {
        if self.host.is_empty() {
            "This page says"
        } else {
            &self.host
        }
    }

    /// Its answer, once; any later answer is nothing.
    pub fn answer(&self, ok: bool, text: Option<String>) {
        let reply = self.reply.borrow_mut().take();
        if let Some(reply) = reply {
            reply(ok, text);
        }
    }

    /// For its first half second it takes no click, so one already on its
    /// way can't land on OK: how long is left of that.
    pub fn wait(&self) -> std::time::Duration {
        std::time::Duration::from_millis(500).saturating_sub(self.asked.elapsed())
    }
}

impl Drop for PaneQuestion {
    fn drop(&mut self) {
        self.answer(false, None);
    }
}

/// What WebKit is told: a dialog of its kind, answered as the card was.
pub fn reply_to(dialog: webkit6::ScriptDialog) -> impl FnOnce(bool, Option<String>) {
    move |ok, text| {
        match dialog.dialog_type() {
            webkit6::ScriptDialogType::Confirm | webkit6::ScriptDialogType::BeforeUnloadConfirm => {
                dialog.confirm_set_confirmed(ok)
            }
            webkit6::ScriptDialogType::Prompt => {
                // A cancelled prompt is null to the page: no text set.
                if ok {
                    dialog.prompt_set_text(&text.unwrap_or_default());
                }
            }
            _ => {}
        }
        dialog.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    fn asked(kind: Kind) -> (PaneQuestion, Rc<RefCell<Vec<(bool, Option<String>)>>>) {
        let heard = Rc::new(RefCell::new(vec![]));
        let h = heard.clone();
        let q = PaneQuestion::new("t1", "example.org", "Sure?", kind, move |ok, text| {
            h.borrow_mut().push((ok, text))
        });
        (q, heard)
    }

    #[test]
    fn a_question_is_answered_once() {
        let (q, heard) = asked(Kind::Confirm);
        q.answer(true, None);
        q.answer(false, None);
        drop(q);
        assert_eq!(*heard.borrow(), vec![(true, None)]);
    }

    #[test]
    fn let_go_unanswered_it_answers_as_dismissed() {
        let (q, heard) = asked(Kind::Prompt("hi".into()));
        assert!(q.prompting());
        drop(q);
        assert_eq!(*heard.borrow(), vec![(false, None)]);
    }

    #[test]
    fn it_is_named_for_the_site_or_the_page() {
        let (q, _) = asked(Kind::Alert);
        assert_eq!(q.heading(), "example.org");
        let q = PaneQuestion::new("t", "", "x", Kind::Alert, |_, _| {});
        assert_eq!(q.heading(), "This page says");
        assert!(q.wait() <= std::time::Duration::from_millis(500));
    }
}
