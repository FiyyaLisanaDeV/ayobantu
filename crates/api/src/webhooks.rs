//! REST API handlers for QRIS Dual-Format Webhooks & Merchant Relay Heartbeat (`T2.3`).
//!
//! Reference: `docs/03-api-contract.md` §2.4 & `.agents/skills/qris-payment-integrity/SKILL.md`.
//! - `POST /api/v1/webhooks/qris`: reads raw body bytes before JSON parsing, enforces rate limit,
//!   verifies HMAC-SHA256 + ±300s replay window (`401 INVALID_WEBHOOK_SIGNATURE`), supports
//!   `merchant_relay` & `structured_acquirer`, and runs single-transaction idempotent processing.
//! - `POST /api/v1/webhooks/qris/heartbeat`: reads raw body bytes before JSON parsing, verifies
//!   HMAC-SHA256 + ±300s replay window, and writes `{ device_id, listener_connected, battery_pct,
//!   app_version, received_at }` to Redis `ayobantu:qris:relay:heartbeat` with TTL 600s.

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use ayobantu_domain::{ApiErrorCode, ApiErrorResponse, Rupiah};
use ayobantu_payment::WebhookHeaders;
use ayobantu_services::{RELAY_HEARTBEAT_TTL_SECS, WebhookHandleOutcome};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::ApiState;
use crate::error::ApiError;

/// Header carrying hex-encoded HMAC-SHA256 signature (`HMAC-SHA256(secret, "{ts}.{raw_body}")`).
pub const QRIS_SIGNATURE_HEADER: &str = "x-qris-signature";

/// Header carrying Unix epoch timestamp in seconds (UTC, ±300s tolerance).
pub const QRIS_TIMESTAMP_HEADER: &str = "x-qris-timestamp";

const WEBHOOK_RATE_LIMIT_MAX: u64 = 120;
const WEBHOOK_RATE_LIMIT_WINDOW_SECS: u64 = 60;

const HEARTBEAT_RATE_LIMIT_MAX: u64 = 60;
const HEARTBEAT_RATE_LIMIT_WINDOW_SECS: u64 = 60;

/// Response envelope for `POST /api/v1/webhooks/qris`.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct QrisWebhookResponse {
    /// Processing status: `paid`, `late_review`, `duplicate`, `ignored`, or `unmatched`.
    pub status: String,
    pub event_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payment_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount: Option<Rupiah>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Request schema documented in OpenAPI for `POST /api/v1/webhooks/qris/heartbeat`.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RelayHeartbeatRequest {
    pub device_id: String,
    pub listener_connected: bool,
    pub battery_pct: Option<u8>,
    pub app_version: String,
}

/// Response envelope for `POST /api/v1/webhooks/qris/heartbeat`.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RelayHeartbeatResponse {
    pub status: String,
    pub device_id: String,
    pub listener_connected: bool,
    pub battery_pct: Option<u8>,
    pub app_version: String,
    pub received_at: DateTime<Utc>,
    pub ttl_seconds: u64,
}

fn extract_client_bucket(headers: &HeaderMap, prefix: &str) -> String {
    let client = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            headers
                .get("x-real-ip")
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or("default");
    format!("{prefix}:{client}")
}

fn extract_webhook_headers(headers: &HeaderMap) -> Result<WebhookHeaders, ApiError> {
    let sig = headers
        .get(QRIS_SIGNATURE_HEADER)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let ts = headers
        .get(QRIS_TIMESTAMP_HEADER)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    WebhookHeaders::from_raw(sig, ts)
        .map_err(|err| ApiError::new(ApiErrorCode::InvalidWebhookSignature, err.to_string()))
}

