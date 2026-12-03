use base64::Engine as _;
use sha2::{Digest, Sha256};

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Password {
    #[serde(default)]
    pub(super) salt: String,
    #[serde(default)]
    pub(super) hash: String,
}

const PASSWORD_VERSION: &str = "pbkdf2-sha256-v1:";
const PASSWORD_ROUNDS: std::num::NonZeroU32 = std::num::NonZeroU32::new(600_000).unwrap();

impl Password {
    pub(super) fn new(pw: &str) -> Self {
        if pw.is_empty() {
            return Self::default();
        }
        let salt = random_hex(16);
        let mut hash = [0u8; 32];
        ring::pbkdf2::derive(
            ring::pbkdf2::PBKDF2_HMAC_SHA256,
            PASSWORD_ROUNDS,
            salt.as_bytes(),
            pw.as_bytes(),
            &mut hash,
        );
        let encoded = base64::engine::general_purpose::STANDARD.encode(hash);
        Self {
            hash: format!("{PASSWORD_VERSION}{encoded}"),
            salt,
        }
    }

    pub(super) fn verify(&mut self, pw: &str) -> bool {
        if self.hash.is_empty() {
            return true;
        }
        if let Some(encoded) = self.hash.strip_prefix(PASSWORD_VERSION) {
            return base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .is_ok_and(|hash| {
                    ring::pbkdf2::verify(
                        ring::pbkdf2::PBKDF2_HMAC_SHA256,
                        PASSWORD_ROUNDS,
                        self.salt.as_bytes(),
                        pw.as_bytes(),
                        &hash,
                    )
                    .is_ok()
                });
        }
        if hash_password(pw, &self.salt) == self.hash {
            *self = Self::new(pw);
            return true;
        }
        false
    }
}

pub(super) fn hash_password(pw: &str, salt: &str) -> String {
    let mut h = Sha256::new();
    h.update(salt.as_bytes());
    h.update(b":");
    h.update(pw.as_bytes());
    format!("{:x}", h.finalize())
}

pub(crate) fn random_hex(n: usize) -> String {
    use rand::RngCore;
    let mut b = vec![0u8; n];
    rand::rngs::OsRng.fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn password_upgrade_preserves_existing_room() {
        let mut password = Password {
            hash: hash_password("room-pass", "old-salt"),
            salt: "old-salt".into(),
        };
        assert!(!password.verify("wrong"));
        assert!(!password.hash.starts_with(PASSWORD_VERSION));
        assert!(password.verify("room-pass"));
        assert!(password.hash.starts_with(PASSWORD_VERSION));
        assert!(password.verify("room-pass"));
        assert!(!password.verify("wrong"));
    }
}
