//! Service layer for `orders` & `order_items` (`docs/03-api-contract.md` §2.3).
//!
//! Enforces:
//! - Server-side price calculation (`unit_price` & `total` are never accepted from client payloads;
//!   `OrderRepo::create` snapshots `packages.price` and `packages.cost_price` inside one transaction
//!   using `Rupiah(i64)` checked arithmetic).
//! - Required `Idempotency-Key` header validation.
//! - Support for `hospital_id = None` ("di mana saja dibutuhkan"), `is_anonymous`, and
//!   `recipient_message` (max 280 chars -> `PENDING_MODERATION`, empty -> `NONE`).
//! - Cursor pagination strictly scoped to the authenticated user.
//! - Anti-IDOR lookup returning `NotFound` when an order belongs to another user.

use std::sync::Arc;

use async_trait::async_trait;
use ayobantu_db::{
    CreateOrderOutcome, CreateOrderParams, Cursor, CursorPage, DbError, OrderRecord, OrderRepo,
    OrderWithItems,
};
use ayobantu_domain::MessageModerationStatus;
use thiserror::Error;
use uuid::Uuid;

/// Maximum allowed characters for `recipient_message` (see `docs/02-database-erd.md` §3.8).
pub const MAX_RECIPIENT_MESSAGE_CHARS: usize = 280;

/// Maximum allowed length for `Idempotency-Key` header.
pub const MAX_IDEMPOTENCY_KEY_LEN: usize = 128;

/// Defensive upper bound for single-order quantity.
pub const MAX_ORDER_QTY: i32 = 10_000;

/// Errors returned by `OrderService` operations.
#[derive(Debug, Error)]
pub enum OrderServiceError {
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    IdempotencyConflict(String),
    #[error("database error: {0}")]
    Database(String),
}

impl From<DbError> for OrderServiceError {
    fn from(err: DbError) -> Self {
        match err {
            DbError::InvalidInput(msg) => Self::Validation(msg),
            DbError::NotFound(msg) => Self::NotFound(msg),
            DbError::IdempotencyConflict(msg) => Self::IdempotencyConflict(msg),
            other => Self::Database(other.to_string()),
        }
    }
}

/// Abstract persistence boundary for `orders` (implemented by `OrderRepo` and test doubles).
#[async_trait]
pub trait OrderStore: Send + Sync {
    async fn create(
        &self,
        params: &CreateOrderParams,
    ) -> Result<CreateOrderOutcome, OrderServiceError>;

    async fn list_for_user(
        &self,
        user_id: Uuid,
        limit: Option<i64>,
        cursor: Option<&Cursor>,
    ) -> Result<CursorPage<OrderRecord>, OrderServiceError>;

    async fn find_by_code_for_user(
        &self,
        user_id: Uuid,
        code: &str,
    ) -> Result<Option<OrderWithItems>, OrderServiceError>;
}

#[async_trait]
impl OrderStore for OrderRepo {
    async fn create(
        &self,
        params: &CreateOrderParams,
    ) -> Result<CreateOrderOutcome, OrderServiceError> {
        Ok(OrderRepo::create(self, params).await?)
    }

    async fn list_for_user(
        &self,
        user_id: Uuid,
        limit: Option<i64>,
        cursor: Option<&Cursor>,
    ) -> Result<CursorPage<OrderRecord>, OrderServiceError> {
        Ok(OrderRepo::list_for_user(self, user_id, limit, cursor).await?)
    }

    async fn find_by_code_for_user(
        &self,
        user_id: Uuid,
        code: &str,
    ) -> Result<Option<OrderWithItems>, OrderServiceError> {
        Ok(OrderRepo::find_by_code_for_user(self, user_id, code).await?)
    }
}

/// Input from REST API / Web SSR to create an order.
///
/// Notice there is deliberately NO `unit_price` or `total` field — prices are always
/// computed server-side from `packages.price` in `Rupiah(i64)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateOrderInput {
    pub user_id: Uuid,
    pub package_id: Uuid,
    pub hospital_id: Option<Uuid>,
    pub qty: i32,
    pub is_anonymous: bool,
    pub recipient_message: Option<String>,
    pub idempotency_key: String,
}

fn moderation_status_as_str(status: MessageModerationStatus) -> &'static str {
    match status {
        MessageModerationStatus::None => "NONE",
        MessageModerationStatus::PendingModeration => "PENDING_MODERATION",
        MessageModerationStatus::Approved => "APPROVED",
        MessageModerationStatus::Rejected => "REJECTED",
    }
}

/// Service orchestrating order validation, idempotency, cursor listing, and anti-IDOR lookups.
#[derive(Clone)]
pub struct OrderService {
    orders: Arc<dyn OrderStore>,
}

impl OrderService {
    pub fn new(orders: Arc<dyn OrderStore>) -> Self {
        Self { orders }
    }