/// `POST /api/v1/webhooks/qris` — Dual-format QRIS webhook (`merchant_relay` & `structured_acquirer`).
#[utoipa::path(
    post,
    path = "/api/v1/webhooks/qris",
    tag = "webhooks",
    params(
        ("X-QRIS-Signature" = String, Header, description = "HMAC-SHA256 hex digest atas '{timestamp}.{raw_body}'"),
        ("X-QRIS-Timestamp" = i64, Header, description = "Unix epoch detik (UTC), toleransi ±300 detik")
    ),
    request_body(
        content = String,
        content_type = "application/json",
        description = "Payload JSON dual-format: merchant_relay atau structured_acquirer"
    ),
    responses(
        (status = 200, description = "Webhook diproses secara idempoten (paid, late_review, duplicate, ignored, atau unmatched)", body = QrisWebhookResponse),
        (status = 400, description = "Payload JSON tidak valid", body = ApiErrorResponse),
        (status = 401, description = "Signature HMAC-SHA256 atau timestamp tidak valid", body = ApiErrorResponse),
        (status = 409, description = "Nominal pembayaran tidak cocok dengan tagihan (AMOUNT_MISMATCH)", body = ApiErrorResponse),
        (status = 429, description = "Melebihi batas permintaan webhook", body = ApiErrorResponse)
    )
)]
pub async fn qris_webhook(
    State(state): State<ApiState>,
    headers: HeaderMap,
    raw_body: Bytes,
) -> Result<(StatusCode, Json<QrisWebhookResponse>), ApiError> {
    let bucket = extract_client_bucket(&headers, "webhooks_qris");
    state
        .auth
        .check_rate_limit(
            &bucket,
            WEBHOOK_RATE_LIMIT_MAX,
            WEBHOOK_RATE_LIMIT_WINDOW_SECS,
        )
        .await?;

    let webhook_headers = extract_webhook_headers(&headers)?;
    let outcome = state
        .webhooks
        .handle_qris_webhook(&webhook_headers, &raw_body)
        .await?;

    let body = match outcome {
        WebhookHandleOutcome::Paid {
            event_key,
            event_id,
            payment_id,
            order_id,
            order_code,
            amount,
        } => QrisWebhookResponse {
            status: "paid".into(),
            event_key,
            event_id: Some(event_id),
            payment_id: Some(payment_id),
            order_id: Some(order_id),
            order_code: Some(order_code),
            amount: Some(amount),
            reason: None,
        },
        WebhookHandleOutcome::LateReview {
            event_key,
            event_id,
            payment_id,
            order_id,
            order_code,
            amount,
        } => QrisWebhookResponse {
            status: "late_review".into(),
            event_key,
            event_id: Some(event_id),
            payment_id: Some(payment_id),
            order_id: Some(order_id),
            order_code: Some(order_code),
            amount: Some(amount),
            reason: None,
        },
        WebhookHandleOutcome::Duplicate { event_key } => QrisWebhookResponse {
            status: "duplicate".into(),
            event_key,
            event_id: None,
            payment_id: None,
            order_id: None,
            order_code: None,
            amount: None,
            reason: None,
        },
        WebhookHandleOutcome::Ignored { event_key, reason } => QrisWebhookResponse {
            status: "ignored".into(),
            event_key,
            event_id: None,
            payment_id: None,
            order_id: None,
            order_code: None,
            amount: None,
            reason: Some(reason),
        },
        WebhookHandleOutcome::Unmatched {
            event_key,
            event_id,
            paid_amount,
        } => QrisWebhookResponse {
            status: "unmatched".into(),
            event_key,
            event_id: Some(event_id),
            payment_id: None,
            order_id: None,
            order_code: None,
            amount: Some(paid_amount),
            reason: None,
        },
    };

    Ok((StatusCode::OK, Json(body)))
}

