//! WKWebExtensionContext's permission side: what an extension was granted,
//! denied, or not yet asked about, and when a grant runs out.

use super::match_pattern::MatchPattern;
use std::collections::{HashMap, HashSet};

/// WKWebExtension.Context.PermissionStatus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionStatus {
    DeniedExplicitly,
    DeniedImplicitly,
    RequestedImplicitly,
    Unknown,
    RequestedExplicitly,
    GrantedImplicitly,
    GrantedExplicitly,
}

impl PermissionStatus {
    pub fn granted(self) -> bool {
        matches!(
            self,
            PermissionStatus::GrantedImplicitly | PermissionStatus::GrantedExplicitly
        )
    }

    pub fn denied(self) -> bool {
        matches!(
            self,
            PermissionStatus::DeniedExplicitly | PermissionStatus::DeniedImplicitly
        )
    }
}

/// A grant with the moment it runs out, as WebKit keeps them: `None` for good.
pub type Until = Option<f64>;

#[derive(Debug, Default, Clone)]
pub struct Permissions {
    pub granted: HashMap<String, Until>,
    pub denied: HashMap<String, Until>,
    pub granted_patterns: HashMap<String, Until>,
    pub denied_patterns: HashMap<String, Until>,
}

fn live(until: &Until) -> bool {
    match until {
        None => true,
        Some(at) => *at > crate::session::now(),
    }
}

impl Permissions {
    fn sweep(map: &mut HashMap<String, Until>) {
        map.retain(|_, until| live(until));
    }

    pub fn sweep_all(&mut self) {
        Self::sweep(&mut self.granted);
        Self::sweep(&mut self.denied);
        Self::sweep(&mut self.granted_patterns);
        Self::sweep(&mut self.denied_patterns);
    }

    pub fn status(&self, permission: &str) -> PermissionStatus {
        if self.granted.get(permission).is_some_and(live) {
            return PermissionStatus::GrantedExplicitly;
        }
        if self.denied.get(permission).is_some_and(live) {
            return PermissionStatus::DeniedExplicitly;
        }
        PermissionStatus::Unknown
    }

    pub fn set_status(&mut self, permission: &str, status: PermissionStatus, until: Until) {
        self.granted.remove(permission);
        self.denied.remove(permission);
        match status {
            s if s.granted() => {
                self.granted.insert(permission.to_string(), until);
            }
            s if s.denied() => {
                self.denied.insert(permission.to_string(), until);
            }
            _ => {}
        }
    }

    pub fn has(&self, permission: &str) -> bool {
        self.status(permission).granted()
    }

    /// Whether this address is one a granted pattern covers and no denied
    /// one does — WebKit's hasAccess(to:).
    pub fn has_access(&self, url: &str) -> bool {
        let matches = |map: &HashMap<String, Until>| {
            map.iter().any(|(p, until)| {
                live(until) && MatchPattern::parse(p).is_some_and(|m| m.matches_url(url))
            })
        };
        !matches(&self.denied_patterns) && matches(&self.granted_patterns)
    }

    pub fn pattern_status(&self, pattern: &str) -> PermissionStatus {
        if self.granted_patterns.get(pattern).is_some_and(live) {
            return PermissionStatus::GrantedExplicitly;
        }
        if self.denied_patterns.get(pattern).is_some_and(live) {
            return PermissionStatus::DeniedExplicitly;
        }
        PermissionStatus::Unknown
    }

    pub fn set_pattern_status(&mut self, pattern: &str, status: PermissionStatus, until: Until) {
        self.granted_patterns.remove(pattern);
        self.denied_patterns.remove(pattern);
        match status {
            s if s.granted() => {
                self.granted_patterns.insert(pattern.to_string(), until);
            }
            s if s.denied() => {
                self.denied_patterns.insert(pattern.to_string(), until);
            }
            _ => {}
        }
    }

    pub fn granted_names(&self) -> HashSet<String> {
        self.granted
            .iter()
            .filter(|(_, u)| live(u))
            .map(|(p, _)| p.clone())
            .collect()
    }

    pub fn granted_pattern_list(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .granted_patterns
            .iter()
            .filter(|(_, u)| live(u))
            .map(|(p, _)| p.clone())
            .collect();
        out.sort();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grant_that_ran_out_is_gone() {
        let mut p = Permissions::default();
        p.set_status("tabs", PermissionStatus::GrantedExplicitly, None);
        p.set_status(
            "history",
            PermissionStatus::GrantedExplicitly,
            Some(crate::session::now() - 1.0),
        );
        assert!(p.has("tabs"));
        assert!(!p.has("history"));
        p.set_status("tabs", PermissionStatus::DeniedExplicitly, None);
        assert!(!p.has("tabs"));
        assert!(p.status("tabs").denied());
    }

    #[test]
    fn access_needs_a_granted_pattern_and_no_denied_one() {
        let mut p = Permissions::default();
        p.set_pattern_status("https://*/*", PermissionStatus::GrantedExplicitly, None);
        assert!(p.has_access("https://a.com/x"));
        assert!(!p.has_access("http://a.com/x"));
        p.set_pattern_status(
            "https://bad.com/*",
            PermissionStatus::DeniedExplicitly,
            None,
        );
        assert!(!p.has_access("https://bad.com/x"));
        assert!(p.has_access("https://a.com/x"));
    }
}
