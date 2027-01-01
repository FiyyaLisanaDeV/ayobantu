//! SQLx repository for `orders` & `order_items` (`docs/02-database-erd.md` §3.8 & §3.18).
//!
//! Enforces:
//! - Atomic transaction inserting `orders` + `order_items` (including `unit_cost_price` snapshot
//!   from `packages.cost_price`).
//! - Server-side price calculation (`Rupiah(i64)` checked arithmetic).
//! - Unique order code generation (`AB-YYMMDD-XXXXXX`) with collision retry.
//! - Per-user idempotency via `UNIQUE (user_id, idempotency_key)`:
//!   - same payload -> return existing order (`CreateOrderOutcome::Existing`)
//!   - different payload -> `DbError::IdempotencyConflict`
//! - Cursor pagination scoped strictly to `user_id`.
//! - Anti-IDOR detail lookup (`WHERE user_id = $1 AND code = $2`).
//! - Append-only audit log entry (`ORDER_CREATED`) inside the same transaction.

use ayobantu_domain::{MessageModerationStatus, OrderStatus, Rupiah, wita_date};
use chrono::{DateTime, Datelike, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::audit::AuditLogRepo;
use crate::pagination::{Cursor, CursorPage, clamp_limit};
use crate::pool::DbError;

const ORDER_CODE_ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const MAX_CODE_GEN_ATTEMPTS: usize = 5;

/// Row representation of `orders`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, FromRow)]
pub struct OrderRecord {
    pub id: Uuid,
    pub code: String,
    pub user_id: Uuid,
    pub package_id: Uuid,
    pub hospital_id: Option<Uuid>,
    pub qty: i32,
    pub unit_price: i64,
    pub total: i64,
    pub is_anonymous: bool,
    pub recipient_message: Option<String>,
    pub recipient_message_status: String,
    pub idempotency_key: String,
    pub status: String,
    pub paid_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl OrderRecord {
    pub fn parsed_status(&self) -> OrderStatus {
        match self.status.as_str() {
            "PAID" => OrderStatus::Paid,
            "ALLOCATED" => OrderStatus::Allocated,
            "DELIVERED" => OrderStatus::Delivered,
            "EXPIRED" => OrderStatus::Expired,
            "REFUNDED" => OrderStatus::Refunded,
            _ => OrderStatus::Pending,
        }
    }

    pub fn parsed_message_status(&self) -> MessageModerationStatus {
        match self.recipient_message_status.as_str() {
            "PENDING_MODERATION" => MessageModerationStatus::PendingModeration,
            "APPROVED" => MessageModerationStatus::Approved,
            "REJECTED" => MessageModerationStatus::Rejected,
            _ => MessageModerationStatus::None,
        }
    }
}

/// Row representation of `order_items`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, FromRow)]
pub struct OrderItemRecord {
    pub id: Uuid,
    pub order_id: Uuid,
    pub package_id: Option<Uuid>,
    pub item_name: String,
    pub qty: i32,
    pub unit_price: i64,
    pub unit_cost_price: i64,
    pub subtotal: i64,
    pub created_at: DateTime<Utc>,
}

/// Order header joined with its line items.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderWithItems {
    pub order: OrderRecord,
    pub items: Vec<OrderItemRecord>,
}

/// Validated parameters passed from the service layer into `OrderRepo::create`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateOrderParams {
    pub user_id: Uuid,
    pub package_id: Uuid,
    pub hospital_id: Option<Uuid>,
    pub qty: i32,
    pub is_anonymous: bool,
    pub recipient_message: Option<String>,
    pub recipient_message_status: String,
    pub idempotency_key: String,
}

/// Outcome of `OrderRepo::create`, distinguishing fresh inserts (`201`) from idempotent replays (`200`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateOrderOutcome {
    Created(OrderWithItems),
    Existing(OrderWithItems),
}

#[derive(Debug, FromRow)]
struct PackageSnapshotRow {
    id: Uuid,
    name: String,
    price: i64,
    cost_price: i64,
    is_active: bool,
}

