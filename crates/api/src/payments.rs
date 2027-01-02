//! REST API handlers for customer payments, QR PNG download, report-paid, and SSE events (`T2.5`).
//!
//! Reference: `docs/03-api-contract.md` §2.3 & `.agents/skills/qris-payment-integrity/SKILL.md`.
//! All endpoints enforce strict ownership (anti-IDOR): non-owners receive `404 NOT_FOUND`.

use std::convert::Infallible;
use std::time::Duration as StdDuration;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use ayobantu_domain::{ApiErrorResponse, OrderStatus, PaymentStatus, Rupiah};
use ayobantu_services::{PaymentEventsSubscription, PaymentRecord};
use chrono::{DateTime, Utc};
use futures_util::{Stream, StreamExt, stream};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::ApiState;
use crate::error::ApiError;
use crate::rbac::AuthUser;

/// Per-user rate limit for `POST /api/v1/orders/{code}/payments/report-paid`.
const REPORT_PAID_RATE_LIMIT_MAX: u64 = 5;
const REPORT_PAID_RATE_LIMIT_WINDOW_SECS: u64 = 300;

/// Keep-alive interval for SSE `/api/v1/payments/{id}/events`.
const SSE_KEEP_ALIVE_SECS: u64 = 15;

/// Response body for `POST /api/v1/orders/{code}/payments`.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CreatePaymentResponse {
    pub payment_id: Uuid,
    pub gateway_ref: String,
    pub amount: Rupiah,
    pub unique_code: i32,
    pub qr_string: String,
    pub qr_svg: String,
    pub expired_at: DateTime<Utc>,
}

/// Response body for `GET /api/v1/orders/{code}/payment-status`.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PaymentStatusResponse {
    pub order_code: String,
    pub order_status: OrderStatus,
    pub payment_id: Option<Uuid>,
    pub gateway_ref: Option<String>,
    pub payment_status: Option<PaymentStatus>,
    pub amount: Option<Rupiah>,
    pub unique_code: Option<i32>,
    pub confirmation_source: Option<String>,
    pub customer_reported_paid_at: Option<DateTime<Utc>>,
    pub expired_at: Option<DateTime<Utc>>,
    pub paid_at: Option<DateTime<Utc>>,
}

/// Response body for `POST /api/v1/orders/{code}/payments/report-paid`.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ReportPaidResponse {
    pub payment_id: Uuid,
    pub status: PaymentStatus,
    pub customer_reported_paid_at: Option<DateTime<Utc>>,
    pub message: String,
}

/// SSE event payload emitted by `GET /api/v1/payments/{id}/events`.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PaymentStreamEvent {
    pub payment_id: Uuid,
    pub status: PaymentStatus,
    pub amount: Rupiah,
    pub paid_at: Option<DateTime<Utc>>,
}

fn payment_snapshot_event(record: &PaymentRecord) -> Result<Event, Infallible> {
    let payload = PaymentStreamEvent {
        payment_id: record.id,
        status: record.parsed_status(),
        amount: Rupiah::new(record.amount),
        paid_at: record.paid_at,
    };
    let data = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
    let event_name = match record.parsed_status() {
        PaymentStatus::Paid => "paid",
        PaymentStatus::Pending => "status",
        _ => "final",
    };
    Ok(Event::default().event(event_name).data(data))
}

/// `POST /api/v1/orders/{code}/payments` — Reuse active `PENDING` payment or create a new QRIS charge.
#[utoipa::path(
    post,
    path = "/api/v1/orders/{code}/payments",
    tag = "payments",
    security(("bearer_auth" = [])),
    params(("code" = String, Path, description = "Kode pesanan (mis. AB-270102-XXXXXX)")),
    responses(
        (status = 201, description = "Tagihan QRIS baru dibuat dengan kode unik +Rp1–999", body = CreatePaymentResponse),
        (status = 200, description = "Tagihan QRIS PENDING aktif dipakai ulang", body = CreatePaymentResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 404, description = "Pesanan tidak ditemukan atau milik pengguna lain", body = ApiErrorResponse),
        (status = 409, description = "Status pesanan tidak memungkinkan pembuatan pembayaran baru", body = ApiErrorResponse),
        (status = 422, description = "Slot kode unik +Rp1–999 sedang penuh", body = ApiErrorResponse)
    )
)]
pub async fn create_order_payment(
    user: AuthUser,
    State(state): State<ApiState>,
    Path(code): Path<String>,
) -> Result<(StatusCode, Json<CreatePaymentResponse>), ApiError> {
    let out = state
        .payments
        .create_or_reuse_payment(user.user_id, &code)
        .await?;

    let status = if out.reused {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };

    Ok((
        status,
        Json(CreatePaymentResponse {
            payment_id: out.payment.id,
            gateway_ref: out.payment.gateway_ref,
            amount: Rupiah::new(out.payment.amount),
            unique_code: out.payment.unique_code,
            qr_string: out.qr_string,
            qr_svg: out.qr_svg,
            expired_at: out.payment.expired_at,
        }),
    ))
}

