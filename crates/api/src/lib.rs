//! REST API router (`/api/v1/*`), RBAC extractors, and utoipa OpenAPI schema.

pub mod auth;
pub mod error;
pub mod home;
pub mod hospitals;
pub mod openapi;
pub mod orders;
pub mod payments;
pub mod programs;
pub mod rbac;
pub mod webhooks;

use axum::Router;
use axum::routing::{get, post};
use ayobantu_services::{
    AuthService, HomeService, HospitalService, OrderService, PaymentService, ProgramService,
    WebhookService,
};

pub use error::ApiError;
pub use openapi::ApiDoc;
pub use rbac::{AuthUser, RequireAdmin, RequireCourier, RequireCustomer, RequireManager};

/// Shared state for `/api/v1/*` handlers.
#[derive(Clone)]
pub struct ApiState {
    pub auth: AuthService,
    pub hospitals: HospitalService,
    pub programs: ProgramService,
    pub home: HomeService,
    pub orders: OrderService,
    pub payments: PaymentService,
    pub webhooks: WebhookService,
}

/// Builds the `/api/v1` REST API router.
pub fn api_router(state: ApiState) -> Router {
    Router::new()
        .route("/api/v1/auth/google", post(auth::google_login))
        .route("/api/v1/auth/2fa/setup", post(auth::totp_setup))
        .route("/api/v1/auth/2fa/verify", post(auth::totp_verify))
        .route("/api/v1/auth/logout", post(auth::logout))
        .route("/api/v1/me", get(auth::get_me).delete(auth::delete_me))
        .route("/api/v1/home", get(home::get_public_home))
        .route("/api/v1/stats", get(home::get_public_stats))
        .route("/api/v1/hospitals", get(hospitals::list_public_hospitals))
        .route("/api/v1/programs/{slug}", get(programs::get_public_program))
        .route(
            "/api/v1/orders",
            get(orders::list_orders).post(orders::create_order),
        )
        .route("/api/v1/orders/{code}", get(orders::get_order))
        .route(
            "/api/v1/orders/{code}/payments",
            post(payments::create_order_payment),
        )
        .route(
            "/api/v1/orders/{code}/payment-status",
            get(payments::get_order_payment_status),
        )
        .route(
            "/api/v1/orders/{code}/payments/qr.png",
            get(payments::download_order_qr_png),
        )
        .route(
            "/api/v1/orders/{code}/payments/report-paid",
            post(payments::report_order_payment_paid),
        )
        .route(
            "/api/v1/payments/{id}/events",
            get(payments::payment_events_sse),
        )
        .route("/api/v1/webhooks/qris", post(webhooks::qris_webhook))
        .route(
            "/api/v1/webhooks/qris/heartbeat",
            post(webhooks::qris_relay_heartbeat),
        )
        .route(
            "/api/v1/admin/hospitals",
            get(hospitals::admin_list_hospitals).post(hospitals::admin_create_hospital),
        )
        .route(
            "/api/v1/admin/hospitals/{id}",
            get(hospitals::admin_get_hospital)
                .put(hospitals::admin_update_hospital)
                .delete(hospitals::admin_delete_hospital),
        )
        .route(
            "/api/v1/admin/wards",
            get(hospitals::admin_list_wards).post(hospitals::admin_create_ward),
        )
        .route(
            "/api/v1/admin/wards/{id}",
            get(hospitals::admin_get_ward)
                .put(hospitals::admin_update_ward)
                .delete(hospitals::admin_delete_ward),
        )
        .route(
            "/api/v1/admin/programs",
            get(programs::admin_list_programs).post(programs::admin_create_program),
        )
        .route(
            "/api/v1/admin/programs/{id}",
            get(programs::admin_get_program)
                .put(programs::admin_update_program)
                .delete(programs::admin_delete_program),
        )
        .route(
            "/api/v1/admin/packages",
            get(programs::admin_list_packages).post(programs::admin_create_package),
        )
        .route(
            "/api/v1/admin/packages/{id}",
            get(programs::admin_get_package)
                .put(programs::admin_update_package)
                .delete(programs::admin_delete_package),
        )
        .route(
            "/api/v1/admin/slides",
            get(home::admin_list_slides).post(home::admin_create_slide),
        )
        .route(
            "/api/v1/admin/slides/{id}",
            get(home::admin_get_slide)
                .put(home::admin_update_slide)
                .delete(home::admin_delete_slide),
        )
        .with_state(state)
}
