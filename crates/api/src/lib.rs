//! REST API router (`/api/v1/*`), RBAC extractors, and utoipa OpenAPI schema.

pub mod auth;
pub mod error;

use axum::Router;
use axum::routing::post;
use ayobantu_services::AuthService;

pub use error::ApiError;

/// Shared state for `/api/v1/*` handlers.
#[derive(Clone)]
pub struct ApiState {
    pub auth: AuthService,
}

/// Builds the `/api/v1` REST API router.
pub fn api_router(state: ApiState) -> Router {
    Router::new()
        .route("/api/v1/auth/google", post(auth::google_login))
        .with_state(state)
}