/// `GET /api/v1/orders/{code}/payment-status` — Read the latest payment status strictly from the server.
#[utoipa::path(
    get,
    path = "/api/v1/orders/{code}/payment-status",
    tag = "payments",
    security(("bearer_auth" = [])),
    params(("code" = String, Path, description = "Kode pesanan (mis. AB-270102-XXXXXX)")),
    responses(
        (status = 200, description = "Status pembayaran terbaru dari server", body = PaymentStatusResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 404, description = "Pesanan tidak ditemukan atau milik pengguna lain", body = ApiErrorResponse)
    )
)]
pub async fn get_order_payment_status(
    user: AuthUser,
    State(state): State<ApiState>,
    Path(code): Path<String>,
) -> Result<Json<PaymentStatusResponse>, ApiError> {
    let out = state
        .payments
        .get_payment_status(user.user_id, &code)
        .await?;

    let resp = match out.payment {
        Some(p) => {
            let payment_status = p.parsed_status();
            PaymentStatusResponse {
                order_code: out.order_code,
                order_status: out.order_status,
                payment_id: Some(p.id),
                gateway_ref: Some(p.gateway_ref),
                payment_status: Some(payment_status),
                amount: Some(Rupiah::new(p.amount)),
                unique_code: Some(p.unique_code),
                confirmation_source: p.confirmation_source,
                customer_reported_paid_at: p.customer_reported_paid_at,
                expired_at: Some(p.expired_at),
                paid_at: p.paid_at,
            }
        }
        None => PaymentStatusResponse {
            order_code: out.order_code,
            order_status: out.order_status,
            payment_id: None,
            gateway_ref: None,
            payment_status: None,
            amount: None,
            unique_code: None,
            confirmation_source: None,
            customer_reported_paid_at: None,
            expired_at: None,
            paid_at: None,
        },
    };

    Ok(Json(resp))
}

/// `GET /api/v1/orders/{code}/payments/qr.png` — Download high-res QRIS PNG for 1-phone scan flow.
#[utoipa::path(
    get,
    path = "/api/v1/orders/{code}/payments/qr.png",
    tag = "payments",
    security(("bearer_auth" = [])),
    params(("code" = String, Path, description = "Kode pesanan (mis. AB-270102-XXXXXX)")),
    responses(
        (status = 200, description = "Gambar QRIS Dinamis PNG resolusi tinggi", content_type = "image/png"),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 404, description = "Pesanan atau tagihan QRIS aktif tidak ditemukan", body = ApiErrorResponse)
    )
)]
pub async fn download_order_qr_png(
    user: AuthUser,
    State(state): State<ApiState>,
    Path(code): Path<String>,
) -> Result<Response, ApiError> {
    let (order_code, png_bytes) = state
        .payments
        .render_order_qr_png(user.user_id, &code)
        .await?;

    let safe_code: String = order_code
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let filename = format!("attachment; filename=\"qris-{safe_code}.png\"");

    let mut resp = (StatusCode::OK, png_bytes).into_response();
    let headers = resp.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("image/png"));
    if let Ok(disposition) = HeaderValue::from_str(&filename) {
        headers.insert(CONTENT_DISPOSITION, disposition);
    }
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));

    Ok(resp)
}

