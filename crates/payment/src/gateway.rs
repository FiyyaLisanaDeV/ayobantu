//! `PaymentGateway` trait contract with `OwnQrisGateway` (production/staging)
//! and `MockQrisGateway` (local/CI/E2E) implementations.
//!
//! Reference: `docs/03-api-contract.md` §4 & `docs/adr/ADR-002-qris-own-gateway-unique-code.md`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use async_trait::async_trait;
use ayobantu_domain::Rupiah;
use chrono::{DateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::emvco::{
    DynamicQrisRequest, QRIS_MAX_AMOUNT_IDR, QRIS_MIN_AMOUNT_IDR, SAMPLE_STATIC_QRIS,
    UniqueCodeStrategy, convert_static_to_dynamic, parse_and_validate_qris,
};
use crate::error::PaymentError;
use crate::hmac::{
    DEFAULT_WEBHOOK_TOLERANCE_SECONDS, WebhookHeaders, compute_webhook_signature,
    verify_webhook_signature,
};
use crate::notification_matcher::{RawMerchantNotification, parse_merchant_payment_notification};

const DEFAULT_HTTP_TIMEOUT: Duration = Duration::from_secs(10);

/// Permintaan pembuatan tagihan QRIS (nominal sudah termasuk kode unik `+Rp1–999`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateChargeRequest {
    pub order_code: String,
    /// Nominal tagihan akhir (`order.total + unique_code`).
    pub amount: Rupiah,
    pub expired_at: DateTime<Utc>,
}

/// Respons pembuatan tagihan QRIS.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChargeResponse {
    pub gateway_ref: String,
    pub qr_string: String,
}

/// Status pembayaran dari sudut pandang gateway/acquirer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GatewayPaymentStatus {
    Pending,
    Paid,
    Expired,
    Failed,
}

/// Respons cek status tagihan dari gateway/reconciliation API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GatewayStatusResponse {
    pub status: GatewayPaymentStatus,
    pub paid_amount: Option<Rupiah>,
    pub paid_at: Option<DateTime<Utc>>,
    pub rrn: Option<String>,
}

/// Sumber konfirmasi pembayaran (sesuai CHECK constraint `payments.confirmation_source`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ConfirmationSource {
    AutoRelay,
    AutoWebhook,
    AutoReconcile,
    ManualManager,
}

impl ConfirmationSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AutoRelay => "AUTO_RELAY",
            Self::AutoWebhook => "AUTO_WEBHOOK",
            Self::AutoReconcile => "AUTO_RECONCILE",
            Self::ManualManager => "MANUAL_MANAGER",
        }
    }
}

/// Payload webhook terverifikasi setelah lolos cek HMAC-SHA256 & replay window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WebhookEventPayload {
    /// Mode A (`merchant_relay`): pembayaran masuk hasil parsing 7 app merchant resmi.
    MerchantRelayPayment {
        app_package: String,
        app_label: String,
        paid_amount: Rupiah,
        paid_at: DateTime<Utc>,
        rrn: Option<String>,
        raw_text: String,
    },
    /// Mode A (`merchant_relay`): notifikasi non-pembayaran (promo/pencairan/OTP) -> 200 OK ignored.
    Ignored { reason: String },
    /// Mode B (`structured_acquirer`): callback terstruktur dari acquirer / SNAP BI / PJP.
    StructuredAcquirer {
        gateway_ref: String,
        status: GatewayPaymentStatus,
        paid_amount: Rupiah,
        paid_at: Option<DateTime<Utc>>,
        rrn: Option<String>,
    },
}

/// Event webhook yang sudah terautentikasi dan siap diproses pipeline transaksi DB (`T2.3`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifiedWebhookEvent {
    pub event_key: String,
    pub source: ConfirmationSource,
    pub payload: WebhookEventPayload,
}

/// Kontrak trait async untuk seluruh driver pembayaran QRIS (`OwnQrisGateway`, `MockQrisGateway`, dll.).
#[async_trait]
pub trait PaymentGateway: Send + Sync {
    async fn create_charge(&self, req: CreateChargeRequest)
    -> Result<ChargeResponse, PaymentError>;
    async fn get_status(&self, gateway_ref: &str) -> Result<GatewayStatusResponse, PaymentError>;
    fn verify_webhook(
        &self,
        headers: &WebhookHeaders,
        raw_body: &[u8],
    ) -> Result<VerifiedWebhookEvent, PaymentError>;
}

