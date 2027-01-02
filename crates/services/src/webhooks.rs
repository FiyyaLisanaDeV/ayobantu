//! QRIS Dual-Format Webhook & Merchant Relay Heartbeat service (`T2.3`).
//!
//! Pipeline guarantees (`docs/03-api-contract.md` §2.4 & `.agents/skills/qris-payment-integrity`):
//! 1. Verifies HMAC-SHA256 (constant-time via `subtle`) + replay window (±300s) on **raw bytes**
//!    BEFORE JSON deserialization.
//! 2. Supports Dual-Format payloads:
//!    - Mode A (`merchant_relay`): parsed via `notification_matcher.rs`; non-payment notifications
//!      return `WebhookHandleOutcome::Ignored` (`200 OK`) without mutating DB state.
//!    - Mode B (`structured_acquirer`): ready for SNAP BI / PJP callbacks.
//! 3. Delegates DB state transitions to `WebhookStore::process_payment_webhook` (single PostgreSQL
//!    transaction with `ON CONFLICT (event_key) DO NOTHING`, `SELECT ... FOR UPDATE`, amount check,
//!    `PENDING -> PAID`, `EXPIRED -> LATE_REVIEW`, and append-only `audit_logs`).
//! 4. Publishes Redis Pub/Sub `ayobantu:payment:paid:{payment_id}` on `PAID` for instant SSE UI.
//! 5. Persists HMAC-verified relay heartbeats to Redis `ayobantu:qris:relay:heartbeat` (TTL 600s).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use async_trait::async_trait;
use ayobantu_db::{
    DbError, DbPools, PaymentRepo, WebhookMatchKey, WebhookProcessOutcome, WebhookProcessRequest,
    prefixed_key,
};
use ayobantu_domain::{OrderStatus, PaymentStatus, Rupiah};
use ayobantu_payment::{
    DEFAULT_WEBHOOK_TOLERANCE_SECONDS, GatewayPaymentStatus, MockQrisGateway, PaymentError,
    PaymentGateway, WebhookEventPayload, WebhookHeaders, verify_webhook_signature,
};
use chrono::{DateTime, Utc};
use deadpool_redis::redis::cmd;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;
use tokio::sync::RwLock;
use uuid::Uuid;

/// Redis key suffix for Merchant Relay heartbeat (`ayobantu:qris:relay:heartbeat`).
pub const RELAY_HEARTBEAT_KEY_SUFFIX: &str = "qris:relay:heartbeat";

/// TTL in seconds for `ayobantu:qris:relay:heartbeat` (10 minutes / 600s).
pub const RELAY_HEARTBEAT_TTL_SECS: u64 = 600;

/// Builds the namespaced Redis Pub/Sub channel for a paid payment (`ayobantu:payment:paid:{id}`).
pub fn payment_paid_channel(redis_key_prefix: &str, payment_id: Uuid) -> String {
    prefixed_key(redis_key_prefix, &format!("payment:paid:{payment_id}"))
}

/// Event published to Redis Pub/Sub `ayobantu:payment:paid:{payment_id}` after DB commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentPaidEvent {
    pub payment_id: Uuid,
    pub order_id: Uuid,
    pub order_code: String,
    pub amount: Rupiah,
    pub paid_at: DateTime<Utc>,
}

/// Incoming JSON payload for `POST /api/v1/webhooks/qris/heartbeat`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayHeartbeatInput {
    pub device_id: String,
    pub listener_connected: bool,
    pub battery_pct: Option<u8>,
    pub app_version: String,
}

/// Stored payload in Redis key `ayobantu:qris:relay:heartbeat`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayHeartbeatRecord {
    pub device_id: String,
    pub listener_connected: bool,
    pub battery_pct: Option<u8>,
    pub app_version: String,
    pub received_at: DateTime<Utc>,
}

/// Outcome returned by [`WebhookService::handle_qris_webhook`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebhookHandleOutcome {
    Paid {
        event_key: String,
        event_id: Uuid,
        payment_id: Uuid,
        order_id: Uuid,
        order_code: String,
        amount: Rupiah,
    },
    LateReview {
        event_key: String,
        event_id: Uuid,
        payment_id: Uuid,
        order_id: Uuid,
        order_code: String,
        amount: Rupiah,
    },
    Duplicate {
        event_key: String,
    },
    Ignored {
        event_key: String,
        reason: String,
    },
    Unmatched {
        event_key: String,
        event_id: Uuid,
        paid_amount: Rupiah,
    },
}