/// `POST /api/v1/orders/{code}/payments/report-paid` — Customer claims *"Saya Sudah Bayar, Bantu Cek"*.
///
/// **NEVER** sets payment `status` to `PAID`; only stamps `customer_reported_paid_at = NOW()`
/// and appends an `audit_logs` entry for operator triage.
#[utoipa::path(
    post,
    path = "/api/v1/orders/{code}/payments/report-paid",
    tag = "payments",
    security(("bearer_auth" = [])),
    params(("code" = String, Path, description = "Kode pesanan (mis. AB-270102-XXXXXX)")),
    responses(
        (status = 200, description = "Laporan nasabah dicatat untuk pengecekan operator (status tidak berubah menjadi PAID)", body = ReportPaidResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 404, description = "Pesanan atau pembayaran tidak ditemukan", body = ApiErrorResponse),
        (status = 429, description = "Melebihi batas laporan pengecekan pembayaran", body = ApiErrorResponse)
    )
)]
pub async fn report_order_payment_paid(
    user: AuthUser,
    State(state): State<ApiState>,
    Path(code): Path<String>,
) -> Result<Json<ReportPaidResponse>, ApiError> {
    let bucket = format!("payment_report_paid:{}:{}", user.user_id, code.trim());
    state
        .auth
        .check_rate_limit(
            &bucket,
            REPORT_PAID_RATE_LIMIT_MAX,
            REPORT_PAID_RATE_LIMIT_WINDOW_SECS,
        )
        .await?;

    let updated = state.payments.report_paid(user.user_id, &code).await?;

    Ok(Json(ReportPaidResponse {
        payment_id: updated.id,
        status: updated.parsed_status(),
        customer_reported_paid_at: updated.customer_reported_paid_at,
        message: "Laporan pembayaran dicatat. Sistem akan memverifikasi mutasi QRIS Anda.".into(),
    }))
}

