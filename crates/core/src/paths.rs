use std::path::PathBuf;

/// `%APPDATA%\Nonet`
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Nonet")
}

pub fn config_file() -> PathBuf {
    if let Some(p) = std::env::var_os("NONET_CONFIG") {
        return PathBuf::from(p);
    }
    data_dir().join("config.toml")
}

pub fn notes_file() -> PathBuf {
    data_dir().join("notes.txt")
}

pub fn shelf_file() -> PathBuf {
    data_dir().join("shelf.txt")
}

/// A plain file name: no folders, no characters Windows refuses, not empty.
pub fn valid_file_name(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty() && !n.ends_with('.') && !n.chars().any(|c| matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control())
}

#[cfg(test)]
mod tests {
    use super::valid_file_name;

    #[test]
    fn file_names_are_checked() {
        assert!(valid_file_name("script.py"));
        assert!(!valid_file_name("a/b.txt"));
        assert!(!valid_file_name("  "));
        assert!(!valid_file_name("x?.txt"));
    }
}