/// Generates a unique-style order code matching `AB-YYMMDD-XXXXXX` using WITA date and CSPRNG bytes.
pub fn generate_order_code(now: DateTime<Utc>) -> String {
    let date = wita_date(now);
    let yy = date.year().rem_euclid(100);
    let mm = date.month();
    let dd = date.day();

    let raw = Uuid::new_v4();
    let bytes = raw.as_bytes();
    let mut suffix = String::with_capacity(6);
    for byte in bytes.iter().take(6) {
        let idx = usize::from(*byte) % ORDER_CODE_ALPHABET.len();
        suffix.push(char::from(ORDER_CODE_ALPHABET[idx]));
    }

    format!("AB-{yy:02}{mm:02}{dd:02}-{suffix}")
}

/// Returns `true` when an existing order matches the caller's request payload for idempotency checks.
pub fn order_matches_params(existing: &OrderRecord, params: &CreateOrderParams) -> bool {
    existing.package_id == params.package_id
        && existing.hospital_id == params.hospital_id
        && existing.qty == params.qty
        && existing.is_anonymous == params.is_anonymous
        && existing.recipient_message == params.recipient_message
}

fn pg_unique_constraint_name(err: &sqlx::Error) -> Option<&str> {
    if let sqlx::Error::Database(db_err) = err
        && db_err.code().as_deref() == Some("23505")
    {
        return db_err.constraint();
    }
    None
}

/// SQLx repository for `orders` and `order_items`.
#[derive(Debug, Clone)]
pub struct OrderRepo {
    pool: PgPool,
}