/// `GET /api/v1/payments/{id}/events` — SSE stream subscribed to Redis Pub/Sub `ayobantu:payment:paid:{id}`.
#[utoipa::path(
    get,
    path = "/api/v1/payments/{id}/events",
    tag = "payments",
    security(("bearer_auth" = [])),
    params(("id" = Uuid, Path, description = "ID pembayaran")),
    responses(
        (status = 200, description = "Stream Server-Sent Events (text/event-stream) status pembayaran", content_type = "text/event-stream"),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 404, description = "Pembayaran tidak ditemukan atau milik pengguna lain", body = ApiErrorResponse)
    )
)]
pub async fn payment_events_sse(
    user: AuthUser,
    State(state): State<ApiState>,
    Path(payment_id): Path<Uuid>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>> + Send + 'static>, ApiError> {
    let sub = state
        .payments
        .subscribe_payment_events(user.user_id, payment_id)
        .await?;

    let event_stream: std::pin::Pin<Box<dyn Stream<Item = Result<Event, Infallible>> + Send>> =
        match sub {
            PaymentEventsSubscription::Final(record) => {
                let first = payment_snapshot_event(&record);
                Box::pin(stream::once(async move { first }))
            }
            PaymentEventsSubscription::Live {
                payment,
                stream: pubsub_stream,
            } => {
                let initial = stream::once(async move { payment_snapshot_event(&payment) });
                let updates = pubsub_stream
                    .map(|payload| Ok(Event::default().event("paid").data(payload)))
                    .take(1);
                Box::pin(initial.chain(updates))
            }
        };

    Ok(Sse::new(event_stream).keep_alive(
        KeepAlive::new()
            .interval(StdDuration::from_secs(SSE_KEEP_ALIVE_SECS))
            .text("keep-alive"),
    ))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Arc;

    use async_trait::async_trait;
    use axum::Router;
    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
    use ayobantu_db::{
        CreateOrderOutcome, CreateOrderParams, Cursor, CursorPage, InsertPendingPaymentOutcome,
        OrderRecord, OrderWithItems, UserRecord, generate_order_code,
    };
    use ayobantu_payment::{
        AllocatePaymentParams, MockQrisGateway, PNG_MAGIC_BYTES, PaymentAllocationStore,
        PaymentError, PaymentGateway, UniqueCodeAllocator, UniqueCodeAllocatorConfig,
    };
    use ayobantu_services::{
        ApiTokenSession, AuthConfig, AuthError, AuthService, AuthStore, InMemoryAuthStore,
        InMemoryPaymentEventSubscriber, MockGoogleVerifier, OrderService, OrderServiceError,
        OrderStore, PaymentPaidEvent, PaymentService, PaymentServiceError, TOTP_KEY_LEN, UserStore,
        WebhookService, auth::hash_token,
    };
    use chrono::Duration;
    use serde_json::Value;
    use tokio::sync::RwLock;
    use tower::ServiceExt;

    const TEST_TOTP_KEY: [u8; TOTP_KEY_LEN] = [23u8; TOTP_KEY_LEN];

    struct NoopPaymentStore;

    #[async_trait]
    impl ayobantu_services::CustomerPaymentStore for NoopPaymentStore {
        async fn find_active_pending_by_order(
            &self,
            _order_id: Uuid,
            _now: DateTime<Utc>,
        ) -> Result<Option<PaymentRecord>, PaymentServiceError> {
            Ok(None)
        }
        async fn find_latest_by_order(
            &self,
            _order_id: Uuid,
        ) -> Result<Option<PaymentRecord>, PaymentServiceError> {
            Ok(None)
        }
        async fn find_by_id_for_user(
            &self,
            _payment_id: Uuid,
            _user_id: Uuid,
        ) -> Result<Option<(PaymentRecord, OrderRecord)>, PaymentServiceError> {
            Ok(None)
        }
        async fn mark_customer_reported_paid(
            &self,
            _payment_id: Uuid,
            _actor_id: Uuid,
        ) -> Result<Option<PaymentRecord>, PaymentServiceError> {
            Ok(None)
        }
        async fn allocate_and_create_payment(
            &self,
            _gateway: &dyn PaymentGateway,
            _params: AllocatePaymentParams,
        ) -> Result<PaymentRecord, PaymentServiceError> {
            Err(PaymentServiceError::NotFound("noop".into()))
        }
    }

    pub(crate) fn noop_payment_service() -> PaymentService {
        PaymentService::new(
            Arc::new(crate::orders::tests::NoopOrderStore),
            Arc::new(NoopPaymentStore),
            Arc::new(MockQrisGateway::new("noop-secret")),
            Arc::new(InMemoryPaymentEventSubscriber::new()),
        )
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

    #[derive(Clone, Default)]
    struct TestOrderStore {
        orders: Arc<RwLock<Vec<OrderRecord>>>,
    }

    impl TestOrderStore {
        async fn seed_order(&self, user_id: Uuid, total: i64, status: &str) -> OrderRecord {
            let now = Utc::now();
            let rec = OrderRecord {
                id: Uuid::new_v4(),
                code: generate_order_code(now),
                user_id,
                package_id: Uuid::new_v4(),
                hospital_id: None,
                qty: 2,
                unit_price: total / 2,
                total,
                is_anonymous: false,
                recipient_message: None,
                recipient_message_status: "NONE".into(),
                idempotency_key: Uuid::new_v4().to_string(),
                status: status.into(),
                paid_at: None,
                created_at: now,
                updated_at: now,
            };
            self.orders.write().await.push(rec.clone());
            rec
        }

        async fn get_order(&self, order_id: Uuid) -> Option<OrderRecord> {
            self.orders
                .read()
                .await
                .iter()
                .find(|o| o.id == order_id)
                .cloned()
        }
    }

    #[async_trait]
    impl OrderStore for TestOrderStore {
        async fn create(
            &self,
            _params: &CreateOrderParams,
        ) -> Result<CreateOrderOutcome, OrderServiceError> {
            Err(OrderServiceError::NotFound("unused".into()))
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
            Ok(order.map(|o| OrderWithItems {
                order: o,
                items: Vec::new(),
            }))
        }
    }

    #[derive(Clone, Default)]
    struct TestPaymentAllocStore {
        rows: Arc<RwLock<Vec<PaymentRecord>>>,
        audits: Arc<RwLock<Vec<(Uuid, String, Uuid)>>>,
        orders: TestOrderStore,
    }

    impl TestPaymentAllocStore {
        fn new(orders: TestOrderStore) -> Self {
            Self {
                rows: Arc::new(RwLock::new(Vec::new())),
                audits: Arc::new(RwLock::new(Vec::new())),
                orders,
            }
        }

        async fn mark_paid_direct(&self, payment_id: Uuid) {
            let mut guard = self.rows.write().await;
            if let Some(p) = guard.iter_mut().find(|r| r.id == payment_id) {
                p.status = "PAID".into();
                p.paid_at = Some(Utc::now());
                p.confirmation_source = Some("AUTO_RELAY".into());
            }
        }

        async fn audits(&self) -> Vec<(Uuid, String, Uuid)> {
            self.audits.read().await.clone()
        }
    }

    #[async_trait]
    impl PaymentAllocationStore for TestPaymentAllocStore {
        async fn list_blocked_amounts(
            &self,
            min_amount: i64,
            max_amount: i64,
            cooldown_since: DateTime<Utc>,
        ) -> Result<Vec<i64>, PaymentError> {
            let guard = self.rows.read().await;
            let mut blocked: Vec<i64> = guard
                .iter()
                .filter(|r| {
                    r.amount >= min_amount
                        && r.amount <= max_amount
                        && (r.status == "PENDING" || r.created_at >= cooldown_since)
                })
                .map(|r| r.amount)
                .collect();
            blocked.sort_unstable();
            blocked.dedup();
            Ok(blocked)
        }

        async fn try_insert_pending_payment(
            &self,
            input: &ayobantu_db::CreatePaymentInput,
        ) -> Result<InsertPendingPaymentOutcome, PaymentError> {
            let mut guard = self.rows.write().await;
            if guard
                .iter()
                .any(|r| r.status == "PENDING" && r.amount == input.amount)
            {
                return Ok(InsertPendingPaymentOutcome::AmountCollision);
            }
            let now = Utc::now();
            let rec = PaymentRecord {
                id: Uuid::new_v4(),
                order_id: input.order_id,
                gateway_ref: input.gateway_ref.clone(),
                method: input.method.clone(),
                unique_code: input.unique_code,
                amount: input.amount,
                mdr_fee: input.mdr_fee,
                qr_string: input.qr_string.clone(),
                status: "PENDING".into(),
                confirmation_source: None,
                customer_reported_paid_at: None,
                rrn: None,
                expired_at: input.expired_at,
                paid_at: None,
                created_at: now,
                updated_at: now,
            };
            guard.push(rec.clone());
            Ok(InsertPendingPaymentOutcome::Inserted(Box::new(rec)))
        }
    }

    #[async_trait]
    impl ayobantu_services::CustomerPaymentStore for TestPaymentAllocStore {
        async fn find_active_pending_by_order(
            &self,
            order_id: Uuid,
            now: DateTime<Utc>,
        ) -> Result<Option<PaymentRecord>, PaymentServiceError> {
            let guard = self.rows.read().await;
            Ok(guard
                .iter()
                .filter(|r| r.order_id == order_id && r.status == "PENDING" && r.expired_at > now)
                .max_by_key(|r| r.created_at)
                .cloned())
        }

        async fn find_latest_by_order(
            &self,
            order_id: Uuid,
        ) -> Result<Option<PaymentRecord>, PaymentServiceError> {
            let guard = self.rows.read().await;
            Ok(guard
                .iter()
                .filter(|r| r.order_id == order_id)
                .max_by_key(|r| r.created_at)
                .cloned())
        }

        async fn find_by_id_for_user(
            &self,
            payment_id: Uuid,
            user_id: Uuid,
        ) -> Result<Option<(PaymentRecord, OrderRecord)>, PaymentServiceError> {
            let payment = self
                .rows
                .read()
                .await
                .iter()
                .find(|r| r.id == payment_id)
                .cloned();
            let Some(payment) = payment else {
                return Ok(None);
            };
            let order = self.orders.get_order(payment.order_id).await;
            Ok(order.filter(|o| o.user_id == user_id).map(|o| (payment, o)))
        }

        async fn mark_customer_reported_paid(
            &self,
            payment_id: Uuid,
            actor_id: Uuid,
        ) -> Result<Option<PaymentRecord>, PaymentServiceError> {
            let mut guard = self.rows.write().await;
            let Some(row) = guard.iter_mut().find(|r| r.id == payment_id) else {
                return Ok(None);
            };
            // NEVER modify status here!
            row.customer_reported_paid_at = Some(Utc::now());
            row.updated_at = Utc::now();
            let cloned = row.clone();
            drop(guard);
            self.audits.write().await.push((
                actor_id,
                "PAYMENT_CUSTOMER_REPORTED_PAID".into(),
                payment_id,
            ));
            Ok(Some(cloned))
        }

        async fn allocate_and_create_payment(
            &self,
            gateway: &dyn PaymentGateway,
            params: AllocatePaymentParams,
        ) -> Result<PaymentRecord, PaymentServiceError> {
            let allocator =
                UniqueCodeAllocator::new(self.clone(), UniqueCodeAllocatorConfig::default())?;
            Ok(allocator
                .allocate_and_create_payment(gateway, params)
                .await?)
        }
    }

    struct PaymentHarness {
        app: Router,
        user_a: UserRecord,
        tok_a: String,
        tok_b: String,
        orders: TestOrderStore,
        payments: TestPaymentAllocStore,
        events: InMemoryPaymentEventSubscriber,
    }

    async fn setup_payments_app() -> PaymentHarness {
        let user_store = Arc::new(TestUserStore::default());
        let auth_store = Arc::new(InMemoryAuthStore::default());
        let user_a = user_store.seed("nasabah-a@ayobantu.test").await;
        let user_b = user_store.seed("nasabah-b@ayobantu.test").await;

        let tok_a = "tok-pay-a".to_string();
        let tok_b = "tok-pay-b".to_string();
        for (tok, uid) in [(&tok_a, user_a.id), (&tok_b, user_b.id)] {
            let _ = auth_store
                .put_api_token(
                    &hash_token(tok),
                    &ApiTokenSession {
                        user_id: uid,
                        role: ayobantu_domain::UserRole::Customer,
                        totp_verified: false,
                    },
                    3600,
                )
                .await;
        }

        let auth = AuthService::new(
            AuthConfig {
                totp_encryption_key: Some(TEST_TOTP_KEY),
                ..AuthConfig::from_env()
            },
            user_store,
            auth_store,
            Arc::new(MockGoogleVerifier),
        );

        let orders = TestOrderStore::default();
        let payments = TestPaymentAllocStore::new(orders.clone());
        let events = InMemoryPaymentEventSubscriber::new();
        let gateway = Arc::new(MockQrisGateway::new("test-payment-secret"));

        let payment_service = PaymentService::new(
            Arc::new(orders.clone()),
            Arc::new(payments.clone()),
            gateway,
            Arc::new(events.clone()),
        );

        let app = crate::api_router(ApiState {
            auth,
            hospitals: crate::hospitals::tests::noop_hospital_service(),
            programs: crate::programs::tests::noop_program_service(),
            home: crate::home::tests::noop_home_service(),
            orders: OrderService::new(Arc::new(orders.clone())),
            payments: payment_service,
            webhooks: WebhookService::noop_for_test(),
        });

        PaymentHarness {
            app,
            user_a,
            tok_a,
            tok_b,
            orders,
            payments,
            events,
        }
    }

    async fn read_json(resp: Response) -> (StatusCode, Value) {
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .unwrap_or_else(|e| panic!("read body: {e}"));
        let val = serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("parse json: {e}"));
        (status, val)
    }

    #[tokio::test]
    async fn payments_create_reuses_pending_and_allocates_additive_unique_code() {
        let h = setup_payments_app().await;
        let order1 = h.orders.seed_order(h.user_a.id, 60_000, "PENDING").await;
        let order2 = h.orders.seed_order(h.user_a.id, 60_000, "PENDING").await;

        // First call creates new payment (201) with additive +Rp1-999 & crisp SVG.
        let req1 = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/orders/{}/payments", order1.code))
            .header(AUTHORIZATION, format!("Bearer {}", h.tok_a))
            .body(Body::empty())
            .unwrap_or_else(|e| panic!("build req1: {e}"));
        let (st1, j1) = read_json(
            h.app
                .clone()
                .oneshot(req1)
                .await
                .unwrap_or_else(|e| panic!("oneshot1: {e}")),
        )
        .await;
        assert_eq!(st1, StatusCode::CREATED);
        let unique1 = j1["unique_code"].as_i64().unwrap_or(0);
        let amount1 = j1["amount"].as_i64().unwrap_or(0);
        assert!((1..=999).contains(&unique1));
        assert_eq!(amount1, 60_000 + unique1);
        assert!(j1["qr_svg"].as_str().unwrap_or("").contains("<svg"));

        // Second call for the same order reuses active PENDING payment (200).
        let req_reuse = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/orders/{}/payments", order1.code))
            .header(AUTHORIZATION, format!("Bearer {}", h.tok_a))
            .body(Body::empty())
            .unwrap_or_else(|e| panic!("build req_reuse: {e}"));
        let (st_r, jr) = read_json(
            h.app
                .clone()
                .oneshot(req_reuse)
                .await
                .unwrap_or_else(|e| panic!("oneshot reuse: {e}")),
        )
        .await;
        assert_eq!(st_r, StatusCode::OK);
        assert_eq!(jr["payment_id"], j1["payment_id"]);
        assert_eq!(jr["amount"], j1["amount"]);
        assert_eq!(jr["unique_code"], j1["unique_code"]);

        // Second order with identical Rp60.000 total receives a distinct additive unique code.
        let req2 = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/orders/{}/payments", order2.code))
            .header(AUTHORIZATION, format!("Bearer {}", h.tok_a))
            .body(Body::empty())
            .unwrap_or_else(|e| panic!("build req2: {e}"));
        let (st2, j2) = read_json(
            h.app
                .clone()
                .oneshot(req2)
                .await
                .unwrap_or_else(|e| panic!("oneshot2: {e}")),
        )
        .await;
        assert_eq!(st2, StatusCode::CREATED);
        assert_ne!(j2["amount"], j1["amount"]);
        assert_ne!(j2["unique_code"], j1["unique_code"]);
    }

    #[tokio::test]
    async fn payments_anti_idor_returns_404_for_other_user_on_all_endpoints() {
        let h = setup_payments_app().await;
        let order_a = h.orders.seed_order(h.user_a.id, 30_000, "PENDING").await;

        let create_req = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/orders/{}/payments", order_a.code))
            .header(AUTHORIZATION, format!("Bearer {}", h.tok_a))
            .body(Body::empty())
            .unwrap_or_else(|e| panic!("build create: {e}"));
        let (st, j) = read_json(
            h.app
                .clone()
                .oneshot(create_req)
                .await
                .unwrap_or_else(|e| panic!("oneshot create: {e}")),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let payment_id = j["payment_id"].as_str().unwrap_or("");

        for (method, path) in [
            ("POST", format!("/api/v1/orders/{}/payments", order_a.code)),
            (
                "GET",
                format!("/api/v1/orders/{}/payment-status", order_a.code),
            ),
            (
                "GET",
                format!("/api/v1/orders/{}/payments/qr.png", order_a.code),
            ),
            (
                "POST",
                format!("/api/v1/orders/{}/payments/report-paid", order_a.code),
            ),
            ("GET", format!("/api/v1/payments/{payment_id}/events")),
        ] {
            let req = Request::builder()
                .method(method)
                .uri(&path)
                .header(AUTHORIZATION, format!("Bearer {}", h.tok_b))
                .body(Body::empty())
                .unwrap_or_else(|e| panic!("build idor req: {e}"));
            let resp = h
                .app
                .clone()
                .oneshot(req)
                .await
                .unwrap_or_else(|e| panic!("oneshot idor: {e}"));
            assert_eq!(
                resp.status(),
                StatusCode::NOT_FOUND,
                "IDOR check failed for {method} {path}"
            );
        }
    }

    #[tokio::test]
    async fn payments_qr_png_returns_valid_png_magic_bytes_and_attachment_header() {
        let h = setup_payments_app().await;
        let order = h.orders.seed_order(h.user_a.id, 30_000, "PENDING").await;

        let create_req = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/orders/{}/payments", order.code))
            .header(AUTHORIZATION, format!("Bearer {}", h.tok_a))
            .body(Body::empty())
            .unwrap_or_else(|e| panic!("build create: {e}"));
        let _ = h
            .app
            .clone()
            .oneshot(create_req)
            .await
            .unwrap_or_else(|e| panic!("oneshot create: {e}"));

        let png_req = Request::builder()
            .method("GET")
            .uri(format!("/api/v1/orders/{}/payments/qr.png", order.code))
            .header(AUTHORIZATION, format!("Bearer {}", h.tok_a))
            .body(Body::empty())
            .unwrap_or_else(|e| panic!("build png req: {e}"));
        let resp = h
            .app
            .clone()
            .oneshot(png_req)
            .await
            .unwrap_or_else(|e| panic!("oneshot png: {e}"));

        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("image/png")
        );
        let expected_disp = format!("attachment; filename=\"qris-{}.png\"", order.code);
        assert_eq!(
            resp.headers()
                .get(CONTENT_DISPOSITION)
                .and_then(|v| v.to_str().ok()),
            Some(expected_disp.as_str())
        );

        let bytes = to_bytes(resp.into_body(), 2 * 1024 * 1024)
            .await
            .unwrap_or_else(|e| panic!("read png bytes: {e}"));
        assert!(bytes.len() > 100);
        assert_eq!(&bytes[..8], &PNG_MAGIC_BYTES);
    }

    #[tokio::test]
    async fn payments_report_paid_never_sets_status_to_paid_and_writes_audit() {
        let h = setup_payments_app().await;
        let order = h.orders.seed_order(h.user_a.id, 30_000, "PENDING").await;

        let create_req = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/orders/{}/payments", order.code))
            .header(AUTHORIZATION, format!("Bearer {}", h.tok_a))
            .body(Body::empty())
            .unwrap_or_else(|e| panic!("build create: {e}"));
        let (_, created) = read_json(
            h.app
                .clone()
                .oneshot(create_req)
                .await
                .unwrap_or_else(|e| panic!("oneshot create: {e}")),
        )
        .await;
        let payment_id: Uuid = created["payment_id"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .unwrap_or_else(|| panic!("valid payment_id"));

        let report_req = Request::builder()
            .method("POST")
            .uri(format!(
                "/api/v1/orders/{}/payments/report-paid",
                order.code
            ))
            .header(AUTHORIZATION, format!("Bearer {}", h.tok_a))
            .body(Body::empty())
            .unwrap_or_else(|e| panic!("build report req: {e}"));
        let (st, j) = read_json(
            h.app
                .clone()
                .oneshot(report_req)
                .await
                .unwrap_or_else(|e| panic!("oneshot report: {e}")),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(j["status"], "PENDING");
        assert!(j["customer_reported_paid_at"].is_string());

        // Double check server-authoritative payment-status endpoint still says PENDING.
        let status_req = Request::builder()
            .method("GET")
            .uri(format!("/api/v1/orders/{}/payment-status", order.code))
            .header(AUTHORIZATION, format!("Bearer {}", h.tok_a))
            .body(Body::empty())
            .unwrap_or_else(|e| panic!("build status req: {e}"));
        let (st_check, j_check) = read_json(
            h.app
                .clone()
                .oneshot(status_req)
                .await
                .unwrap_or_else(|e| panic!("oneshot status: {e}")),
        )
        .await;
        assert_eq!(st_check, StatusCode::OK);
        assert_eq!(j_check["payment_status"], "PENDING");
        assert_eq!(j_check["order_status"], "PENDING");
        assert!(j_check["customer_reported_paid_at"].is_string());

        let audits = h.payments.audits().await;
        assert_eq!(audits.len(), 1);
        assert_eq!(audits[0].0, h.user_a.id);
        assert_eq!(audits[0].1, "PAYMENT_CUSTOMER_REPORTED_PAID");
        assert_eq!(audits[0].2, payment_id);
    }

    #[tokio::test]
    async fn payments_sse_emits_live_paid_event_and_immediate_final_status() {
        let h = setup_payments_app().await;
        let order = h.orders.seed_order(h.user_a.id, 60_000, "PENDING").await;

        let create_req = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/orders/{}/payments", order.code))
            .header(AUTHORIZATION, format!("Bearer {}", h.tok_a))
            .body(Body::empty())
            .unwrap_or_else(|e| panic!("build create: {e}"));
        let (_, created) = read_json(
            h.app
                .clone()
                .oneshot(create_req)
                .await
                .unwrap_or_else(|e| panic!("oneshot create: {e}")),
        )
        .await;
        let payment_id: Uuid = created["payment_id"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .unwrap_or_else(|| panic!("valid payment_id"));
        let amount = created["amount"].as_i64().unwrap_or(0);

        // 1. Live SSE while PENDING: receives initial status event, then live `paid` event.
        let sse_req = Request::builder()
            .method("GET")
            .uri(format!("/api/v1/payments/{payment_id}/events"))
            .header(AUTHORIZATION, format!("Bearer {}", h.tok_a))
            .body(Body::empty())
            .unwrap_or_else(|e| panic!("build sse req: {e}"));
        let resp = h
            .app
            .clone()
            .oneshot(sse_req)
            .await
            .unwrap_or_else(|e| panic!("oneshot sse: {e}"));
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(
            resp.headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .starts_with("text/event-stream")
        );

        let events_clone = h.events.clone();
        let order_id = order.id;
        let order_code = order.code.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::milliseconds(30).to_std().unwrap_or_default()).await;
            events_clone
                .publish_payment_paid(
                    payment_id,
                    &PaymentPaidEvent {
                        payment_id,
                        order_id,
                        order_code,
                        amount: Rupiah::new(amount),
                        paid_at: Utc::now(),
                    },
                )
                .await;
        });

        let body_bytes = to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .unwrap_or_else(|e| panic!("read sse body: {e}"));
        let body_text = String::from_utf8_lossy(&body_bytes);
        assert!(body_text.contains("event: status"));
        assert!(body_text.contains("PENDING"));
        assert!(body_text.contains("event: paid"));
        assert!(body_text.contains(&payment_id.to_string()));

        // 2. Final SSE when already PAID: emits `event: paid` immediately and closes.
        h.payments.mark_paid_direct(payment_id).await;
        let sse_final_req = Request::builder()
            .method("GET")
            .uri(format!("/api/v1/payments/{payment_id}/events"))
            .header(AUTHORIZATION, format!("Bearer {}", h.tok_a))
            .body(Body::empty())
            .unwrap_or_else(|e| panic!("build final sse req: {e}"));
        let final_resp = h
            .app
            .clone()
            .oneshot(sse_final_req)
            .await
            .unwrap_or_else(|e| panic!("oneshot final sse: {e}"));
        assert_eq!(final_resp.status(), StatusCode::OK);
        let final_bytes = to_bytes(final_resp.into_body(), 1024 * 1024)
            .await
            .unwrap_or_else(|e| panic!("read final sse body: {e}"));
        let final_text = String::from_utf8_lossy(&final_bytes);
        assert!(final_text.contains("event: paid"));
        assert!(final_text.contains("PAID"));
    }
}
