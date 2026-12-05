//! Port of ImageMenu.swift (ImageRelay, PictureMenu, Browser's picture
//! items): a right-click on a picture, and this app's own menu over it.
//!
//! Upstream's problem was that WebKit's own menu can't be fixed from the
//! outside: Download Image never asks for a download, and Copy Image writes
//! a pasteboard promise that doesn't always resolve, so upstream takes
//! WebKit's menu away for one element with a script (ImageRelay.watch) and
//! stands its own in. WebKitGTK hands the menu over itself — the
//! `context-menu` signal, with its own hit test — so the script isn't
//! needed here and isn't ported (DROPPED.md); the menu, its items, their
//! order and what each one does are upstream's, and `replaces` is the same
//! rule: a picture that is also a link keeps the link's items, a picture
//! alone becomes this app's, and while an extension may have right-click
//! items (keep) WebKit's own stands.
//!
//! Copy Subject and Look Up are the one real loss, as upstream says: both
//! are system features with no equivalent here.

use crate::browser::BrowserRef;
use crate::tab::TabRef;
use gtk::prelude::*;
use std::cell::Cell;
use webkit6::prelude::*;

/// The most a copied picture may weigh, and the most pixels it may unpack
/// to: a small file can claim to be enormous, and it is this process that
/// would decode it.
const LARGEST_IMAGE: usize = 50_000_000;
const MOST_PIXELS: u64 = 100_000_000;

/// The schemes a picture arrives by: the page names the address and the menu
/// carries it into the app's own opening, copying and downloading.
fn ours(url: &str) -> bool {
    let scheme = url.split(':').next().unwrap_or("").to_ascii_lowercase();
    ["http", "https", "data", "blob"].contains(&scheme.as_str())
}

thread_local! {
    /// ImageRelay.keepMenu: set while an extension may put items in a page's
    /// right-click menu (contextMenus). WebKit adds them to its own menu
    /// only, and this app's picture menu would leave them out. B13 sets it.
    static KEEP: Cell<bool> = const { Cell::new(false) };
}

pub fn keep_menu(on: bool) {
    KEEP.with(|k| k.set(on));
}

pub fn keeping() -> bool {
    KEEP.with(|k| k.get())
}

/// PictureMenu.replaces: whether WebKit's menu gives way to this app's
/// picture menu. Upstream reads WebKit's own item identifiers; WebKitGTK's
/// hit test says the same two things — a picture's items are there because
/// it is a picture, a link's because it is a link.
pub fn replaces(image: bool, link: bool, keep: bool) -> bool {
    !keep && image && !link
}

/// Hangs the picture menu on `view`: a right-click over a picture that is no
/// link opens this app's items in place of WebKitGTK's.
pub fn watch(browser: &BrowserRef, tab: &TabRef, view: &webkit6::WebView) {
    let b = std::rc::Rc::downgrade(browser);
    let t = std::rc::Rc::downgrade(tab);
    view.connect_context_menu(move |_, menu, hit| {
        let (Some(b), Some(t)) = (b.upgrade(), t.upgrade()) else {
            return false;
        };
        // A page's or a link's own items, shaped as upstream shapes them
        // (page_menu.rs). A picture's menu below is this app's own.
        crate::page_menu::shape(&b, &t, menu, hit);
        let url = hit.image_uri().map(|u| u.to_string()).filter(|u| ours(u));
        let Some(url) = url else { return false };
        if !replaces(hit.context_is_image(), hit.context_is_link(), keeping()) {
            // WebKit's own menu stands — over a picture that is also a
            // link, or while an extension may have items — but its Copy
            // Image and Download Image are this app's, as upstream
            // retargets them.
            retarget(menu, &b, &t, &url);
            return false;
        }
        menu.remove_all();
        for item in items(&b, &t, &url) {
            menu.append(&item);
        }
        false
    });
}

/// PictureMenu.shape's `retarget`: WebKitGTK's own Copy Image and Download
/// Image swapped for this app's, which fetch the picture themselves.
fn retarget(menu: &webkit6::ContextMenu, browser: &BrowserRef, tab: &TabRef, url: &str) {
    for item in menu.items() {
        let swap = match item.stock_action() {
            webkit6::ContextMenuAction::CopyImageToClipboard => Some(copy_item(browser, tab, url)),
            webkit6::ContextMenuAction::DownloadImageToDisk => Some(download_item(tab, url)),
            _ => None,
        };
        if let Some(new) = swap {
            let at = menu.items().iter().position(|i| i == &item).unwrap_or(0) as i32;
            menu.remove(&item);
            menu.insert(&new, at);
        }
    }
}

