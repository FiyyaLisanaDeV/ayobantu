//! SQLx repository for `payments` & `payment_events` (`docs/02-database-erd.md` §3.9–3.10).
//!
//! Supports:
//! - Additive unique-code allocation queries (`uq_payments_pending_amount` + 24-hour cooldown).
//! - Collision detection on PostgreSQL `23505` (`uq_payments_pending_amount`) for bounded retry.
//! - Payment & triage fields (`confirmation_source`, `customer_reported_paid_at`,
//!   `payment_events.{resolved_at, resolved_by, resolution_note}`).

use ayobantu_domain::{OrderStatus, PaymentStatus, Rupiah};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::audit::AuditLogRepo;
use crate::orders::OrderRecord;
use crate::pool::DbError;

/// Exact constraint name for the partial unique index enforcing unique `PENDING` amounts.
pub const UQ_PAYMENTS_PENDING_AMOUNT: &str = "uq_payments_pending_amount";

const PAYMENT_SELECT_COLUMNS: &str = "id, order_id, gateway_ref, method, unique_code, amount, mdr_fee, qr_string, status, confirmation_source, customer_reported_paid_at, rrn, expired_at, paid_at, created_at, updated_at";

const ORDER_SELECT_COLUMNS: &str = "id, code, user_id, package_id, hospital_id, qty, unit_price, total, is_anonymous, recipient_message, recipient_message_status, idempotency_key, status, paid_at, created_at, updated_at";

/// Row representation of `payments` (including additive triage fields from `T2.2`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, FromRow)]
pub struct PaymentRecord {
    pub id: Uuid,
    pub order_id: Uuid,
    pub gateway_ref: String,
    pub method: String,
    pub unique_code: i32,
    pub amount: i64,
    pub mdr_fee: i64,
    pub qr_string: Option<String>,
    pub status: String,
    pub confirmation_source: Option<String>,
    pub customer_reported_paid_at: Option<DateTime<Utc>>,
    pub rrn: Option<String>,
    pub expired_at: DateTime<Utc>,
    pub paid_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl PaymentRecord {
    pub fn parsed_status(&self) -> PaymentStatus {
        match self.status.as_str() {
            "PAID" => PaymentStatus::Paid,
            "EXPIRED" => PaymentStatus::Expired,
            "LATE_REVIEW" => PaymentStatus::LateReview,
            "FAILED" => PaymentStatus::Failed,
            _ => PaymentStatus::Pending,
        }
    }

    pub const fn amount_rupiah(&self) -> Rupiah {
        Rupiah(self.amount)
    }
}

/// Row representation of `payment_events` (including additive triage fields from `T2.2`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, FromRow)]
pub struct PaymentEventRecord {
    pub id: Uuid,
    pub payment_id: Option<Uuid>,
    pub event_key: String,
    pub event_type: String,
    pub payload: Value,
    pub processing_status: String,
    pub resolved_at: Option<DateTime<Utc>>,
    pub resolved_by: Option<Uuid>,
    pub resolution_note: Option<String>,
    pub received_at: DateTime<Utc>,
}

/// Input required to persist a new `PENDING` payment charge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatePaymentInput {
    pub order_id: Uuid,
    pub gateway_ref: String,
    pub method: String,
    pub unique_code: i32,
    pub amount: i64,
    pub mdr_fee: i64,
    pub qr_string: Option<String>,
    pub expired_at: DateTime<Utc>,
}

/// Result of attempting to insert a `PENDING` payment row under `uq_payments_pending_amount`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InsertPendingPaymentOutcome {
    Inserted(Box<PaymentRecord>),
    /// PostgreSQL `23505` unique violation on `uq_payments_pending_amount`.
    AmountCollision,
}

/// How an incoming payment webhook matches a `payments` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebhookMatchKey {
    /// Mode B (`structured_acquirer`): exact lookup on `payments.gateway_ref`.
    GatewayRef(String),
    /// Mode A (`merchant_relay`): exact lookup on `payments.amount` (`order.total + unique_code`).
    ExactAmount(i64),
}