/// Service-level errors for QRIS webhook & heartbeat endpoints.
#[derive(Debug, Error)]
pub enum WebhookServiceError {
    #[error("invalid webhook signature: {0}")]
    InvalidSignature(String),

    #[error("validation error: {0}")]
    Validation(String),

    #[error("amount mismatch: expected Rp{expected}, got Rp{actual}")]
    AmountMismatch { expected: i64, actual: i64 },

    #[error("database error: {0}")]
    Database(#[from] DbError),

    #[error("runtime store error: {0}")]
    RuntimeStore(String),
}

/// Persistence abstraction for single-transaction QRIS webhook processing.
#[async_trait]
pub trait WebhookStore: Send + Sync {
    async fn process_payment_webhook(
        &self,
        req: &WebhookProcessRequest,
    ) -> Result<WebhookProcessOutcome, DbError>;
}

#[async_trait]
impl WebhookStore for PaymentRepo {
    async fn process_payment_webhook(
        &self,
        req: &WebhookProcessRequest,
    ) -> Result<WebhookProcessOutcome, DbError> {
        PaymentRepo::process_payment_webhook(self, req).await
    }
}

/// Redis runtime abstraction for Pub/Sub payment notifications & Relay heartbeat persistence.
#[async_trait]
pub trait WebhookRuntimeStore: Send + Sync {
    async fn publish_payment_paid(
        &self,
        payment_id: Uuid,
        event: &PaymentPaidEvent,
    ) -> Result<(), WebhookServiceError>;

    async fn save_relay_heartbeat(
        &self,
        record: &RelayHeartbeatRecord,
        ttl_secs: u64,
    ) -> Result<(), WebhookServiceError>;

    async fn get_relay_heartbeat(
        &self,
    ) -> Result<Option<RelayHeartbeatRecord>, WebhookServiceError>;
}

/// Production Redis implementation backed by [`DbPools`] (`ayobantu:` prefix).
#[derive(Clone)]
pub struct RedisWebhookRuntimeStore {
    pools: DbPools,
}

impl RedisWebhookRuntimeStore {
    pub fn new(pools: DbPools) -> Self {
        Self { pools }
    }
}

#[async_trait]
impl WebhookRuntimeStore for RedisWebhookRuntimeStore {
    async fn publish_payment_paid(
        &self,
        payment_id: Uuid,
        event: &PaymentPaidEvent,
    ) -> Result<(), WebhookServiceError> {
        let mut conn = self
            .pools
            .redis
            .get()
            .await
            .map_err(|e| WebhookServiceError::RuntimeStore(e.to_string()))?;
        let channel = payment_paid_channel(&self.pools.redis_key_prefix, payment_id);
        let payload = serde_json::to_string(event)
            .map_err(|e| WebhookServiceError::RuntimeStore(e.to_string()))?;
        let _: i64 = cmd("PUBLISH")
            .arg(&channel)
            .arg(&payload)
            .query_async(&mut conn)
            .await
            .map_err(|e| WebhookServiceError::RuntimeStore(e.to_string()))?;
        Ok(())
    }

    async fn save_relay_heartbeat(
        &self,
        record: &RelayHeartbeatRecord,
        ttl_secs: u64,
    ) -> Result<(), WebhookServiceError> {
        let mut conn = self
            .pools
            .redis
            .get()
            .await
            .map_err(|e| WebhookServiceError::RuntimeStore(e.to_string()))?;
        let key = prefixed_key(&self.pools.redis_key_prefix, RELAY_HEARTBEAT_KEY_SUFFIX);
        let payload = serde_json::to_string(record)
            .map_err(|e| WebhookServiceError::RuntimeStore(e.to_string()))?;
        let _: () = cmd("SET")
            .arg(&key)
            .arg(&payload)
            .arg("EX")
            .arg(ttl_secs)
            .query_async(&mut conn)
            .await
            .map_err(|e| WebhookServiceError::RuntimeStore(e.to_string()))?;
        Ok(())
    }

