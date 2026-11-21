use boringtun::x25519::{PublicKey, StaticSecret};

use crate::engine::encode_key;

/// Persisted device identity so virtual IPs stay stable across restarts.
pub(super) fn load_or_create_secret(override_path: Option<&std::path::Path>) -> StaticSecret {
    use base64::Engine as _;
    let path = match override_path {
        Some(p) => p.to_path_buf(),
        None => {
            let base = if cfg!(target_os = "windows") {
                std::env::var("APPDATA").unwrap_or_else(|_| ".".into())
            } else {
                format!(
                    "{}/.config",
                    std::env::var("HOME").unwrap_or_else(|_| ".".into())
                )
            };
            std::path::PathBuf::from(base)
                .join("ara")
                .join("identity.key")
        }
    };
    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(text.trim()) {
            if let Ok(arr) = <[u8; 32]>::try_from(bytes) {
                return StaticSecret::from(arr);
            }
        }
    }
    let secret = StaticSecret::random_from_rng(rand::rngs::OsRng);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(
        &path,
        base64::engine::general_purpose::STANDARD.encode(secret.to_bytes()),
    );
    secret
}

/// Public key (device ID) for the current identity, without starting a session.
pub fn own_public_key(identity_path: Option<&std::path::Path>) -> String {
    let secret = load_or_create_secret(identity_path);
    encode_key(&PublicKey::from(&secret))
}