/// Validated, signature-verified webhook event ready for single-transaction DB processing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookProcessRequest {
    pub event_key: String,
    pub event_type: String,
    pub payload: Value,
    pub match_key: WebhookMatchKey,
    pub paid_amount: i64,
    pub paid_at: DateTime<Utc>,
    pub confirmation_source: String,
    pub rrn: Option<String>,
}

/// Outcome of the single-transaction webhook processing pipeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebhookProcessOutcome {
    /// `event_key` already existed in `payment_events`; zero state mutations performed.
    Duplicate { event_key: String },
    /// Normal payment settled (`PENDING -> PAID` on both `payments` & `orders`).
    Paid {
        event_id: Uuid,
        payment_id: Uuid,
        order_id: Uuid,
        order_code: String,
        amount: i64,
        paid_at: DateTime<Utc>,
    },
    /// Payment arrived after expiry (`EXPIRED -> LATE_REVIEW`, order left for manager triage).
    LateReview {
        event_id: Uuid,
        payment_id: Uuid,
        order_id: Uuid,
        order_code: String,
        amount: i64,
    },
    /// `paid_amount != payment.amount`; event & audit recorded, payment/order state unchanged.
    AmountMismatch {
        event_id: Uuid,
        payment_id: Uuid,
        order_id: Uuid,
        expected_amount: i64,
        paid_amount: i64,
    },
    /// No matching `payments` row found; event & audit recorded for manager triage.
    Unmatched { event_id: Uuid, paid_amount: i64 },
    /// Payment was already in a terminal/non-pending state (e.g., already `PAID`).
    Noop {
        event_id: Uuid,
        payment_id: Uuid,
        reason: String,
    },
}

/// Summary of a single overdue `PENDING` payment transitioned to `EXPIRED`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpiredPaymentOutcome {
    pub payment_id: Uuid,
    pub order_id: Uuid,
    pub order_code: String,
    pub amount: i64,
    pub expired_at: DateTime<Utc>,
    pub order_expired: bool,
}

fn pg_unique_constraint_name(err: &sqlx::Error) -> Option<&str> {
    if let sqlx::Error::Database(db_err) = err
        && db_err.code().as_deref() == Some("23505")
    {
        return db_err.constraint();
    }
    None
}

/// SQLx repository for `payments` and `payment_events`.
#[derive(Debug, Clone)]
pub struct PaymentRepo {
    pool: PgPool,
}