impl OrderRepo {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Creates an order and its `order_items` snapshot inside one PostgreSQL transaction.
    ///
    /// Replays with the same `(user_id, idempotency_key)` and matching payload return
    /// `CreateOrderOutcome::Existing`; differing payloads return `DbError::IdempotencyConflict`.
    pub async fn create(&self, params: &CreateOrderParams) -> Result<CreateOrderOutcome, DbError> {
        let mut tx = self.pool.begin().await?;

        if let Some(existing) =
            Self::find_by_idempotency_tx(&mut tx, params.user_id, params.idempotency_key.as_str())
                .await?
        {
            if order_matches_params(&existing, params) {
                let items = Self::fetch_items_tx(&mut tx, existing.id).await?;
                tx.rollback().await?;
                return Ok(CreateOrderOutcome::Existing(OrderWithItems {
                    order: existing,
                    items,
                }));
            }
            tx.rollback().await?;
            return Err(DbError::IdempotencyConflict(
                "Idempotency-Key sudah digunakan dengan data pesanan berbeda.".into(),
            ));
        }

        let pkg = sqlx::query_as::<_, PackageSnapshotRow>(
            r#"
            SELECT id, name, price, cost_price, is_active
            FROM packages
            WHERE id = $1
            "#,
        )
        .bind(params.package_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| DbError::NotFound("Paket tidak ditemukan.".into()))?;

        if !pkg.is_active {
            tx.rollback().await?;
            return Err(DbError::InvalidInput("Paket sedang tidak aktif.".into()));
        }

        if let Some(hospital_id) = params.hospital_id {
            let active_hospital: Option<bool> = sqlx::query_scalar(
                r#"
                SELECT is_active
                FROM hospitals
                WHERE id = $1
                "#,
            )
            .bind(hospital_id)
            .fetch_optional(&mut *tx)
            .await?;

            match active_hospital {
                Some(true) => {}
                Some(false) => {
                    tx.rollback().await?;
                    return Err(DbError::InvalidInput(
                        "Rumah sakit tujuan sedang tidak aktif.".into(),
                    ));
                }
                None => {
                    tx.rollback().await?;
                    return Err(DbError::NotFound(
                        "Rumah sakit tujuan tidak ditemukan.".into(),
                    ));
                }
            }
        }

        let unit_price = Rupiah::new(pkg.price);
        let unit_cost_price = Rupiah::new(pkg.cost_price);
        if !unit_price.is_positive() {
            tx.rollback().await?;
            return Err(DbError::InvalidInput("Harga paket tidak valid.".into()));
        }
        let total = unit_price
            .checked_mul(i64::from(params.qty))
            .ok_or_else(|| DbError::InvalidInput("Total pesanan melebihi batas.".into()))?;

        let mut inserted_order: Option<OrderRecord> = None;
        for _ in 0..MAX_CODE_GEN_ATTEMPTS {
            let code = generate_order_code(Utc::now());
            sqlx::query("SAVEPOINT sp_order_insert")
                .execute(&mut *tx)
                .await?;

            let res = sqlx::query_as::<_, OrderRecord>(
                r#"
                INSERT INTO orders (
                    code,
                    user_id,
                    package_id,
                    hospital_id,
                    qty,
                    unit_price,
                    total,
                    is_anonymous,
                    recipient_message,
                    recipient_message_status,
                    idempotency_key,
                    status
                )
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, 'PENDING')
                RETURNING
                    id, code, user_id, package_id, hospital_id, qty, unit_price, total,
                    is_anonymous, recipient_message, recipient_message_status,
                    idempotency_key, status, paid_at, created_at, updated_at
                "#,
            )
            .bind(&code)
            .bind(params.user_id)
            .bind(pkg.id)
            .bind(params.hospital_id)
            .bind(params.qty)
            .bind(unit_price.value())
            .bind(total.value())
            .bind(params.is_anonymous)
            .bind(params.recipient_message.as_deref())
            .bind(&params.recipient_message_status)
            .bind(&params.idempotency_key)
            .fetch_one(&mut *tx)
            .await;

            match res {
                Ok(order) => {
                    sqlx::query("RELEASE SAVEPOINT sp_order_insert")
                        .execute(&mut *tx)
                        .await?;
                    inserted_order = Some(order);
                    break;
                }
                Err(err) => {
                    let constraint = pg_unique_constraint_name(&err).map(str::to_string);
                    sqlx::query("ROLLBACK TO SAVEPOINT sp_order_insert")
                        .execute(&mut *tx)
                        .await?;
                    sqlx::query("RELEASE SAVEPOINT sp_order_insert")
                        .execute(&mut *tx)
                        .await?;

                    if let Some(name) = constraint {
                        if name.contains("code") {
                            continue;
                        }
                        if name.contains("idempotency_key") {
                            if let Some(existing) = Self::find_by_idempotency_tx(
                                &mut tx,
                                params.user_id,
                                &params.idempotency_key,
                            )
                            .await?
                            {
                                if order_matches_params(&existing, params) {
                                    let items = Self::fetch_items_tx(&mut tx, existing.id).await?;
                                    tx.rollback().await?;
                                    return Ok(CreateOrderOutcome::Existing(OrderWithItems {
                                        order: existing,
                                        items,
                                    }));
                                }
                                tx.rollback().await?;
                                return Err(DbError::IdempotencyConflict(
                                    "Idempotency-Key sudah digunakan dengan data pesanan berbeda."
                                        .into(),
                                ));
                            }
                        }
                    }
                    tx.rollback().await?;
                    return Err(DbError::Postgres(err));
                }
            }
        }

        let order = inserted_order.ok_or_else(|| {
            DbError::InvalidInput("Gagal membuat kode pesanan unik. Silakan coba kembali.".into())
        })?;

        let item = sqlx::query_as::<_, OrderItemRecord>(
            r#"
            INSERT INTO order_items (
                order_id,
                package_id,
                item_name,
                qty,
                unit_price,
                unit_cost_price,
                subtotal
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7)
            RETURNING
                id, order_id, package_id, item_name, qty,
                unit_price, unit_cost_price, subtotal, created_at
            "#,
        )
        .bind(order.id)
        .bind(pkg.id)
        .bind(&pkg.name)
        .bind(params.qty)
        .bind(unit_price.value())
        .bind(unit_cost_price.value())
        .bind(total.value())
        .fetch_one(&mut *tx)
        .await?;

        let after_json = serde_json::to_value(&order).ok();
        AuditLogRepo::record(
            &mut tx,
            Some(params.user_id),
            "ORDER_CREATED",
            "orders",
            order.id,
            None,
            after_json,
        )
        .await?;