    async fn get_relay_heartbeat(
        &self,
    ) -> Result<Option<RelayHeartbeatRecord>, WebhookServiceError> {
        let mut conn = self
            .pools
            .redis
            .get()
            .await
            .map_err(|e| WebhookServiceError::RuntimeStore(e.to_string()))?;
        let key = prefixed_key(&self.pools.redis_key_prefix, RELAY_HEARTBEAT_KEY_SUFFIX);
        let raw: Option<String> = cmd("GET")
            .arg(&key)
            .query_async(&mut conn)
            .await
            .map_err(|e| WebhookServiceError::RuntimeStore(e.to_string()))?;
        raw.map(|s| {
            serde_json::from_str(&s).map_err(|e| WebhookServiceError::RuntimeStore(e.to_string()))
        })
        .transpose()
    }
}

/// In-memory runtime store for fast unit & router integration tests.
#[derive(Clone, Default)]
pub struct InMemoryWebhookRuntimeStore {
    published: Arc<RwLock<Vec<(String, PaymentPaidEvent)>>>,
    heartbeat: Arc<RwLock<Option<(RelayHeartbeatRecord, u64)>>>,
}

impl InMemoryWebhookRuntimeStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn published_events(&self) -> Vec<(String, PaymentPaidEvent)> {
        self.published.read().await.clone()
    }

    pub async fn heartbeat_with_ttl(&self) -> Option<(RelayHeartbeatRecord, u64)> {
        self.heartbeat.read().await.clone()
    }
}

#[async_trait]
impl WebhookRuntimeStore for InMemoryWebhookRuntimeStore {
    async fn publish_payment_paid(
        &self,
        payment_id: Uuid,
        event: &PaymentPaidEvent,
    ) -> Result<(), WebhookServiceError> {
        let channel = payment_paid_channel("ayobantu:", payment_id);
        self.published.write().await.push((channel, event.clone()));
        Ok(())
    }

    async fn save_relay_heartbeat(
        &self,
        record: &RelayHeartbeatRecord,
        ttl_secs: u64,
    ) -> Result<(), WebhookServiceError> {
        *self.heartbeat.write().await = Some((record.clone(), ttl_secs));
        Ok(())
    }

    async fn get_relay_heartbeat(
        &self,
    ) -> Result<Option<RelayHeartbeatRecord>, WebhookServiceError> {
        Ok(self.heartbeat.read().await.as_ref().map(|(r, _)| r.clone()))
    }
}

/// In-memory payment record used by [`InMemoryWebhookStore`] for router/service tests.
#[derive(Debug, Clone)]
pub struct InMemoryPaymentEntry {
    pub payment_id: Uuid,
    pub order_id: Uuid,
    pub order_code: String,
    pub gateway_ref: String,
    pub order_total: i64,
    pub unique_code: i32,
    pub amount: i64,
    pub payment_status: PaymentStatus,
    pub order_status: OrderStatus,
    pub confirmation_source: Option<String>,
    pub rrn: Option<String>,
    pub paid_at: Option<DateTime<Utc>>,
}

/// Recorded event entry inside [`InMemoryWebhookStore`].
#[derive(Debug, Clone)]
pub struct InMemoryPaymentEventEntry {
    pub id: Uuid,
    pub payment_id: Option<Uuid>,
    pub event_key: String,
    pub event_type: String,
    pub processing_status: String,
}

/// Recorded audit log entry inside [`InMemoryWebhookStore`].
#[derive(Debug, Clone)]
pub struct InMemoryAuditEntry {
    pub action: String,
    pub entity: String,
    pub entity_id: Uuid,
}

#[derive(Default)]
struct InMemoryWebhookState {
    payments: HashMap<Uuid, InMemoryPaymentEntry>,
    seen_event_keys: HashSet<String>,
    events: Vec<InMemoryPaymentEventEntry>,
    audits: Vec<InMemoryAuditEntry>,
}

/// Thread-safe in-memory [`WebhookStore`] mirroring the PostgreSQL transaction semantics.
#[derive(Clone, Default)]
pub struct InMemoryWebhookStore {
    state: Arc<RwLock<InMemoryWebhookState>>,
}

impl InMemoryWebhookStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn seed_payment(&self, entry: InMemoryPaymentEntry) {
        self.state
            .write()
            .await
            .payments
            .insert(entry.payment_id, entry);
    }

    pub async fn get_payment(&self, payment_id: Uuid) -> Option<InMemoryPaymentEntry> {
        self.state.read().await.payments.get(&payment_id).cloned()
    }

    pub async fn events(&self) -> Vec<InMemoryPaymentEventEntry> {
        self.state.read().await.events.clone()
    }

    pub async fn audits(&self) -> Vec<InMemoryAuditEntry> {
        self.state.read().await.audits.clone()
    }
}

