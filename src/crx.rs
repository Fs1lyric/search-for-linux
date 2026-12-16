//! Port of Crx.swift: Chrome extensions, straight from the Chrome Web Store.
//!
//! An extension there is a .crx: a zip with a signed header in front of it.
//! It is fetched from the same public update address every Chromium browser
//! asks, the header is checked, and the zip is unpacked into the app's own
//! folder for the extension runtime to load.
//!
//! The check that matters: a Chrome extension's id is not a name anybody
//! chose — it is the first sixteen bytes of the SHA-256 of its public key,
//! written as letters a to p. So the header must carry a public key that
//! hashes to the id that was asked for, and a signature by that key over the
//! zip that came with it. A file that was altered on the way, or an
//! extension passed off under another's id, fails one or the other.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    NotAnId,
    Download(u32),
    Empty,
    NotCrx,
    UnsignedOrWrong,
    Unpack,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::NotAnId => write!(f, "That isn't a Chrome Web Store link or extension id"),
            Refused::Download(code) => write!(f, "The Chrome Web Store answered {code}"),
            Refused::Empty => write!(
                f,
                "The Chrome Web Store has nothing for that id — it may have been taken down, or only exist for old versions of Chrome"
            ),
            Refused::NotCrx => write!(f, "What came back isn't a Chrome extension"),
            Refused::UnsignedOrWrong => write!(f, "The extension's signature doesn't hold up"),
            Refused::Unpack => write!(f, "The extension couldn't be unpacked"),
        }
    }
}

impl std::error::Error for Refused {}

/// The version of Chrome the store is told it is talking to, and the one
/// extensions see in navigator.userAgent (ExtensionShims). Some set a
/// minimum; the store refuses to hand those to a browser that says it
/// is older, and some turn a feature off below a version: 1Password
/// opens its popup to unlock only from Chrome 149, so at 140 its button
/// in a field did nothing while it was locked (#685). Kept at Chrome's
/// stable version (156 on 24 Oct 2026); look again every few releases.
pub const CHROME_VERSION: &str = "156.0.0.0";

/// The id Chrome gives a folder loaded unpacked, from its real path:
/// native messaging hosts shipped for such a folder list this id. The
/// manifest's "key" is ignored, as nothing checks it and store keys are
/// public, so a folder could otherwise take any extension's id.
pub fn unpacked_id(folder: &Path) -> String {
    let hash = Sha256::digest(real_path(folder).as_bytes());
    letters(&hash[..16])
}

