//! Customer payment orchestration service (`T2.5`).
//!
//! Covers:
//! - `POST /api/v1/orders/{code}/payments`: reuse active unexpired `PENDING` payment or allocate
//!   a new additive (`+Rp1–999`, 24h cooldown) QRIS charge + crisp SVG.
//! - `GET /api/v1/orders/{code}/payment-status`: server-authoritative status lookup.
//! - `GET /api/v1/orders/{code}/payments/qr.png`: high-resolution PNG render for 1-phone scan.
//! - `POST /api/v1/orders/{code}/payments/report-paid`: sets `customer_reported_paid_at = NOW()`
//!   + `audit_logs` — **NEVER** transitions `status` to `PAID`.
//! - `GET /api/v1/payments/{id}/events`: Redis Pub/Sub SSE subscription (`ayobantu:payment:paid:{id}`).

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use ayobantu_db::{DbError, OrderRecord, PaymentRecord, PaymentRepo};
use ayobantu_domain::{OrderStatus, PaymentStatus, Rupiah};
use ayobantu_payment::{
    AllocatePaymentParams, PaymentError, PaymentGateway, UniqueCodeAllocator,
    UniqueCodeAllocatorConfig, render_qr_png, render_qr_svg,
};
use chrono::{DateTime, Duration, Utc};
use futures_util::{Stream, StreamExt};
use thiserror::Error;
use tokio::sync::{RwLock, broadcast};
use tokio_stream::wrappers::BroadcastStream;
use uuid::Uuid;

use crate::orders::{OrderServiceError, OrderStore};
use crate::webhooks::{PaymentPaidEvent, payment_paid_channel};

/// Default expiry window for QRIS payment attempts (15 minutes).
pub const DEFAULT_PAYMENT_EXPIRY_MINUTES: i64 = 15;

/// Type-erased async stream of JSON-encoded payment event payloads.
pub type PaymentEventStream = Pin<Box<dyn Stream<Item = String> + Send>>;

/// Errors returned by [`PaymentService`].
#[derive(Debug, Error)]
pub enum PaymentServiceError {
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    InvalidStateTransition(String),
    #[error("{0}")]
    UniqueCodeExhausted(String),
    #[error("database error: {0}")]
    Database(String),
    #[error("gateway error: {0}")]
    Gateway(String),
    #[error("runtime store error: {0}")]
    RuntimeStore(String),
}

impl From<DbError> for PaymentServiceError {
    fn from(err: DbError) -> Self {
        match err {
            DbError::InvalidInput(msg) => Self::Validation(msg),
            DbError::NotFound(msg) => Self::NotFound(msg),
            other => Self::Database(other.to_string()),
        }
    }
}

impl From<OrderServiceError> for PaymentServiceError {
    fn from(err: OrderServiceError) -> Self {
        match err {
            OrderServiceError::Validation(msg) => Self::Validation(msg),
            OrderServiceError::NotFound(msg) => Self::NotFound(msg),
            OrderServiceError::IdempotencyConflict(msg) => Self::InvalidStateTransition(msg),
            OrderServiceError::Database(msg) => Self::Database(msg),
        }
    }
}

impl From<PaymentError> for PaymentServiceError {
    fn from(err: PaymentError) -> Self {
        match err {
            PaymentError::Validation(msg) => Self::Validation(msg),
            PaymentError::NotFound(msg) => Self::NotFound(msg),
            PaymentError::UniqueCodeExhausted(msg) => Self::UniqueCodeExhausted(msg),
            PaymentError::Database(e) => Self::from(e),
            PaymentError::Gateway(msg) | PaymentError::Config(msg) => Self::Gateway(msg),
            other => Self::Validation(other.to_string()),
        }
    }
}

/// Output of `create_or_reuse_payment`.
#[derive(Debug, Clone)]
pub struct CreatePaymentOutput {
    pub payment: PaymentRecord,
    pub qr_string: String,
    pub qr_svg: String,
    pub reused: bool,
}

/// Output of `get_payment_status`.
#[derive(Debug, Clone)]
pub struct PaymentStatusOutput {
    pub order_code: String,
    pub order_status: OrderStatus,
    pub payment: Option<PaymentRecord>,
}

/// Subscription result for `GET /api/v1/payments/{id}/events`.
pub enum PaymentEventsSubscription {
    /// Payment already reached a terminal state (`PAID`, `EXPIRED`, `LATE_REVIEW`, `FAILED`).
    Final(Box<PaymentRecord>),
    /// Payment is still `PENDING`; emit initial status then forward Pub/Sub messages.
    Live {
        payment: Box<PaymentRecord>,
        stream: PaymentEventStream,
    },
}

