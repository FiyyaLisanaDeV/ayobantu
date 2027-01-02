//! REST API handlers for customer `orders` (`docs/03-api-contract.md` §2.3).
//!
//! - `POST /api/v1/orders`: Authenticated (`AuthUser`), requires `Idempotency-Key` header,
//!   enforces per-user rate limit, computes `unit_price` & `total` strictly on the server
//!   in `Rupiah(i64)`. Returns `201 Created` on new order or `200 OK` on idempotent replay,
//!   and `409 IDEMPOTENCY_CONFLICT` when reused with a different payload.
//! - `GET /api/v1/orders`: Authenticated (`AuthUser`), cursor-paginated listing strictly
//!   scoped to the caller.
//! - `GET /api/v1/orders/{code}`: Authenticated (`AuthUser`), anti-IDOR detail lookup
//!   returning `404 NOT_FOUND` when missing or owned by another user.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use ayobantu_domain::{
    ApiErrorCode, ApiErrorResponse, MessageModerationStatus, OrderStatus, Rupiah,
};
use ayobantu_services::{
    CreateOrderInput, CreateOrderOutcome, OrderItemRecord, OrderRecord, OrderWithItems,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::ApiState;
use crate::error::ApiError;
use crate::hospitals::PaginationQuery;
use crate::rbac::AuthUser;

/// HTTP header carrying the caller-generated idempotency key for `POST /api/v1/orders`.
pub const IDEMPOTENCY_KEY_HEADER: &str = "idempotency-key";

/// Per-user rate limit for creating orders (max requests per window).
const ORDER_RATE_LIMIT_MAX: u64 = 20;
const ORDER_RATE_LIMIT_WINDOW_SECS: u64 = 60;

/// Request body for `POST /api/v1/orders`.
///
/// Any client-supplied price or total fields are ignored by design; prices are always
/// computed server-side from `packages.price`.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateOrderRequest {
    pub package_id: Uuid,
    /// Optional target hospital ID. `null` means *"di mana saja dibutuhkan"*.
    pub hospital_id: Option<Uuid>,
    pub qty: i32,
    #[serde(default)]
    pub is_anonymous: bool,
    /// Optional note for recipients (max 280 chars; queued as `PENDING_MODERATION`).
    pub recipient_message: Option<String>,
}

/// Line-item snapshot returned in order detail responses.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OrderItemResponse {
    pub id: Uuid,
    pub package_id: Option<Uuid>,
    pub item_name: String,
    pub qty: i32,
    pub unit_price: Rupiah,
    pub subtotal: Rupiah,
    pub created_at: DateTime<Utc>,
}

impl From<OrderItemRecord> for OrderItemResponse {
    fn from(r: OrderItemRecord) -> Self {
        Self {
            id: r.id,
            package_id: r.package_id,
            item_name: r.item_name,
            qty: r.qty,
            unit_price: Rupiah::new(r.unit_price),
            subtotal: Rupiah::new(r.subtotal),
            created_at: r.created_at,
        }
    }
}

