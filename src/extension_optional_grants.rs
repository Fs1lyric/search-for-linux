//! Port of ExtensionOptionalGrants.swift: what an extension was given later,
//! through permissions.request, kept as Chrome keeps it — until it is given
//! back or the extension is removed.
//!
//! At load Search grants what the manifest asked for at install; nothing
//! granted afterwards survives a relaunch on its own. So an optional
//! permission someone agreed to was gone at the next launch: Trellus asks
//! for "scripting" and every website when you set it up, and after a
//! relaunch found neither (idea 1601).
//!
//! Only what the manifest names as optional and doesn't require is written
//! down (a required one is granted at every load anyway), and only what it
//! still names is granted again. Sites come back only while "Runs on" is
//! every site: a narrower choice made since is not widened by an older yes.
//! Given back (permissions.remove) or taken by a narrower "Runs on", it is
//! struck off.
//!
//! Upstream keeps the list in the profile's defaults under
//! `extensions.optional.<id>`; here it is the extension's `granted.json`
//! beside its storage, as the port kept it before.

use crate::platform::web_extension::{Context, MatchPattern, PermissionStatus};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub origins: Vec<String>,
}

/// Where an extension's kept grants are written.
pub fn file(id: &str) -> PathBuf {
    crate::platform::web_extension::storage::folder(id).join("granted.json")
}

pub fn kept(file: &Path) -> Kept {
    std::fs::read(file)
        .ok()
        .and_then(|d| serde_json::from_slice(&d).ok())
        .unwrap_or_default()
}

pub fn save(kept: &Kept, file: &Path) {
    if kept.permissions.is_empty() && kept.origins.is_empty() {
        forget(file);
        return;
    }
    let sorted = |list: &[String]| -> Vec<String> {
        list.iter().cloned().collect::<BTreeSet<_>>().into_iter().collect()
    };
    let out = Kept { permissions: sorted(&kept.permissions), origins: sorted(&kept.origins) };
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(data) = serde_json::to_vec(&out) {
        let _ = std::fs::write(file, data);
    }
}

pub fn forget(file: &Path) {
    let _ = std::fs::remove_file(file);
}

// MARK: what may be kept

/// Permissions the manifest names as optional and doesn't require.
pub fn optional_names(names: &[String], required: &[String], optional: &[String]) -> Vec<String> {
    names
        .iter()
        .filter(|n| optional.contains(n) && !required.contains(n))
        .cloned()
        .collect()
}

/// Whether `outer` reaches `inner`'s hosts and scheme, paths aside.
fn reaches_ignoring_paths(outer: &MatchPattern, inner: &MatchPattern) -> bool {
    if outer.matches_all_urls() {
        return true;
    }
    let mut outer = outer.clone();
    let mut inner = inner.clone();
    outer.path = "/*".into();
    inner.path = "/*".into();
    outer.matches_pattern(&inner)
}

/// Sites an optional pattern of the manifest covers and no required one
/// does; never extension pages or files (see extension_site_access::withheld).
pub fn optional_patterns(patterns: &[String], required: &[String], optional: &[String]) -> Vec<String> {
    let parse = |list: &[String]| -> Vec<MatchPattern> {
        list.iter().filter_map(|p| MatchPattern::parse(p)).collect()
    };
    let (required, optional) = (parse(required), parse(optional));
    patterns
        .iter()
        .filter(|text| {
            let Some(pattern) = MatchPattern::parse(text) else { return false };
            !crate::extension_site_access::withheld(&pattern)
                && optional.iter().any(|o| reaches_ignoring_paths(o, &pattern))
                && !required.iter().any(|r| reaches_ignoring_paths(r, &pattern))
        })
        .cloned()
        .collect()
}

/// Every site the manifest asks for at install: its host permissions and
/// where its content scripts run.
fn required_sites(context: &Context) -> Vec<String> {
    let mut out = context.web_extension.requested_match_patterns();
    for script in context.web_extension.content_scripts() {
        out.extend(script.matches);
    }
    out
}

fn same(a: &[String], b: &[String]) -> bool {
    a.iter().collect::<BTreeSet<_>>() == b.iter().collect::<BTreeSet<_>>()
}

// MARK: at load

/// Granted again as the extension loads, after what its manifest asks for.
/// `every_site`: "Runs on" is All sites.
pub fn restore(context: &Context, every_site: bool, file: &Path) {
    let found = &context.web_extension;
    let saved = kept(file);
    let names = optional_names(
        &saved.permissions,
        &found.requested_permissions(),
        &found.optional_permissions(),
    );
    let patterns = optional_patterns(&saved.origins, &required_sites(context), &found.optional_match_patterns());
    // What this version no longer names as optional is struck off, so a
    // later version naming it again asks again rather than finding an old yes.
    let still = Kept { permissions: names.clone(), origins: patterns.clone() };
    if !same(&still.permissions, &saved.permissions) || !same(&still.origins, &saved.origins) {
        save(&still, file);
    }
    for name in &names {
        context.set_permission_status(name, PermissionStatus::GrantedExplicitly, None);
    }
    if !every_site {
        return;
    }
    for pattern in &patterns {
        context.set_permission_match_pattern_status(pattern, PermissionStatus::GrantedExplicitly, None);
    }
}

/// "Runs on" narrowed: the sites it was given are struck off, loaded or
/// not, so going back to All sites doesn't bring an older yes back.
pub fn forget_sites(file: &Path) {
    let mut saved = kept(file);
    if saved.origins.is_empty() {
        return;
    }
    saved.origins.clear();
    save(&saved, file);
}

// MARK: while it runs