/// Konfigurasi runtime [`OwnQrisGateway`].
#[derive(Debug, Clone)]
pub struct OwnQrisConfig {
    /// Payload EMVCo QRIS statis milik merchant AyoBantu (`QRIS_STATIC_PAYLOAD`).
    pub static_qris_payload: String,
    /// Base URL opsional untuk polling status rekonsiliasi (`QRIS_API_BASE_URL`).
    pub api_base_url: Option<String>,
    /// API key opsional untuk endpoint polling status (`QRIS_API_KEY`).
    pub api_key: Option<String>,
    /// Rahasia HMAC-SHA256 webhook (`QRIS_WEBHOOK_SECRET`).
    pub webhook_secret: String,
    /// Toleransi replay attack dalam detik (`QRIS_WEBHOOK_TOLERANCE_SECONDS`, default 300).
    pub webhook_tolerance_seconds: i64,
}

/// Driver produksi/staging untuk Sistem QRIS Sendiri AyoBantu.
#[derive(Debug, Clone)]
pub struct OwnQrisGateway {
    config: OwnQrisConfig,
    http: reqwest::Client,
}

impl OwnQrisGateway {
    /// Membuat instance [`OwnQrisGateway`] dengan validasi awal payload QRIS statis & secret webhook.
    pub fn new(config: OwnQrisConfig) -> Result<Self, PaymentError> {
        parse_and_validate_qris(&config.static_qris_payload).map_err(|err| {
            PaymentError::Config(format!("QRIS_STATIC_PAYLOAD tidak valid: {err}"))
        })?;

        if config.webhook_secret.trim().is_empty() {
            return Err(PaymentError::Config(
                "QRIS_WEBHOOK_SECRET wajib diisi untuk OwnQrisGateway".into(),
            ));
        }

        let http = reqwest::Client::builder()
            .timeout(DEFAULT_HTTP_TIMEOUT)
            .build()
            .map_err(|err| PaymentError::Config(format!("Gagal membuat HTTP client: {err}")))?;

        Ok(Self { config, http })
    }

    /// Varian deterministik `verify_webhook` dengan waktu referensi eksplisit untuk pengujian batas window.
    pub fn verify_webhook_at(
        &self,
        headers: &WebhookHeaders,
        raw_body: &[u8],
        now: DateTime<Utc>,
    ) -> Result<VerifiedWebhookEvent, PaymentError> {
        verify_and_parse_dual_webhook(
            &self.config.webhook_secret,
            self.config.webhook_tolerance_seconds,
            headers,
            raw_body,
            now,
        )
    }
}

#[async_trait]
impl PaymentGateway for OwnQrisGateway {
    async fn create_charge(
        &self,
        req: CreateChargeRequest,
    ) -> Result<ChargeResponse, PaymentError> {
        validate_charge_request(&req)?;

        let dynamic = convert_static_to_dynamic(
            &self.config.static_qris_payload,
            &DynamicQrisRequest {
                base_amount: req.amount.value(),
                strategy: UniqueCodeStrategy::Disabled,
                unique_code_override: None,
                blocked_payable_amounts: Vec::new(),
                entropy: 0,
                reference_label: Some(req.order_code.clone()),
            },
        )?;

        let suffix = Uuid::new_v4().simple().to_string();
        let short_suffix = suffix.get(..12).unwrap_or(&suffix);
        let gateway_ref = format!("OWNQRIS-{}-{short_suffix}", req.order_code);

        Ok(ChargeResponse {
            gateway_ref,
            qr_string: dynamic.payload,
        })
    }

    async fn get_status(&self, gateway_ref: &str) -> Result<GatewayStatusResponse, PaymentError> {
        let Some(base_url) = self
            .config
            .api_base_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            // Mode pure merchant_relay (tanpa API polling eksternal): tetap laporkan Pending secara aman.
            return Ok(GatewayStatusResponse {
                status: GatewayPaymentStatus::Pending,
                paid_amount: None,
                paid_at: None,
                rrn: None,
            });
        };

