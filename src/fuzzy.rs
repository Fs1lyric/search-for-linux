//! Port of Fuzzy.swift: typed words matched against a title or an address,
//! allowing a slip.

/// 1 if every word is in `text` as typed, 0 if one needed a typo forgiven,
/// none if one isn't there. Both are lowercased.
pub fn matches(typed: &[Vec<u8>], text: &str) -> Option<i32> {
    let t = text.as_bytes();
    let mut slipped = false;
    for word in typed {
        if !contains(t, word) {
            if !nearly_bytes(word, t) {
                return None;
            }
            slipped = true;
        }
    }
    Some(if slipped { 0 } else { 1 })
}

/// Whether a word in `text` starts with `typed`, allowing one typo, or two in
/// long words. None under four letters, where a guess is noise.
pub fn nearly(typed: &[u8], text: &str) -> bool {
    nearly_bytes(typed, text.as_bytes())
}

/// "dwn" for downloads: the letters in order, starting with the first.
pub fn abbreviates(typed: &str, word: &str) -> bool {
    let mut t = typed.chars();
    let mut w = word.chars();
    let (Some(first), Some(wf)) = (t.next(), w.next()) else {
        return false;
    };
    if first != wf {
        return false;
    }
    let mut rest: Vec<char> = t.collect();
    rest.reverse();
    for letter in w {
        if rest.last() == Some(&letter) {
            rest.pop();
        }
    }
    rest.is_empty()
}

pub fn contains(text: &[u8], word: &[u8]) -> bool {
    word.is_empty() || text.windows(word.len()).any(|w| w == word)
}

/// Whether `word` starts a word of `text`: "api" in "team/api", not "rapid".
pub fn starts_word(word: &[u8], text: &[u8]) -> bool {
    if word.is_empty() || text.len() < word.len() {
        return false;
    }
    let anywhere = !in_word(word[0]);
    let mut from = 0;
    while from + word.len() <= text.len() {
        let Some(off) = text[from..].windows(word.len()).position(|w| w == word) else {
            return false;
        };
        let at = from + off;
        if anywhere || at == 0 || !in_word(text[at - 1]) {
            return true;
        }
        from = at + 1;
    }
    false
}

/// Letters and digits, and anything outside ASCII.
fn in_word(b: u8) -> bool {
    b >= 0x80 || b.is_ascii_digit() || b.is_ascii_lowercase()
}

fn nearly_bytes(typed: &[u8], text: &[u8]) -> bool {
    let allowed: usize = if typed.len() < 4 {
        0
    } else if typed.len() < 8 {
        1
    } else {
        2
    };
    if allowed == 0 {
        return false;
    }
    let width = typed.len() + allowed + 1;
    let mut before = vec![0usize; width];
    let mut above = vec![0usize; width];
    let mut row = vec![0usize; width];
    let mut start = 0;
    while start < text.len() {
        if !in_word(text[start]) {
            start += 1;
            continue;
        }
        let mut end = start;
        while end < text.len() && in_word(text[end]) {
            end += 1;
        }
        let word = &text[start..end];
        start = end;
        if word.len() < 2
            || word.len() + allowed < typed.len()
            || !(word[0] == typed[0] || (word[0] == typed[1] && word[1] == typed[0]))
        {
            continue;
        }
        let columns = word.len().min(width - 1);
        for (j, a) in above.iter_mut().enumerate().take(columns + 1) {
            *a = j;
        }
        let mut far = false;
        for i in 1..=typed.len() {
            row[0] = i;
            let mut least = i;
            for j in 1..=columns {
                let mut best = (above[j] + 1)
                    .min(row[j - 1] + 1)
                    .min(above[j - 1] + usize::from(typed[i - 1] != word[j - 1]));
                if i > 1 && j > 1 && typed[i - 1] == word[j - 2] && typed[i - 2] == word[j - 1] {
                    best = best.min(before[j - 2] + 1);
                }
                row[j] = best;
                least = least.min(best);
            }
            if least > allowed {
                far = true;
                break;
            }
            std::mem::swap(&mut before, &mut above);
            std::mem::swap(&mut above, &mut row);
        }
        if !far && above[1..=columns].iter().any(|v| *v <= allowed) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(typed: &str, text: &str) -> bool {
        nearly(typed.as_bytes(), &text.to_lowercase())
    }

    #[test]
    fn a_slip_finds_the_word_it_meant() {
        assert!(n("githb", "GitHub"));
        assert!(n("gihtub", "github.com"));
        assert!(n("youtbe", "YouTube"));
        assert!(n("wikipeida", "wikipedia.org"));
        assert!(n("igthub", "github"));
        assert!(n("documantation", "Swift Documentation"));
    }

    #[test]
    fn too_far_or_too_short_finds_nothing() {
        assert!(!n("gti", "git"));
        assert!(!n("xithub", "github"));
        assert!(!n("gthbb", "github"));
        assert!(!n("hello", "world wide web"));
    }

    #[test]
    fn letters_in_order_abbreviate() {
        assert!(abbreviates("dwn", "downloads"));
        assert!(!abbreviates("wnd", "downloads"));
        assert!(!abbreviates("dnw", "downloads"));
    }

    #[test]
    fn match_scores_and_word_starts() {
        let w = |s: &str| {
            s.split(' ')
                .map(|x| x.as_bytes().to_vec())
                .collect::<Vec<_>>()
        };
        assert_eq!(matches(&w("git hub"), "github"), Some(1));
        assert_eq!(matches(&w("githb"), "github"), Some(0));
        assert_eq!(matches(&w("zzz"), "github"), None);
        assert!(starts_word(b"api", b"team/api"));
        assert!(!starts_word(b"api", b"rapid"));
    }
}