/// Summary representation of an order.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OrderResponse {
    pub id: Uuid,
    pub code: String,
    pub package_id: Uuid,
    pub hospital_id: Option<Uuid>,
    pub qty: i32,
    pub unit_price: Rupiah,
    pub total: Rupiah,
    pub is_anonymous: bool,
    pub recipient_message: Option<String>,
    pub recipient_message_status: MessageModerationStatus,
    pub status: OrderStatus,
    pub paid_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<OrderRecord> for OrderResponse {
    fn from(r: OrderRecord) -> Self {
        let status = r.parsed_status();
        let recipient_message_status = r.parsed_message_status();
        Self {
            id: r.id,
            code: r.code,
            package_id: r.package_id,
            hospital_id: r.hospital_id,
            qty: r.qty,
            unit_price: Rupiah::new(r.unit_price),
            total: Rupiah::new(r.total),
            is_anonymous: r.is_anonymous,
            recipient_message: r.recipient_message,
            recipient_message_status,
            status,
            paid_at: r.paid_at,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

/// Detailed order response including line items (`POST /api/v1/orders`, `GET /api/v1/orders/{code}`).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OrderDetailResponse {
    #[serde(flatten)]
    pub order: OrderResponse,
    pub items: Vec<OrderItemResponse>,
}

impl From<OrderWithItems> for OrderDetailResponse {
    fn from(bundle: OrderWithItems) -> Self {
        Self {
            order: bundle.order.into(),
            items: bundle.items.into_iter().map(Into::into).collect(),
        }
    }
}

/// Cursor-paginated list of the caller's orders.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OrderListResponse {
    pub items: Vec<OrderResponse>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

fn extract_idempotency_key(headers: &HeaderMap) -> Result<String, ApiError> {
    let raw = headers
        .get(IDEMPOTENCY_KEY_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ApiError::new(
                ApiErrorCode::ValidationError,
                "Header Idempotency-Key wajib diisi.",
            )
        })?;
    Ok(raw.to_string())
}

/// `POST /api/v1/orders` — Create a new package order with server-side pricing & idempotency.
#[utoipa::path(
    post,
    path = "/api/v1/orders",
    tag = "orders",
    security(("bearer_auth" = [])),
    params(
        ("Idempotency-Key" = String, Header, description = "Kunci idempotensi unik per pengguna")
    ),
    request_body = CreateOrderRequest,
    responses(
        (status = 201, description = "Pesanan baru dibuat", body = OrderDetailResponse),
        (status = 200, description = "Respons idempoten untuk pesanan yang sudah dibuat", body = OrderDetailResponse),
        (status = 400, description = "Validasi gagal atau header Idempotency-Key kosong", body = ApiErrorResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 404, description = "Paket atau rumah sakit tidak ditemukan", body = ApiErrorResponse),
        (status = 409, description = "Idempotency-Key dipakai ulang dengan data berbeda", body = ApiErrorResponse),
        (status = 429, description = "Melebihi batas pembuatan pesanan", body = ApiErrorResponse)
    )
)]
pub async fn create_order(
    user: AuthUser,
    State(state): State<ApiState>,
    headers: HeaderMap,
    Json(req): Json<CreateOrderRequest>,
) -> Result<(StatusCode, Json<OrderDetailResponse>), ApiError> {
    let idempotency_key = extract_idempotency_key(&headers)?;

    let bucket = format!("orders_create:{}", user.user_id);
    state
        .auth
        .check_rate_limit(&bucket, ORDER_RATE_LIMIT_MAX, ORDER_RATE_LIMIT_WINDOW_SECS)
        .await?;

    let outcome = state
        .orders
        .create_order(CreateOrderInput {
            user_id: user.user_id,
            package_id: req.package_id,
            hospital_id: req.hospital_id,
            qty: req.qty,
            is_anonymous: req.is_anonymous,
            recipient_message: req.recipient_message,
            idempotency_key,
        })
        .await?;

    match outcome {
        CreateOrderOutcome::Created(bundle) => Ok((StatusCode::CREATED, Json(bundle.into()))),
        CreateOrderOutcome::Existing(bundle) => Ok((StatusCode::OK, Json(bundle.into()))),
    }
}

/// `GET /api/v1/orders` — List the authenticated user's own orders using cursor pagination.
#[utoipa::path(
    get,
    path = "/api/v1/orders",
    tag = "orders",
    security(("bearer_auth" = [])),
    params(PaginationQuery),
    responses(
        (status = 200, description = "Daftar pesanan milik pengguna", body = OrderListResponse),
        (status = 400, description = "Cursor tidak valid", body = ApiErrorResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse)
    )
)]
pub async fn list_orders(
    user: AuthUser,
    State(state): State<ApiState>,
    Query(query): Query<PaginationQuery>,
) -> Result<Json<OrderListResponse>, ApiError> {
    let page = state
        .orders
        .list_orders_for_user(user.user_id, query.limit, query.cursor.as_deref())
        .await?;
    Ok(Json(OrderListResponse {
        items: page.items.into_iter().map(Into::into).collect(),
        next_cursor: page.next_cursor,
        has_more: page.has_more,
    }))
}

