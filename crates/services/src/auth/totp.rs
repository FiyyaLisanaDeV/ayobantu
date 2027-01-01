//! AES-256-GCM TOTP secret encryption and RFC 6238 6-digit TOTP generation/verification.
//!
//! Security properties:
//! - Master encryption key is loaded strictly from environment (`TOTP_ENCRYPTION_KEY`), never hardcoded.
//! - Each encryption generates a fresh 96-bit CSPRNG nonce (`OsRng`).
//! - The user's `Uuid` bytes are bound as AES-GCM AAD so ciphertexts cannot be transplanted across users.
//! - Zero `unsafe`, zero `unwrap()`, zero `expect()`.

use std::fmt;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use rand::RngCore;
use totp_rs::{Algorithm, TOTP};
use uuid::Uuid;

use crate::auth::AuthError;

/// Version prefix for persisted AES-256-GCM ciphertexts.
const CIPHERTEXT_PREFIX: &str = "v1:";
/// AES-256 key size in bytes.
pub const TOTP_KEY_LEN: usize = 32;
/// AES-GCM standard 96-bit nonce length.
const NONCE_LEN: usize = 12;
/// TOTP issuer shown in authenticator apps.
pub const TOTP_ISSUER: &str = "AyoBantu";
/// 160-bit TOTP shared secret length (RFC 4226 / RFC 6238 minimum recommended).
const TOTP_SECRET_LEN: usize = 20;

/// Envelope cipher for `users.totp_secret_encrypted` using AES-256-GCM.
#[derive(Clone)]
pub struct TotpCipher {
    key: [u8; TOTP_KEY_LEN],
}

impl fmt::Debug for TotpCipher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TotpCipher")
            .field("key", &"[REDACTED]")
            .finish()
    }
}

impl TotpCipher {
    /// Creates a cipher from raw 32-byte key material.
    pub fn from_key_bytes(key: [u8; TOTP_KEY_LEN]) -> Self {
        Self { key }
    }

    /// Parses a 32-byte key from a 64-char hex string or standard/URL-safe base64 string.
    pub fn parse_key_str(raw: &str) -> Result<[u8; TOTP_KEY_LEN], AuthError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(AuthError::TotpNotConfigured);
        }

        let decoded = if trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
            hex::decode(trimmed).map_err(|_| AuthError::InvalidTotpKey)?
        } else {
            STANDARD
                .decode(trimmed)
                .or_else(|_| STANDARD_NO_PAD.decode(trimmed))
                .or_else(|_| URL_SAFE.decode(trimmed))
                .or_else(|_| URL_SAFE_NO_PAD.decode(trimmed))
                .map_err(|_| AuthError::InvalidTotpKey)?
        };

        let key: [u8; TOTP_KEY_LEN] = decoded.try_into().map_err(|_| AuthError::InvalidTotpKey)?;
        Ok(key)
    }

    /// Creates a cipher by decoding `TOTP_ENCRYPTION_KEY` (hex or base64, exact 32 bytes).
    pub fn from_env_str(raw: &str) -> Result<Self, AuthError> {
        Ok(Self::from_key_bytes(Self::parse_key_str(raw)?))
    }

    /// Encrypts raw TOTP secret bytes bound to `user_id` via AES-256-GCM AAD.
    pub fn encrypt(&self, user_id: Uuid, plaintext: &[u8]) -> Result<String, AuthError> {
        let cipher =
            Aes256Gcm::new_from_slice(&self.key).map_err(|_| AuthError::TotpCryptoError)?;
        let mut nonce_bytes = [0u8; NONCE_LEN];
        rand::rngs::OsRng.fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);

        let ciphertext = cipher
            .encrypt(
                nonce,
                Payload {
                    msg: plaintext,
                    aad: user_id.as_bytes(),
                },
            )
            .map_err(|_| AuthError::TotpCryptoError)?;

        Ok(format!(
            "{CIPHERTEXT_PREFIX}{}.{}",
            URL_SAFE_NO_PAD.encode(nonce_bytes),
            URL_SAFE_NO_PAD.encode(ciphertext)
        ))
    }

    /// Decrypts a versioned AES-256-GCM ciphertext and verifies the `user_id` AAD tag.
    pub fn decrypt(&self, user_id: Uuid, encoded: &str) -> Result<Vec<u8>, AuthError> {
        let rest = encoded
            .strip_prefix(CIPHERTEXT_PREFIX)
            .ok_or(AuthError::TotpCryptoError)?;
        let (nonce_b64, ct_b64) = rest.split_once('.').ok_or(AuthError::TotpCryptoError)?;

        let nonce_vec = URL_SAFE_NO_PAD
            .decode(nonce_b64)
            .map_err(|_| AuthError::TotpCryptoError)?;
        let nonce_arr: [u8; NONCE_LEN] = nonce_vec
            .try_into()
            .map_err(|_| AuthError::TotpCryptoError)?;
        let ciphertext = URL_SAFE_NO_PAD
            .decode(ct_b64)
            .map_err(|_| AuthError::TotpCryptoError)?;

        let cipher =
            Aes256Gcm::new_from_slice(&self.key).map_err(|_| AuthError::TotpCryptoError)?;
        let nonce = Nonce::from_slice(&nonce_arr);

        cipher
            .decrypt(
                nonce,
                Payload {
                    msg: &ciphertext,
                    aad: user_id.as_bytes(),
                },
            )
            .map_err(|_| AuthError::TotpCryptoError)
    }
}

