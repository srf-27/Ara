use std::path::PathBuf;

fn nickname_path() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_owned());
    PathBuf::from(base).join("ara").join("gui-nickname.txt")
}

pub(super) fn load_nickname() -> Option<String> {
    std::fs::read_to_string(nickname_path())
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

pub(super) fn save_nickname(s: &str) {
    let path = nickname_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, s.trim());
}

fn access_meta_path() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_owned());
    PathBuf::from(base).join("ara").join("gui-access-path.txt")
}

pub(super) fn load_last_access_path() -> Option<String> {
    std::fs::read_to_string(access_meta_path())
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

pub(super) fn save_access_path(s: &str) {
    let path = access_meta_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, s.trim());
}