/// `GET /api/v1/orders/{code}` — Anti-IDOR order detail lookup for the authenticated owner.
#[utoipa::path(
    get,
    path = "/api/v1/orders/{code}",
    tag = "orders",
    security(("bearer_auth" = [])),
    params(("code" = String, Path, description = "Kode pesanan (mis. AB-270102-XXXXXX)")),
    responses(
        (status = 200, description = "Detail pesanan", body = OrderDetailResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 404, description = "Pesanan tidak ditemukan atau milik pengguna lain", body = ApiErrorResponse)
    )
)]
pub async fn get_order(
    user: AuthUser,
    State(state): State<ApiState>,
    Path(code): Path<String>,
) -> Result<Json<OrderDetailResponse>, ApiError> {
    let bundle = state.orders.get_order_by_code(user.user_id, &code).await?;
    Ok(Json(bundle.into()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Arc;

    use async_trait::async_trait;
    use axum::Router;
    use axum::body::Body;
    use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
    use axum::http::{Request, StatusCode};
    use ayobantu_db::{
        CreateOrderParams, Cursor, CursorPage, UserRecord, clamp_limit, generate_order_code,
        order_matches_params,
    };
    use ayobantu_services::{
        ApiTokenSession, AuthConfig, AuthError, AuthService, AuthStore, InMemoryAuthStore,
        MAX_RECIPIENT_MESSAGE_CHARS, MockGoogleVerifier, OrderService, OrderServiceError,
        OrderStore, TOTP_KEY_LEN, UserStore, auth::hash_token,
    };
    use chrono::Duration;
    use serde_json::json;
    use tokio::sync::RwLock;
    use tower::ServiceExt;

    const TEST_TOTP_KEY: [u8; TOTP_KEY_LEN] = [19u8; TOTP_KEY_LEN];

    pub(crate) struct NoopOrderStore;

    #[async_trait]
    impl OrderStore for NoopOrderStore {
        async fn create(
            &self,
            _params: &CreateOrderParams,
        ) -> Result<CreateOrderOutcome, OrderServiceError> {
            Err(OrderServiceError::NotFound("noop".into()))
        }
        async fn list_for_user(
            &self,
            _user_id: Uuid,
            _limit: Option<i64>,
            _cursor: Option<&Cursor>,
        ) -> Result<CursorPage<OrderRecord>, OrderServiceError> {
            Ok(CursorPage {
                items: Vec::new(),
                next_cursor: None,
                has_more: false,
            })
        }
        async fn find_by_code_for_user(
            &self,
            _user_id: Uuid,
            _code: &str,
        ) -> Result<Option<OrderWithItems>, OrderServiceError> {
            Ok(None)
        }
    }

    pub(crate) fn noop_order_service() -> OrderService {
        OrderService::new(Arc::new(NoopOrderStore))
    }

    #[derive(Default)]
    struct TestUserStore {
        users: RwLock<HashMap<Uuid, UserRecord>>,
    }

    impl TestUserStore {
        async fn seed(&self, email: &str) -> UserRecord {
            let now = Utc::now();
            let rec = UserRecord {
                id: Uuid::new_v4(),
                google_sub: Some(format!("sub-{email}")),
                email: email.to_string(),
                name: format!("User {email}"),
                phone: None,
                role: "customer".to_string(),
                totp_enabled_at: None,
                is_active: true,
                deleted_at: None,
                created_at: now,
                updated_at: now,
            };
            self.users.write().await.insert(rec.id, rec.clone());
            rec
        }
    }

    #[async_trait]
    impl UserStore for TestUserStore {
        async fn find_by_id(&self, user_id: Uuid) -> Result<Option<UserRecord>, AuthError> {
            Ok(self.users.read().await.get(&user_id).cloned())
        }
        async fn upsert_from_google(
            &self,
            _google_sub: &str,
            _email: &str,
            _name: &str,
        ) -> Result<UserRecord, AuthError> {
            Err(AuthError::Unauthenticated)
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
        async fn get_totp_secret(&self, _user_id: Uuid) -> Result<Option<String>, AuthError> {
            Ok(None)
        }
        async fn save_totp_secret(
            &self,
            _user_id: Uuid,
            _encrypted_secret: &str,
        ) -> Result<(), AuthError> {
            Ok(())
        }
        async fn enable_totp(&self, _user_id: Uuid) -> Result<DateTime<Utc>, AuthError> {
            Ok(Utc::now())
        }
        async fn record_totp_verified(&self, _user_id: Uuid) -> Result<(), AuthError> {
            Ok(())
        }
    }

    struct InMemoryOrderStore {
        package_id: Uuid,
        package_name: String,
        package_price: i64,
        package_cost_price: i64,
        orders: RwLock<Vec<OrderRecord>>,
        items: RwLock<Vec<OrderItemRecord>>,
        audits: RwLock<Vec<(Uuid, String, String, Uuid)>>,
        tick: RwLock<i64>,
    }

    impl InMemoryOrderStore {
        fn new(package_id: Uuid, price: i64, cost_price: i64) -> Self {
            Self {
                package_id,
                package_name: "Paket Air Penjaga Pasien".into(),
                package_price: price,
                package_cost_price: cost_price,
                orders: RwLock::new(Vec::new()),
                items: RwLock::new(Vec::new()),
                audits: RwLock::new(Vec::new()),
                tick: RwLock::new(0),
            }
        }

        async fn next_ts(&self) -> DateTime<Utc> {
            let mut t = self.tick.write().await;
            *t += 1;
            Utc::now() + Duration::milliseconds(*t)
        }
    }

    #[async_trait]
    impl OrderStore for InMemoryOrderStore {
        async fn create(
            &self,
            params: &CreateOrderParams,
        ) -> Result<CreateOrderOutcome, OrderServiceError> {
            let existing = self
                .orders
                .read()
                .await
                .iter()
                .find(|o| {
                    o.user_id == params.user_id && o.idempotency_key == params.idempotency_key
                })
                .cloned();
            if let Some(order) = existing {
                if order_matches_params(&order, params) {
                    let items = self
                        .items
                        .read()
                        .await
                        .iter()
                        .filter(|i| i.order_id == order.id)
                        .cloned()
                        .collect();
                    return Ok(CreateOrderOutcome::Existing(OrderWithItems {
                        order,
                        items,
                    }));
                }
                return Err(OrderServiceError::IdempotencyConflict(
                    "Idempotency-Key sudah digunakan dengan data pesanan berbeda.".into(),
                ));
            }

            if params.package_id != self.package_id {
                return Err(OrderServiceError::NotFound("Paket tidak ditemukan.".into()));
            }

            let now = self.next_ts().await;
            let total = Rupiah::new(self.package_price)
                .checked_mul(i64::from(params.qty))
                .ok_or_else(|| OrderServiceError::Validation("Total overflow".into()))?;
            let order = OrderRecord {
                id: Uuid::new_v4(),
                code: generate_order_code(now),
                user_id: params.user_id,
                package_id: params.package_id,
                hospital_id: params.hospital_id,
                qty: params.qty,
                unit_price: self.package_price,
                total: total.value(),
                is_anonymous: params.is_anonymous,
                recipient_message: params.recipient_message.clone(),
                recipient_message_status: params.recipient_message_status.clone(),
                idempotency_key: params.idempotency_key.clone(),
                status: "PENDING".into(),
                paid_at: None,
                created_at: now,
                updated_at: now,
            };
            let item = OrderItemRecord {
                id: Uuid::new_v4(),
                order_id: order.id,
                package_id: Some(self.package_id),
                item_name: self.package_name.clone(),
                qty: params.qty,
                unit_price: self.package_price,
                unit_cost_price: self.package_cost_price,
                subtotal: total.value(),
                created_at: now,
            };

            self.orders.write().await.push(order.clone());
            self.items.write().await.push(item.clone());
            self.audits.write().await.push((
                params.user_id,
                "ORDER_CREATED".into(),
                "orders".into(),
                order.id,
            ));

            Ok(CreateOrderOutcome::Created(OrderWithItems {
                order,
                items: vec![item],
            }))
        }

        async fn list_for_user(
            &self,
            user_id: Uuid,
            limit: Option<i64>,
            cursor: Option<&Cursor>,
        ) -> Result<CursorPage<OrderRecord>, OrderServiceError> {
            let bounded = clamp_limit(limit);
            let mut rows: Vec<OrderRecord> = self
                .orders
                .read()
                .await
                .iter()
                .filter(|o| o.user_id == user_id)
                .filter(|o| match cursor {
                    Some(c) => (o.created_at, o.id) < (c.created_at, c.id),
                    None => true,
                })
                .cloned()
                .collect();
            rows.sort_by_key(|a| std::cmp::Reverse((a.created_at, a.id)));
            rows.truncate(usize::try_from(bounded.saturating_add(1)).unwrap_or(21));
            CursorPage::from_rows(rows, bounded, |o| Cursor::new(o.created_at, o.id))
                .map_err(OrderServiceError::from)
        }

        async fn find_by_code_for_user(
            &self,
            user_id: Uuid,
            code: &str,
        ) -> Result<Option<OrderWithItems>, OrderServiceError> {
            let order = self
                .orders
                .read()
                .await
                .iter()
                .find(|o| o.user_id == user_id && o.code == code)
                .cloned();
            let Some(order) = order else {
                return Ok(None);
            };
            let items = self
                .items
                .read()
                .await
                .iter()
                .filter(|i| i.order_id == order.id)
                .cloned()
                .collect();
            Ok(Some(OrderWithItems { order, items }))
        }
    }

    async fn setup_app() -> (Router, Uuid, Arc<InMemoryOrderStore>, String, String) {
        let user_store = Arc::new(TestUserStore::default());
        let auth_store = Arc::new(InMemoryAuthStore::default());
        let user_a = user_store.seed("a@ayobantu.test").await;
        let user_b = user_store.seed("b@ayobantu.test").await;

        let tok_a = "tok-customer-a".to_string();
        let tok_b = "tok-customer-b".to_string();
        let _ = auth_store
            .put_api_token(
                &hash_token(&tok_a),
                &ApiTokenSession {
                    user_id: user_a.id,
                    role: ayobantu_domain::UserRole::Customer,
                    totp_verified: false,
                },
                3600,
            )
            .await;
        let _ = auth_store
            .put_api_token(
                &hash_token(&tok_b),
                &ApiTokenSession {
                    user_id: user_b.id,
                    role: ayobantu_domain::UserRole::Customer,
                    totp_verified: false,
                },
                3600,
            )
            .await;

        let cfg = AuthConfig {
            totp_encryption_key: Some(TEST_TOTP_KEY),
            ..AuthConfig::from_env()
        };
        let auth_service =
            AuthService::new(cfg, user_store, auth_store, Arc::new(MockGoogleVerifier));

        let pkg_id = Uuid::new_v4();
        let order_store = Arc::new(InMemoryOrderStore::new(pkg_id, 30_000, 19_000));
        let app = crate::api_router(ApiState {
            auth: auth_service,
            hospitals: crate::hospitals::tests::noop_hospital_service(),
            programs: crate::programs::tests::noop_program_service(),
            home: crate::home::tests::noop_home_service(),
            orders: OrderService::new(order_store.clone()),
            payments: crate::payments::tests::noop_payment_service(),
            webhooks: ayobantu_services::WebhookService::noop_for_test(),
        });

        (app, pkg_id, order_store, tok_a, tok_b)
    }

    #[tokio::test]
    async fn orders_server_pricing_idempotency_and_cost_snapshot() {
        let (app, pkg_id, store, tok_a, _tok_b) = setup_app().await;

        // Missing Idempotency-Key -> 400
        let req_missing_key = Request::builder()
            .method("POST")
            .uri("/api/v1/orders")
            .header(AUTHORIZATION, format!("Bearer {tok_a}"))
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "package_id": pkg_id,
                    "qty": 2
                })
                .to_string(),
            ))
            .ok();
        if let Some(req) = req_missing_key
            && let Ok(resp) = app.clone().oneshot(req).await
        {
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        }

        // Client tries to spoof unit_price & total -> server ignores and computes 3 * 30_000 = 90_000
        let payload = json!({
            "package_id": pkg_id,
            "hospital_id": null,
            "qty": 3,
            "unit_price": 1,
            "total": 1,
            "is_anonymous": true,
            "recipient_message": "Semoga lekas sembuh"
        });
        let req_create = Request::builder()
            .method("POST")
            .uri("/api/v1/orders")
            .header(AUTHORIZATION, format!("Bearer {tok_a}"))
            .header(CONTENT_TYPE, "application/json")
            .header(IDEMPOTENCY_KEY_HEADER, "idem-key-1")
            .body(Body::from(payload.to_string()))
            .ok();
        let mut created_code = String::new();
        if let Some(req) = req_create
            && let Ok(resp) = app.clone().oneshot(req).await
        {
            assert_eq!(resp.status(), StatusCode::CREATED);
            if let Ok(bytes) = axum::body::to_bytes(resp.into_body(), usize::MAX).await
                && let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes)
            {
                assert_eq!(val["unit_price"], 30_000);
                assert_eq!(val["total"], 90_000);
                assert_eq!(val["is_anonymous"], true);
                assert!(val["hospital_id"].is_null());
                assert_eq!(val["recipient_message_status"], "PENDING_MODERATION");
                assert_eq!(val["items"].as_array().map(Vec::len), Some(1));
                created_code = val["code"].as_str().unwrap_or_default().to_string();
                assert!(created_code.starts_with("AB-"));
            }
        }

        // Snapshot unit_cost_price & audit log recorded
        assert_eq!(
            store.items.read().await.first().map(|i| i.unit_cost_price),
            Some(19_000)
        );
        assert_eq!(store.audits.read().await.len(), 1);

        // Idempotent replay with same payload -> 200 OK same order code
        let req_replay = Request::builder()
            .method("POST")
            .uri("/api/v1/orders")
            .header(AUTHORIZATION, format!("Bearer {tok_a}"))
            .header(CONTENT_TYPE, "application/json")
            .header(IDEMPOTENCY_KEY_HEADER, "idem-key-1")
            .body(Body::from(payload.to_string()))
            .ok();
        if let Some(req) = req_replay
            && let Ok(resp) = app.clone().oneshot(req).await
        {
            assert_eq!(resp.status(), StatusCode::OK);
            if let Ok(bytes) = axum::body::to_bytes(resp.into_body(), usize::MAX).await
                && let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes)
            {
                assert_eq!(val["code"].as_str(), Some(created_code.as_str()));
            }
        }

        // Idempotency key reused with different payload -> 409 IDEMPOTENCY_CONFLICT
        let req_conflict = Request::builder()
            .method("POST")
            .uri("/api/v1/orders")
            .header(AUTHORIZATION, format!("Bearer {tok_a}"))
            .header(CONTENT_TYPE, "application/json")
            .header(IDEMPOTENCY_KEY_HEADER, "idem-key-1")
            .body(Body::from(
                json!({
                    "package_id": pkg_id,
                    "qty": 5
                })
                .to_string(),
            ))
            .ok();
        if let Some(req) = req_conflict
            && let Ok(resp) = app.oneshot(req).await
        {
            assert_eq!(resp.status(), StatusCode::CONFLICT);
            if let Ok(bytes) = axum::body::to_bytes(resp.into_body(), usize::MAX).await
                && let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes)
            {
                assert_eq!(val["code"], "IDEMPOTENCY_CONFLICT");
            }
        }
    }

    #[tokio::test]
    async fn orders_anti_idor_pagination_and_message_limit() {
        let (app, pkg_id, _store, tok_a, tok_b) = setup_app().await;

        // Message > 280 chars -> 400 VALIDATION_ERROR
        let req_long_msg = Request::builder()
            .method("POST")
            .uri("/api/v1/orders")
            .header(AUTHORIZATION, format!("Bearer {tok_a}"))
            .header(CONTENT_TYPE, "application/json")
            .header(IDEMPOTENCY_KEY_HEADER, "long-msg-1")
            .body(Body::from(
                json!({
                    "package_id": pkg_id,
                    "qty": 1,
                    "recipient_message": "x".repeat(MAX_RECIPIENT_MESSAGE_CHARS + 1)
                })
                .to_string(),
            ))
            .ok();
        if let Some(req) = req_long_msg
            && let Ok(resp) = app.clone().oneshot(req).await
        {
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        }

        // Create 2 orders for user A
        let mut code_a1 = String::new();
        for idx in 1..=2 {
            let req = Request::builder()
                .method("POST")
                .uri("/api/v1/orders")
                .header(AUTHORIZATION, format!("Bearer {tok_a}"))
                .header(CONTENT_TYPE, "application/json")
                .header(IDEMPOTENCY_KEY_HEADER, format!("page-key-{idx}"))
                .body(Body::from(
                    json!({
                        "package_id": pkg_id,
                        "qty": idx
                    })
                    .to_string(),
                ))
                .ok();
            if let Some(req) = req
                && let Ok(resp) = app.clone().oneshot(req).await
            {
                assert_eq!(resp.status(), StatusCode::CREATED);
                if let Ok(bytes) = axum::body::to_bytes(resp.into_body(), usize::MAX).await
                    && let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes)
                    && idx == 1
                {
                    code_a1 = val["code"].as_str().unwrap_or_default().to_string();
                }
            }
        }

        // Cursor pagination limit=1 returns 1 item + has_more=true
        let mut next_cursor = String::new();
        let req_list = Request::builder()
            .method("GET")
            .uri("/api/v1/orders?limit=1")
            .header(AUTHORIZATION, format!("Bearer {tok_a}"))
            .body(Body::empty())
            .ok();
        if let Some(req) = req_list
            && let Ok(resp) = app.clone().oneshot(req).await
        {
            assert_eq!(resp.status(), StatusCode::OK);
            if let Ok(bytes) = axum::body::to_bytes(resp.into_body(), usize::MAX).await
                && let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes)
            {
                assert_eq!(val["items"].as_array().map(Vec::len), Some(1));
                assert_eq!(val["has_more"], true);
                next_cursor = val["next_cursor"].as_str().unwrap_or_default().to_string();
                assert!(!next_cursor.is_empty());
            }
        }

        // Second page returns remaining 1 item + has_more=false
        let req_list_p2 = Request::builder()
            .method("GET")
            .uri(format!("/api/v1/orders?limit=1&cursor={next_cursor}"))
            .header(AUTHORIZATION, format!("Bearer {tok_a}"))
            .body(Body::empty())
            .ok();
        if let Some(req) = req_list_p2
            && let Ok(resp) = app.clone().oneshot(req).await
        {
            assert_eq!(resp.status(), StatusCode::OK);
            if let Ok(bytes) = axum::body::to_bytes(resp.into_body(), usize::MAX).await
                && let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes)
            {
                assert_eq!(val["items"].as_array().map(Vec::len), Some(1));
                assert_eq!(val["has_more"], false);
            }
        }

        // Anti-IDOR: user B gets empty list and 404 on user A's order code
        let req_b_list = Request::builder()
            .method("GET")
            .uri("/api/v1/orders")
            .header(AUTHORIZATION, format!("Bearer {tok_b}"))
            .body(Body::empty())
            .ok();
        if let Some(req) = req_b_list
            && let Ok(resp) = app.clone().oneshot(req).await
        {
            assert_eq!(resp.status(), StatusCode::OK);
            if let Ok(bytes) = axum::body::to_bytes(resp.into_body(), usize::MAX).await
                && let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes)
            {
                assert_eq!(val["items"].as_array().map(Vec::len), Some(0));
            }
        }

        let req_b_detail = Request::builder()
            .method("GET")
            .uri(format!("/api/v1/orders/{code_a1}"))
            .header(AUTHORIZATION, format!("Bearer {tok_b}"))
            .body(Body::empty())
            .ok();
        if let Some(req) = req_b_detail
            && let Ok(resp) = app.clone().oneshot(req).await
        {
            assert_eq!(resp.status(), StatusCode::NOT_FOUND);
        }

        // Owner A can view own order detail -> 200 OK
        let req_a_detail = Request::builder()
            .method("GET")
            .uri(format!("/api/v1/orders/{code_a1}"))
            .header(AUTHORIZATION, format!("Bearer {tok_a}"))
            .body(Body::empty())
            .ok();
        if let Some(req) = req_a_detail
            && let Ok(resp) = app.oneshot(req).await
        {
            assert_eq!(resp.status(), StatusCode::OK);
        }
    }

    #[tokio::test]
    async fn orders_rate_limit_enforced() {
        let (app, pkg_id, _store, tok_a, _tok_b) = setup_app().await;
        let mut saw_rate_limited = false;
        for idx in 1..=(ORDER_RATE_LIMIT_MAX + 1) {
            let req = Request::builder()
                .method("POST")
                .uri("/api/v1/orders")
                .header(AUTHORIZATION, format!("Bearer {tok_a}"))
                .header(CONTENT_TYPE, "application/json")
                .header(IDEMPOTENCY_KEY_HEADER, format!("rl-key-{idx}"))
                .body(Body::from(
                    json!({
                        "package_id": pkg_id,
                        "qty": 1
                    })
                    .to_string(),
                ))
                .ok();
            if let Some(req) = req
                && let Ok(resp) = app.clone().oneshot(req).await
                && resp.status() == StatusCode::TOO_MANY_REQUESTS
            {
                saw_rate_limited = true;
            }
        }
        assert!(saw_rate_limited);
    }

    #[test]
    fn orders_api_copy_free_of_anti_pub_terms() {
        let src = include_str!("orders.rs").to_ascii_lowercase();
        for forbidden in [
            concat!("don", "asi"),
            concat!("sum", "bangan"),
            concat!("berdon", "asi"),
            concat!("nominal ", "bebas"),
        ] {
            assert!(
                !src.contains(forbidden),
                "forbidden anti-PUB term found in orders.rs: {forbidden}"
            );
        }
    }
}
