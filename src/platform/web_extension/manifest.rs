//! WKWebExtension's reading of a package: manifest.json with its `__MSG_…__`
//! strings from _locales, and the parts of it the browser asks about.

use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub enum LoadError {
    NoManifest,
    BadManifest(String),
    Unsupported(String),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::NoManifest => write!(f, "The extension has no manifest.json"),
            LoadError::BadManifest(why) => write!(f, "Its manifest.json can't be read: {why}"),
            LoadError::Unsupported(why) => write!(f, "{why}"),
        }
    }
}

/// One content_scripts entry, or one registered by scripting.registerContentScripts.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ContentScript {
    pub id: Option<String>,
    pub matches: Vec<String>,
    pub exclude_matches: Vec<String>,
    pub include_globs: Vec<String>,
    pub exclude_globs: Vec<String>,
    pub js: Vec<String>,
    pub css: Vec<String>,
    /// document_start, document_end or document_idle.
    pub run_at: String,
    pub all_frames: bool,
    pub match_about_blank: bool,
    /// ISOLATED or MAIN.
    pub world: String,
}

impl ContentScript {
    pub fn from_value(v: &Value) -> ContentScript {
        let list = |k: &str| -> Vec<String> {
            v.get(k)
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default()
        };
        ContentScript {
            id: v.get("id").and_then(Value::as_str).map(String::from),
            matches: list("matches"),
            exclude_matches: list("exclude_matches")
                .into_iter()
                .chain(list("excludeMatches"))
                .collect(),
            include_globs: list("include_globs"),
            exclude_globs: list("exclude_globs"),
            js: list("js"),
            css: list("css"),
            run_at: v
                .get("run_at")
                .or_else(|| v.get("runAt"))
                .and_then(Value::as_str)
                .unwrap_or("document_idle")
                .to_string(),
            all_frames: v
                .get("all_frames")
                .or_else(|| v.get("allFrames"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
            match_about_blank: v
                .get("match_about_blank")
                .or_else(|| v.get("matchOriginAsFallback"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
            world: v
                .get("world")
                .and_then(Value::as_str)
                .unwrap_or("ISOLATED")
                .to_string(),
        }
    }
}

/// What background content the manifest asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum Background {
    /// Manifest V3's service worker: one script, perhaps a module.
    Worker { script: String, module: bool },
    /// Manifest V2's scripts, run in one generated page.
    Scripts {
        scripts: Vec<String>,
        persistent: bool,
    },
    /// Manifest V2's own page.
    Page { page: String, persistent: bool },
}

#[derive(Debug, Clone)]
pub struct WebExtension {
    pub folder: PathBuf,
    /// The manifest as written, `__MSG_…__` strings filled in.
    pub manifest: Value,
    pub messages: HashMap<String, Value>,
    pub default_locale: Option<String>,
    pub errors: Vec<String>,
}

impl WebExtension {
    pub fn load(folder: &Path) -> Result<WebExtension, LoadError> {
        let text = std::fs::read_to_string(folder.join("manifest.json"))
            .map_err(|_| LoadError::NoManifest)?;
        // Chrome accepts a byte-order mark and comments in manifest.json.
        let text = strip_comments(text.trim_start_matches('\u{feff}'));
        let raw: Value =
            serde_json::from_str(&text).map_err(|e| LoadError::BadManifest(e.to_string()))?;
        if !raw.is_object() {
            return Err(LoadError::BadManifest("not an object".into()));
        }
        let version = raw.get("manifest_version").and_then(Value::as_i64);
        if !matches!(version, Some(2) | Some(3)) {
            return Err(LoadError::Unsupported(format!(
                "Manifest version {} isn't one Search runs",
                version
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "none".into())
            )));
        }
        let default_locale = raw
            .get("default_locale")
            .and_then(Value::as_str)
            .map(String::from);
        let messages = messages(folder, default_locale.as_deref());
        let manifest = localized(&raw, &messages);
        Ok(WebExtension {
            folder: folder.to_path_buf(),
            manifest,
            messages,
            default_locale,
            errors: Vec::new(),
        })
    }

    fn str(&self, key: &str) -> Option<String> {
        self.manifest
            .get(key)
            .and_then(Value::as_str)
            .map(String::from)
    }

    pub fn manifest_version(&self) -> i64 {
        self.manifest
            .get("manifest_version")
            .and_then(Value::as_i64)
            .unwrap_or(3)
    }

    pub fn display_name(&self) -> String {
        self.str("name").unwrap_or_default()
    }

    pub fn display_short_name(&self) -> String {
        self.str("short_name")
            .unwrap_or_else(|| self.display_name())
    }

    pub fn display_version(&self) -> String {
        self.str("version_name")
            .or_else(|| self.str("version"))
            .unwrap_or_default()
    }

    pub fn version(&self) -> String {
        self.str("version").unwrap_or_default()
    }

    pub fn display_description(&self) -> String {
        self.str("description").unwrap_or_default()
    }

    /// The action, `action` in Manifest V3, `browser_action` or `page_action` in V2.
    pub fn action(&self) -> Option<&Map<String, Value>> {
        ["action", "browser_action", "page_action"]
            .iter()
            .find_map(|k| self.manifest.get(*k).and_then(Value::as_object))
    }

    pub fn has_action(&self) -> bool {
        self.action().is_some()
    }

    pub fn default_popup(&self) -> Option<String> {
        self.action()?
            .get("default_popup")
            .and_then(Value::as_str)
            .filter(|p| !p.is_empty())
            .map(String::from)
    }

    pub fn action_title(&self) -> String {
        self.action()
            .and_then(|a| a.get("default_title"))
            .and_then(Value::as_str)
            .map(String::from)
            .unwrap_or_else(|| self.display_name())
    }

    /// The best icon file for `size` points: the smallest at least that big,
    /// else the biggest there is. `icons` is the manifest's or an action's.
    pub fn icon_path(icons: Option<&Value>, size: u32) -> Option<String> {
        match icons? {
            Value::String(s) => Some(s.clone()),
            Value::Object(m) => {
                let mut sizes: Vec<(u32, String)> = m
                    .iter()
                    .filter_map(|(k, v)| Some((k.parse().ok()?, v.as_str()?.to_string())))
                    .collect();
                sizes.sort();
                sizes
                    .iter()
                    .find(|(s, _)| *s >= size)
                    .or(sizes.last())
                    .map(|(_, p)| p.clone())
            }
            _ => None,
        }
    }

    /// The extension's own icon, as a file in the package.
    pub fn icon(&self, size: u32) -> Option<PathBuf> {
        let path = Self::icon_path(self.manifest.get("icons"), size)
            .or_else(|| Self::icon_path(self.action().and_then(|a| a.get("default_icon")), size))?;
        crate::extension_shims::inside(&path, &self.folder)
    }

    pub fn action_icon(&self, size: u32) -> Option<PathBuf> {
        let path = Self::icon_path(self.action().and_then(|a| a.get("default_icon")), size)
            .or_else(|| Self::icon_path(self.manifest.get("icons"), size))?;
        crate::extension_shims::inside(&path, &self.folder)
    }

    fn strings(&self, key: &str) -> Vec<String> {
        self.manifest
            .get(key)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// API permissions asked for: Manifest V2 mixes match patterns in.
    pub fn requested_permissions(&self) -> Vec<String> {
        self.strings("permissions")
            .into_iter()
            .filter(|p| !is_pattern(p))
            .collect()
    }

    pub fn optional_permissions(&self) -> Vec<String> {
        self.strings("optional_permissions")
            .into_iter()
            .filter(|p| !is_pattern(p))
            .collect()
    }

    /// Sites asked for: host_permissions, V2's patterns among permissions,
    /// and every content script's matches (Chrome grants those too).
    pub fn requested_match_patterns(&self) -> Vec<String> {
        let mut out: Vec<String> = self.strings("host_permissions");
        out.extend(
            self.strings("permissions")
                .into_iter()
                .filter(|p| is_pattern(p)),
        );
        for script in self.content_scripts() {
            out.extend(script.matches);
        }
        out.sort();
        out.dedup();
        out
    }

    pub fn optional_match_patterns(&self) -> Vec<String> {
        let mut out = self.strings("optional_host_permissions");
        out.extend(
            self.strings("optional_permissions")
                .into_iter()
                .filter(|p| is_pattern(p)),
        );
        out
    }

    pub fn content_scripts(&self) -> Vec<ContentScript> {
        self.manifest
            .get("content_scripts")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(ContentScript::from_value).collect())
            .unwrap_or_default()
    }

    pub fn background(&self) -> Option<Background> {
        let b = self.manifest.get("background")?;
        let persistent = b
            .get("persistent")
            .and_then(Value::as_bool)
            .unwrap_or(self.manifest_version() == 2);
        if let Some(script) = b.get("service_worker").and_then(Value::as_str) {
            return Some(Background::Worker {
                script: script.to_string(),
                module: b.get("type").and_then(Value::as_str) == Some("module"),
            });
        }
        if let Some(page) = b.get("page").and_then(Value::as_str) {
            return Some(Background::Page {
                page: page.to_string(),
                persistent,
            });
        }
        let scripts: Vec<String> = b
            .get("scripts")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        if scripts.is_empty() {
            return None;
        }
        Some(Background::Scripts {
            scripts,
            persistent,
        })
    }

    pub fn has_background_content(&self) -> bool {
        self.background().is_some()
    }

    pub fn options_page(&self) -> Option<String> {
        self.manifest
            .get("options_ui")
            .and_then(|o| o.get("page"))
            .and_then(Value::as_str)
            .or_else(|| self.manifest.get("options_page").and_then(Value::as_str))
            .map(String::from)
    }

    pub fn new_tab_override(&self) -> Option<String> {
        self.manifest
            .get("chrome_url_overrides")
            .and_then(|o| o.get("newtab"))
            .and_then(Value::as_str)
            .map(String::from)
    }

    pub fn side_panel_path(&self) -> Option<String> {
        self.manifest
            .get("side_panel")
            .and_then(|o| o.get("default_path"))
            .and_then(Value::as_str)
            .map(String::from)
    }

    /// chrome.i18n.getMessage, with `$1`… and named placeholders.
    pub fn message(&self, name: &str, substitutions: &[String]) -> String {
        message(&self.messages, name, substitutions)
    }
}

/// A match pattern rather than an API permission.
pub fn is_pattern(p: &str) -> bool {
    p == "<all_urls>" || p.contains("://")
}

fn strip_comments(text: &str) -> String {
    let (mut out, mut chars) = (String::with_capacity(text.len()), text.chars().peekable());
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if c == '\\' {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                in_string = true;
                out.push(c);
            }
            ('/', Some('/')) => {
                for n in chars.by_ref() {
                    if n == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            ('/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for n in chars.by_ref() {
                    if last == '*' && n == '/' {
                        break;
                    }
                    last = n;
                }
            }
            _ => out.push(c),
        }
    }
    out
}

/// The UI language's messages over the default locale's, as Chrome picks
/// them: "en_GB", then "en", then default_locale.
fn messages(folder: &Path, default_locale: Option<&str>) -> HashMap<String, Value> {
    let mut out = HashMap::new();
    let read = |locale: &str| -> Option<Map<String, Value>> {
        let text =
            std::fs::read_to_string(folder.join("_locales").join(locale).join("messages.json"))
                .ok()?;
        serde_json::from_str::<Value>(&strip_comments(text.trim_start_matches('\u{feff}')))
            .ok()?
            .as_object()
            .cloned()
    };
    let language = ui_language().replace('-', "_");
    let base = language.split('_').next().unwrap_or("en").to_string();
    let mut order: Vec<String> = Vec::new();
    if let Some(d) = default_locale {
        order.push(d.to_string());
    }
    order.push(base);
    order.push(language);
    for locale in order {
        if let Some(m) = read(&locale) {
            for (k, v) in m {
                out.insert(k.to_lowercase(), v);
            }
        }
    }
    out
}

/// The browser's language, as chrome.i18n.getUILanguage gives it ("en-US").
pub fn ui_language() -> String {
    let lang = std::env::var("LC_ALL")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("LC_MESSAGES").ok().filter(|s| !s.is_empty()))
        .or_else(|| std::env::var("LANG").ok())
        .unwrap_or_default();
    let lang = lang.split('.').next().unwrap_or("").replace('_', "-");
    if lang.is_empty() || lang == "C" || lang == "POSIX" {
        "en-US".into()
    } else {
        lang
    }
}