#[async_trait]
impl WebhookStore for InMemoryWebhookStore {
    async fn process_payment_webhook(
        &self,
        req: &WebhookProcessRequest,
    ) -> Result<WebhookProcessOutcome, DbError> {
        let mut guard = self.state.write().await;

        if !guard.seen_event_keys.insert(req.event_key.clone()) {
            return Ok(WebhookProcessOutcome::Duplicate {
                event_key: req.event_key.clone(),
            });
        }

        let event_id = Uuid::new_v4();

        let matched_id = match &req.match_key {
            WebhookMatchKey::GatewayRef(gw_ref) => guard
                .payments
                .values()
                .find(|p| p.gateway_ref == *gw_ref)
                .map(|p| p.payment_id),
            WebhookMatchKey::ExactAmount(amount) => guard
                .payments
                .values()
                .find(|p| p.amount == *amount && p.payment_status == PaymentStatus::Pending)
                .or_else(|| {
                    guard
                        .payments
                        .values()
                        .find(|p| p.amount == *amount && p.payment_status == PaymentStatus::Expired)
                })
                .map(|p| p.payment_id),
        };

        let Some(payment_id) = matched_id else {
            guard.events.push(InMemoryPaymentEventEntry {
                id: event_id,
                payment_id: None,
                event_key: req.event_key.clone(),
                event_type: req.event_type.clone(),
                processing_status: "UNMATCHED".into(),
            });
            guard.audits.push(InMemoryAuditEntry {
                action: "PAYMENT_WEBHOOK_UNMATCHED".into(),
                entity: "payment_events".into(),
                entity_id: event_id,
            });
            return Ok(WebhookProcessOutcome::Unmatched {
                event_id,
                paid_amount: req.paid_amount,
            });
        };

        let Some(payment) = guard.payments.get_mut(&payment_id) else {
            return Ok(WebhookProcessOutcome::Unmatched {
                event_id,
                paid_amount: req.paid_amount,
            });
        };

        if req.paid_amount != payment.amount {
            let expected = payment.amount;
            let order_id = payment.order_id;
            guard.events.push(InMemoryPaymentEventEntry {
                id: event_id,
                payment_id: Some(payment_id),
                event_key: req.event_key.clone(),
                event_type: req.event_type.clone(),
                processing_status: "AMOUNT_MISMATCH".into(),
            });
            guard.audits.push(InMemoryAuditEntry {
                action: "PAYMENT_AMOUNT_MISMATCH".into(),
                entity: "payments".into(),
                entity_id: payment_id,
            });
            return Ok(WebhookProcessOutcome::AmountMismatch {
                event_id,
                payment_id,
                order_id,
                expected_amount: expected,
                paid_amount: req.paid_amount,
            });
        }

        if payment.payment_status == PaymentStatus::Pending
            && payment.order_status == OrderStatus::Pending
        {
            payment.payment_status = PaymentStatus::Paid;
            payment.order_status = OrderStatus::Paid;
            payment.confirmation_source = Some(req.confirmation_source.clone());
            if req.rrn.is_some() {
                payment.rrn = req.rrn.clone();
            }
            payment.paid_at = Some(req.paid_at);
            let order_id = payment.order_id;
            let order_code = payment.order_code.clone();
            let amount = payment.amount;

            guard.events.push(InMemoryPaymentEventEntry {
                id: event_id,
                payment_id: Some(payment_id),
                event_key: req.event_key.clone(),
                event_type: req.event_type.clone(),
                processing_status: "PROCESSED".into(),
            });
            guard.audits.push(InMemoryAuditEntry {
                action: "PAYMENT_PAID".into(),
                entity: "payments".into(),
                entity_id: payment_id,
            });

            return Ok(WebhookProcessOutcome::Paid {
                event_id,
                payment_id,
                order_id,
                order_code,
                amount,
                paid_at: req.paid_at,
            });
        }

        if payment.payment_status == PaymentStatus::Expired
            || payment.order_status == OrderStatus::Expired
        {
            payment.payment_status = PaymentStatus::LateReview;
            payment.confirmation_source = Some(req.confirmation_source.clone());
            if req.rrn.is_some() {
                payment.rrn = req.rrn.clone();
            }
            if payment.paid_at.is_none() {
                payment.paid_at = Some(req.paid_at);
            }
            let order_id = payment.order_id;
            let order_code = payment.order_code.clone();
            let amount = payment.amount;

            guard.events.push(InMemoryPaymentEventEntry {
                id: event_id,
                payment_id: Some(payment_id),
                event_key: req.event_key.clone(),
                event_type: req.event_type.clone(),
                processing_status: "LATE_REVIEW".into(),
            });
            guard.audits.push(InMemoryAuditEntry {
                action: "PAYMENT_LATE_REVIEW".into(),
                entity: "payments".into(),
                entity_id: payment_id,
            });

            return Ok(WebhookProcessOutcome::LateReview {
                event_id,
                payment_id,
                order_id,
                order_code,
                amount,
            });
        }

        let status_label = format!("{:?}", payment.payment_status);
        guard.events.push(InMemoryPaymentEventEntry {
            id: event_id,
            payment_id: Some(payment_id),
            event_key: req.event_key.clone(),
            event_type: req.event_type.clone(),
            processing_status: "DUPLICATE".into(),
        });
        Ok(WebhookProcessOutcome::Noop {
            event_id,
            payment_id,
            reason: format!("Pembayaran sudah berstatus {status_label}"),
        })
    }
}

