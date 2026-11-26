//! Port of Registrable.swift: a host's registrable domain, given a public
//! suffix test (libsoup's on Linux, `soup_tld_domain_is_public_suffix`).

pub fn domain(host: &str, is_suffix: Option<&dyn Fn(&str) -> bool>) -> String {
    let name = host.to_lowercase().trim_matches('.').to_string();
    let labels: Vec<&str> = name.split('.').filter(|l| !l.is_empty()).collect();
    let address = name.contains(':')
        || labels
            .iter()
            .all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_digit()));
    let Some(is_suffix) = is_suffix else {
        return name;
    };
    if address || labels.len() <= 1 || is_suffix(&name) {
        return name;
    }
    for count in (1..labels.len()).rev() {
        if is_suffix(&labels[labels.len() - count..].join(".")) {
            return labels[labels.len() - count - 1..].join(".");
        }
    }
    name
}

/// The system's own list of public suffixes: libsoup's, as WebKit uses it
/// (upstream asks the Mac's, see Passkeys.publicSuffix).
pub fn system_suffix(name: &str) -> bool {
    // The list's default rule ("*"): a top-level name it doesn't list is a
    // suffix all the same, as the Mac's list treats .example.
    !name.contains('.') || soup::tld_domain_is_public_suffix(name)
}

/// Whether two hosts are one site: the same host, or the same registrable
/// domain. Never for an address, nor when the domain couldn't be worked out.
pub fn same_site(one: &str, other: &str, is_suffix: Option<&dyn Fn(&str) -> bool>) -> bool {
    let (a, b) = (one.to_lowercase(), other.to_lowercase());
    if a == b {
        return true;
    }
    let left = domain(&a, is_suffix);
    left.contains('.') && left == domain(&b, is_suffix)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn suffix(s: &str) -> bool {
        ["com", "io", "github.io", "uk", "co.uk"].contains(&s)
    }

    #[test]
    fn registrable_regressions() {
        let s: &dyn Fn(&str) -> bool = &suffix;
        assert!(same_site("account.apple.com", "idmsa.apple.com", Some(s)));
        assert!(same_site("appleid.apple.com", "idmsa.apple.com", Some(s)));
        assert!(same_site("example.com", "example.com", Some(s)));
        assert!(!same_site("raindrop.io", "idmsa.apple.com", Some(s)));
        assert!(!same_site("evil.github.io", "victim.github.io", Some(s)));
        assert!(!same_site("a.co.uk", "b.co.uk", Some(s)));
        assert!(!same_site("10.0.0.1", "10.0.0.2", Some(s)));
        assert!(!same_site("apple.com.evil.com", "idmsa.apple.com", Some(s)));
        assert!(!same_site("a.example.com", "b.example.com", None));
    }
}