    fn parse_cursor(raw: Option<&str>) -> Result<Option<Cursor>, OrderServiceError> {
        match raw.map(str::trim).filter(|s| !s.is_empty()) {
            Some(token) => Ok(Some(Cursor::decode(token)?)),
            None => Ok(None),
        }
    }

    fn normalize_idempotency_key(raw: &str) -> Result<String, OrderServiceError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(OrderServiceError::Validation(
                "Header Idempotency-Key wajib diisi.".into(),
            ));
        }
        if trimmed.len() > MAX_IDEMPOTENCY_KEY_LEN {
            return Err(OrderServiceError::Validation(format!(
                "Header Idempotency-Key maksimal {MAX_IDEMPOTENCY_KEY_LEN} karakter."
            )));
        }
        Ok(trimmed.to_string())
    }

    fn normalize_recipient_message(
        raw: Option<String>,
    ) -> Result<(Option<String>, MessageModerationStatus), OrderServiceError> {
        match raw.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            None => Ok((None, MessageModerationStatus::None)),
            Some(msg) => {
                if msg.chars().count() > MAX_RECIPIENT_MESSAGE_CHARS {
                    return Err(OrderServiceError::Validation(format!(
                        "Pesan penerima maksimal {MAX_RECIPIENT_MESSAGE_CHARS} karakter."
                    )));
                }
                Ok((
                    Some(msg.to_string()),
                    MessageModerationStatus::PendingModeration,
                ))
            }
        }
    }

    /// Validates an order request and delegates transactional creation + server-side pricing
    /// to the repository.
    pub async fn create_order(
        &self,
        input: CreateOrderInput,
    ) -> Result<CreateOrderOutcome, OrderServiceError> {
        let idempotency_key = Self::normalize_idempotency_key(&input.idempotency_key)?;
        if input.qty < 1 {
            return Err(OrderServiceError::Validation(
                "Jumlah paket minimal 1.".into(),
            ));
        }
        if input.qty > MAX_ORDER_QTY {
            return Err(OrderServiceError::Validation(format!(
                "Jumlah paket maksimal {MAX_ORDER_QTY} per pesanan."
            )));
        }

        let (recipient_message, msg_status) =
            Self::normalize_recipient_message(input.recipient_message)?;

        let params = CreateOrderParams {
            user_id: input.user_id,
            package_id: input.package_id,
            hospital_id: input.hospital_id,
            qty: input.qty,
            is_anonymous: input.is_anonymous,
            recipient_message,
            recipient_message_status: moderation_status_as_str(msg_status).to_string(),
            idempotency_key,
        };

        self.orders.create(&params).await
    }

    /// Lists orders owned by `user_id` using opaque cursor pagination.
    pub async fn list_orders_for_user(
        &self,
        user_id: Uuid,
        limit: Option<i64>,
        cursor: Option<&str>,
    ) -> Result<CursorPage<OrderRecord>, OrderServiceError> {
        let decoded = Self::parse_cursor(cursor)?;
        self.orders
            .list_for_user(user_id, limit, decoded.as_ref())
            .await
    }

    /// Anti-IDOR detail fetch: returns `NotFound` if the order does not exist or belongs to another user.
    pub async fn get_order_by_code(
        &self,
        user_id: Uuid,
        code: &str,
    ) -> Result<OrderWithItems, OrderServiceError> {
        let trimmed = code.trim();
        if trimmed.is_empty() {
            return Err(OrderServiceError::NotFound(
                "Pesanan tidak ditemukan.".into(),
            ));
        }
        self.orders
            .find_by_code_for_user(user_id, trimmed)
            .await?
            .ok_or_else(|| OrderServiceError::NotFound("Pesanan tidak ditemukan.".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_recipient_message_sets_moderation_status() {
        let empty = OrderService::normalize_recipient_message(Some("   ".into()));
        assert!(matches!(empty, Ok((None, MessageModerationStatus::None))));

        let valid =
            OrderService::normalize_recipient_message(Some("  Semoga lekas pulih  ".into()));
        assert!(matches!(
            valid,
            Ok((Some(ref s), MessageModerationStatus::PendingModeration)) if s == "Semoga lekas pulih"
        ));

        let too_long = "a".repeat(MAX_RECIPIENT_MESSAGE_CHARS + 1);
        assert!(matches!(
            OrderService::normalize_recipient_message(Some(too_long)),
            Err(OrderServiceError::Validation(_))
        ));
    }

    #[test]
    fn normalize_idempotency_key_rejects_empty_and_oversized() {
        assert!(matches!(
            OrderService::normalize_idempotency_key("   "),
            Err(OrderServiceError::Validation(_))
        ));
        let long_key = "k".repeat(MAX_IDEMPOTENCY_KEY_LEN + 1);
        assert!(matches!(
            OrderService::normalize_idempotency_key(&long_key),
            Err(OrderServiceError::Validation(_))
        ));
        assert_eq!(
            OrderService::normalize_idempotency_key("  req-123  ").ok(),
            Some("req-123".to_string())
        );
    }
}
