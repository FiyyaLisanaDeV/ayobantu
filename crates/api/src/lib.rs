//! REST API router (`/api/v1/*`), RBAC extractors, and utoipa OpenAPI schema.

pub mod auth;
pub mod error;
pub mod hospitals;
pub mod rbac;

use axum::Router;
use axum::routing::{get, post};
use ayobantu_services::{AuthService, HospitalService};

pub use error::ApiError;
pub use rbac::{AuthUser, RequireAdmin, RequireCourier, RequireCustomer, RequireManager};

/// Shared state for `/api/v1/*` handlers.
#[derive(Clone)]
pub struct ApiState {
    pub auth: AuthService,
    pub hospitals: HospitalService,
}

/// Builds the `/api/v1` REST API router.
pub fn api_router(state: ApiState) -> Router {
    Router::new()
        .route("/api/v1/auth/google", post(auth::google_login))
        .route("/api/v1/auth/2fa/setup", post(auth::totp_setup))
        .route("/api/v1/auth/2fa/verify", post(auth::totp_verify))
        .route("/api/v1/auth/logout", post(auth::logout))
        .route("/api/v1/me", get(auth::get_me).delete(auth::delete_me))
        .route("/api/v1/hospitals", get(hospitals::list_public_hospitals))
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
        .with_state(state)
}
