//! The extension engine WebKitGTK has no equivalent for.
//!
//! WebKit gives upstream WKWebExtension, WKWebExtensionContext and
//! WKWebExtensionController: the manifest read, chrome-extension:// served,
//! content scripts run, the worker kept, the `chrome` object in every page
//! and the messages between them. WebKitGTK has none of it, so it is here,
//! shaped after those three classes so Extensions.swift and the files around
//! it translate onto it call for call (PLAN rule 2).
//!
//! | WebKit | here |
//! |---|---|
//! | `WKWebExtension` | `manifest::WebExtension` |
//! | `WKWebExtension.MatchPattern` | `match_pattern::MatchPattern` |
//! | `WKWebExtensionContext` | `context::Context` |
//! | `WKWebExtensionController` | `controller::Controller` |
//! | `WKWebExtensionTab` / `Window` | the `Tab` / `Window` traits here |
//! | the `chrome` object WebKit injects | `assets/extension-runtime/runtime.js` |

pub mod context;
pub mod controller;
pub mod manifest;
pub mod match_pattern;
pub mod message_port;
pub mod permissions;
pub mod storage;

pub use context::Context;
pub use controller::Controller;
pub use manifest::{Background, ContentScript, LoadError, WebExtension};
pub use match_pattern::MatchPattern;
pub use message_port::MessagePort;
pub use permissions::{PermissionStatus, Permissions};