/// Persistence abstraction for customer-facing payment operations.
#[async_trait]
pub trait CustomerPaymentStore: Send + Sync {
    async fn find_active_pending_by_order(
        &self,
        order_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<Option<PaymentRecord>, PaymentServiceError>;

    async fn find_latest_by_order(
        &self,
        order_id: Uuid,
    ) -> Result<Option<PaymentRecord>, PaymentServiceError>;

    async fn find_by_id_for_user(
        &self,
        payment_id: Uuid,
        user_id: Uuid,
    ) -> Result<Option<(PaymentRecord, OrderRecord)>, PaymentServiceError>;

    async fn mark_customer_reported_paid(
        &self,
        payment_id: Uuid,
        actor_id: Uuid,
    ) -> Result<Option<PaymentRecord>, PaymentServiceError>;

    async fn allocate_and_create_payment(
        &self,
        gateway: &dyn PaymentGateway,
        params: AllocatePaymentParams,
    ) -> Result<PaymentRecord, PaymentServiceError>;
}

/// PostgreSQL implementation backed by [`PaymentRepo`] and [`UniqueCodeAllocator`].
#[derive(Clone)]
pub struct PgCustomerPaymentStore {
    repo: PaymentRepo,
    allocator: UniqueCodeAllocator<PaymentRepo>,
}

impl PgCustomerPaymentStore {
    pub fn new(
        repo: PaymentRepo,
        allocator_config: UniqueCodeAllocatorConfig,
    ) -> Result<Self, PaymentError> {
        let allocator = UniqueCodeAllocator::new(repo.clone(), allocator_config)?;
        Ok(Self { repo, allocator })
    }
}

#[async_trait]
impl CustomerPaymentStore for PgCustomerPaymentStore {
    async fn find_active_pending_by_order(
        &self,
        order_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<Option<PaymentRecord>, PaymentServiceError> {
        Ok(self
            .repo
            .find_active_pending_by_order(order_id, now)
            .await?)
    }

    async fn find_latest_by_order(
        &self,
        order_id: Uuid,
    ) -> Result<Option<PaymentRecord>, PaymentServiceError> {
        Ok(self.repo.find_latest_by_order(order_id).await?)
    }

    async fn find_by_id_for_user(
        &self,
        payment_id: Uuid,
        user_id: Uuid,
    ) -> Result<Option<(PaymentRecord, OrderRecord)>, PaymentServiceError> {
        Ok(self.repo.find_by_id_for_user(payment_id, user_id).await?)
    }

    async fn mark_customer_reported_paid(
        &self,
        payment_id: Uuid,
        actor_id: Uuid,
    ) -> Result<Option<PaymentRecord>, PaymentServiceError> {
        Ok(self
            .repo
            .mark_customer_reported_paid(payment_id, actor_id)
            .await?)
    }

    async fn allocate_and_create_payment(
        &self,
        gateway: &dyn PaymentGateway,
        params: AllocatePaymentParams,
    ) -> Result<PaymentRecord, PaymentServiceError> {
        Ok(self
            .allocator
            .allocate_and_create_payment(gateway, params)
            .await?)
    }
}

/// Pub/Sub subscriber abstraction for SSE live updates on `ayobantu:payment:paid:{id}`.
#[async_trait]
pub trait PaymentEventSubscriber: Send + Sync {
    async fn subscribe_payment_paid(
        &self,
        payment_id: Uuid,
    ) -> Result<PaymentEventStream, PaymentServiceError>;
}

/// Production Redis Pub/Sub subscriber opening a dedicated non-pooled pubsub connection per SSE client.
#[derive(Clone)]
pub struct RedisPaymentEventSubscriber {
    client: redis::Client,
    redis_key_prefix: String,
}

impl RedisPaymentEventSubscriber {
    pub fn new(
        redis_url: &str,
        redis_key_prefix: impl Into<String>,
    ) -> Result<Self, PaymentServiceError> {
        let client = redis::Client::open(redis_url)
            .map_err(|err| PaymentServiceError::RuntimeStore(err.to_string()))?;
        Ok(Self {
            client,
            redis_key_prefix: redis_key_prefix.into(),
        })
    }
}

#[async_trait]
impl PaymentEventSubscriber for RedisPaymentEventSubscriber {
    async fn subscribe_payment_paid(
        &self,
        payment_id: Uuid,
    ) -> Result<PaymentEventStream, PaymentServiceError> {
        let mut pubsub = self
            .client
            .get_async_pubsub()
            .await
            .map_err(|err| PaymentServiceError::RuntimeStore(err.to_string()))?;
        let channel = payment_paid_channel(&self.redis_key_prefix, payment_id);
        pubsub
            .subscribe(&channel)
            .await
            .map_err(|err| PaymentServiceError::RuntimeStore(err.to_string()))?;

        let stream = pubsub
            .into_on_message()
            .filter_map(|msg| async move { msg.get_payload::<String>().ok() });

        Ok(Box::pin(stream))
    }
}

/// In-memory broadcast-backed subscriber for deterministic SSE unit & integration tests.
#[derive(Clone, Default)]
pub struct InMemoryPaymentEventSubscriber {
    channels: Arc<RwLock<HashMap<Uuid, broadcast::Sender<String>>>>,
}

impl InMemoryPaymentEventSubscriber {
    pub fn new() -> Self {
        Self::default()
    }

