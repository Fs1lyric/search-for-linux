//! Port of PinIconHome.swift: a pin that has wandered from the page it was
//! pinned at goes back home on a click on its row's icon, or a double-click
//! on its square, as Arc's pinned tabs do.

use crate::tab::Tab;

/// A pin away from the page it was pinned at, square or row.
pub fn wandered(tab: &Tab) -> bool {
    if tab.pin.borrow().is_none() {
        return false;
    }
    let Some(home) = tab.home.borrow().clone() else {
        return false;
    };
    !tab.address()
        .is_some_and(|a| crate::tab::same_page(&home, &a))
}

/// PinDouble.goesHome: whether the double-click goes to Browser.goHome.
/// `opened`: its first click made the pin the one on screen; `live`: it is.
pub fn goes_home(clicks: i32, live: bool, opened: bool, wandered: bool) -> bool {
    if clicks != 2 {
        return false;
    }
    if opened { wandered } else { live }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_double_click_goes_home() {
        assert!(!goes_home(1, true, false, true));
        assert!(goes_home(2, true, false, false));
        assert!(goes_home(2, false, true, true));
        assert!(!goes_home(2, false, true, false));
        assert!(!goes_home(2, false, false, true));
    }
}
