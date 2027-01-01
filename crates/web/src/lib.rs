//! Server-side rendered Web Publik, Dashboard Manager, and Dashboard Admin (Askama + HTMX).

pub mod csrf;

use axum::{Router, middleware};
use ayobantu_services::AuthService;

pub use csrf::{CSRF_HEADER_NAME, csrf_guard, extract_session_cookie};

/// Shared state for Web SSR & HTMX handlers.
#[derive(Clone)]
pub struct WebState {
    pub auth: AuthService,
}

/// Builds the Web SSR router with CSRF protection middleware on mutating methods.
pub fn web_router(state: WebState) -> Router {
    Router::new()
        .layer(middleware::from_fn_with_state(state.clone(), csrf_guard))
        .with_state(state)
}
