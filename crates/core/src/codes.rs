//! Launch codes: 1 to 3 digits, each 1-9. That gives 9 + 81 + 729 = 819 codes.

use crate::config::Shortcut;

pub const MAX_LEN: usize = 3;
pub const TOTAL_CODES: usize = 9 + 81 + 729;

pub fn is_valid(code: &str) -> bool {
    (1..=MAX_LEN).contains(&code.len()) && code.bytes().all(|b| (b'1'..=b'9').contains(&b))
}

pub fn find<'a>(shortcuts: &'a [Shortcut], code: &str) -> Option<&'a Shortcut> {
    shortcuts.iter().find(|s| s.code == code)
}

/// Shortcuts whose code starts with `prefix`, ordered by code.
pub fn matching<'a>(shortcuts: &'a [Shortcut], prefix: &str) -> Vec<&'a Shortcut> {
    let mut v: Vec<&Shortcut> = shortcuts.iter().filter(|s| s.code.starts_with(prefix)).collect();
    v.sort_by(|a, b| a.code.cmp(&b.code));
    v
}

/// Group name shown in settings, from the first digit.
pub fn group_label(first: char) -> &'static str {
    match first {
        '1' => "web",
        '2' => "study",
        '3' => "work",
        '4' => "media",
        '5' => "files",
        '6' => "tools",
        '7' => "coding",
        '8' => "system",
        '9' => "other",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Kind;

    fn sc(code: &str) -> Shortcut {
        Shortcut { code: code.into(), name: code.into(), kind: Kind::App, target: "x".into(), args: String::new() }
    }

    #[test]
    fn validity() {
        assert!(is_valid("1") && is_valid("789") && is_valid("123"));
        assert!(!is_valid("") && !is_valid("0") && !is_valid("1234") && !is_valid("10") && !is_valid("a"));
    }

    #[test]
    fn prefixes_coexist() {
        let list = vec![sc("1"), sc("12"), sc("123"), sc("2")];
        assert_eq!(matching(&list, "1").len(), 3);
        assert_eq!(matching(&list, "12").len(), 2);
        assert!(find(&list, "12").is_some());
        assert!(find(&list, "13").is_none());
    }

    #[test]
    fn total() {
        assert_eq!(TOTAL_CODES, 819);
    }
}
