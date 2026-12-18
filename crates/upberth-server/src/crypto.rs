use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use rand::RngCore;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

type HmacSha256 = Hmac<Sha256>;

#[derive(Clone)]
pub struct SecretBox {
    cipher: Aes256Gcm,
}

impl SecretBox {
    pub fn from_master_key(master_key: &str) -> Self {
        let hk = Hkdf::<Sha256>::new(Some(b"upberth-v1-secrets-salt"), master_key.as_bytes());
        let mut okm = [0u8; 32];
        hk.expand(b"upberth-aes-256-gcm-key", &mut okm)
            .expect("32-byte HKDF expansion cannot fail");
        let cipher = Aes256Gcm::new_from_slice(&okm).expect("valid 32-byte AES key");
        Self { cipher }
    }

    pub fn encrypt(&self, plaintext: &str, aad: &str) -> Result<(Vec<u8>, Vec<u8>), String> {
        let mut nonce_bytes = [0u8; 12];
        rand::rngs::OsRng.fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);
        let ciphertext = self
            .cipher
            .encrypt(
                nonce,
                Payload {
                    msg: plaintext.as_bytes(),
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| "encryption failed".to_string())?;
        Ok((ciphertext, nonce_bytes.to_vec()))
    }

    pub fn decrypt(&self, ciphertext: &[u8], nonce_bytes: &[u8], aad: &str) -> Result<String, String> {
        if nonce_bytes.len() != 12 {
            return Err("invalid nonce length".into());
        }
        let nonce = Nonce::from_slice(nonce_bytes);
        let plaintext = self
            .cipher
            .decrypt(
                nonce,
                Payload {
                    msg: ciphertext,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| "decryption failed".to_string())?;
        String::from_utf8(plaintext).map_err(|_| "invalid utf-8 plaintext".into())
    }
}

pub fn hash_password(password: &str) -> Result<String, String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| format!("password hash error: {e}"))
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

pub fn generate_token(prefix: &str) -> String {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    format!("{prefix}_{}", URL_SAFE_NO_PAD.encode(bytes))
}

pub fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn verify_github_signature(secret: &str, body: &[u8], header_value: &str) -> bool {
    let Some(hex_sig) = header_value.strip_prefix("sha256=") else {
        return false;
    };
    let Ok(provided) = hex::decode(hex_sig) else {
        return false;
    };
    let Ok(mut mac) = <HmacSha256 as Mac>::new_from_slice(secret.as_bytes()) else {
        return false;
    };
    mac.update(body);
    let expected = mac.finalize().into_bytes();
    expected.as_slice().ct_eq(provided.as_slice()).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_box_roundtrip_and_aad_enforcement() {
        let sb = SecretBox::from_master_key("unit-test-master-key-1234567890");
        let aad = "ws1:app1:DATABASE_URL";
        let (ct, nonce) = sb.encrypt("postgres://secret", aad).unwrap();
        assert_ne!(ct, b"postgres://secret");

        let pt = sb.decrypt(&ct, &nonce, aad).unwrap();
        assert_eq!(pt, "postgres://secret");

        // Wrong AAD must fail authentication
        assert!(sb.decrypt(&ct, &nonce, "ws1:app1:OTHER_KEY").is_err());
    }

    #[test]
    fn argon2_password_hash_and_verify() {
        let hash = hash_password("super-secret-pass").unwrap();
        assert!(verify_password("super-secret-pass", &hash));
        assert!(!verify_password("wrong-pass", &hash));
    }

    #[test]
    fn github_webhook_hmac_verification() {
        let secret = "my-webhook-secret";
        let payload = br#"{"ref":"refs/heads/main"}"#;
        let mut mac = <HmacSha256 as Mac>::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(payload);
        let sig = format!("sha256={}", hex::encode(mac.finalize().into_bytes()));

        assert!(verify_github_signature(secret, payload, &sig));
        assert!(!verify_github_signature("wrong-secret", payload, &sig));
        assert!(!verify_github_signature(secret, payload, "sha256=deadbeef"));
        assert!(!verify_github_signature(secret, payload, "invalid"));
    }
}