/// Output of `POST /api/v1/auth/2fa/setup`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TotpSetupOutput {
    pub secret_base32: String,
    pub otpauth_uri: String,
}

/// Output of `POST /api/v1/auth/2fa/verify`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TotpVerifyOutput {
    pub totp_enabled: bool,
    pub totp_verified: bool,
}

/// Generates a 160-bit cryptographically random TOTP secret.
pub fn generate_totp_secret() -> [u8; TOTP_SECRET_LEN] {
    let mut bytes = [0u8; TOTP_SECRET_LEN];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    bytes
}

/// Constructs an RFC 6238 SHA-1 / 6-digit / 30s TOTP instance with ±1 step clock skew.
pub fn build_totp(secret: Vec<u8>, account_email: &str) -> Result<TOTP, AuthError> {
    TOTP::new(
        Algorithm::SHA1,
        6,
        1,
        30,
        secret,
        Some(TOTP_ISSUER.to_string()),
        account_email.to_string(),
    )
    .map_err(|_| AuthError::TotpCryptoError)
}

/// Validates a 6-digit numeric TOTP code against the current 30-second window (±1 step skew).
pub fn verify_totp_code(
    secret: Vec<u8>,
    account_email: &str,
    code: &str,
) -> Result<bool, AuthError> {
    let trimmed = code.trim();
    if trimmed.len() != 6 || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(false);
    }
    let totp = build_totp(secret, account_email)?;
    totp.check_current(trimmed)
        .map_err(|_| AuthError::TotpCryptoError)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totp_cipher_round_trip_and_aad_binding() {
        let mut key = [0u8; TOTP_KEY_LEN];
        for (i, b) in key.iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(7).wrapping_add(3);
        }
        let cipher = TotpCipher::from_key_bytes(key);
        let user_a = Uuid::new_v4();
        let user_b = Uuid::new_v4();
        let secret = generate_totp_secret();

        let enc1 = cipher.encrypt(user_a, &secret);
        let enc2 = cipher.encrypt(user_a, &secret);
        assert!(enc1.is_ok());
        assert!(enc2.is_ok());
        if let (Ok(c1), Ok(c2)) = (enc1, enc2) {
            assert!(c1.starts_with("v1:"));
            // Fresh random nonce ensures distinct ciphertexts for identical plaintext.
            assert_ne!(c1, c2);
            assert_eq!(cipher.decrypt(user_a, &c1).ok(), Some(secret.to_vec()));
            // Cross-user AAD mismatch must fail decryption.
            assert!(cipher.decrypt(user_b, &c1).is_err());
        }
    }

    #[test]
    fn totp_key_parser_accepts_base64_and_hex_and_rejects_short_keys() {
        let raw_key = [42u8; TOTP_KEY_LEN];
        let b64 = STANDARD.encode(raw_key);
        let hex_key = hex::encode(raw_key);

        assert_eq!(TotpCipher::parse_key_str(&b64).ok(), Some(raw_key));
        assert_eq!(TotpCipher::parse_key_str(&hex_key).ok(), Some(raw_key));
        assert!(TotpCipher::parse_key_str("change-me-32-bytes-base64-aes-gcm-key").is_err());
        assert!(TotpCipher::parse_key_str("").is_err());
    }

    #[test]
    fn totp_code_generation_and_verification() {
        let secret = generate_totp_secret();
        let totp = build_totp(secret.to_vec(), "manager@ayobantu.local");
        assert!(totp.is_ok());
        if let Ok(t) = totp {
            let uri = t.get_url();
            assert!(uri.starts_with("otpauth://totp/"));
            assert!(uri.contains("AyoBantu"));
            let code = t.generate_current();
            assert!(code.is_ok());
            if let Ok(valid_code) = code {
                assert_eq!(valid_code.len(), 6);
                assert_eq!(
                    verify_totp_code(secret.to_vec(), "manager@ayobantu.local", &valid_code).ok(),
                    Some(true)
                );
                assert_eq!(
                    verify_totp_code(secret.to_vec(), "manager@ayobantu.local", "000000").ok(),
                    Some(false)
                );
                assert_eq!(
                    verify_totp_code(secret.to_vec(), "manager@ayobantu.local", "abc123").ok(),
                    Some(false)
                );
            }
        }
    }
}