/// Business service orchestrating QRIS webhook verification, DB processing, Pub/Sub, and Relay heartbeats.
#[derive(Clone)]
pub struct WebhookService {
    gateway: Arc<dyn PaymentGateway>,
    webhook_secret: String,
    tolerance_seconds: i64,
    store: Arc<dyn WebhookStore>,
    runtime: Arc<dyn WebhookRuntimeStore>,
}

impl WebhookService {
    pub fn new(
        gateway: Arc<dyn PaymentGateway>,
        webhook_secret: impl Into<String>,
        tolerance_seconds: i64,
        store: Arc<dyn WebhookStore>,
        runtime: Arc<dyn WebhookRuntimeStore>,
    ) -> Self {
        Self {
            gateway,
            webhook_secret: webhook_secret.into(),
            tolerance_seconds,
            store,
            runtime,
        }
    }

    /// Lightweight in-memory instance for tests that do not exercise webhooks.
    pub fn noop_for_test() -> Self {
        let secret = "ayobantu-test-webhook-secret";
        Self::new(
            Arc::new(MockQrisGateway::new(secret)),
            secret,
            DEFAULT_WEBHOOK_TOLERANCE_SECONDS,
            Arc::new(InMemoryWebhookStore::new()),
            Arc::new(InMemoryWebhookRuntimeStore::new()),
        )
    }

    /// Processes an incoming `POST /api/v1/webhooks/qris` request using **raw body bytes**.
    pub async fn handle_qris_webhook(
        &self,
        headers: &WebhookHeaders,
        raw_body: &[u8],
    ) -> Result<WebhookHandleOutcome, WebhookServiceError> {
        // Step 1: HMAC-SHA256 constant-time verification + replay window (±300s) + Dual-Format parse.
        let verified = self
            .gateway
            .verify_webhook(headers, raw_body)
            .map_err(map_payment_error)?;

        let raw_payload: Value =
            serde_json::from_slice(raw_body).unwrap_or_else(|_| json!({ "raw": "<unparsed>" }));

        let (event_type, match_key, paid_amount, paid_at, rrn) = match verified.payload {
            WebhookEventPayload::Ignored { reason } => {
                tracing::info!(
                    event_key = %verified.event_key,
                    reason = %reason,
                    "qris webhook notification ignored"
                );
                return Ok(WebhookHandleOutcome::Ignored {
                    event_key: verified.event_key,
                    reason,
                });
            }
            WebhookEventPayload::MerchantRelayPayment {
                paid_amount,
                paid_at,
                rrn,
                ..
            } => (
                "MERCHANT_RELAY_PAYMENT".to_string(),
                WebhookMatchKey::ExactAmount(paid_amount.value()),
                paid_amount.value(),
                paid_at,
                rrn,
            ),
            WebhookEventPayload::StructuredAcquirer {
                gateway_ref,
                status,
                paid_amount,
                paid_at,
                rrn,
            } => {
                if status != GatewayPaymentStatus::Paid {
                    let reason = format!("Status acquirer non-paid diabaikan: {status:?}");
                    tracing::info!(
                        event_key = %verified.event_key,
                        gateway_ref = %gateway_ref,
                        status = ?status,
                        "qris structured acquirer non-paid webhook ignored"
                    );
                    return Ok(WebhookHandleOutcome::Ignored {
                        event_key: verified.event_key,
                        reason,
                    });
                }
                (
                    "STRUCTURED_ACQUIRER_PAID".to_string(),
                    WebhookMatchKey::GatewayRef(gateway_ref),
                    paid_amount.value(),
                    paid_at.unwrap_or_else(Utc::now),
                    rrn,
                )
            }
        };

        let event_key = verified.event_key;
        let source_label = verified.source.as_str().to_string();

        let process_req = WebhookProcessRequest {
            event_key: event_key.clone(),
            event_type,
            payload: raw_payload,
            match_key,
            paid_amount,
            paid_at,
            confirmation_source: source_label.clone(),
            rrn,
        };

        // Step 2: Single-transaction DB pipeline.
        let outcome = self.store.process_payment_webhook(&process_req).await?;
        self.dispatch_webhook_outcome(event_key, &source_label, outcome)
            .await
    }