/// Where a folder really is, every link on the way resolved.
pub fn real_path(folder: &Path) -> String {
    std::fs::canonicalize(folder)
        .unwrap_or_else(|_| folder.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

/// Thirty-two letters from a to p, wherever they are — a bare id, a store
/// link, an old chrome.google.com/webstore link.
pub fn id(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let b = lower.as_bytes();
    let is_az = |c: u8| c.is_ascii_lowercase();
    let mut i = 0;
    while i + 32 <= b.len() {
        let run = &b[i..i + 32];
        if run.iter().all(|c| (b'a'..=b'p').contains(c))
            && (i == 0 || !is_az(b[i - 1]))
            && (i + 32 == b.len() || !is_az(b[i + 32]))
        {
            return Some(lower[i..i + 32].to_string());
        }
        i += 1;
    }
    None
}

fn detail_id(path: &str, prefix: &str) -> Option<String> {
    // ^<prefix>(?:[^/]+/)?([a-p]{32})(?:/.*)?$
    let rest = path.strip_prefix(prefix)?;
    let valid = |s: &str| s.len() == 32 && s.bytes().all(|c| (b'a'..=b'p').contains(&c));
    let parts: Vec<&str> = rest.splitn(3, '/').collect();
    match parts.as_slice() {
        [id] if valid(id) => Some(id.to_string()),
        [id, _] if valid(id) => Some(id.to_string()),
        [id, _, _] if valid(id) => Some(id.to_string()),
        [name, id] if !name.is_empty() && valid(id) => Some(id.to_string()),
        [name, id, _] if !name.is_empty() && valid(id) => Some(id.to_string()),
        _ => None,
    }
}

/// The extension a store page is about: the id in its /detail/ path
/// and nowhere else — the listing the page shows is that one. Only on
/// the store itself, over https, with nothing before its host.
pub fn store_id(url: &url::Url) -> Option<String> {
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let host = url.host_str().unwrap_or("").to_lowercase();
    let prefix = match host.as_str() {
        "chromewebstore.google.com" => "/detail/",
        "chrome.google.com" => "/webstore/detail/",
        _ => return None,
    };
    let path = percent_encoding::percent_decode_str(url.path())
        .decode_utf8_lossy()
        .into_owned();
    detail_id(&path, prefix)
}

pub fn download_url(id: &str) -> String {
    let mut u = url::Url::parse("https://clients2.google.com/service/update2/crx").unwrap();
    u.query_pairs_mut()
        .append_pair("response", "redirect")
        .append_pair("prodversion", CHROME_VERSION)
        .append_pair("acceptformat", "crx3")
        .append_pair("x", &format!("id={id}&installsource=ondemand&uc"));
    u.to_string()
}

/// What URLRequest carried: the address, its headers and its timeout.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub timeout: u32,
}

/// Where updates are asked about; a test run may point it elsewhere
/// (the bench's ext-check), to see a failed check retried.
pub const UPDATE_BASE: &str = "https://clients2.google.com/service/update2/crx";

/// Asking the store whether there is a newer version, as Chrome asks it
/// (extensions/browser/updater: manifest_fetch_data.cc for `x`,
/// update_query_params.cc for the rest, the traffic headers from
/// extension_downloader.cc), the way Chrome's own "Update" button asks:
/// installsource=ondemand, in the foreground. Asked as a background
/// check, without it, the store answered `noupdate` for Bitwarden from
/// 19 Nov 2026, whatever version was named and from Chrome's own update
/// protocol too, while handing 2026.11.0 to every new install (most
/// likely a rollout in stages, idea 992). Search has no Update button,
/// so it asks as one: an update gets what a new install gets. No ping,
/// brand or language: nothing about the person or their use.
pub fn update_check_request(id: &str, version: &str, base: &str) -> Option<Request> {
    let mut u = url::Url::parse(base).ok()?;
    let (arch, nacl) = if cfg!(target_arch = "aarch64") {
        ("arm64", "arm")
    } else {
        ("x64", "x86-64")
    };
    let x = format!("id={id}&v={version}&installsource=ondemand&installedby=internal&uc");
    let query: [(&str, &str); 10] = [
        ("response", "updatecheck"),
        // The store hands Linux the same packages; "mac" as upstream sends it.
        ("os", "mac"),
        ("arch", arch),
        ("os_arch", if arch == "arm64" { "arm64" } else { "x86_64" }),
        ("nacl_arch", nacl),
        ("prod", "chromecrx"),
        ("prodchannel", ""),
        ("prodversion", CHROME_VERSION),
        ("acceptformat", "crx3"),
        ("x", &x),
    ];
    // x is one parameter holding its own & and =, escaped as Chrome
    // sends it; URLQueryItem would leave them bare.
    const QUERY: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~')
        .remove(b'!')
        .remove(b'$')
        .remove(b'\'')
        .remove(b'(')
        .remove(b')')
        .remove(b'*')
        .remove(b',')
        .remove(b';')
        .remove(b':')
        .remove(b'@')
        .remove(b'/')
        .remove(b'?');
    let encoded = query
        .iter()
        .map(|(name, value)| {
            format!(
                "{name}={}",
                percent_encoding::utf8_percent_encode(value, QUERY)
            )
        })
        .collect::<Vec<_>>()
        .join("&");
    u.set_query(Some(&encoded));
    Some(Request {
        url: u.to_string(),
        headers: vec![
            ("X-Goog-Update-Interactivity".into(), "fg".into()),
            ("X-Goog-Update-AppId".into(), id.into()),
            (
                "X-Goog-Update-Updater".into(),
                format!("chromecrx-{CHROME_VERSION}"),
            ),
        ],
        timeout: 60,
    })
}

thread_local! {
    /// Not a shared default session: one that follows the system's proxy,
    /// so the Web Store isn't told every extension you add over a direct line.
    static SESSION: soup::Session = {
        use soup::prelude::*;
        let s = soup::Session::new();
        s.set_timeout(60);
        s
    };
}

/// The crx for `id`, or why not; `done` runs on the main loop.
pub fn fetch(id: &str, done: impl FnOnce(Result<Vec<u8>, Refused>) + 'static) {
    use gtk::glib::translate::IntoGlib;
    use soup::prelude::*;
    let Ok(message) = soup::Message::new("GET", &download_url(id)) else {
        done(Err(Refused::NotAnId));
        return;
    };
    SESSION.with(|session| {
        let m = message.clone();
        session.send_and_read_async(
            &message,
            gtk::glib::Priority::DEFAULT,
            None::<&gtk::gio::Cancellable>,
            move |answer| {
                let status = m.status().into_glib() as u32;
                match answer {
                    Err(_) => done(Err(Refused::Download(status))),
                    Ok(_) if !(200..300).contains(&status) => done(Err(Refused::Download(status))),
                    Ok(bytes) if bytes.is_empty() => done(Err(Refused::Empty)),
                    Ok(bytes) => done(Ok(bytes.to_vec())),
                }
            },
        );
    });
}

/// The id a CRX3 says it is (its signed header's crx_id), for a file
/// opened from disk; `verified_zip` then holds it to that id.
pub fn id_of(crx: &[u8]) -> Option<String> {
    if crx.len() <= 12 || &crx[0..4] != b"Cr24" || le32(crx, 4) != 3 {
        return None;
    }
    let header_size = le32(crx, 8) as usize;
    let header = crx.get(12..12 + header_size)?;
    let signed = protobuf(header).into_iter().find(|f| f.0 == 10000)?.1;
    let crx_id = protobuf(&signed).into_iter().find(|f| f.0 == 1)?.1;
    (crx_id.len() == 16).then(|| letters(&crx_id))
}

/// The zip inside a CRX3, once its signature has been checked against `id`.
pub fn verified_zip(crx: &[u8], id: &str) -> Result<Vec<u8>, Refused> {
    let bytes = crx;
    if bytes.len() <= 12 || &bytes[0..4] != b"Cr24" {
        return Err(Refused::NotCrx);
    }
    if le32(bytes, 4) != 3 {
        return Err(Refused::NotCrx);
    }
    let header_size = le32(bytes, 8) as usize;
    if 12 + header_size > bytes.len() {
        return Err(Refused::NotCrx);
    }
    let header = &bytes[12..12 + header_size];
    let zip = &bytes[12 + header_size..];

    // CrxFileHeader: 2 = sha256_with_rsa proofs, 3 = sha256_with_ecdsa
    // proofs, 10000 = signed_header_data (SignedData: 1 = crx_id).
    let fields = protobuf(header);
    let signed_header = fields
        .iter()
        .find(|f| f.0 == 10000)
        .map(|f| f.1.clone())
        .ok_or(Refused::UnsignedOrWrong)?;
    match protobuf(&signed_header).into_iter().find(|f| f.0 == 1) {
        Some((_, crx_id)) if letters(&crx_id) == id => {}
        _ => return Err(Refused::UnsignedOrWrong),
    }

    // What is signed: a fixed prefix, the signed header, and the zip.
    let mut message = b"CRX3 SignedData".to_vec();
    message.push(0);
    message.extend_from_slice(&(signed_header.len() as u32).to_le_bytes());
    message.extend_from_slice(&signed_header);
    message.extend_from_slice(zip);

    // One RSA proof, whose key is the one the id is made from, and whose
    // signature holds over the message. The store adds a proof of its
    // own; that one is fine to hold too but is not the one that counts.
    let owns = fields.iter().filter(|f| f.0 == 2).any(|f| {
        let proof = protobuf(&f.1);
        let key = proof.iter().find(|p| p.0 == 1).map(|p| &p.1);
        let signature = proof.iter().find(|p| p.0 == 2).map(|p| &p.1);
        let (Some(key), Some(signature)) = (key, signature) else {
            return false;
        };
        if letters(&Sha256::digest(key)[..16]) != id {
            return false;
        }
        verify(key, signature, &message)
    });
    if !owns {
        return Err(Refused::UnsignedOrWrong);
    }
    Ok(zip.to_vec())
}

/// Unpacks a zip into `folder`, which is replaced whole.
pub fn unpack(zip: &[u8], folder: &Path) -> Result<(), Refused> {
    let scratch = std::env::temp_dir().join(format!(
        "search-crx-{}-{}",
        std::process::id(),
        crate::ids::uuid()
    ));
    std::fs::create_dir_all(&scratch).map_err(|_| Refused::Unpack)?;
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(scratch.clone());
    let archive = scratch.join("x.zip");
    std::fs::write(&archive, zip).map_err(|_| Refused::Unpack)?;
    let out = scratch.join("out");
    std::fs::create_dir_all(&out).map_err(|_| Refused::Unpack)?;
    // `ditto -x -k` on the Mac; bsdtar reads the same zips (a crx's zip may
    // carry a prefix, which unzip refuses and bsdtar skips).
    let status = std::process::Command::new("bsdtar")
        .arg("-x")
        .arg("-f")
        .arg(&archive)
        .arg("-C")
        .arg(&out)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|_| Refused::Unpack)?;
    if !status.success() || !out.join("manifest.json").exists() {
        return Err(Refused::Unpack);
    }
    // bsdtar keeps a symbolic link as a link, and the shim is installed
    // by rewriting the pages a package ships: a link among them would
    // have that rewrite land wherever it points. Nothing an extension
    // needs is a link, so one is refused whole.
    if has_link(&out) {
        return Err(Refused::Unpack);
    }
    let _ = std::fs::remove_dir_all(folder);
    if let Some(parent) = folder.parent() {
        std::fs::create_dir_all(parent).map_err(|_| Refused::Unpack)?;
    }
    if std::fs::rename(&out, folder).is_err() {
        copy_tree(&out, folder).map_err(|_| Refused::Unpack)?;
    }
    Ok(())
}

