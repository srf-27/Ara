use anyhow::{Context, Result};
use base64::Engine as _;
use boringtun::x25519::{PublicKey, StaticSecret};
use sha2::{Digest, Sha256};

pub fn encode_key(key: &PublicKey) -> String {
    base64::engine::general_purpose::STANDARD.encode(key.as_bytes())
}

pub fn decode_key(s: &str) -> Result<PublicKey> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(s)
        .context("base64 public key")?;
    let arr: [u8; 32] = bytes
        .try_into()
        .map_err(|_| anyhow::anyhow!("key not 32 bytes"))?;
    Ok(PublicKey::from(arr))
}

pub fn public_key_b64(secret: &StaticSecret) -> String {
    encode_key(&PublicKey::from(secret))
}

/// Proof of possession: both sides derive the same X25519 shared secret and
/// hash it with the server nonce. X25519 is a DH key, not a signature key.
pub fn dh_proof(secret: &StaticSecret, peer: &PublicKey, nonce: &str) -> String {
    let shared = secret.diffie_hellman(peer);
    let mut h = Sha256::new();
    h.update(shared.as_bytes());
    h.update(nonce.as_bytes());
    format!("{:x}", h.finalize())
}

/// Load or create the server's long-term X25519 key (0600 on Unix).
pub fn load_or_create_server_key(path: &std::path::Path) -> StaticSecret {
    if let Ok(text) = std::fs::read_to_string(path) {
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
        path,
        base64::engine::general_purpose::STANDARD.encode(secret.to_bytes()),
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    secret
}