impl PaymentRepo {
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub const fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Finds a payment by primary key.
    pub async fn find_by_id(&self, id: Uuid) -> Result<Option<PaymentRecord>, DbError> {
        let sql = format!("SELECT {PAYMENT_SELECT_COLUMNS} FROM payments WHERE id = $1");
        let row = sqlx::query_as::<_, PaymentRecord>(&sql)
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row)
    }

    /// Finds a payment by its unique `gateway_ref`.
    pub async fn find_by_gateway_ref(
        &self,
        gateway_ref: &str,
    ) -> Result<Option<PaymentRecord>, DbError> {
        let sql = format!("SELECT {PAYMENT_SELECT_COLUMNS} FROM payments WHERE gateway_ref = $1");
        let row = sqlx::query_as::<_, PaymentRecord>(&sql)
            .bind(gateway_ref)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row)
    }

    /// Finds the active (unexpired) `PENDING` payment for an order, if any.
    pub async fn find_active_pending_by_order(
        &self,
        order_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<Option<PaymentRecord>, DbError> {
        let sql = format!(
            "SELECT {PAYMENT_SELECT_COLUMNS} \
             FROM payments \
             WHERE order_id = $1 AND status = 'PENDING' AND expired_at > $2 \
             ORDER BY created_at DESC \
             LIMIT 1"
        );
        let row = sqlx::query_as::<_, PaymentRecord>(&sql)
            .bind(order_id)
            .bind(now)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row)
    }

    /// Finds the most recent payment record for an order regardless of status.
    pub async fn find_latest_by_order(
        &self,
        order_id: Uuid,
    ) -> Result<Option<PaymentRecord>, DbError> {
        let sql = format!(
            "SELECT {PAYMENT_SELECT_COLUMNS} \
             FROM payments \
             WHERE order_id = $1 \
             ORDER BY created_at DESC \
             LIMIT 1"
        );
        let row = sqlx::query_as::<_, PaymentRecord>(&sql)
            .bind(order_id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row)
    }

    /// Anti-IDOR lookup: finds a payment only if its parent order belongs to `user_id`.
    pub async fn find_by_id_for_user(
        &self,
        payment_id: Uuid,
        user_id: Uuid,
    ) -> Result<Option<(PaymentRecord, OrderRecord)>, DbError> {
        let sql = format!(
            "SELECT {PAYMENT_SELECT_COLUMNS} \
             FROM payments \
             WHERE id = $1"
        );
        let payment = sqlx::query_as::<_, PaymentRecord>(&sql)
            .bind(payment_id)
            .fetch_optional(&self.pool)
            .await?;
        let Some(payment) = payment else {
            return Ok(None);
        };

        let order_sql = format!(
            "SELECT {ORDER_SELECT_COLUMNS} \
             FROM orders \
             WHERE id = $1 AND user_id = $2"
        );
        let order = sqlx::query_as::<_, OrderRecord>(&order_sql)
            .bind(payment.order_id)
            .bind(user_id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(order.map(|o| (payment, o)))
    }

    /// Records the customer's *"Saya Sudah Bayar, Bantu Cek"* claim in a transaction.
    ///
    /// **CRITICAL GUARDRAIL**: ONLY sets `customer_reported_paid_at = NOW()` and appends an
    /// `audit_logs` record. **NEVER** changes `payments.status` or `orders.status` to `PAID`.
    pub async fn mark_customer_reported_paid(
        &self,
        payment_id: Uuid,
        actor_id: Uuid,
    ) -> Result<Option<PaymentRecord>, DbError> {
        let mut tx = self.pool.begin().await?;

        let lock_sql = format!(
            "SELECT {PAYMENT_SELECT_COLUMNS} \
             FROM payments \
             WHERE id = $1 \
             FOR UPDATE"
        );
        let Some(before) = sqlx::query_as::<_, PaymentRecord>(&lock_sql)
            .bind(payment_id)
            .fetch_optional(&mut *tx)
            .await?
        else {
            tx.rollback().await?;
            return Ok(None);
        };

        let update_sql = format!(
            "UPDATE payments \
             SET customer_reported_paid_at = NOW(), updated_at = NOW() \
             WHERE id = $1 \
             RETURNING {PAYMENT_SELECT_COLUMNS}"
        );
        let after = sqlx::query_as::<_, PaymentRecord>(&update_sql)
            .bind(payment_id)
            .fetch_one(&mut *tx)
            .await?;

        AuditLogRepo::record(
            &mut tx,
            Some(actor_id),
            "PAYMENT_CUSTOMER_REPORTED_PAID",
            "payments",
            payment_id,
            Some(json!({
                "status": before.status,
                "customer_reported_paid_at": before.customer_reported_paid_at,
            })),
            Some(json!({
                "status": after.status,
                "customer_reported_paid_at": after.customer_reported_paid_at,
            })),
        )
        .await?;

        tx.commit().await?;
        Ok(Some(after))
    }

    /// Lists all `amount` values within `[min_amount, max_amount]` that cannot be reused
    /// because they are either currently `PENDING` or created at/after `cooldown_since` (24h).
    pub async fn list_blocked_amounts(
        &self,
        min_amount: i64,
        max_amount: i64,
        cooldown_since: DateTime<Utc>,
    ) -> Result<Vec<i64>, DbError> {
        let rows = sqlx::query_scalar::<_, i64>(
            "SELECT DISTINCT amount \
             FROM payments \
             WHERE amount BETWEEN $1 AND $2 \
               AND (status = 'PENDING' OR created_at >= $3) \
             ORDER BY amount ASC",
        )
        .bind(min_amount)
        .bind(max_amount)
        .bind(cooldown_since)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// Inserts a `PENDING` payment row. Maps PostgreSQL `23505` on `uq_payments_pending_amount`
    /// to [`InsertPendingPaymentOutcome::AmountCollision`] so callers can retry with a fresh code.
    pub async fn insert_pending_payment(
        &self,
        input: &CreatePaymentInput,
    ) -> Result<InsertPendingPaymentOutcome, DbError> {
        if input.amount <= 0 {
            return Err(DbError::InvalidInput(
                "Nominal pembayaran harus lebih besar dari Rp0".into(),
            ));
        }
        if !(0..=999).contains(&input.unique_code) {
            return Err(DbError::InvalidInput(
                "Kode unik pembayaran harus berada pada rentang 0..=999".into(),
            ));
        }
        if input.mdr_fee < 0 {
            return Err(DbError::InvalidInput(
                "Biaya MDR tidak boleh bernilai negatif".into(),
            ));
        }

        let sql = format!(
            "INSERT INTO payments \
                (order_id, gateway_ref, method, unique_code, amount, mdr_fee, qr_string, status, expired_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, 'PENDING', $8) \
             RETURNING {PAYMENT_SELECT_COLUMNS}"
        );

        let result = sqlx::query_as::<_, PaymentRecord>(&sql)
            .bind(input.order_id)
            .bind(&input.gateway_ref)
            .bind(&input.method)
            .bind(input.unique_code)
            .bind(input.amount)
            .bind(input.mdr_fee)
            .bind(&input.qr_string)
            .bind(input.expired_at)
            .fetch_one(&self.pool)
            .await;

        match result {
            Ok(record) => Ok(InsertPendingPaymentOutcome::Inserted(Box::new(record))),
            Err(err) if pg_unique_constraint_name(&err) == Some(UQ_PAYMENTS_PENDING_AMOUNT) => {
                Ok(InsertPendingPaymentOutcome::AmountCollision)
            }
            Err(err) => Err(DbError::Postgres(err)),
        }
    }

    /// Processes a signature-verified QRIS payment webhook inside a single PostgreSQL transaction:
    /// 1. Idempotency guard via `INSERT INTO payment_events ... ON CONFLICT (event_key) DO NOTHING RETURNING id`.
    /// 2. Row locks on `payments` & `orders` via `SELECT ... FOR UPDATE`.
    /// 3. Strict amount equality check (`paid_amount == payment.amount`).
    /// 4. State transition (`PENDING -> PAID` or `EXPIRED -> LATE_REVIEW`) + append-only `audit_logs`.
    pub async fn process_payment_webhook(
        &self,
        req: &WebhookProcessRequest,
    ) -> Result<WebhookProcessOutcome, DbError> {
        let mut tx = self.pool.begin().await?;

        // 1. Atomic idempotency claim on `payment_events(event_key)`.
        let inserted_event_id: Option<Uuid> = sqlx::query_scalar(
            r#"
            INSERT INTO payment_events (payment_id, event_key, event_type, payload, processing_status)
            VALUES (NULL, $1, $2, $3, 'PROCESSED')
            ON CONFLICT (event_key) DO NOTHING
            RETURNING id
            "#,
        )
        .bind(&req.event_key)
        .bind(&req.event_type)
        .bind(&req.payload)
        .fetch_optional(&mut *tx)
        .await?;

        let Some(event_id) = inserted_event_id else {
            tx.commit().await?;
            return Ok(WebhookProcessOutcome::Duplicate {
                event_key: req.event_key.clone(),
            });
        };

        // 2. Locate and lock target `payments` row with `SELECT ... FOR UPDATE`.
        let payment = match &req.match_key {
            WebhookMatchKey::GatewayRef(gateway_ref) => {
                let sql = format!(
                    "SELECT {PAYMENT_SELECT_COLUMNS} FROM payments WHERE gateway_ref = $1 FOR UPDATE"
                );
                sqlx::query_as::<_, PaymentRecord>(&sql)
                    .bind(gateway_ref)
                    .fetch_optional(&mut *tx)
                    .await?
            }
            WebhookMatchKey::ExactAmount(amount) => {
                let pending_sql = format!(
                    "SELECT {PAYMENT_SELECT_COLUMNS} \
                     FROM payments \
                     WHERE amount = $1 AND status = 'PENDING' \
                     ORDER BY created_at DESC \
                     LIMIT 1 \
                     FOR UPDATE"
                );
                let pending = sqlx::query_as::<_, PaymentRecord>(&pending_sql)
                    .bind(*amount)
                    .fetch_optional(&mut *tx)
                    .await?;
                if pending.is_some() {
                    pending
                } else {
                    let expired_sql = format!(
                        "SELECT {PAYMENT_SELECT_COLUMNS} \
                         FROM payments \
                         WHERE amount = $1 AND status = 'EXPIRED' \
                         ORDER BY expired_at DESC \
                         LIMIT 1 \
                         FOR UPDATE"
                    );
                    sqlx::query_as::<_, PaymentRecord>(&expired_sql)
                        .bind(*amount)
                        .fetch_optional(&mut *tx)
                        .await?
                }
            }
        };

        let Some(payment) = payment else {
            sqlx::query("UPDATE payment_events SET processing_status = 'UNMATCHED' WHERE id = $1")
                .bind(event_id)
                .execute(&mut *tx)
                .await?;

            AuditLogRepo::record(
                &mut tx,
                None,
                "PAYMENT_WEBHOOK_UNMATCHED",
                "payment_events",
                event_id,
                None,
                Some(json!({
                    "event_key": req.event_key,
                    "event_type": req.event_type,
                    "paid_amount": req.paid_amount,
                    "confirmation_source": req.confirmation_source,
                    "rrn": req.rrn,
                })),
            )
            .await?;

            tx.commit().await?;
            return Ok(WebhookProcessOutcome::Unmatched {
                event_id,
                paid_amount: req.paid_amount,
            });
        };

        // 3. Lock parent `orders` row with `SELECT ... FOR UPDATE`.
        let order_sql =
            format!("SELECT {ORDER_SELECT_COLUMNS} FROM orders WHERE id = $1 FOR UPDATE");
        let order = sqlx::query_as::<_, OrderRecord>(&order_sql)
            .bind(payment.order_id)
            .fetch_one(&mut *tx)
            .await?;

        // 4. Strict server-side nominal validation: `paid_amount == payment.amount`.
        if req.paid_amount != payment.amount {
            sqlx::query(
                "UPDATE payment_events \
                 SET payment_id = $1, processing_status = 'AMOUNT_MISMATCH' \
                 WHERE id = $2",
            )
            .bind(payment.id)
            .bind(event_id)
            .execute(&mut *tx)
            .await?;

            AuditLogRepo::record(
                &mut tx,
                None,
                "PAYMENT_AMOUNT_MISMATCH",
                "payments",
                payment.id,
                Some(json!({
                    "status": payment.status,
                    "order_status": order.status,
                    "expected_amount": payment.amount,
                })),
                Some(json!({
                    "paid_amount": req.paid_amount,
                    "event_id": event_id,
                    "event_key": req.event_key,
                    "confirmation_source": req.confirmation_source,
                    "rrn": req.rrn,
                })),
            )
            .await?;

            tx.commit().await?;
            return Ok(WebhookProcessOutcome::AmountMismatch {
                event_id,
                payment_id: payment.id,
                order_id: order.id,
                expected_amount: payment.amount,
                paid_amount: req.paid_amount,
            });
        }

        let payment_status = payment.parsed_status();
        let order_status = order.parsed_status();

        // 5a. Normal settlement: `PENDING -> PAID`.
        if payment_status == PaymentStatus::Pending && order_status == OrderStatus::Pending {
            sqlx::query(
                r#"
                UPDATE payments
                SET status = 'PAID',
                    confirmation_source = $2,
                    rrn = COALESCE($3, rrn),
                    paid_at = $4,
                    updated_at = NOW()
                WHERE id = $1
                "#,
            )
            .bind(payment.id)
            .bind(&req.confirmation_source)
            .bind(&req.rrn)
            .bind(req.paid_at)
            .execute(&mut *tx)
            .await?;

            sqlx::query(
                r#"
                UPDATE orders
                SET status = 'PAID',
                    paid_at = $2,
                    updated_at = NOW()
                WHERE id = $1
                "#,
            )
            .bind(order.id)
            .bind(req.paid_at)
            .execute(&mut *tx)
            .await?;

            sqlx::query(
                "UPDATE payment_events \
                 SET payment_id = $1, processing_status = 'PROCESSED' \
                 WHERE id = $2",
            )
            .bind(payment.id)
            .bind(event_id)
            .execute(&mut *tx)
            .await?;

            AuditLogRepo::record(
                &mut tx,
                None,
                "PAYMENT_PAID",
                "payments",
                payment.id,
                Some(json!({
                    "status": payment.status,
                    "order_status": order.status,
                })),
                Some(json!({
                    "status": "PAID",
                    "order_status": "PAID",
                    "order_id": order.id,
                    "order_code": order.code,
                    "amount": payment.amount,
                    "confirmation_source": req.confirmation_source,
                    "paid_at": req.paid_at,
                    "rrn": req.rrn,
                    "event_id": event_id,
                    "event_key": req.event_key,
                })),
            )
            .await?;

            tx.commit().await?;
            return Ok(WebhookProcessOutcome::Paid {
                event_id,
                payment_id: payment.id,
                order_id: order.id,
                order_code: order.code,
                amount: payment.amount,
                paid_at: req.paid_at,
            });
        }

        // 5b. Late payment after expiry: `EXPIRED -> LATE_REVIEW` (never drop funds or auto-allocate).
        if payment_status == PaymentStatus::Expired || order_status == OrderStatus::Expired {
            sqlx::query(
                r#"
                UPDATE payments
                SET status = 'LATE_REVIEW',
                    confirmation_source = $2,
                    rrn = COALESCE($3, rrn),
                    paid_at = COALESCE(paid_at, $4),
                    updated_at = NOW()
                WHERE id = $1
                "#,
            )
            .bind(payment.id)
            .bind(&req.confirmation_source)
            .bind(&req.rrn)
            .bind(req.paid_at)
            .execute(&mut *tx)
            .await?;

            sqlx::query(
                "UPDATE payment_events \
                 SET payment_id = $1, processing_status = 'LATE_REVIEW' \
                 WHERE id = $2",
            )
            .bind(payment.id)
            .bind(event_id)
            .execute(&mut *tx)
            .await?;

            AuditLogRepo::record(
                &mut tx,
                None,
                "PAYMENT_LATE_REVIEW",
                "payments",
                payment.id,
                Some(json!({
                    "status": payment.status,
                    "order_status": order.status,
                })),
                Some(json!({
                    "status": "LATE_REVIEW",
                    "order_status": order.status,
                    "order_id": order.id,
                    "order_code": order.code,
                    "amount": payment.amount,
                    "confirmation_source": req.confirmation_source,
                    "paid_at": req.paid_at,
                    "rrn": req.rrn,
                    "event_id": event_id,
                    "event_key": req.event_key,
                })),
            )
            .await?;

            tx.commit().await?;
            return Ok(WebhookProcessOutcome::LateReview {
                event_id,
                payment_id: payment.id,
                order_id: order.id,
                order_code: order.code,
                amount: payment.amount,
            });
        }

        // 5c. Already settled (`PAID`, `LATE_REVIEW`, or `FAILED`): record event without mutating state.
        sqlx::query(
            "UPDATE payment_events \
             SET payment_id = $1, processing_status = 'DUPLICATE' \
             WHERE id = $2",
        )
        .bind(payment.id)
        .bind(event_id)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(WebhookProcessOutcome::Noop {
            event_id,
            payment_id: payment.id,
            reason: format!(
                "Pembayaran sudah berstatus {} (pesanan {})",
                payment.status, order.status
            ),
        })
    }

    /// Transactionally transitions overdue `PENDING` payments (and their `PENDING` orders)
    /// to `EXPIRED` using `SELECT ... FOR UPDATE SKIP LOCKED`, recording append-only `audit_logs`.
    pub async fn expire_overdue_pending_payments(
        &self,
        now: DateTime<Utc>,
        limit: i64,
    ) -> Result<Vec<ExpiredPaymentOutcome>, DbError> {
        let clamped_limit = limit.clamp(1, 500);
        let mut tx = self.pool.begin().await?;

        let sql = format!(
            "SELECT {PAYMENT_SELECT_COLUMNS} \
             FROM payments \
             WHERE status = 'PENDING' AND expired_at <= $1 \
             ORDER BY expired_at ASC \
             LIMIT $2 \
             FOR UPDATE SKIP LOCKED"
        );
        let overdue = sqlx::query_as::<_, PaymentRecord>(&sql)
            .bind(now)
            .bind(clamped_limit)
            .fetch_all(&mut *tx)
            .await?;

        let mut outcomes = Vec::with_capacity(overdue.len());

        for payment in overdue {
            let order_sql =
                format!("SELECT {ORDER_SELECT_COLUMNS} FROM orders WHERE id = $1 FOR UPDATE");
            let order = sqlx::query_as::<_, OrderRecord>(&order_sql)
                .bind(payment.order_id)
                .fetch_one(&mut *tx)
                .await?;

            sqlx::query(
                r#"
                UPDATE payments
                SET status = 'EXPIRED',
                    updated_at = NOW()
                WHERE id = $1 AND status = 'PENDING'
                "#,
            )
            .bind(payment.id)
            .execute(&mut *tx)
            .await?;

            let mut order_expired = false;
            if order.parsed_status() == OrderStatus::Pending {
                let updated = sqlx::query(
                    r#"
                    UPDATE orders
                    SET status = 'EXPIRED',
                        updated_at = NOW()
                    WHERE id = $1 AND status = 'PENDING'
                    "#,
                )
                .bind(order.id)
                .execute(&mut *tx)
                .await?;
                order_expired = updated.rows_affected() > 0;
            }

            let next_order_status = if order_expired {
                "EXPIRED"
            } else {
                order.status.as_str()
            };

            AuditLogRepo::record(
                &mut tx,
                None,
                "PAYMENT_EXPIRED",
                "payments",
                payment.id,
                Some(json!({
                    "status": payment.status,
                    "order_status": order.status,
                    "expired_at": payment.expired_at,
                })),
                Some(json!({
                    "status": "EXPIRED",
                    "order_status": next_order_status,
                    "order_id": order.id,
                    "order_code": order.code,
                    "amount": payment.amount,
                    "expired_by_worker_at": now,
                })),
            )
            .await?;

            outcomes.push(ExpiredPaymentOutcome {
                payment_id: payment.id,
                order_id: order.id,
                order_code: order.code,
                amount: payment.amount,
                expired_at: payment.expired_at,
                order_expired,
            });
        }

        tx.commit().await?;
        Ok(outcomes)
    }

    /// Lists `PENDING` payments and recently `EXPIRED` payments (`expired_at >= expired_since`)
    /// eligible for gateway reconciliation.
    pub async fn list_payments_for_reconciliation(
        &self,
        expired_since: DateTime<Utc>,
        limit: i64,
    ) -> Result<Vec<PaymentRecord>, DbError> {
        let clamped_limit = limit.clamp(1, 500);
        let sql = format!(
            "SELECT {PAYMENT_SELECT_COLUMNS} \
             FROM payments \
             WHERE status = 'PENDING' \
                OR (status = 'EXPIRED' AND expired_at >= $1) \
             ORDER BY updated_at ASC, created_at ASC \
             LIMIT $2"
        );
        let rows = sqlx::query_as::<_, PaymentRecord>(&sql)
            .bind(expired_since)
            .bind(clamped_limit)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRIAGE_MIGRATION_SQL: &str =
        include_str!("../migrations/20270102000001_payment_triage_fields.sql");

    #[test]
    fn triage_migration_defines_expected_columns_constraints_and_partial_indexes() {
        for required in [
            "ALTER TABLE payments",
            "ADD COLUMN confirmation_source TEXT",
            "CHECK (confirmation_source IN ('AUTO_RELAY', 'AUTO_WEBHOOK', 'AUTO_RECONCILE', 'MANUAL_MANAGER'))",
            "ADD COLUMN customer_reported_paid_at TIMESTAMPTZ",
            "ALTER TABLE payment_events",
            "ADD COLUMN resolved_at TIMESTAMPTZ",
            "ADD COLUMN resolved_by UUID REFERENCES users(id)",
            "ADD COLUMN resolution_note TEXT",
            "CREATE INDEX idx_payments_customer_reported_triage",
            "WHERE customer_reported_paid_at IS NOT NULL AND status <> 'PAID'",
            "CREATE INDEX idx_payments_late_review_triage",
            "WHERE status = 'LATE_REVIEW'",
            "CREATE INDEX idx_payment_events_unresolved_triage",
            "WHERE resolved_at IS NULL",
            "AND processing_status IN ('UNMATCHED', 'AMOUNT_MISMATCH', 'LATE_REVIEW')",
        ] {
            assert!(
                TRIAGE_MIGRATION_SQL.contains(required),
                "missing required SQL fragment in triage migration: {required}"
            );
        }
    }

    #[test]
    fn triage_migration_contains_no_forbidden_anti_pub_words() {
        let lower = TRIAGE_MIGRATION_SQL.to_lowercase();
        for forbidden in [
            concat!("don", "asi"),
            concat!("sum", "bangan"),
            concat!("berdon", "asi"),
            concat!("nominal ", "bebas"),
        ] {
            assert!(
                !lower.contains(forbidden),
                "forbidden anti-PUB word in triage migration: {forbidden}"
            );
        }
    }

    #[tokio::test]
    async fn payments_triage_and_pending_amount_collision_when_postgres_configured() {
        let Ok(database_url) = std::env::var("DATABASE_URL") else {
            return;
        };
        let Ok(pool) = PgPool::connect(&database_url).await else {
            return;
        };
        if crate::run_migrations(&pool).await.is_err() {
            return;
        }
        let _ = crate::seed_dev_data(&pool).await;

        let user_id: Option<Uuid> = sqlx::query_scalar("SELECT id FROM users LIMIT 1")
            .fetch_optional(&pool)
            .await
            .ok()
            .flatten();
        let pkg_id: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM packages WHERE is_active = TRUE LIMIT 1")
                .fetch_optional(&pool)
                .await
                .ok()
                .flatten();
        let (Some(user_id), Some(pkg_id)) = (user_id, pkg_id) else {
            return;
        };

        let order_repo = crate::OrderRepo::new(pool.clone());
        let order_res = order_repo
            .create(&crate::CreateOrderParams {
                user_id,
                package_id: pkg_id,
                hospital_id: None,
                qty: 2,
                is_anonymous: false,
                recipient_message: None,
                recipient_message_status: "NONE".into(),
                idempotency_key: format!("pay-test-{}", Uuid::new_v4()),
            })
            .await;
        let Ok(crate::CreateOrderOutcome::Created(order_with_items)) = order_res else {
            return;
        };

        let pay_repo = PaymentRepo::new(pool.clone());
        let now = Utc::now();
        let unique_test_amount = 60_000 + i64::from((Uuid::new_v4().as_bytes()[0] % 200) + 1);
        let input1 = CreatePaymentInput {
            order_id: order_with_items.order.id,
            gateway_ref: format!("TEST-GW-1-{}", Uuid::new_v4().simple()),
            method: "QRIS".into(),
            unique_code: i32::try_from(unique_test_amount - 60_000).unwrap_or(1),
            amount: unique_test_amount,
            mdr_fee: 0,
            qr_string: Some("000201".into()),
            expired_at: now + chrono::Duration::minutes(15),
        };
        let first = pay_repo.insert_pending_payment(&input1).await;
        assert!(matches!(
            first,
            Ok(InsertPendingPaymentOutcome::Inserted(_))
        ));

        // Second PENDING insert with the exact same amount must collide on uq_payments_pending_amount (23505).
        let mut input2 = input1;
        input2.gateway_ref = format!("TEST-GW-2-{}", Uuid::new_v4().simple());
        let second = pay_repo.insert_pending_payment(&input2).await;
        assert!(matches!(
            second,
            Ok(InsertPendingPaymentOutcome::AmountCollision)
        ));

        let blocked = pay_repo
            .list_blocked_amounts(60_001, 60_999, now - chrono::Duration::hours(24))
            .await
            .unwrap_or_default();
        assert!(blocked.contains(&unique_test_amount));
    }
}