fn has_link(folder: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return false;
    };
    entries.flatten().any(|e| {
        let Ok(kind) = e.file_type() else {
            return false;
        };
        kind.is_symlink() || (kind.is_dir() && has_link(&e.path()))
    })
}

/// A move across file systems (the temporary folder to the store).
fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let target = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_tree(&e.path(), &target)?;
        } else {
            std::fs::copy(e.path(), target)?;
        }
    }
    Ok(())
}

// MARK: - pieces

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// The id's letters: each half-byte is a letter from a (0) to p (15).
pub fn letters(bytes: &[u8]) -> String {
    bytes
        .iter()
        .flat_map(|b| [b >> 4, b & 0x0f])
        .map(|n| (b'a' + n) as char)
        .collect()
}

/// Length-delimited fields only, which is all a CRX header holds.
fn protobuf(b: &[u8]) -> Vec<(u64, Vec<u8>)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let varint = |i: &mut usize| -> Option<u64> {
        let (mut value, mut shift) = (0u64, 0u32);
        while *i < b.len() {
            let byte = b[*i] as u64;
            *i += 1;
            value |= (byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
            shift += 7;
            if shift > 56 {
                return None;
            }
        }
        None
    };
    while i < b.len() {
        let Some(key) = varint(&mut i) else { break };
        let (field, wire) = (key >> 3, key & 7);
        match wire {
            2 => {
                let Some(length) = varint(&mut i) else {
                    return out;
                };
                let length = length as usize;
                if i + length > b.len() {
                    return out;
                }
                out.push((field, b[i..i + length].to_vec()));
                i += length;
            }
            0 => {
                let _ = varint(&mut i);
            }
            1 => i += 8,
            5 => i += 4,
            _ => return out,
        }
    }
    out
}