/// Writes down what was granted or given back.
pub fn changed(context: &Context, permissions: &[String], patterns: &[String], granted: bool, file: &Path) {
    let found = &context.web_extension;
    let mut saved = kept(file);
    let before = saved.clone();
    if granted {
        let names = optional_names(permissions, &found.requested_permissions(), &found.optional_permissions());
        saved.permissions.extend(names);
        let sites = optional_patterns(patterns, &required_sites(context), &found.optional_match_patterns());
        saved.origins.extend(sites);
        saved.permissions = saved.permissions.into_iter().collect::<BTreeSet<_>>().into_iter().collect();
        saved.origins = saved.origins.into_iter().collect::<BTreeSet<_>>().into_iter().collect();
    } else {
        saved.permissions.retain(|p| !permissions.contains(p));
        saved.origins.retain(|o| !patterns.contains(o));
    }
    if !same(&saved.permissions, &before.permissions) || !same(&saved.origins, &before.origins) {
        save(&saved, file);
    }
}

#[cfg(test)]
mod tests {
    //! ExtensionOptionalGrantsTests.swift: what an extension was given
    //! through permissions.request comes back at the next load.
    use super::*;
    use crate::platform::web_extension::WebExtension;
    use serde_json::json;

    fn fixture(optional: &[&str]) -> (PathBuf, Context) {
        let folder = std::env::temp_dir().join(format!("optional-grants-{}", crate::ids::uuid()));
        std::fs::create_dir_all(&folder).unwrap();
        let manifest = json!({
            "manifest_version": 3, "name": "Optional grants", "version": "1",
            "permissions": ["storage"], "optional_permissions": optional,
            "host_permissions": ["*://app.example.com/*"], "optional_host_permissions": ["https://*/*", "http://*/*"],
        });
        std::fs::write(folder.join("manifest.json"), manifest.to_string()).unwrap();
        let ext = WebExtension::load(&folder).unwrap();
        (folder.clone(), Context::new(ext, "optionalgrantsfixture"))
    }

    fn store(folder: &Path) -> PathBuf {
        folder.join("granted.json")
    }

    fn s(list: &[&str]) -> Vec<String> {
        list.iter().map(|x| x.to_string()).collect()
    }

    fn holds_site(context: &Context, pattern: &str) -> bool {
        context.granted_permission_match_patterns().iter().any(|p| p == pattern)
    }

    #[test]
    fn only_optional_grants_are_kept_and_come_back() {
        let (folder, running) = fixture(&["scripting", "cookies"]);
        let file = store(&folder);
        changed(&running, &s(&["scripting", "storage", "tabs"]),
            &s(&["https://*/*", "*://app.example.com/*", "file:///*"]), true, &file);
        let k = kept(&file);
        assert_eq!(k.permissions, s(&["scripting"]), "required and unnamed permissions aren't kept");
        assert_eq!(k.origins, s(&["https://*/*"]), "required sites and files aren't kept");
        let (_, next) = fixture(&["scripting", "cookies"]);
        restore(&next, true, &file);
        assert_eq!(next.permissions.borrow().status("scripting"), PermissionStatus::GrantedExplicitly);
        assert_ne!(next.permissions.borrow().status("cookies"), PermissionStatus::GrantedExplicitly);
        assert!(holds_site(&next, "https://*/*"));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_narrower_runs_on_keeps_sites_out() {
        let (folder, running) = fixture(&["scripting", "cookies"]);
        let file = store(&folder);
        changed(&running, &s(&["scripting"]), &s(&["https://*/*"]), true, &file);
        let (_, next) = fixture(&["scripting", "cookies"]);
        restore(&next, false, &file);
        assert_eq!(next.permissions.borrow().status("scripting"), PermissionStatus::GrantedExplicitly);
        assert!(!holds_site(&next, "https://*/*"));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn given_back_is_struck_off() {
        let (folder, running) = fixture(&["scripting", "cookies"]);
        let file = store(&folder);
        changed(&running, &s(&["scripting", "cookies"]), &s(&["https://*/*", "http://*/*"]), true, &file);
        changed(&running, &s(&["cookies"]), &s(&["http://*/*"]), false, &file);
        let k = kept(&file);
        assert_eq!(k.permissions, s(&["scripting"]));
        assert_eq!(k.origins, s(&["https://*/*"]));
        changed(&running, &s(&["scripting"]), &s(&["https://*/*"]), false, &file);
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_permission_the_manifest_no_longer_names_is_not_granted() {
        let (folder, running) = fixture(&["scripting", "cookies"]);
        let file = store(&folder);
        changed(&running, &s(&["scripting"]), &[], true, &file);
        let (newer, updated) = fixture(&["cookies"]);
        restore(&updated, true, &file);
        assert_ne!(updated.permissions.borrow().status("scripting"), PermissionStatus::GrantedExplicitly);
        assert!(!file.exists(), "struck off, so a later version naming it again asks again");
        let _ = std::fs::remove_dir_all(&folder);
        let _ = std::fs::remove_dir_all(&newer);
    }

    #[test]
    fn narrowing_runs_on_forgets_sites_even_when_not_loaded() {
        let (folder, running) = fixture(&["scripting", "cookies"]);
        let file = store(&folder);
        changed(&running, &s(&["scripting"]), &s(&["https://*/*"]), true, &file);
        forget_sites(&file);
        let k = kept(&file);
        assert_eq!(k.permissions, s(&["scripting"]));
        assert!(k.origins.is_empty());
        let (_, next) = fixture(&["scripting", "cookies"]);
        restore(&next, true, &file);
        assert!(!holds_site(&next, "https://*/*"));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