/// Browser.pictureItems: the picture menu's items, in upstream's order.
pub fn items(browser: &BrowserRef, tab: &TabRef, url: &str) -> Vec<webkit6::ContextMenuItem> {
    let mut items = vec![];
    items.push(act("Open Image in New Tab", {
        let (b, url) = (browser.clone(), url.to_string());
        move || {
            b.open(Some(&url), false);
        }
    }));
    // As a link's menu has it: the picture beside its page (idea 474). Only
    // from a tab in the row, which a pair can be made with, and only an
    // address a tab can show again. prefs.splitView is always on upstream.
    let scheme = url.split(':').next().unwrap_or("").to_ascii_lowercase();
    let in_row = browser.tab(&tab.id).is_some();
    if in_row && ["http", "https"].contains(&scheme.as_str()) {
        items.push(act("Open Image in Split View", {
            let (b, id, url) = (browser.clone(), tab.id.clone(), url.to_string());
            move || b.open_link_beside(&url, &id)
        }));
    }
    items.push(webkit6::ContextMenuItem::new_separator());
    items.push(copy_item(browser, tab, url));
    items.push(download_item(tab, url));
    items.push(webkit6::ContextMenuItem::new_separator());
    items.push(act("Copy Image Address", {
        let url = url.to_string();
        move || {
            if let Some(d) = gtk::gdk::Display::default() {
                d.clipboard().set_text(&url);
            }
        }
    }));
    items
}

fn copy_item(browser: &BrowserRef, tab: &TabRef, url: &str) -> webkit6::ContextMenuItem {
    let (b, t, url) = (browser.clone(), tab.clone(), url.to_string());
    act("Copy Image", move || copy_image(&b, &t, &url))
}

fn download_item(tab: &TabRef, url: &str) -> webkit6::ContextMenuItem {
    let (t, url) = (tab.clone(), url.to_string());
    act("Download Image", move || {
        if let Some(v) = t.built() {
            download_image(&v, &url)
        }
    })
}

/// Upstream's ImageMenuItem: a menu item that runs a closure.
fn act(title: &str, run: impl Fn() + 'static) -> webkit6::ContextMenuItem {
    let name = format!("picture-{}", title.to_lowercase().replace(' ', "-"));
    let action = gtk::gio::SimpleAction::new(&name, None);
    action.connect_activate(move |_, _| run());
    webkit6::ContextMenuItem::from_gaction(&action, title, None)
}

/// Browser.copyImage: fetched once, written as an actual picture rather than
/// a reference to one.
pub fn copy_image(browser: &BrowserRef, tab: &TabRef, url: &str) {
    let b = std::rc::Rc::downgrade(browser);
    image_data(tab, url, move |data| {
        let Some(b) = b.upgrade() else { return };
        let fine = data
            .filter(|d| reasonable(d))
            .and_then(|d| gtk::gdk::Texture::from_bytes(&gtk::glib::Bytes::from_owned(d)).ok());
        let Some(texture) = fine else {
            return b.announce("Couldn't copy that image");
        };
        if let Some(d) = gtk::gdk::Display::default() {
            d.clipboard().set_texture(&texture);
        }
        b.announce("Image copied");
    });
}

/// Browser.imageData: the picture's bytes. Fetched without a cache on disk —
/// it may be a private tab's, and a copy is not a visit. A `blob:` picture
/// exists only inside the page that made it, where no fetch of ours can
/// reach: it is read there, in Search's own world (idea 179). A `data:` one
/// is already in hand.
pub fn image_data(tab: &TabRef, url: &str, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
    let scheme = url.split(':').next().unwrap_or("").to_ascii_lowercase();
    match scheme.as_str() {
        "data" => done(data_url(url)),
        "blob" => {
            let Some(web) = tab.built() else {
                return done(None);
            };
            let args = gtk::glib::VariantDict::new(None);
            args.insert("src", url);
            // Upstream's read, as it is written there.
            let read = r#"
        const found = await fetch(src);
        const blob = await found.blob();
        if (!blob.type.startsWith("image/") || blob.size > 50000000) return null;
        const bytes = new Uint8Array(await blob.arrayBuffer());
        let text = "";
        for (let i = 0; i < bytes.length; i += 32768) text += String.fromCharCode.apply(null, bytes.subarray(i, i + 32768));
        return btoa(text);
        "#;
            web.call_async_javascript_function(
                read,
                Some(&args.end()),
                Some(crate::web::WORLD),
                None,
                gtk::gio::Cancellable::NONE,
                move |r| {
                    // null when the page's blob is no picture, or too big.
                    let text = r
                        .ok()
                        .map(|v| v.to_str().to_string())
                        .filter(|s| !s.is_empty() && s != "null" && s != "undefined");
                    done(text.as_deref().and_then(base64));
                },
            );
        }
        _ => fetch(url, done),
    }
}