/// An RSA public key as Chrome writes it (SubjectPublicKeyInfo DER),
/// checked against a PKCS#1 v1.5 SHA-256 signature.
fn verify(rsa_spki: &[u8], signature: &[u8], message: &[u8]) -> bool {
    use rsa::pkcs1v15::{Signature, VerifyingKey};
    use rsa::pkcs8::DecodePublicKey;
    use rsa::signature::Verifier;
    let Ok(key) = rsa::RsaPublicKey::from_public_key_der(rsa_spki) else {
        return false;
    };
    let Ok(signature) = Signature::try_from(signature) else {
        return false;
    };
    VerifyingKey::<Sha256>::new(key)
        .verify(message, &signature)
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_found_in_links_and_text() {
        let id = "cjpalhdlnbpafiamejdnhcphjbkeiagm";
        assert_eq!(super::id(id).as_deref(), Some(id));
        assert_eq!(
            super::id(&format!(
                "https://chromewebstore.google.com/detail/ublock-origin/{id}"
            ))
            .as_deref(),
            Some(id)
        );
        assert_eq!(super::id(&format!("x{id}")), None);
        assert_eq!(super::id("nothing"), None);
    }

    #[test]
    fn store_ids_only_from_the_stores_detail_path() {
        let id = "cjpalhdlnbpafiamejdnhcphjbkeiagm";
        let u = |s: &str| url::Url::parse(s).unwrap();
        assert_eq!(
            store_id(&u(&format!(
                "https://chromewebstore.google.com/detail/ublock/{id}"
            )))
            .as_deref(),
            Some(id)
        );
        assert_eq!(
            store_id(&u(&format!(
                "https://chromewebstore.google.com/detail/{id}"
            )))
            .as_deref(),
            Some(id)
        );
        assert_eq!(
            store_id(&u(&format!(
                "https://chrome.google.com/webstore/detail/x/{id}/reviews"
            )))
            .as_deref(),
            Some(id)
        );
        assert_eq!(
            store_id(&u(&format!(
                "http://chromewebstore.google.com/detail/x/{id}"
            ))),
            None
        );
        assert_eq!(
            store_id(&u(&format!("https://evil.com/detail/x/{id}"))),
            None
        );
        assert_eq!(
            store_id(&u(&format!(
                "https://a@chromewebstore.google.com/detail/x/{id}"
            ))),
            None
        );
        assert_eq!(
            store_id(&u(&format!(
                "https://chromewebstore.google.com/search/{id}"
            ))),
            None
        );
    }

    #[test]
    fn letters_are_half_bytes_from_a() {
        assert_eq!(letters(&[0x01, 0xfe]), "abpo");
    }

    #[test]
    fn update_checks_escape_x_as_chrome_does() {
        let r = update_check_request("abc", "1.0", UPDATE_BASE).unwrap();
        assert!(
            r.url.contains(
                "x=id%3Dabc%26v%3D1.0%26installsource%3Dondemand%26installedby%3Dinternal%26uc"
            ),
            "{}",
            r.url
        );
        assert!(r.url.contains("prodchannel=&"));
        assert!(
            r.headers
                .contains(&("X-Goog-Update-AppId".into(), "abc".into()))
        );
    }

    #[test]
    fn a_file_that_isnt_a_crx_is_refused() {
        assert_eq!(
            verified_zip(b"PK\x03\x04zipzipzipzip", "a"),
            Err(Refused::NotCrx)
        );
        let mut v = b"Cr24".to_vec();
        v.extend_from_slice(&3u32.to_le_bytes());
        v.extend_from_slice(&0u32.to_le_bytes());
        v.extend_from_slice(b"zip");
        assert_eq!(verified_zip(&v, "a"), Err(Refused::UnsignedOrWrong));
    }

    #[test]
    fn unpacked_ids_come_from_the_real_path() {
        let a = unpacked_id(Path::new("/nonexistent/x"));
        assert_eq!(a.len(), 32);
        assert!(a.bytes().all(|c| (b'a'..=b'p').contains(&c)));
    }
}
