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
