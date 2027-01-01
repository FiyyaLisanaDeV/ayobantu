//! Server-side rendered Web Publik, Dashboard Manager, and Dashboard Admin (Askama + HTMX).

pub mod csrf;
pub mod totp;

use axum::routing::{get, post};
use axum::{Router, middleware};
use ayobantu_services::AuthService;

pub use csrf::{CSRF_HEADER_NAME, csrf_guard, extract_session_cookie};
pub use totp::require_web_2fa_session;

/// Shared state for Web SSR & HTMX handlers.
#[derive(Clone)]
pub struct WebState {
    pub auth: AuthService,
}

/// Builds the Web SSR router with CSRF protection middleware on mutating methods.
pub fn web_router(state: WebState) -> Router {
    Router::new()
        .route("/auth/2fa", get(totp::totp_page))
        .route("/auth/2fa/setup", post(totp::totp_setup_post))
        .route("/auth/2fa/verify", post(totp::totp_verify_post))
        .layer(middleware::from_fn_with_state(state.clone(), csrf_guard))
        .with_state(state)
}