    /// Publishes a serialized [`PaymentPaidEvent`] to any active SSE listeners for `payment_id`.
    pub async fn publish_payment_paid(&self, payment_id: Uuid, event: &PaymentPaidEvent) {
        let Ok(payload) = serde_json::to_string(event) else {
            return;
        };
        let guard = self.channels.read().await;
        if let Some(tx) = guard.get(&payment_id) {
            let _ = tx.send(payload);
        }
    }
}

#[async_trait]
impl PaymentEventSubscriber for InMemoryPaymentEventSubscriber {
    async fn subscribe_payment_paid(
        &self,
        payment_id: Uuid,
    ) -> Result<PaymentEventStream, PaymentServiceError> {
        let mut guard = self.channels.write().await;
        let tx = guard.entry(payment_id).or_insert_with(|| {
            let (tx, _rx) = broadcast::channel(8);
            tx
        });
        let rx = tx.subscribe();
        let stream = BroadcastStream::new(rx).filter_map(|res| async move { res.ok() });
        Ok(Box::pin(stream))
    }
}

/// Customer-facing payment service enforcing ownership (anti-IDOR), additive unique-code reuse,
/// crisp QR rendering, safe `report-paid`, and live SSE updates.
#[derive(Clone)]
pub struct PaymentService {
    orders: Arc<dyn OrderStore>,
    payments: Arc<dyn CustomerPaymentStore>,
    gateway: Arc<dyn PaymentGateway>,
    events: Arc<dyn PaymentEventSubscriber>,
    expiry_minutes: i64,
    mdr_bps: i64,
}

impl PaymentService {
    pub fn new(
        orders: Arc<dyn OrderStore>,
        payments: Arc<dyn CustomerPaymentStore>,
        gateway: Arc<dyn PaymentGateway>,
        events: Arc<dyn PaymentEventSubscriber>,
    ) -> Self {
        Self {
            orders,
            payments,
            gateway,
            events,
            expiry_minutes: DEFAULT_PAYMENT_EXPIRY_MINUTES,
            mdr_bps: 0,
        }
    }

    pub fn with_expiry_minutes(mut self, minutes: i64) -> Self {
        self.expiry_minutes = minutes.max(1);
        self
    }

    pub fn with_mdr_bps(mut self, mdr_bps: i64) -> Self {
        self.mdr_bps = mdr_bps.max(0);
        self
    }

    /// Computes estimated MDR fee in integer Rupiah (`floor(amount * mdr_bps / 10_000)`).
    fn estimate_mdr_fee(&self, order_total: i64) -> Rupiah {
        if self.mdr_bps <= 0 || order_total <= 0 {
            return Rupiah::new(0);
        }
        let fee = i128::from(order_total)
            .saturating_mul(i128::from(self.mdr_bps))
            .checked_div(10_000)
            .unwrap_or(0);
        Rupiah::new(i64::try_from(fee).unwrap_or(0))
    }

    async fn require_owned_order(
        &self,
        user_id: Uuid,
        order_code: &str,
    ) -> Result<OrderRecord, PaymentServiceError> {
        let trimmed = order_code.trim();
        if trimmed.is_empty() {
            return Err(PaymentServiceError::NotFound(
                "Pesanan tidak ditemukan.".into(),
            ));
        }
        let bundle = self
            .orders
            .find_by_code_for_user(user_id, trimmed)
            .await?
            .ok_or_else(|| PaymentServiceError::NotFound("Pesanan tidak ditemukan.".into()))?;
        Ok(bundle.order)
    }

