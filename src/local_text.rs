//! Port of LocalText.swift.
//!
//! A file on this computer that reads as text, whatever its name says (#525).
//! Only a `file:` address, only a regular file, only up to a few megabytes,
//! and only when it is UTF-8 with no NUL in it — anything else is still
//! downloaded.

pub const LARGEST: u64 = 5 << 20;

pub fn contents(url: &str) -> Option<Vec<u8>> {
    let path = url.strip_prefix("file://")?;
    let path = percent_decode(path);
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > LARGEST {
        return None;
    }
    let data = std::fs::read(&path).ok()?;
    is_text(&data).then_some(data)
}

pub fn is_text(data: &[u8]) -> bool {
    !data.contains(&0) && std::str::from_utf8(data).is_ok()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_has_no_nul_and_is_utf8() {
        assert!(is_text(b"hello\n"));
        assert!(!is_text(b"he\0llo"));
        assert!(!is_text(&[0xff, 0xfe]));
    }

    #[test]
    fn reads_a_small_text_file_only() {
        let dir = std::env::temp_dir().join(format!("lt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("notes file.conf");
        std::fs::write(&f, "a = 1\n").unwrap();
        let url = format!("file://{}", f.display().to_string().replace(' ', "%20"));
        assert_eq!(contents(&url).as_deref(), Some(&b"a = 1\n"[..]));
        assert!(contents(&format!("file://{}", dir.display())).is_none());
        assert!(contents("https://example.com/a.txt").is_none());
        std::fs::remove_dir_all(&dir).ok();
    }
}
