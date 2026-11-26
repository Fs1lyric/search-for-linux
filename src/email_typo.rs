//! Port of EmailTypo.swift: "Did you mean …?" for an email address.

pub const PROVIDERS: [&str; 18] = [
    "gmail.com",
    "icloud.com",
    "me.com",
    "mac.com",
    "outlook.com",
    "hotmail.com",
    "live.com",
    "yahoo.com",
    "proton.me",
    "protonmail.com",
    "pm.me",
    "fastmail.com",
    "hey.com",
    "aol.com",
    "gmx.com",
    "web.de",
    "qq.com",
    "163.com",
];
/// Real providers a letter or two away from one above: never "corrected".
pub const ALSO_REAL: [&str; 9] = [
    "mail.com",
    "email.com",
    "ymail.com",
    "foxmail.com",
    "googlemail.com",
    "126.com",
    "msn.com",
    "gmx.de",
    "gmx.net",
];
pub const TLDS: [&str; 11] = [
    "com", "co", "net", "org", "io", "me", "app", "dev", "fr", "de", "uk",
];
const SLIPS: [(&str, &str); 11] = [
    ("gmail.con", "gmail.com"),
    ("gmail.cin", "gmail.com"),
    ("gnail.com", "gmail.com"),
    ("gmial.com", "gmail.com"),
    ("gmal.com", "gmail.com"),
    ("gamil.com", "gmail.com"),
    ("icloud.con", "icloud.com"),
    ("iclod.com", "icloud.com"),
    ("outlok.com", "outlook.com"),
    ("hotmial.com", "hotmail.com"),
    ("yaho.com", "yahoo.com"),
];
const TLD_SLIPS: [(&str, &str); 3] = [("col", "com"), ("cmo", "com"), ("vom", "com")];

/// Damerau-Levenshtein distance (optimal string alignment).
pub fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.is_empty() || b.is_empty() {
        return a.len().max(b.len());
    }
    let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
    for (i, r) in d.iter_mut().enumerate() {
        r[0] = i;
    }
    for j in 0..=b.len() {
        d[0][j] = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

fn reach(provider: &str) -> usize {
    let n = provider.chars().count();
    if n >= 9 {
        2
    } else if n >= 7 {
        1
    } else {
        0
    }
}

fn fix(domain: &str) -> Option<String> {
    if PROVIDERS.contains(&domain) || ALSO_REAL.contains(&domain) {
        return None;
    }
    if let Some((_, s)) = SLIPS.iter().find(|(k, _)| *k == domain) {
        return Some(s.to_string());
    }
    let mut best: Option<&str> = None;
    let mut best_distance = usize::MAX;
    for p in PROVIDERS {
        let n = distance(domain, p);
        if n > 0 && n <= reach(p) && n < best_distance {
            best = Some(p);
            best_distance = n;
        }
    }
    if let Some(b) = best {
        return Some(b.to_string());
    }
    let dot = domain.rfind('.')?;
    let (name, tld) = (&domain[..dot], &domain[dot + 1..]);
    if name.is_empty() || TLDS.contains(&tld) {
        return None;
    }
    if let Some((_, s)) = TLD_SLIPS.iter().find(|(k, _)| *k == tld) {
        return Some(format!("{name}.{s}"));
    }
    if tld.chars().count() < 3 {
        return None;
    }
    let near = TLDS
        .iter()
        .find(|t| t.len() >= 3 && distance(tld, t) == 1)?;
    Some(format!("{name}.{near}"))
}

/// The address it was likely meant to be, or none.
pub fn suggestion(email: &str) -> Option<String> {
    let email = email.trim();
    let at = email.rfind('@')?;
    if at == 0 {
        return None;
    }
    let local = &email[..at];
    let domain = email[at + 1..].to_lowercase();
    if !domain.contains('.') || domain.starts_with('.') || domain.ends_with('.') {
        return None;
    }
    let fixed = fix(&domain)?;
    (fixed != domain).then(|| format!("{local}@{fixed}"))
}

/// A press of Join: the line to show instead of sending, or none to send as
/// typed. The line shows once for what was typed.
pub fn hold(typed: &str, shown_for: Option<&str>) -> Option<String> {
    let typed = typed.trim();
    if Some(typed) == shown_for {
        return None;
    }
    suggestion(typed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typos_give_the_address_they_were_meant_to_be() {
        for (typed, meant) in [
            ("name@gmail.con", "name@gmail.com"),
            ("name@gmail.cin", "name@gmail.com"),
            ("name@gnail.com", "name@gmail.com"),
            ("name@gmial.com", "name@gmail.com"),
            ("name@gmal.com", "name@gmail.com"),
            ("name@gamil.com", "name@gmail.com"),
            ("name@icloud.con", "name@icloud.com"),
            ("name@iclod.com", "name@icloud.com"),
            ("name@outlok.com", "name@outlook.com"),
            ("name@hotmial.com", "name@hotmail.com"),
            ("name@yaho.com", "name@yahoo.com"),
            ("name@gmail.co", "name@gmail.com"),
            ("Name.Last@GMAIL.CON", "Name.Last@gmail.com"),
            ("  name@gmail.con ", "name@gmail.com"),
            ("name@protonmial.com", "name@protonmail.com"),
            ("name@fastmial.com", "name@fastmail.com"),
            ("name@outlook.cmo", "name@outlook.com"),
            ("name@studio.col", "name@studio.com"),
            ("name@studio.cmo", "name@studio.com"),
            ("name@studio.vom", "name@studio.com"),
            ("name@studio.ogr", "name@studio.org"),
            ("name@studio.nte", "name@studio.net"),
        ] {
            assert_eq!(suggestion(typed).as_deref(), Some(meant), "{typed}");
        }
    }

    #[test]
    fn real_addresses_give_nothing() {
        for typed in [
            "name@gmail.com",
            "name@icloud.com",
            "name@me.com",
            "name@mac.com",
            "name@proton.me",
            "name@pm.me",
            "name@hey.com",
            "name@web.de",
            "name@qq.com",
            "name@163.com",
            "jlyons@jlyons.co",
            "hello@officecommun.com",
            "hi@office-commun.studio",
            "team@studio.design",
            "name@studio.fr",
            "name@company.co.uk",
            "name@company.com.au",
            "name@startup.ai",
            "name@agency.io",
            "name@site.be",
            "name@site.ch",
            "name@site.nl",
            "name@lab.tech",
            "name@mail.com",
            "name@ymail.com",
            "name@foxmail.com",
            "name@gmx.de",
            "name@gmx.net",
            "name@126.com",
            "name@msn.com",
            "name@yahoo.fr",
            "name@hotmail.fr",
            "name@orange.fr",
            "name@university.edu",
            "name@city.gov",
            "name@example.org",
            "name@me.dev",
            "name@x.app",
            "",
            "name",
            "name@",
            "@gmail.con",
            "name@localhost",
        ] {
            assert_eq!(suggestion(typed), None, "{typed}");
        }
    }

    #[test]
    fn distance_counts_a_swap_as_one() {
        assert_eq!(distance("gmial", "gmail"), 1);
        assert_eq!(distance("gmal", "gmail"), 1);
        assert_eq!(distance("gamil", "gmail"), 1);
        assert_eq!(distance("abc", "abc"), 0);
        assert_eq!(distance("", "com"), 3);
    }

    #[test]
    fn the_line_shows_once_then_the_address_goes_as_typed() {
        let first = hold("name@gmail.con", None);
        assert_eq!(first.as_deref(), Some("name@gmail.com"));
        assert_eq!(hold("name@gmail.con", Some("name@gmail.con")), None);
    }
}
