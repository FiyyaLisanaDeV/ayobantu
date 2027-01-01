//! Constant-time HMAC-SHA256 webhook signature verification and replay-window enforcement.
//!
//! Contract (`docs/03-api-contract.md` §4):
//! - Signature: `HMAC-SHA256(QRIS_WEBHOOK_SECRET, format!("{timestamp}.{raw_body}"))`
//! - Comparison: constant-time via `subtle::ConstantTimeEq`
//! - Replay Window: reject timestamps skewed by more than ±300 seconds from server UTC time.

use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use subtle::ConstantTimeEq;

use crate::error::PaymentError;

/// Jendela toleransi replay attack default (±300 detik / ±5 menit).
pub const DEFAULT_WEBHOOK_TOLERANCE_SECONDS: i64 = 300;

type HmacSha256 = Hmac<Sha256>;

/// Header otentikasi webhook QRIS yang diekstrak oleh lapisan HTTP (`crates/api`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookHeaders {
    /// Hex digest HMAC-SHA256 (boleh memakai prefix opsional `sha256=`).
    pub signature: String,
    /// Unix epoch timestamp dalam detik (UTC).
    pub timestamp: i64,
}

impl WebhookHeaders {
    /// Mem-parse nilai header mentah (`X-QRIS-Signature`, `X-QRIS-Timestamp`).
    pub fn from_raw(signature: &str, timestamp_raw: &str) -> Result<Self, PaymentError> {
        let trimmed_sig = signature.trim();
        if trimmed_sig.is_empty() {
            return Err(PaymentError::InvalidWebhookSignature(
                "Header signature webhook kosong".into(),
            ));
        }

        let timestamp = timestamp_raw.trim().parse::<i64>().map_err(|_| {
            PaymentError::InvalidWebhookSignature(
                "Header timestamp webhook bukan angka Unix epoch detik yang valid".into(),
            )
        })?;

        Ok(Self {
            signature: trimmed_sig.to_string(),
            timestamp,
        })
    }
}

/// Menghitung digest mentah 32-byte `HMAC-SHA256(secret, "{timestamp}." || raw_body)`.
fn compute_hmac_bytes(
    secret: &str,
    timestamp: i64,
    raw_body: &[u8],
) -> Result<[u8; 32], PaymentError> {
    if secret.is_empty() {
        return Err(PaymentError::Config(
            "QRIS_WEBHOOK_SECRET tidak boleh kosong".into(),
        ));
    }

    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).map_err(|_| {
        PaymentError::Config("Gagal menginisialisasi kunci HMAC-SHA256 webhook".into())
    })?;
    let ts_prefix = format!("{timestamp}.");
    mac.update(ts_prefix.as_bytes());
    mac.update(raw_body);

    let result = mac.finalize().into_bytes();
    let mut out = [0u8; 32];
    out.copy_from_slice(&result);
    Ok(out)
}

/// Menghitung signature HMAC-SHA256 dalam format hex huruf kecil (64 karakter).
pub fn compute_webhook_signature(
    secret: &str,
    timestamp: i64,
    raw_body: &[u8],
) -> Result<String, PaymentError> {
    let bytes = compute_hmac_bytes(secret, timestamp, raw_body)?;
    Ok(hex::encode(bytes))
}

