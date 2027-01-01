//! REST API router (`/api/v1/*`), RBAC extractors, and utoipa OpenAPI schema.

pub mod auth;
pub mod error;
pub mod rbac;

use axum::Router;
use axum::routing::{get, post};
use ayobantu_services::AuthService;

pub use error::ApiError;
pub use rbac::{AuthUser, RequireAdmin, RequireCourier, RequireCustomer, RequireManager};

/// Shared state for `/api/v1/*` handlers.
#[derive(Clone)]
pub struct ApiState {
    pub auth: AuthService,
}

/// Builds the `/api/v1` REST API router.
pub fn api_router(state: ApiState) -> Router {
    Router::new()
        .route("/api/v1/auth/google", post(auth::google_login))
        .route("/api/v1/auth/2fa/setup", post(auth::totp_setup))
        .route("/api/v1/auth/2fa/verify", post(auth::totp_verify))
        .route("/api/v1/auth/logout", post(auth::logout))
        .route("/api/v1/me", get(auth::get_me).delete(auth::delete_me))
        .with_state(state)
}