pub fn message(messages: &HashMap<String, Value>, name: &str, substitutions: &[String]) -> String {
    let lower = name.to_lowercase();
    match lower.as_str() {
        "@@extension_id"
        | "@@ui_locale"
        | "@@bidi_dir"
        | "@@bidi_reversed_dir"
        | "@@bidi_start_edge"
        | "@@bidi_end_edge" => {
            return match lower.as_str() {
                "@@ui_locale" => ui_language().replace('-', "_"),
                "@@bidi_dir" => "ltr".into(),
                "@@bidi_reversed_dir" => "rtl".into(),
                "@@bidi_start_edge" => "left".into(),
                "@@bidi_end_edge" => "right".into(),
                _ => String::new(),
            };
        }
        _ => {}
    }
    let Some(entry) = messages.get(&lower) else {
        return String::new();
    };
    let mut text = entry
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    // Named placeholders: $name$ → its content, which may be $1.
    if let Some(placeholders) = entry.get("placeholders").and_then(Value::as_object) {
        for (key, p) in placeholders {
            let content = p.get("content").and_then(Value::as_str).unwrap_or("");
            let needle = format!("${key}$");
            let mut found = String::new();
            let mut rest = text.as_str();
            while let Some(at) = rest.to_lowercase().find(&needle.to_lowercase()) {
                found.push_str(&rest[..at]);
                found.push_str(content);
                rest = &rest[at + needle.len()..];
            }
            found.push_str(rest);
            text = found;
        }
    }
    // $1…$9, and $$ for a dollar sign.
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '$' {
            match chars.peek() {
                Some('$') => {
                    chars.next();
                    out.push('$');
                }
                Some(d) if d.is_ascii_digit() => {
                    let n = d.to_digit(10).unwrap_or(0) as usize;
                    chars.next();
                    if n >= 1 {
                        if let Some(s) = substitutions.get(n - 1) {
                            out.push_str(s);
                        }
                    }
                }
                _ => out.push('$'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Every string in the manifest with `__MSG_name__` in it, filled in.
fn localized(v: &Value, messages: &HashMap<String, Value>) -> Value {
    match v {
        Value::String(s) if s.contains("__MSG_") => {
            let mut out = String::new();
            let mut rest = s.as_str();
            while let Some(start) = rest.find("__MSG_") {
                out.push_str(&rest[..start]);
                let after = &rest[start + 6..];
                match after.find("__") {
                    Some(end) => {
                        out.push_str(&message(messages, &after[..end], &[]));
                        rest = &after[end + 2..];
                    }
                    None => {
                        out.push_str(&rest[start..]);
                        rest = "";
                    }
                }
            }
            out.push_str(rest);
            Value::String(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| localized(x, messages)).collect()),
        Value::Object(m) => Value::Object(
            m.iter()
                .map(|(k, x)| (k.clone(), localized(x, messages)))
                .collect(),
        ),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(files: &[(&str, &str)]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("sfl-manifest-{}", crate::ids::uuid()));
        for (name, text) in files {
            let p = root.join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        root
    }

    #[test]
    fn names_come_from_the_default_locale() {
        let root = package(&[
            (
                "manifest.json",
                r#"{"manifest_version":3,"name":"__MSG_appName__","version":"1.2","default_locale":"en", // a comment
              "action":{"default_popup":"popup.html"},"background":{"service_worker":"bg.js","type":"module"},
              "permissions":["storage","tabs"],"host_permissions":["https://*/*"],
              "content_scripts":[{"matches":["*://*.example.com/*"],"js":["c.js"],"run_at":"document_start"}]}"#,
            ),
            (
                "_locales/en/messages.json",
                r#"{"appName":{"message":"Hello $who$","placeholders":{"who":{"content":"$1"}}}}"#,
            ),
        ]);
        let e = WebExtension::load(&root).unwrap();
        assert_eq!(e.display_name(), "Hello ");
        assert_eq!(e.message("appName", &["you".into()]), "Hello you");
        assert_eq!(e.default_popup().as_deref(), Some("popup.html"));
        assert_eq!(
            e.background(),
            Some(Background::Worker {
                script: "bg.js".into(),
                module: true
            })
        );
        assert_eq!(e.requested_permissions(), vec!["storage", "tabs"]);
        assert_eq!(
            e.requested_match_patterns(),
            vec!["*://*.example.com/*", "https://*/*"]
        );
        assert_eq!(e.content_scripts()[0].run_at, "document_start");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn only_manifest_two_and_three_load() {
        let root = package(&[("manifest.json", r#"{"manifest_version":1,"name":"x"}"#)]);
        assert!(matches!(
            WebExtension::load(&root),
            Err(LoadError::Unsupported(_))
        ));
        let _ = std::fs::remove_dir_all(root);
        let root = package(&[]);
        assert_eq!(WebExtension::load(&root).err(), Some(LoadError::NoManifest));
    }

    #[test]
    fn icons_pick_the_smallest_big_enough() {
        let icons = serde_json::json!({"16": "a.png", "48": "b.png", "128": "c.png"});
        assert_eq!(
            WebExtension::icon_path(Some(&icons), 32).as_deref(),
            Some("b.png")
        );
        assert_eq!(
            WebExtension::icon_path(Some(&icons), 256).as_deref(),
            Some("c.png")
        );
    }
}