        let url = format!("{}/charges/{gateway_ref}", base_url.trim_end_matches('/'));
        let mut req_builder = self.http.get(&url);
        if let Some(api_key) = self
            .config
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            req_builder = req_builder.bearer_auth(api_key);
        }

        let resp = req_builder.send().await.map_err(|err| {
            PaymentError::Gateway(format!("Gagal memanggil QRIS status API: {err}"))
        })?;

        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(PaymentError::NotFound(format!(
                "Transaksi gateway_ref '{gateway_ref}' tidak ditemukan"
            )));
        }
        if !resp.status().is_success() {
            return Err(PaymentError::Gateway(format!(
                "QRIS status API mengembalikan HTTP {}",
                resp.status()
            )));
        }

        resp.json::<GatewayStatusResponse>().await.map_err(|err| {
            PaymentError::Gateway(format!("Gagal mem-parse respons QRIS status API: {err}"))
        })
    }

    fn verify_webhook(
        &self,
        headers: &WebhookHeaders,
        raw_body: &[u8],
    ) -> Result<VerifiedWebhookEvent, PaymentError> {
        self.verify_webhook_at(headers, raw_body, Utc::now())
    }
}

#[derive(Debug, Clone)]
struct MockChargeEntry {
    status: GatewayPaymentStatus,
    paid_amount: Option<Rupiah>,
    paid_at: Option<DateTime<Utc>>,
    rrn: Option<String>,
}

/// Driver deterministik untuk pengembangan lokal, CI, dan pengujian otomatis.
///
/// Menghasilkan QRIS EMVCo dinamis yang 100% valid (CRC-16 terverifikasi) dan memakai
/// pipeline verifikasi HMAC-SHA256 + parser dual-format yang sama persis dengan [`OwnQrisGateway`].
#[derive(Debug, Clone)]
pub struct MockQrisGateway {
    static_qris_payload: String,
    webhook_secret: String,
    webhook_tolerance_seconds: i64,
    sequence: Arc<AtomicU64>,
    charges: Arc<RwLock<HashMap<String, MockChargeEntry>>>,
}