    /// Returns the configured [`PaymentGateway`] so reconciliation workers share the same client.
    pub fn gateway(&self) -> &Arc<dyn PaymentGateway> {
        &self.gateway
    }

    /// Returns the configured [`WebhookRuntimeStore`] (Redis Pub/Sub & Relay heartbeat store).
    pub fn runtime(&self) -> &Arc<dyn WebhookRuntimeStore> {
        &self.runtime
    }

    /// Processes a confirmed `Paid` status returned by `PaymentGateway::get_status`
    /// through the exact same idempotent single-transaction DB & Pub/Sub pipeline as webhooks.
    pub async fn process_reconciled_paid(
        &self,
        gateway_ref: &str,
        paid_amount: Rupiah,
        paid_at: DateTime<Utc>,
        rrn: Option<String>,
        raw_payload: Value,
    ) -> Result<WebhookHandleOutcome, WebhookServiceError> {
        let event_key = match rrn.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(rrn_val) => format!("reconcile:{gateway_ref}:{rrn_val}"),
            None => format!("reconcile:{gateway_ref}:{}", paid_amount.value()),
        };

        let process_req = WebhookProcessRequest {
            event_key: event_key.clone(),
            event_type: "RECONCILE_PAID".to_string(),
            payload: raw_payload,
            match_key: WebhookMatchKey::GatewayRef(gateway_ref.to_string()),
            paid_amount: paid_amount.value(),
            paid_at,
            confirmation_source: "AUTO_RECONCILE".to_string(),
            rrn,
        };