/// Memverifikasi signature HMAC-SHA256 secara *constant-time* (`subtle`) beserta replay window.
///
/// Selalu terima **raw request body bytes** sebelum deserialisasi JSON.
pub fn verify_webhook_signature(
    secret: &str,
    headers: &WebhookHeaders,
    raw_body: &[u8],
    now: DateTime<Utc>,
    tolerance_seconds: i64,
) -> Result<(), PaymentError> {
    if tolerance_seconds < 0 {
        return Err(PaymentError::Config(
            "QRIS_WEBHOOK_TOLERANCE_SECONDS tidak boleh negatif".into(),
        ));
    }

    let max_skew = u64::try_from(tolerance_seconds).unwrap_or(0);
    let delta = now
        .timestamp()
        .checked_sub(headers.timestamp)
        .ok_or_else(|| {
            PaymentError::InvalidWebhookSignature("Timestamp webhook di luar rentang valid".into())
        })?;

    if delta.unsigned_abs() > max_skew {
        return Err(PaymentError::InvalidWebhookSignature(format!(
            "Timestamp webhook di luar jendela toleransi ±{tolerance_seconds} detik"
        )));
    }

    let stripped = headers
        .signature
        .trim()
        .strip_prefix("sha256=")
        .or_else(|| headers.signature.trim().strip_prefix("SHA256="))
        .unwrap_or(headers.signature.trim());

    let provided_vec = hex::decode(stripped).map_err(|_| {
        PaymentError::InvalidWebhookSignature("Format hex signature webhook tidak valid".into())
    })?;

    if provided_vec.len() != 32 {
        return Err(PaymentError::InvalidWebhookSignature(
            "Panjang digest signature webhook harus 32 byte (SHA-256)".into(),
        ));
    }

    let mut provided = [0u8; 32];
    provided.copy_from_slice(&provided_vec);

    let expected = compute_hmac_bytes(secret, headers.timestamp, raw_body)?;
    let is_equal = bool::from(expected.ct_eq(&provided));
    if !is_equal {
        return Err(PaymentError::InvalidWebhookSignature(
            "Signature HMAC-SHA256 webhook tidak cocok".into(),
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    const SECRET: &str = "ayobantu-test-webhook-secret-32bytes";

    #[test]
    fn verifies_valid_hmac_signature_within_replay_window() {
        let now = Utc
            .timestamp_opt(1_767_300_000, 0)
            .single()
            .unwrap_or_else(|| panic!("valid unix timestamp"));
        let body = br#"{"format":"merchant_relay","amount":60137}"#;
        let sig = compute_webhook_signature(SECRET, now.timestamp() - 120, body)
            .unwrap_or_else(|e| panic!("compute sig: {e}"));

        let headers = WebhookHeaders {
            signature: sig.clone(),
            timestamp: now.timestamp() - 120,
        };
        assert!(
            verify_webhook_signature(
                SECRET,
                &headers,
                body,
                now,
                DEFAULT_WEBHOOK_TOLERANCE_SECONDS
            )
            .is_ok()
        );

        // Also accepts `sha256=` prefix and uppercase hex.
        let prefixed = WebhookHeaders {
            signature: format!("sha256={}", sig.to_ascii_uppercase()),
            timestamp: now.timestamp() - 120,
        };
        assert!(
            verify_webhook_signature(
                SECRET,
                &prefixed,
                body,
                now,
                DEFAULT_WEBHOOK_TOLERANCE_SECONDS
            )
            .is_ok()
        );
    }

    #[test]
    fn rejects_tampered_body_or_wrong_signature() {
        let now = Utc
            .timestamp_opt(1_767_300_000, 0)
            .single()
            .unwrap_or_else(|| panic!("valid unix timestamp"));
        let body = br#"{"amount":60137}"#;
        let sig = compute_webhook_signature(SECRET, now.timestamp(), body)
            .unwrap_or_else(|e| panic!("compute sig: {e}"));

        let headers = WebhookHeaders {
            signature: sig,
            timestamp: now.timestamp(),
        };

        let tampered_body = br#"{"amount":60138}"#;
        let err = verify_webhook_signature(
            SECRET,
            &headers,
            tampered_body,
            now,
            DEFAULT_WEBHOOK_TOLERANCE_SECONDS,
        );
        assert!(matches!(err, Err(PaymentError::InvalidWebhookSignature(_))));

        let wrong_sig = WebhookHeaders {
            signature: "00".repeat(32),
            timestamp: now.timestamp(),
        };
        let err2 = verify_webhook_signature(
            SECRET,
            &wrong_sig,
            body,
            now,
            DEFAULT_WEBHOOK_TOLERANCE_SECONDS,
        );
        assert!(matches!(
            err2,
            Err(PaymentError::InvalidWebhookSignature(_))
        ));
    }

    #[test]
    fn rejects_expired_or_future_timestamp_outside_300s_window() {
        let now = Utc
            .timestamp_opt(1_767_300_000, 0)
            .single()
            .unwrap_or_else(|| panic!("valid unix timestamp"));
        let body = br#"{"event":"ping"}"#;

        for skewed_ts in [now.timestamp() - 301, now.timestamp() + 301] {
            let sig = compute_webhook_signature(SECRET, skewed_ts, body)
                .unwrap_or_else(|e| panic!("compute sig: {e}"));
            let headers = WebhookHeaders {
                signature: sig,
                timestamp: skewed_ts,
            };
            let res = verify_webhook_signature(
                SECRET,
                &headers,
                body,
                now,
                DEFAULT_WEBHOOK_TOLERANCE_SECONDS,
            );
            assert!(
                matches!(res, Err(PaymentError::InvalidWebhookSignature(_))),
                "timestamp {skewed_ts} must be rejected outside ±300s window"
            );
        }

        // Exact boundary ±300s is allowed.
        for boundary_ts in [now.timestamp() - 300, now.timestamp() + 300] {
            let sig = compute_webhook_signature(SECRET, boundary_ts, body)
                .unwrap_or_else(|e| panic!("compute sig: {e}"));
            let headers = WebhookHeaders {
                signature: sig,
                timestamp: boundary_ts,
            };
            assert!(
                verify_webhook_signature(
                    SECRET,
                    &headers,
                    body,
                    now,
                    DEFAULT_WEBHOOK_TOLERANCE_SECONDS
                )
                .is_ok(),
                "exact boundary {boundary_ts} should be accepted"
            );
        }
    }
}