/// `POST /api/v1/webhooks/qris/heartbeat` — Health ping from Merchant Relay Android app.
#[utoipa::path(
    post,
    path = "/api/v1/webhooks/qris/heartbeat",
    tag = "webhooks",
    params(
        ("X-QRIS-Signature" = String, Header, description = "HMAC-SHA256 hex digest atas '{timestamp}.{raw_body}'"),
        ("X-QRIS-Timestamp" = i64, Header, description = "Unix epoch detik (UTC), toleransi ±300 detik")
    ),
    request_body = RelayHeartbeatRequest,
    responses(
        (status = 200, description = "Heartbeat relay tersimpan di Redis (TTL 600 detik)", body = RelayHeartbeatResponse),
        (status = 400, description = "Payload heartbeat tidak valid", body = ApiErrorResponse),
        (status = 401, description = "Signature HMAC-SHA256 atau timestamp tidak valid", body = ApiErrorResponse),
        (status = 429, description = "Melebihi batas permintaan heartbeat", body = ApiErrorResponse)
    )
)]
pub async fn qris_relay_heartbeat(
    State(state): State<ApiState>,
    headers: HeaderMap,
    raw_body: Bytes,
) -> Result<(StatusCode, Json<RelayHeartbeatResponse>), ApiError> {
    let bucket = extract_client_bucket(&headers, "webhooks_qris_heartbeat");
    state
        .auth
        .check_rate_limit(
            &bucket,
            HEARTBEAT_RATE_LIMIT_MAX,
            HEARTBEAT_RATE_LIMIT_WINDOW_SECS,
        )
        .await?;

    let webhook_headers = extract_webhook_headers(&headers)?;
    let record = state
        .webhooks
        .handle_relay_heartbeat(&webhook_headers, &raw_body)
        .await?;

    Ok((
        StatusCode::OK,
        Json(RelayHeartbeatResponse {
            status: "ok".into(),
            device_id: record.device_id,
            listener_connected: record.listener_connected,
            battery_pct: record.battery_pct,
            app_version: record.app_version,
            received_at: record.received_at,
            ttl_seconds: RELAY_HEARTBEAT_TTL_SECS,
        }),
    ))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::Router;
    use axum::body::{Body, to_bytes};
    use axum::http::{Method, Request, StatusCode};
    use ayobantu_db::UserRecord;
    use ayobantu_domain::{OrderStatus, PaymentStatus, Rupiah};
    use ayobantu_payment::{
        DEFAULT_WEBHOOK_TOLERANCE_SECONDS, MockQrisGateway, compute_webhook_signature,
    };
    use ayobantu_services::{
        AuthConfig, AuthError, AuthService, InMemoryAuthStore, InMemoryPaymentEntry,
        InMemoryWebhookRuntimeStore, InMemoryWebhookStore, MockGoogleVerifier, UserStore,
        WebhookService, payment_paid_channel,
    };
    use chrono::{DateTime, Utc};
    use serde_json::{Value, json};
    use tower::ServiceExt;
    use uuid::Uuid;

    use super::*;

    const TEST_WEBHOOK_SECRET: &str = "ayobantu-webhook-integration-secret-32b";

    #[derive(Default)]
    struct NoopUserStore;

    #[async_trait::async_trait]
    impl UserStore for NoopUserStore {
        async fn upsert_from_google(
            &self,
            _google_sub: &str,
            _email: &str,
            _name: &str,
        ) -> Result<UserRecord, AuthError> {
            Err(AuthError::Unauthenticated)
        }

        async fn find_by_id(&self, _id: Uuid) -> Result<Option<UserRecord>, AuthError> {
            Ok(None)
        }

        async fn upsert_device_token(
            &self,
            _user_id: Uuid,
            _token: &str,
            _platform: &str,
        ) -> Result<(), AuthError> {
            Ok(())
        }

        async fn list_hospital_ids(&self, _user_id: Uuid) -> Result<Vec<Uuid>, AuthError> {
            Ok(Vec::new())
        }

        async fn delete_device_tokens_for_user(&self, _user_id: Uuid) -> Result<(), AuthError> {
            Ok(())
        }

        async fn soft_delete_and_anonymize(&self, _user_id: Uuid) -> Result<bool, AuthError> {
            Ok(false)
        }

        async fn save_totp_secret(
            &self,
            _user_id: Uuid,
            _encrypted_secret: &str,
        ) -> Result<(), AuthError> {
            Ok(())
        }

        async fn get_totp_secret(&self, _user_id: Uuid) -> Result<Option<String>, AuthError> {
            Ok(None)
        }

        async fn enable_totp(&self, _user_id: Uuid) -> Result<DateTime<Utc>, AuthError> {
            Ok(Utc::now())
        }

        async fn record_totp_verified(&self, _user_id: Uuid) -> Result<(), AuthError> {
            Ok(())
        }
    }

    struct WebhookTestHarness {
        app: Router,
        store: Arc<InMemoryWebhookStore>,
        runtime: Arc<InMemoryWebhookRuntimeStore>,
    }

    fn setup_webhook_app() -> WebhookTestHarness {
        let auth_cfg = AuthConfig {
            google_client_id: "test-client".into(),
            google_jwks_url: "https://example.invalid/jwks".into(),
            google_auth_mock_enabled: true,
            api_token_ttl_secs: 3600,
            web_session_ttl_secs: 3600,
            auth_rate_limit_max: 100,
            auth_rate_limit_window_secs: 60,
            session_cookie_secure: false,
            totp_encryption_key: None,
        };
        let auth = AuthService::new(
            auth_cfg,
            Arc::new(NoopUserStore),
            Arc::new(InMemoryAuthStore::default()),
            Arc::new(MockGoogleVerifier),
        );
        let store = Arc::new(InMemoryWebhookStore::new());
        let runtime = Arc::new(InMemoryWebhookRuntimeStore::new());
        let gateway = Arc::new(MockQrisGateway::new(TEST_WEBHOOK_SECRET));
        let webhooks = WebhookService::new(
            gateway,
            TEST_WEBHOOK_SECRET,
            DEFAULT_WEBHOOK_TOLERANCE_SECONDS,
            store.clone(),
            runtime.clone(),
        );

        let app = crate::api_router(ApiState {
            auth,
            hospitals: crate::hospitals::tests::noop_hospital_service(),
            programs: crate::programs::tests::noop_program_service(),
            home: crate::home::tests::noop_home_service(),
            orders: crate::orders::tests::noop_order_service(),
            payments: crate::payments::tests::noop_payment_service(),
            webhooks,
        });

        WebhookTestHarness {
            app,
            store,
            runtime,
        }
    }

    fn signed_post(path: &str, body: &[u8], timestamp: i64, secret: &str) -> Request<Body> {
        let sig = compute_webhook_signature(secret, timestamp, body)
            .unwrap_or_else(|e| panic!("sign webhook failed: {e}"));
        Request::builder()
            .method(Method::POST)
            .uri(path)
            .header("content-type", "application/json")
            .header(QRIS_SIGNATURE_HEADER, sig)
            .header(QRIS_TIMESTAMP_HEADER, timestamp.to_string())
            .body(Body::from(body.to_vec()))
            .unwrap_or_else(|e| panic!("build request failed: {e}"))
    }

    async fn read_json(resp: axum::response::Response) -> (StatusCode, Value) {
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .unwrap_or_else(|e| panic!("read response body: {e}"));
        let json: Value =
            serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("parse json response: {e}"));
        (status, json)
    }

    fn make_payment(
        order_total: i64,
        unique_code: i32,
        gateway_ref: &str,
        payment_status: PaymentStatus,
        order_status: OrderStatus,
    ) -> InMemoryPaymentEntry {
        InMemoryPaymentEntry {
            payment_id: Uuid::new_v4(),
            order_id: Uuid::new_v4(),
            order_code: "AB-270101-A9X2K1".into(),
            gateway_ref: gateway_ref.into(),
            order_total,
            unique_code,
            amount: order_total + i64::from(unique_code),
            payment_status,
            order_status,
            confirmation_source: None,
            rrn: None,
            paid_at: None,
        }
    }

    #[tokio::test]
    async fn webhook_rejects_invalid_hmac_tampered_body_and_expired_timestamp() {
        let harness = setup_webhook_app();
        let now = Utc::now().timestamp();
        let body = br#"{"format":"merchant_relay","id":"gp-sec-1","package_name":"com.gojek.gopaymerchant","title":"Pembayaran QRIS diterima","text":"Kamu menerima pembayaran sebesar Rp60.137 lewat QRIS.","post_time_ms":1767300000000}"#;

        // 1. Missing headers -> 401 INVALID_WEBHOOK_SIGNATURE
        let missing_req = Request::builder()
            .method(Method::POST)
            .uri("/api/v1/webhooks/qris")
            .header("content-type", "application/json")
            .body(Body::from(body.to_vec()))
            .unwrap_or_else(|e| panic!("build req: {e}"));
        let (status, payload) = read_json(
            harness
                .app
                .clone()
                .oneshot(missing_req)
                .await
                .unwrap_or_else(|e| panic!("oneshot: {e}")),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(payload["code"], "INVALID_WEBHOOK_SIGNATURE");

        // 2. Wrong secret -> 401 INVALID_WEBHOOK_SIGNATURE
        let wrong_secret_req = signed_post("/api/v1/webhooks/qris", body, now, "wrong-secret");
        let (status, payload) = read_json(
            harness
                .app
                .clone()
                .oneshot(wrong_secret_req)
                .await
                .unwrap_or_else(|e| panic!("oneshot: {e}")),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(payload["code"], "INVALID_WEBHOOK_SIGNATURE");

        // 3. Tampered body (whitespace/digit changed after signing) -> 401 INVALID_WEBHOOK_SIGNATURE
        let valid_sig = compute_webhook_signature(TEST_WEBHOOK_SECRET, now, body)
            .unwrap_or_else(|e| panic!("sign: {e}"));
        let tampered_body = br#"{"format":"merchant_relay","id":"gp-sec-1","package_name":"com.gojek.gopaymerchant","title":"Pembayaran QRIS diterima","text":"Kamu menerima pembayaran sebesar Rp60.138 lewat QRIS.","post_time_ms":1767300000000}"#;
        let tampered_req = Request::builder()
            .method(Method::POST)
            .uri("/api/v1/webhooks/qris")
            .header("content-type", "application/json")
            .header(QRIS_SIGNATURE_HEADER, valid_sig)
            .header(QRIS_TIMESTAMP_HEADER, now.to_string())
            .body(Body::from(tampered_body.to_vec()))
            .unwrap_or_else(|e| panic!("build tampered req: {e}"));
        let (status, payload) = read_json(
            harness
                .app
                .clone()
                .oneshot(tampered_req)
                .await
                .unwrap_or_else(|e| panic!("oneshot: {e}")),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(payload["code"], "INVALID_WEBHOOK_SIGNATURE");

        // 4. Timestamp outside ±300s replay window (past & future) -> 401 INVALID_WEBHOOK_SIGNATURE
        for skewed_ts in [now - 301, now + 301] {
            let req = signed_post(
                "/api/v1/webhooks/qris",
                body,
                skewed_ts,
                TEST_WEBHOOK_SECRET,
            );
            let (status, payload) = read_json(
                harness
                    .app
                    .clone()
                    .oneshot(req)
                    .await
                    .unwrap_or_else(|e| panic!("oneshot: {e}")),
            )
            .await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
            assert_eq!(payload["code"], "INVALID_WEBHOOK_SIGNATURE");
        }
    }

    #[tokio::test]
    async fn webhook_pending_to_paid_with_unique_code_dual_format_and_ignored_promo() {
        let harness = setup_webhook_app();
        let now = Utc::now().timestamp();

        // Seed Payment A for Mode A (merchant_relay): order.total 60_000 + unique_code 137 = 60_137
        let payment_a = make_payment(
            60_000,
            137,
            "OWNQRIS-AB-270101-A9X2K1-0001",
            PaymentStatus::Pending,
            OrderStatus::Pending,
        );
        let payment_a_id = payment_a.payment_id;
        harness.store.seed_payment(payment_a).await;

        // Seed Payment B for Mode B (structured_acquirer): order.total 90_000 + unique_code 258 = 90_258
        let payment_b = make_payment(
            90_000,
            258,
            "OWNQRIS-AB-270101-B2C3D4-0002",
            PaymentStatus::Pending,
            OrderStatus::Pending,
        );
        let payment_b_id = payment_b.payment_id;
        harness.store.seed_payment(payment_b).await;

        // Mode A: non-payment promo notification -> 200 {"status": "ignored"} without touching DB
        let promo_body = serde_json::to_vec(&json!({
            "format": "merchant_relay",
            "id": "gp-promo-01",
            "package_name": "com.gojek.gopaymerchant",
            "title": "Promo Cashback",
            "text": "Cashback Rp60.137 diterima hari ini!",
            "post_time_ms": now * 1000
        }))
        .unwrap_or_else(|e| panic!("serialize promo: {e}"));
        let (status, payload) = read_json(
            harness
                .app
                .clone()
                .oneshot(signed_post(
                    "/api/v1/webhooks/qris",
                    &promo_body,
                    now,
                    TEST_WEBHOOK_SECRET,
                ))
                .await
                .unwrap_or_else(|e| panic!("oneshot promo: {e}")),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(payload["status"], "ignored");
        assert!(harness.store.events().await.is_empty());

        // Mode A: valid GoPay Merchant payment for Rp60.137 -> PENDING -> PAID + Pub/Sub + Audit
        let relay_body = serde_json::to_vec(&json!({
            "format": "merchant_relay",
            "id": "gp-paid-01",
            "package_name": "com.gojek.gopaymerchant",
            "title": "Pembayaran QRIS diterima",
            "text": "Kamu menerima pembayaran sebesar Rp60.137 lewat QRIS.",
            "post_time_ms": now * 1000,
            "rrn": "RRN-RELAY-60137"
        }))
        .unwrap_or_else(|e| panic!("serialize relay: {e}"));
        let (status, payload) = read_json(
            harness
                .app
                .clone()
                .oneshot(signed_post(
                    "/api/v1/webhooks/qris",
                    &relay_body,
                    now,
                    TEST_WEBHOOK_SECRET,
                ))
                .await
                .unwrap_or_else(|e| panic!("oneshot relay: {e}")),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(payload["status"], "paid");
        assert_eq!(payload["payment_id"], payment_a_id.to_string());
        assert_eq!(payload["amount"], 60_137);

        let updated_a = harness
            .store
            .get_payment(payment_a_id)
            .await
            .unwrap_or_else(|| panic!("payment_a must exist"));
        assert_eq!(updated_a.payment_status, PaymentStatus::Paid);
        assert_eq!(updated_a.order_status, OrderStatus::Paid);
        assert_eq!(updated_a.confirmation_source.as_deref(), Some("AUTO_RELAY"));
        assert!(updated_a.paid_at.is_some());

        // Mode B: structured_acquirer payment for Rp90.258 -> PENDING -> PAID + Pub/Sub + Audit
        let acq_body = serde_json::to_vec(&json!({
            "format": "structured_acquirer",
            "event_key": "snap-evt-90258",
            "gateway_ref": "OWNQRIS-AB-270101-B2C3D4-0002",
            "status": "PAID",
            "paid_amount": 90_258,
            "rrn": "RRN-SNAP-90258"
        }))
        .unwrap_or_else(|e| panic!("serialize acq: {e}"));
        let (status, payload) = read_json(
            harness
                .app
                .clone()
                .oneshot(signed_post(
                    "/api/v1/webhooks/qris",
                    &acq_body,
                    now,
                    TEST_WEBHOOK_SECRET,
                ))
                .await
                .unwrap_or_else(|e| panic!("oneshot acq: {e}")),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(payload["status"], "paid");
        assert_eq!(payload["payment_id"], payment_b_id.to_string());
        assert_eq!(payload["amount"], 90_258);

        let updated_b = harness
            .store
            .get_payment(payment_b_id)
            .await
            .unwrap_or_else(|| panic!("payment_b must exist"));
        assert_eq!(updated_b.payment_status, PaymentStatus::Paid);
        assert_eq!(updated_b.order_status, OrderStatus::Paid);
        assert_eq!(
            updated_b.confirmation_source.as_deref(),
            Some("AUTO_WEBHOOK")
        );

        // Verify Redis Pub/Sub channel `ayobantu:payment:paid:{payment_id}` received both events.
        let published = harness.runtime.published_events().await;
        assert_eq!(published.len(), 2);
        assert_eq!(
            published[0].0,
            payment_paid_channel("ayobantu:", payment_a_id)
        );
        assert_eq!(published[0].1.amount, Rupiah(60_137));
        assert_eq!(
            published[1].0,
            payment_paid_channel("ayobantu:", payment_b_id)
        );
        assert_eq!(published[1].1.amount, Rupiah(90_258));

        // Verify append-only audit logs recorded both PAYMENT_PAID transitions.
        let audits = harness.store.audits().await;
        assert_eq!(
            audits.iter().filter(|a| a.action == "PAYMENT_PAID").count(),
            2
        );
    }

    #[tokio::test]
    async fn webhook_parallel_duplicate_processes_exactly_once_and_both_return_200() {
        let harness = setup_webhook_app();
        let now = Utc::now().timestamp();

        let payment = make_payment(
            30_000,
            421,
            "OWNQRIS-AB-270101-DUP001",
            PaymentStatus::Pending,
            OrderStatus::Pending,
        );
        let payment_id = payment.payment_id;
        harness.store.seed_payment(payment).await;

        let body = serde_json::to_vec(&json!({
            "format": "structured_acquirer",
            "event_key": "evt-parallel-dup-421",
            "gateway_ref": "OWNQRIS-AB-270101-DUP001",
            "status": "PAID",
            "paid_amount": 30_421,
            "rrn": "RRN-DUP-421"
        }))
        .unwrap_or_else(|e| panic!("serialize dup: {e}"));

        let req1 = signed_post("/api/v1/webhooks/qris", &body, now, TEST_WEBHOOK_SECRET);
        let req2 = signed_post("/api/v1/webhooks/qris", &body, now, TEST_WEBHOOK_SECRET);

        let (res1, res2) = tokio::join!(
            harness.app.clone().oneshot(req1),
            harness.app.clone().oneshot(req2),
        );

        let (status1, json1) = read_json(res1.unwrap_or_else(|e| panic!("res1: {e}"))).await;
        let (status2, json2) = read_json(res2.unwrap_or_else(|e| panic!("res2: {e}"))).await;

        assert_eq!(status1, StatusCode::OK);
        assert_eq!(status2, StatusCode::OK);

        let statuses = [
            json1["status"].as_str().unwrap_or(""),
            json2["status"].as_str().unwrap_or(""),
        ];
        assert!(statuses.contains(&"paid"), "one request must process paid");
        assert!(
            statuses.contains(&"duplicate"),
            "second parallel request must be idempotent duplicate"
        );

        // Exactly 1 payment_event, 1 audit_log, and 1 Redis Pub/Sub publish!
        assert_eq!(harness.store.events().await.len(), 1);
        assert_eq!(harness.store.audits().await.len(), 1);
        assert_eq!(harness.runtime.published_events().await.len(), 1);

        let updated = harness
            .store
            .get_payment(payment_id)
            .await
            .unwrap_or_else(|| panic!("payment must exist"));
        assert_eq!(updated.payment_status, PaymentStatus::Paid);
        assert_eq!(updated.order_status, OrderStatus::Paid);
    }

    #[tokio::test]
    async fn webhook_amount_mismatch_and_unmatched_do_not_mark_paid() {
        let harness = setup_webhook_app();
        let now = Utc::now().timestamp();

        let payment = make_payment(
            60_000,
            137,
            "OWNQRIS-AB-270101-MISMATCH",
            PaymentStatus::Pending,
            OrderStatus::Pending,
        );
        let payment_id = payment.payment_id;
        harness.store.seed_payment(payment).await;

        // 1. AMOUNT_MISMATCH: paid_amount 60_000 != payment.amount 60_137 -> 409 AMOUNT_MISMATCH
        let mismatch_body = serde_json::to_vec(&json!({
            "format": "structured_acquirer",
            "event_key": "evt-mismatch-1",
            "gateway_ref": "OWNQRIS-AB-270101-MISMATCH",
            "status": "PAID",
            "paid_amount": 60_000,
            "rrn": "RRN-MIS-1"
        }))
        .unwrap_or_else(|e| panic!("serialize mismatch: {e}"));
        let (status, payload) = read_json(
            harness
                .app
                .clone()
                .oneshot(signed_post(
                    "/api/v1/webhooks/qris",
                    &mismatch_body,
                    now,
                    TEST_WEBHOOK_SECRET,
                ))
                .await
                .unwrap_or_else(|e| panic!("oneshot mismatch: {e}")),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(payload["code"], "AMOUNT_MISMATCH");

        let still_pending = harness
            .store
            .get_payment(payment_id)
            .await
            .unwrap_or_else(|| panic!("payment must exist"));
        assert_eq!(still_pending.payment_status, PaymentStatus::Pending);
        assert_eq!(still_pending.order_status, OrderStatus::Pending);

        // 2. UNMATCHED: merchant_relay notification with unknown amount Rp99.777 -> 200 unmatched
        let unmatched_body = serde_json::to_vec(&json!({
            "format": "merchant_relay",
            "id": "gp-unmatched-1",
            "package_name": "id.dana",
            "title": "Pembayaran QRIS masuk",
            "text": "Kamu menerima pembayaran sebesar Rp99.777 dari QRIS.",
            "post_time_ms": now * 1000
        }))
        .unwrap_or_else(|e| panic!("serialize unmatched: {e}"));
        let (status, payload) = read_json(
            harness
                .app
                .clone()
                .oneshot(signed_post(
                    "/api/v1/webhooks/qris",
                    &unmatched_body,
                    now,
                    TEST_WEBHOOK_SECRET,
                ))
                .await
                .unwrap_or_else(|e| panic!("oneshot unmatched: {e}")),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(payload["status"], "unmatched");
        assert_eq!(payload["amount"], 99_777);

        let events = harness.store.events().await;
        assert!(
            events
                .iter()
                .any(|e| e.processing_status == "AMOUNT_MISMATCH")
        );
        assert!(events.iter().any(|e| e.processing_status == "UNMATCHED"));

        let audits = harness.store.audits().await;
        assert!(audits.iter().any(|a| a.action == "PAYMENT_AMOUNT_MISMATCH"));
        assert!(
            audits
                .iter()
                .any(|a| a.action == "PAYMENT_WEBHOOK_UNMATCHED")
        );

        // Neither mismatch nor unmatched may publish a paid event.
        assert!(harness.runtime.published_events().await.is_empty());
    }

    #[tokio::test]
    async fn webhook_expired_payment_transitions_to_late_review_with_audit() {
        let harness = setup_webhook_app();
        let now = Utc::now().timestamp();

        let expired_payment = make_payment(
            60_000,
            512,
            "OWNQRIS-AB-270101-EXPIRED",
            PaymentStatus::Expired,
            OrderStatus::Expired,
        );
        let payment_id = expired_payment.payment_id;
        harness.store.seed_payment(expired_payment).await;

        let late_body = serde_json::to_vec(&json!({
            "format": "merchant_relay",
            "id": "gp-late-512",
            "package_name": "com.gojek.gopaymerchant",
            "title": "Pembayaran QRIS diterima",
            "text": "Kamu menerima pembayaran sebesar Rp60.512 lewat QRIS.",
            "post_time_ms": now * 1000
        }))
        .unwrap_or_else(|e| panic!("serialize late: {e}"));

        let (status, payload) = read_json(
            harness
                .app
                .clone()
                .oneshot(signed_post(
                    "/api/v1/webhooks/qris",
                    &late_body,
                    now,
                    TEST_WEBHOOK_SECRET,
                ))
                .await
                .unwrap_or_else(|e| panic!("oneshot late: {e}")),
        )
        .await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(payload["status"], "late_review");
        assert_eq!(payload["payment_id"], payment_id.to_string());
        assert_eq!(payload["amount"], 60_512);

        let updated = harness
            .store
            .get_payment(payment_id)
            .await
            .unwrap_or_else(|| panic!("expired payment must exist"));
        assert_eq!(updated.payment_status, PaymentStatus::LateReview);
        // Order must NOT be auto-promoted to PAID/ALLOCATED; stays EXPIRED until manager triage.
        assert_eq!(updated.order_status, OrderStatus::Expired);
        assert_eq!(updated.confirmation_source.as_deref(), Some("AUTO_RELAY"));

        let audits = harness.store.audits().await;
        assert!(audits.iter().any(|a| a.action == "PAYMENT_LATE_REVIEW"));
        assert!(harness.runtime.published_events().await.is_empty());
    }

    #[tokio::test]
    async fn webhook_relay_heartbeat_verifies_hmac_and_stores_ttl_600s() {
        let harness = setup_webhook_app();
        let now = Utc::now().timestamp();

        let hb_body = serde_json::to_vec(&json!({
            "device_id": "relay-kendari-01",
            "listener_connected": true,
            "battery_pct": 87,
            "app_version": "1.0.2"
        }))
        .unwrap_or_else(|e| panic!("serialize heartbeat: {e}"));

        // 1. Invalid HMAC -> 401 INVALID_WEBHOOK_SIGNATURE
        let bad_req = signed_post(
            "/api/v1/webhooks/qris/heartbeat",
            &hb_body,
            now,
            "bad-secret",
        );
        let (status, payload) = read_json(
            harness
                .app
                .clone()
                .oneshot(bad_req)
                .await
                .unwrap_or_else(|e| panic!("oneshot bad hb: {e}")),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(payload["code"], "INVALID_WEBHOOK_SIGNATURE");

        // 2. Valid HMAC -> 200 OK & stored with TTL 600s
        let ok_req = signed_post(
            "/api/v1/webhooks/qris/heartbeat",
            &hb_body,
            now,
            TEST_WEBHOOK_SECRET,
        );
        let (status, payload) = read_json(
            harness
                .app
                .clone()
                .oneshot(ok_req)
                .await
                .unwrap_or_else(|e| panic!("oneshot ok hb: {e}")),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(payload["status"], "ok");
        assert_eq!(payload["device_id"], "relay-kendari-01");
        assert_eq!(payload["listener_connected"], true);
        assert_eq!(payload["battery_pct"], 87);
        assert_eq!(payload["app_version"], "1.0.2");
        assert_eq!(payload["ttl_seconds"], 600);
        assert!(payload["received_at"].is_string());

        let (stored, ttl) = harness
            .runtime
            .heartbeat_with_ttl()
            .await
            .unwrap_or_else(|| panic!("heartbeat must be stored"));
        assert_eq!(stored.device_id, "relay-kendari-01");
        assert!(stored.listener_connected);
        assert_eq!(stored.battery_pct, Some(87));
        assert_eq!(stored.app_version, "1.0.2");
        assert_eq!(ttl, 600);

        // 3. Invalid battery_pct > 100 -> 400 VALIDATION_ERROR
        let invalid_hb = serde_json::to_vec(&json!({
            "device_id": "relay-kendari-01",
            "listener_connected": true,
            "battery_pct": 150,
            "app_version": "1.0.2"
        }))
        .unwrap_or_else(|e| panic!("serialize invalid hb: {e}"));
        let (status, payload) = read_json(
            harness
                .app
                .clone()
                .oneshot(signed_post(
                    "/api/v1/webhooks/qris/heartbeat",
                    &invalid_hb,
                    now,
                    TEST_WEBHOOK_SECRET,
                ))
                .await
                .unwrap_or_else(|e| panic!("oneshot invalid hb: {e}")),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(payload["code"], "VALIDATION_ERROR");
    }
}