        tx.commit().await?;
        Ok(CreateOrderOutcome::Created(OrderWithItems {
            order,
            items: vec![item],
        }))
    }

    /// Lists orders owned by `user_id` ordered by `(created_at DESC, id DESC)` using cursor pagination.
    pub async fn list_for_user(
        &self,
        user_id: Uuid,
        limit: Option<i64>,
        cursor: Option<&Cursor>,
    ) -> Result<CursorPage<OrderRecord>, DbError> {
        let bounded = clamp_limit(limit);
        let fetch_limit = bounded.saturating_add(1);
        let rows = match cursor {
            Some(c) => {
                sqlx::query_as::<_, OrderRecord>(
                    r#"
                    SELECT
                        id, code, user_id, package_id, hospital_id, qty, unit_price, total,
                        is_anonymous, recipient_message, recipient_message_status,
                        idempotency_key, status, paid_at, created_at, updated_at
                    FROM orders
                    WHERE user_id = $1
                      AND (created_at, id) < ($2, $3)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $4
                    "#,
                )
                .bind(user_id)
                .bind(c.created_at)
                .bind(c.id)
                .bind(fetch_limit)
                .fetch_all(&self.pool)
                .await?
            }
            None => {
                sqlx::query_as::<_, OrderRecord>(
                    r#"
                    SELECT
                        id, code, user_id, package_id, hospital_id, qty, unit_price, total,
                        is_anonymous, recipient_message, recipient_message_status,
                        idempotency_key, status, paid_at, created_at, updated_at
                    FROM orders
                    WHERE user_id = $1
                    ORDER BY created_at DESC, id DESC
                    LIMIT $2
                    "#,
                )
                .bind(user_id)
                .bind(fetch_limit)
                .fetch_all(&self.pool)
                .await?
            }
        };

        CursorPage::from_rows(rows, bounded, |o| Cursor::new(o.created_at, o.id))
    }

    /// Anti-IDOR lookup: returns an order with its line items only if it belongs to `user_id`.
    pub async fn find_by_code_for_user(
        &self,
        user_id: Uuid,
        code: &str,
    ) -> Result<Option<OrderWithItems>, DbError> {
        let order = sqlx::query_as::<_, OrderRecord>(
            r#"
            SELECT
                id, code, user_id, package_id, hospital_id, qty, unit_price, total,
                is_anonymous, recipient_message, recipient_message_status,
                idempotency_key, status, paid_at, created_at, updated_at
            FROM orders
            WHERE user_id = $1 AND code = $2
            "#,
        )
        .bind(user_id)
        .bind(code.trim())
        .fetch_optional(&self.pool)
        .await?;

        let Some(order) = order else {
            return Ok(None);
        };

        let items = sqlx::query_as::<_, OrderItemRecord>(
            r#"
            SELECT
                id, order_id, package_id, item_name, qty,
                unit_price, unit_cost_price, subtotal, created_at
            FROM order_items
            WHERE order_id = $1
            ORDER BY created_at ASC, id ASC
            "#,
        )
        .bind(order.id)
        .fetch_all(&self.pool)
        .await?;

        Ok(Some(OrderWithItems { order, items }))
    }

    async fn find_by_idempotency_tx(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        user_id: Uuid,
        idempotency_key: &str,
    ) -> Result<Option<OrderRecord>, DbError> {
        let row = sqlx::query_as::<_, OrderRecord>(
            r#"
            SELECT
                id, code, user_id, package_id, hospital_id, qty, unit_price, total,
                is_anonymous, recipient_message, recipient_message_status,
                idempotency_key, status, paid_at, created_at, updated_at
            FROM orders
            WHERE user_id = $1 AND idempotency_key = $2
            "#,
        )
        .bind(user_id)
        .bind(idempotency_key)
        .fetch_optional(&mut **tx)
        .await?;
        Ok(row)
    }

    async fn fetch_items_tx(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        order_id: Uuid,
    ) -> Result<Vec<OrderItemRecord>, DbError> {
        let rows = sqlx::query_as::<_, OrderItemRecord>(
            r#"
            SELECT
                id, order_id, package_id, item_name, qty,
                unit_price, unit_cost_price, subtotal, created_at
            FROM order_items
            WHERE order_id = $1
            ORDER BY created_at ASC, id ASC
            "#,
        )
        .bind(order_id)
        .fetch_all(&mut **tx)
        .await?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn generate_order_code_matches_ab_yymmdd_format() {
        let dt = Utc
            .with_ymd_and_hms(2027, 1, 1, 20, 0, 0)
            .single()
            .unwrap_or_else(Utc::now);
        // 2027-01-01 20:00 UTC == 2027-01-02 04:00 WITA
        let code = generate_order_code(dt);
        assert_eq!(code.len(), 16);
        assert!(code.starts_with("AB-270102-"));
        assert!(code[10..].bytes().all(|b| ORDER_CODE_ALPHABET.contains(&b)));
    }

    #[test]
    fn order_matches_params_checks_all_payload_fields() {
        let user_id = Uuid::new_v4();
        let pkg_id = Uuid::new_v4();
        let now = Utc::now();
        let params = CreateOrderParams {
            user_id,
            package_id: pkg_id,
            hospital_id: None,
            qty: 2,
            is_anonymous: false,
            recipient_message: Some("Semoga lekas sehat".into()),
            recipient_message_status: "PENDING_MODERATION".into(),
            idempotency_key: "key-1".into(),
        };
        let order = OrderRecord {
            id: Uuid::new_v4(),
            code: "AB-270102-ABC123".into(),
            user_id,
            package_id: pkg_id,
            hospital_id: None,
            qty: 2,
            unit_price: 30_000,
            total: 60_000,
            is_anonymous: false,
            recipient_message: Some("Semoga lekas sehat".into()),
            recipient_message_status: "PENDING_MODERATION".into(),
            idempotency_key: "key-1".into(),
            status: "PENDING".into(),
            paid_at: None,
            created_at: now,
            updated_at: now,
        };
        assert!(order_matches_params(&order, &params));

        let mut diff_qty = params.clone();
        diff_qty.qty = 3;
        assert!(!order_matches_params(&order, &diff_qty));

        let mut diff_msg = params;
        diff_msg.recipient_message = Some("Beda pesan".into());
        assert!(!order_matches_params(&order, &diff_msg));
    }

    #[tokio::test]
    async fn orders_create_idempotency_and_anti_idor_when_postgres_configured() {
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

        let user_a: Option<Uuid> = sqlx::query_scalar("SELECT id FROM users LIMIT 1")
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
        let (Some(user_a), Some(pkg_id)) = (user_a, pkg_id) else {
            return;
        };

        let repo = OrderRepo::new(pool.clone());
        let idem = format!("test-{}", Uuid::new_v4());
        let params = CreateOrderParams {
            user_id: user_a,
            package_id: pkg_id,
            hospital_id: None,
            qty: 2,
            is_anonymous: true,
            recipient_message: Some("Tetap semangat".into()),
            recipient_message_status: "PENDING_MODERATION".into(),
            idempotency_key: idem.clone(),
        };

        let first = repo.create(&params).await;
        assert!(matches!(first, Ok(CreateOrderOutcome::Created(_))));
        let Ok(CreateOrderOutcome::Created(created)) = first else {
            return;
        };
        assert_eq!(created.items.len(), 1);
        assert_eq!(created.order.total, created.order.unit_price * 2);

        let replay = repo.create(&params).await;
        assert!(matches!(replay, Ok(CreateOrderOutcome::Existing(_))));

        let mut conflict_params = params;
        conflict_params.qty = 5;
        assert!(matches!(
            repo.create(&conflict_params).await,
            Err(DbError::IdempotencyConflict(_))
        ));

        let other_user = Uuid::new_v4();
        let cross_read = repo
            .find_by_code_for_user(other_user, &created.order.code)
            .await;
        assert!(matches!(cross_read, Ok(None)));

        let audits = AuditLogRepo::list_for_entity(&pool, "orders", created.order.id, 10)
            .await
            .unwrap_or_default();
        assert_eq!(audits.len(), 1);
    }
}
