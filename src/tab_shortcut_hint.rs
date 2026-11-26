//! Port of TabShortcutHint.swift: while ⌘ (Ctrl here) is held, with Settings
//! › Tabs › Show tab shortcuts on, each of the first eight tabs shows the
//! number that goes to it, and the last shows 9 (Browser.tabShortcutNumbers).

use gtk::prelude::*;
use std::collections::HashMap;

/// The numbers ⌘1–⌘9 go to, by tab id, for `targets` in the order the keys
/// count them: the first eight, and 9 on the last when there are more.
pub fn numbers(held: bool, shows: bool, targets: &[String]) -> HashMap<String, usize> {
    if !shows || !held {
        return HashMap::new();
    }
    let mut n: HashMap<String, usize> = targets
        .iter()
        .take(8)
        .enumerate()
        .map(|(i, id)| (id.clone(), i + 1))
        .collect();
    if targets.len() > 8 {
        if let Some(last) = targets.last() {
            n.insert(last.clone(), 9);
        }
    }
    n
}

/// The number, 15 square, where the tab's close button goes.
pub fn number(n: usize) -> gtk::Widget {
    let l = gtk::Label::new(Some(&n.to_string()));
    l.add_css_class("tab-shortcut-number");
    l.set_size_request(15, 15);
    l.set_can_target(false);
    l.update_property(&[gtk::accessible::Property::Label(&format!("Control {n}"))]);
    l.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("t{i}")).collect()
    }

    #[test]
    fn nothing_unless_held_and_asked_for() {
        assert!(numbers(false, true, &ids(3)).is_empty());
        assert!(numbers(true, false, &ids(3)).is_empty());
    }

    #[test]
    fn eight_then_nine_on_the_last() {
        let n = numbers(true, true, &ids(12));
        assert_eq!(n["t0"], 1);
        assert_eq!(n["t7"], 8);
        assert_eq!(n["t11"], 9);
        assert!(!n.contains_key("t8"));
        let few = numbers(true, true, &ids(3));
        assert_eq!(few.len(), 3);
        assert_eq!(few["t2"], 3);
    }
}