impl MockQrisGateway {
    /// Membuat [`MockQrisGateway`] dengan payload EMVCo statis bawaan & secret webhook.
    pub fn new(webhook_secret: impl Into<String>) -> Self {
        Self {
            static_qris_payload: SAMPLE_STATIC_QRIS.to_string(),
            webhook_secret: webhook_secret.into(),
            webhook_tolerance_seconds: DEFAULT_WEBHOOK_TOLERANCE_SECONDS,
            sequence: Arc::new(AtomicU64::new(1)),
            charges: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Mengubah status tagihan mock menjadi `PAID` untuk pengujian rekonsiliasi.
    pub fn simulate_paid(
        &self,
        gateway_ref: &str,
        paid_amount: Rupiah,
        paid_at: DateTime<Utc>,
        rrn: Option<String>,
    ) {
        let mut guard = self
            .charges
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.insert(
            gateway_ref.to_string(),
            MockChargeEntry {
                status: GatewayPaymentStatus::Paid,
                paid_amount: Some(paid_amount),
                paid_at: Some(paid_at),
                rrn,
            },
        );
    }

    /// Mengubah status tagihan mock menjadi `EXPIRED`.
    pub fn simulate_expired(&self, gateway_ref: &str) {
        let mut guard = self
            .charges
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.insert(
            gateway_ref.to_string(),
            MockChargeEntry {
                status: GatewayPaymentStatus::Expired,
                paid_amount: None,
                paid_at: None,
                rrn: None,
            },
        );
    }

    /// Mengubah status tagihan mock menjadi `FAILED`.
    pub fn simulate_failed(&self, gateway_ref: &str) {
        let mut guard = self
            .charges
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.insert(
            gateway_ref.to_string(),
            MockChargeEntry {
                status: GatewayPaymentStatus::Failed,
                paid_amount: None,
                paid_at: None,
                rrn: None,
            },
        );
    }

    /// Helper pengujian: menandatangani raw body dengan HMAC-SHA256 milik gateway ini.
    pub fn sign_webhook(
        &self,
        timestamp: i64,
        raw_body: &[u8],
    ) -> Result<WebhookHeaders, PaymentError> {
        let signature = compute_webhook_signature(&self.webhook_secret, timestamp, raw_body)?;
        Ok(WebhookHeaders {
            signature,
            timestamp,
        })
    }

    /// Varian deterministik `verify_webhook` dengan waktu referensi eksplisit.
    pub fn verify_webhook_at(
        &self,
        headers: &WebhookHeaders,
        raw_body: &[u8],
        now: DateTime<Utc>,
    ) -> Result<VerifiedWebhookEvent, PaymentError> {
        verify_and_parse_dual_webhook(
            &self.webhook_secret,
            self.webhook_tolerance_seconds,
            headers,
            raw_body,
            now,
        )
    }
}

#[async_trait]
impl PaymentGateway for MockQrisGateway {
    async fn create_charge(
        &self,
        req: CreateChargeRequest,
    ) -> Result<ChargeResponse, PaymentError> {
        validate_charge_request(&req)?;

        let dynamic = convert_static_to_dynamic(
            &self.static_qris_payload,
            &DynamicQrisRequest {
                base_amount: req.amount.value(),
                strategy: UniqueCodeStrategy::Disabled,
                unique_code_override: None,
                blocked_payable_amounts: Vec::new(),
                entropy: 0,
                reference_label: Some(req.order_code.clone()),
            },
        )?;

        let seq = self.sequence.fetch_add(1, Ordering::Relaxed);
        let gateway_ref = format!("MOCK-QRIS-{}-{seq:04}", req.order_code);

        {
            let mut guard = self
                .charges
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.insert(
                gateway_ref.clone(),
                MockChargeEntry {
                    status: GatewayPaymentStatus::Pending,
                    paid_amount: None,
                    paid_at: None,
                    rrn: None,
                },
            );
        }

        Ok(ChargeResponse {
            gateway_ref,
            qr_string: dynamic.payload,
        })
    }

    async fn get_status(&self, gateway_ref: &str) -> Result<GatewayStatusResponse, PaymentError> {
        let guard = self
            .charges
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let entry = guard.get(gateway_ref).ok_or_else(|| {
            PaymentError::NotFound(format!(
                "Transaksi mock gateway_ref '{gateway_ref}' tidak ditemukan"
            ))
        })?;

        Ok(GatewayStatusResponse {
            status: entry.status,
            paid_amount: entry.paid_amount,
            paid_at: entry.paid_at,
            rrn: entry.rrn.clone(),
        })
    }

    fn verify_webhook(
        &self,
        headers: &WebhookHeaders,
        raw_body: &[u8],
    ) -> Result<VerifiedWebhookEvent, PaymentError> {
        self.verify_webhook_at(headers, raw_body, Utc::now())
    }
}

fn validate_charge_request(req: &CreateChargeRequest) -> Result<(), PaymentError> {
    if req.order_code.trim().is_empty() {
        return Err(PaymentError::Validation(
            "order_code tidak boleh kosong".into(),
        ));
    }
    let amount = req.amount.value();
    if !(QRIS_MIN_AMOUNT_IDR..=QRIS_MAX_AMOUNT_IDR).contains(&amount) {
        return Err(PaymentError::Validation(format!(
            "Nominal tagihan QRIS Rp{amount} berada di luar batas BI (Rp{QRIS_MIN_AMOUNT_IDR} - Rp{QRIS_MAX_AMOUNT_IDR})"
        )));
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(tag = "format", rename_all = "snake_case")]
enum DualWebhookBody {
    MerchantRelay {
        #[serde(default)]
        event_key: Option<String>,
        #[serde(default)]
        rrn: Option<String>,
        #[serde(flatten)]
        notification: RawMerchantNotification,
    },
    StructuredAcquirer {
        #[serde(default)]
        event_key: Option<String>,
        gateway_ref: String,
        status: GatewayPaymentStatus,
        paid_amount: Rupiah,
        #[serde(default)]
        paid_at: Option<DateTime<Utc>>,
        #[serde(default)]
        rrn: Option<String>,
    },
}

fn verify_and_parse_dual_webhook(
    secret: &str,
    tolerance_seconds: i64,
    headers: &WebhookHeaders,
    raw_body: &[u8],
    now: DateTime<Utc>,
) -> Result<VerifiedWebhookEvent, PaymentError> {
    // 1. Verifikasi HMAC-SHA256 & replay window SEBELUM deserialisasi JSON.
    verify_webhook_signature(secret, headers, raw_body, now, tolerance_seconds)?;

    // 2. Parse payload dual-format (`merchant_relay` atau `structured_acquirer`).
    let parsed_body: DualWebhookBody = serde_json::from_slice(raw_body).map_err(|err| {
        PaymentError::Validation(format!("Payload JSON webhook QRIS tidak valid: {err}"))
    })?;

    match parsed_body {
        DualWebhookBody::MerchantRelay {
            event_key,
            rrn,
            notification,
        } => {
            let resolved_key = event_key
                .filter(|k| !k.trim().is_empty())
                .unwrap_or_else(|| {
                    format!("relay:{}:{}", notification.package_name, notification.id)
                });

            let paid_at = Utc
                .timestamp_millis_opt(notification.post_time_ms)
                .single()
                .unwrap_or(now);

            let matched = parse_merchant_payment_notification(notification);
            let payload = if matched.is_payment_received
                && let Some(paid_amount) = matched.amount
            {
                WebhookEventPayload::MerchantRelayPayment {
                    app_package: matched.raw.package_name,
                    app_label: matched.app_label,
                    paid_amount,
                    paid_at,
                    rrn,
                    raw_text: matched.combined_text,
                }
            } else {
                WebhookEventPayload::Ignored {
                    reason: matched
                        .reject_reason
                        .unwrap_or_else(|| "Notifikasi non-pembayaran diabaikan".into()),
                }
            };

            Ok(VerifiedWebhookEvent {
                event_key: resolved_key,
                source: ConfirmationSource::AutoRelay,
                payload,
            })
        }
        DualWebhookBody::StructuredAcquirer {
            event_key,
            gateway_ref,
            status,
            paid_amount,
            paid_at,
            rrn,
        } => {
            if gateway_ref.trim().is_empty() {
                return Err(PaymentError::Validation(
                    "gateway_ref wajib diisi pada webhook structured_acquirer".into(),
                ));
            }
            if !(QRIS_MIN_AMOUNT_IDR..=QRIS_MAX_AMOUNT_IDR).contains(&paid_amount.value()) {
                return Err(PaymentError::Validation(format!(
                    "paid_amount Rp{} di luar batas valid QRIS",
                    paid_amount.value()
                )));
            }
            let resolved_key = event_key
                .filter(|k| !k.trim().is_empty())
                .unwrap_or_else(|| format!("acquirer:{gateway_ref}:{status:?}"));

            Ok(VerifiedWebhookEvent {
                event_key: resolved_key,
                source: ConfirmationSource::AutoWebhook,
                payload: WebhookEventPayload::StructuredAcquirer {
                    gateway_ref,
                    status,
                    paid_amount,
                    paid_at,
                    rrn,
                },
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::Duration;

    use super::*;

    const TEST_SECRET: &str = "ayobantu-gateway-test-secret";

    #[tokio::test]
    async fn own_qris_gateway_generates_valid_dynamic_qris_and_verifies_dual_webhooks() {
        let gw = OwnQrisGateway::new(OwnQrisConfig {
            static_qris_payload: SAMPLE_STATIC_QRIS.into(),
            api_base_url: None,
            api_key: None,
            webhook_secret: TEST_SECRET.into(),
            webhook_tolerance_seconds: DEFAULT_WEBHOOK_TOLERANCE_SECONDS,
        })
        .unwrap_or_else(|e| panic!("own qris gateway init: {e}"));

        let charge = gw
            .create_charge(CreateChargeRequest {
                order_code: "AB-270101-A9X2K1".into(),
                amount: Rupiah(60_137),
                expired_at: Utc::now() + Duration::minutes(15),
            })
            .await
            .unwrap_or_else(|e| panic!("create_charge: {e}"));

        assert!(charge.gateway_ref.starts_with("OWNQRIS-AB-270101-A9X2K1-"));
        let parsed = parse_and_validate_qris(&charge.qr_string)
            .unwrap_or_else(|e| panic!("generated QR must validate: {e}"));
        assert!(parsed.is_dynamic);
        assert_eq!(parsed.existing_amount.as_deref(), Some("60137"));

        // Relay mode get_status returns Pending safely when api_base_url is None.
        let st = gw
            .get_status(&charge.gateway_ref)
            .await
            .unwrap_or_else(|e| panic!("get_status: {e}"));
        assert_eq!(st.status, GatewayPaymentStatus::Pending);

        // Mode A: merchant_relay webhook.
        let now = Utc::now();
        let relay_body = br#"{
            "format": "merchant_relay",
            "id": "gp-001",
            "package_name": "com.gojek.gopaymerchant",
            "title": "Pembayaran QRIS diterima",
            "text": "Kamu menerima pembayaran sebesar Rp60.137 lewat QRIS.",
            "post_time_ms": 1767300000000
        }"#;
        let sig = compute_webhook_signature(TEST_SECRET, now.timestamp(), relay_body)
            .unwrap_or_else(|e| panic!("sign relay: {e}"));
        let event = gw
            .verify_webhook_at(
                &WebhookHeaders {
                    signature: sig,
                    timestamp: now.timestamp(),
                },
                relay_body,
                now,
            )
            .unwrap_or_else(|e| panic!("verify relay webhook: {e}"));

        assert_eq!(event.event_key, "relay:com.gojek.gopaymerchant:gp-001");
        assert_eq!(event.source, ConfirmationSource::AutoRelay);
        assert!(matches!(
            event.payload,
            WebhookEventPayload::MerchantRelayPayment {
                paid_amount: Rupiah(60_137),
                ..
            }
        ));

        // Mode B: structured_acquirer webhook.
        let acq_body = format!(
            r#"{{
                "format": "structured_acquirer",
                "event_key": "snap-evt-999",
                "gateway_ref": "{}",
                "status": "PAID",
                "paid_amount": 60137,
                "rrn": "RRN-20270101-001"
            }}"#,
            charge.gateway_ref
        );
        let acq_sig = compute_webhook_signature(TEST_SECRET, now.timestamp(), acq_body.as_bytes())
            .unwrap_or_else(|e| panic!("sign acquirer: {e}"));
        let acq_event = gw
            .verify_webhook_at(
                &WebhookHeaders {
                    signature: acq_sig,
                    timestamp: now.timestamp(),
                },
                acq_body.as_bytes(),
                now,
            )
            .unwrap_or_else(|e| panic!("verify acquirer webhook: {e}"));

        assert_eq!(acq_event.event_key, "snap-evt-999");
        assert_eq!(acq_event.source, ConfirmationSource::AutoWebhook);
        assert!(matches!(
            acq_event.payload,
            WebhookEventPayload::StructuredAcquirer {
                status: GatewayPaymentStatus::Paid,
                paid_amount: Rupiah(60_137),
                ..
            }
        ));
    }

    #[tokio::test]
    async fn mock_qris_gateway_tracks_lifecycle_and_ignores_promo_notifications() {
        let gw = MockQrisGateway::new(TEST_SECRET);
        let charge = gw
            .create_charge(CreateChargeRequest {
                order_code: "AB-270101-MOCK01".into(),
                amount: Rupiah(30_245),
                expired_at: Utc::now() + Duration::minutes(15),
            })
            .await
            .unwrap_or_else(|e| panic!("mock create_charge: {e}"));

        assert_eq!(charge.gateway_ref, "MOCK-QRIS-AB-270101-MOCK01-0001");
        let parsed = parse_and_validate_qris(&charge.qr_string)
            .unwrap_or_else(|e| panic!("mock QR must be valid EMVCo: {e}"));
        assert_eq!(parsed.existing_amount.as_deref(), Some("30245"));

        let now = Utc::now();
        gw.simulate_paid(
            &charge.gateway_ref,
            Rupiah(30_245),
            now,
            Some("MOCK-RRN-1".into()),
        );
        let status = gw
            .get_status(&charge.gateway_ref)
            .await
            .unwrap_or_else(|e| panic!("mock get_status: {e}"));
        assert_eq!(status.status, GatewayPaymentStatus::Paid);
        assert_eq!(status.paid_amount, Some(Rupiah(30_245)));
        assert_eq!(status.rrn.as_deref(), Some("MOCK-RRN-1"));

        // Non-payment promo notification should verify HMAC cleanly and return Ignored.
        let promo_body = br#"{
            "format": "merchant_relay",
            "id": "gp-promo-1",
            "package_name": "com.gojek.gopaymerchant",
            "title": "Promo Cashback",
            "text": "Cashback Rp15.000 diterima hari ini!",
            "post_time_ms": 1767300000000
        }"#;
        let headers = gw
            .sign_webhook(now.timestamp(), promo_body)
            .unwrap_or_else(|e| panic!("sign promo: {e}"));
        let evt = gw
            .verify_webhook_at(&headers, promo_body, now)
            .unwrap_or_else(|e| panic!("verify promo: {e}"));
        assert!(matches!(evt.payload, WebhookEventPayload::Ignored { .. }));
    }
}