    /// Creates a new QRIS payment (with `+Rp1–999` additive unique code) or reuses an active
    /// unexpired `PENDING` payment for the given order.
    pub async fn create_or_reuse_payment(
        &self,
        user_id: Uuid,
        order_code: &str,
    ) -> Result<CreatePaymentOutput, PaymentServiceError> {
        let order = self.require_owned_order(user_id, order_code).await?;
        let now = Utc::now();

        if let Some(existing) = self
            .payments
            .find_active_pending_by_order(order.id, now)
            .await?
        {
            let qr_string = existing.qr_string.clone().unwrap_or_default();
            let qr_svg = if qr_string.trim().is_empty() {
                String::new()
            } else {
                render_qr_svg(&qr_string)?
            };
            return Ok(CreatePaymentOutput {
                payment: existing,
                qr_string,
                qr_svg,
                reused: true,
            });
        }

        if order.parsed_status() != OrderStatus::Pending {
            return Err(PaymentServiceError::InvalidStateTransition(format!(
                "Pesanan berstatus {} tidak dapat dibuatkan tagihan pembayaran baru.",
                order.status
            )));
        }

        let expired_at = now + Duration::minutes(self.expiry_minutes);
        let mdr_fee = self.estimate_mdr_fee(order.total);
        let payment = self
            .payments
            .allocate_and_create_payment(
                self.gateway.as_ref(),
                AllocatePaymentParams {
                    order_id: order.id,
                    order_code: order.code,
                    order_total: Rupiah::new(order.total),
                    mdr_fee,
                    expired_at,
                    now,
                },
            )
            .await?;

        let qr_string = payment.qr_string.clone().ok_or_else(|| {
            PaymentServiceError::Gateway("Gateway QRIS tidak mengembalikan qr_string.".into())
        })?;
        let qr_svg = render_qr_svg(&qr_string)?;

        Ok(CreatePaymentOutput {
            payment,
            qr_string,
            qr_svg,
            reused: false,
        })
    }

    /// Reads the latest payment status strictly from the server database.
    pub async fn get_payment_status(
        &self,
        user_id: Uuid,
        order_code: &str,
    ) -> Result<PaymentStatusOutput, PaymentServiceError> {
        let order = self.require_owned_order(user_id, order_code).await?;
        let payment = self.payments.find_latest_by_order(order.id).await?;
        let order_status = order.parsed_status();
        Ok(PaymentStatusOutput {
            order_code: order.code,
            order_status,
            payment,
        })
    }

    /// Renders a high-resolution PNG of the order's active QRIS payload for single-phone scan.
    pub async fn render_order_qr_png(
        &self,
        user_id: Uuid,
        order_code: &str,
    ) -> Result<(String, Vec<u8>), PaymentServiceError> {
        let order = self.require_owned_order(user_id, order_code).await?;
        let now = Utc::now();
        let payment = self
            .payments
            .find_active_pending_by_order(order.id, now)
            .await?
            .ok_or_else(|| {
                PaymentServiceError::NotFound(
                    "Tidak ada tagihan QRIS aktif yang belum kedaluwarsa untuk pesanan ini.".into(),
                )
            })?;

        let qr_string = payment.qr_string.as_deref().ok_or_else(|| {
            PaymentServiceError::NotFound("Payload QRIS tidak tersedia untuk tagihan ini.".into())
        })?;
        let png = render_qr_png(qr_string)?;
        Ok((order.code, png))
    }

    /// Marks `payments.customer_reported_paid_at = NOW()` + records `audit_logs`.
    ///
    /// **NEVER** modifies `payments.status` or `orders.status` to `PAID`.
    pub async fn report_paid(
        &self,
        user_id: Uuid,
        order_code: &str,
    ) -> Result<PaymentRecord, PaymentServiceError> {
        let order = self.require_owned_order(user_id, order_code).await?;
        let latest = self
            .payments
            .find_latest_by_order(order.id)
            .await?
            .ok_or_else(|| {
                PaymentServiceError::NotFound(
                    "Belum ada tagihan pembayaran untuk pesanan ini.".into(),
                )
            })?;

        let updated = self
            .payments
            .mark_customer_reported_paid(latest.id, user_id)
            .await?
            .ok_or_else(|| PaymentServiceError::NotFound("Pembayaran tidak ditemukan.".into()))?;

        Ok(updated)
    }

    /// Prepares an SSE subscription for `GET /api/v1/payments/{id}/events` (anti-IDOR enforced).
    pub async fn subscribe_payment_events(
        &self,
        user_id: Uuid,
        payment_id: Uuid,
    ) -> Result<PaymentEventsSubscription, PaymentServiceError> {
        let (payment, _order) = self
            .payments
            .find_by_id_for_user(payment_id, user_id)
            .await?
            .ok_or_else(|| PaymentServiceError::NotFound("Pembayaran tidak ditemukan.".into()))?;

        if payment.parsed_status() != PaymentStatus::Pending {
            return Ok(PaymentEventsSubscription::Final(Box::new(payment)));
        }

        let stream = self.events.subscribe_payment_paid(payment_id).await?;
        Ok(PaymentEventsSubscription::Live {
            payment: Box::new(payment),
            stream,
        })
    }
}