/// Browser.fetcher: no cookies at all — not kept, not sent, not shared
/// between a normal tab's copy and a private one's — nothing cached, and a
/// thirty-second timeout.
fn fetch(url: &str, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
    use soup::prelude::*;
    let Ok(message) = soup::Message::new("GET", url) else {
        return done(None);
    };
    message.connect_authenticate(|_, auth, _| {
        auth.cancel();
        false
    });
    let session = soup::Session::builder().build();
    session.set_timeout(30);
    crate::proxy::stamp(&session);
    let m = message.clone();
    session.send_and_read_async(
        &message,
        gtk::glib::Priority::DEFAULT,
        gtk::gio::Cancellable::NONE,
        move |res| {
            // A picture is kept while it comes in and let go of past the
            // limit (upstream's ImageFetch).
            let bytes = res.ok().filter(|_| m.status() == soup::Status::Ok);
            let data = bytes
                .map(|b| b.to_vec())
                .filter(|d| !d.is_empty() && d.len() <= LARGEST_IMAGE);
            done(data);
        },
    );
}

/// A `data:` picture's bytes.
fn data_url(url: &str) -> Option<Vec<u8>> {
    let (head, body) = url.split_once(',')?;
    if head.to_ascii_lowercase().ends_with(";base64") {
        base64(body)
    } else {
        Some(
            gtk::glib::uri_unescape_string(body, None::<&str>)?
                .as_bytes()
                .to_vec(),
        )
    }
}

fn base64(text: &str) -> Option<Vec<u8>> {
    let mut out = vec![];
    let (mut acc, mut bits) = (0u32, 0);
    for c in text
        .bytes()
        .filter(|c| !c.is_ascii_whitespace() && *c != b'=')
    {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Browser.reasonable: a picture this process may decode — one frame of at
/// most `MOST_PIXELS`, read from its header before anything is unpacked
/// (upstream's CGImageSource properties; here gdk-pixbuf's loader, which
/// says the size as soon as the header is in).
pub fn reasonable(data: &[u8]) -> bool {
    if data.is_empty() || data.len() > LARGEST_IMAGE {
        return false;
    }
    let loader = gtk::gdk_pixbuf::PixbufLoader::new();
    let said = std::rc::Rc::new(Cell::new((0i32, 0i32)));
    let s = said.clone();
    loader.connect_size_prepared(move |_, w, h| s.set((w, h)));
    // The header alone: enough for the size, never the whole picture.
    let head = &data[..data.len().min(64 * 1024)];
    let _ = loader.write(head);
    let _ = loader.close();
    let (w, h) = said.get();
    w > 0 && h > 0 && (w as u64) * (h as u64) <= MOST_PIXELS
}

/// Browser.downloadImage: the same download this app already knows how to
/// finish, asked for directly (see fetching.rs).
pub fn download_image(view: &webkit6::WebView, url: &str) {
    view.download_uri(url);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_that_is_no_link_becomes_this_apps_menu() {
        assert!(replaces(true, false, false));
    }

    #[test]
    fn a_picture_that_is_a_link_keeps_webkits_menu() {
        assert!(!replaces(true, true, false));
    }

    #[test]
    fn an_extensions_items_keep_webkits_menu() {
        assert!(!replaces(true, false, true));
        assert!(!replaces(false, false, false));
    }

    #[test]
    fn only_the_schemes_a_picture_arrives_by() {
        assert!(ours("https://example.com/cat.png"));
        assert!(ours("data:image/png;base64,iVBOR"));
        assert!(ours("blob:https://example.com/abc"));
        assert!(!ours("file:///etc/passwd"));
        assert!(!ours("javascript:alert(1)"));
    }

    #[test]
    fn a_data_picture_is_already_in_hand() {
        assert_eq!(data_url("data:image/png;base64,aGk=").unwrap(), b"hi");
        assert_eq!(data_url("data:text/plain,hi%21").unwrap(), b"hi!");
    }

    #[test]
    fn nothing_enormous_is_decoded() {
        assert!(!reasonable(&[]));
        assert!(!reasonable(&vec![0u8; LARGEST_IMAGE + 1]));
    }
}
