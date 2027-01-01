//! SQLx repository for `payments` & `payment_events` (`docs/02-database-erd.md` §3.9–3.10).
//!
//! Supports:
//! - Additive unique-code allocation queries (`uq_payments_pending_amount` + 24-hour cooldown).
//! - Collision detection on PostgreSQL `23505` (`uq_payments_pending_amount`) for bounded retry.
//! - Payment & triage fields (`confirmation_source`, `customer_reported_paid_at`,
//!   `payment_events.{resolved_at, resolved_by, resolution_note}`).

use ayobantu_domain::{PaymentStatus, Rupiah};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::pool::DbError;

/// Exact constraint name for the partial unique index enforcing unique `PENDING` amounts.
pub const UQ_PAYMENTS_PENDING_AMOUNT: &str = "uq_payments_pending_amount";

const PAYMENT_SELECT_COLUMNS: &str = "id, order_id, gateway_ref, method, unique_code, amount, mdr_fee, qr_string, status, confirmation_source, customer_reported_paid_at, rrn, expired_at, paid_at, created_at, updated_at";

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
        for forbidden in ["donasi", "sumbangan", "berdonasi", "nominal bebas"] {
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