        let outcome = self.store.process_payment_webhook(&process_req).await?;
        self.dispatch_webhook_outcome(event_key, "AUTO_RECONCILE", outcome)
            .await
    }

    async fn dispatch_webhook_outcome(
        &self,
        event_key: String,
        source_label: &str,
        outcome: WebhookProcessOutcome,
    ) -> Result<WebhookHandleOutcome, WebhookServiceError> {
        match outcome {
            WebhookProcessOutcome::Duplicate { event_key } => {
                Ok(WebhookHandleOutcome::Duplicate { event_key })
            }
            WebhookProcessOutcome::Paid {
                event_id,
                payment_id,
                order_id,
                order_code,
                amount,
                paid_at,
            } => {
                // Step 3: Publish Redis Pub/Sub `ayobantu:payment:paid:{payment_id}` after DB commit.
                let paid_event = PaymentPaidEvent {
                    payment_id,
                    order_id,
                    order_code: order_code.clone(),
                    amount: Rupiah::new(amount),
                    paid_at,
                };
                if let Err(err) = self
                    .runtime
                    .publish_payment_paid(payment_id, &paid_event)
                    .await
                {
                    tracing::warn!(
                        payment_id = %payment_id,
                        error = %err,
                        "failed to publish payment paid event to redis pub/sub"
                    );
                }

                tracing::info!(
                    event_key = %event_key,
                    payment_id = %payment_id,
                    order_code = %order_code,
                    amount = amount,
                    source = %source_label,
                    "payment confirmed via qris pipeline"
                );

                Ok(WebhookHandleOutcome::Paid {
                    event_key,
                    event_id,
                    payment_id,
                    order_id,
                    order_code,
                    amount: Rupiah::new(amount),
                })
            }
            WebhookProcessOutcome::LateReview {
                event_id,
                payment_id,
                order_id,
                order_code,
                amount,
            } => {
                tracing::warn!(
                    event_key = %event_key,
                    payment_id = %payment_id,
                    order_code = %order_code,
                    amount = amount,
                    source = %source_label,
                    "late qris payment routed to LATE_REVIEW triage queue"
                );
                Ok(WebhookHandleOutcome::LateReview {
                    event_key,
                    event_id,
                    payment_id,
                    order_id,
                    order_code,
                    amount: Rupiah::new(amount),
                })
            }
            WebhookProcessOutcome::AmountMismatch {
                event_id,
                payment_id,
                order_id,
                expected_amount,
                paid_amount,
            } => {
                tracing::warn!(
                    event_key = %event_key,
                    event_id = %event_id,
                    payment_id = %payment_id,
                    order_id = %order_id,
                    expected_amount = expected_amount,
                    paid_amount = paid_amount,
                    source = %source_label,
                    "qris payment amount mismatch rejected"
                );
                Err(WebhookServiceError::AmountMismatch {
                    expected: expected_amount,
                    actual: paid_amount,
                })
            }
            WebhookProcessOutcome::Unmatched {
                event_id,
                paid_amount,
            } => {
                tracing::warn!(
                    event_key = %event_key,
                    event_id = %event_id,
                    paid_amount = paid_amount,
                    source = %source_label,
                    "qris payment unmatched event recorded for triage"
                );
                Ok(WebhookHandleOutcome::Unmatched {
                    event_key,
                    event_id,
                    paid_amount: Rupiah::new(paid_amount),
                })
            }
            WebhookProcessOutcome::Noop { reason, .. } => {
                Ok(WebhookHandleOutcome::Ignored { event_key, reason })
            }
        }
    }

    /// Processes an incoming `POST /api/v1/webhooks/qris/heartbeat` request using **raw body bytes**.
    pub async fn handle_relay_heartbeat(
        &self,
        headers: &WebhookHeaders,
        raw_body: &[u8],
    ) -> Result<RelayHeartbeatRecord, WebhookServiceError> {
        let now = Utc::now();

        // Step 1: Verify HMAC-SHA256 + replay window (±300s) BEFORE deserializing JSON.
        verify_webhook_signature(
            &self.webhook_secret,
            headers,
            raw_body,
            now,
            self.tolerance_seconds,
        )
        .map_err(map_payment_error)?;

        // Step 2: Parse & validate heartbeat payload.
        let input: RelayHeartbeatInput = serde_json::from_slice(raw_body).map_err(|err| {
            WebhookServiceError::Validation(format!("Payload JSON heartbeat tidak valid: {err}"))
        })?;

        let device_id = input.device_id.trim();
        if device_id.is_empty() || device_id.len() > 128 {
            return Err(WebhookServiceError::Validation(
                "device_id wajib diisi (1–128 karakter).".into(),
            ));
        }

        let app_version = input.app_version.trim();
        if app_version.is_empty() || app_version.len() > 64 {
            return Err(WebhookServiceError::Validation(
                "app_version wajib diisi (1–64 karakter).".into(),
            ));
        }

        if let Some(pct) = input.battery_pct
            && pct > 100
        {
            return Err(WebhookServiceError::Validation(
                "battery_pct harus berada pada rentang 0–100.".into(),
            ));
        }

        let record = RelayHeartbeatRecord {
            device_id: device_id.to_string(),
            listener_connected: input.listener_connected,
            battery_pct: input.battery_pct,
            app_version: app_version.to_string(),
            received_at: now,
        };

        self.runtime
            .save_relay_heartbeat(&record, RELAY_HEARTBEAT_TTL_SECS)
            .await?;

        Ok(record)
    }
}

fn map_payment_error(err: PaymentError) -> WebhookServiceError {
    match err {
        PaymentError::InvalidWebhookSignature(msg) => WebhookServiceError::InvalidSignature(msg),
        PaymentError::Validation(msg) => WebhookServiceError::Validation(msg),
        PaymentError::AmountMismatch { expected, actual } => {
            WebhookServiceError::AmountMismatch { expected, actual }
        }
        PaymentError::Database(db_err) => WebhookServiceError::Database(db_err),
        PaymentError::NotFound(msg)
        | PaymentError::UniqueCodeExhausted(msg)
        | PaymentError::Config(msg)
        | PaymentError::Gateway(msg) => WebhookServiceError::RuntimeStore(msg),
    }
}
