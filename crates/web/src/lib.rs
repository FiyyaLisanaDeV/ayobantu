//! Server-side rendered Web Publik, Dashboard Manager, and Dashboard Admin (Askama + HTMX).

pub mod csrf;
pub mod home;
pub mod static_assets;
pub mod totp;

use axum::routing::{get, post};
use axum::{Router, middleware};
use ayobantu_services::{AuthService, HomeService};

pub use csrf::{CSRF_HEADER_NAME, csrf_guard, extract_session_cookie};
pub use totp::require_web_2fa_session;

/// Shared state for Web SSR & HTMX handlers.
#[derive(Clone)]
pub struct WebState {
    pub auth: AuthService,
    pub home: HomeService,
}

/// Builds the Web SSR router with static assets, public Guest-First routes,
/// and CSRF protection middleware on mutating methods.
pub fn web_router(state: WebState) -> Router {
    Router::new()
        .route("/", get(home::home_page))
        .route("/favicon.ico", get(static_assets::favicon))
        .route("/static/app.css", get(static_assets::app_css))
        .route("/static/htmx.min.js", get(static_assets::htmx_js))
        .route(
            "/static/icons/bottles-3.svg",
            get(static_assets::bottles_3_svg),
        )
        .route(
            "/static/icons/bottle-1.svg",
            get(static_assets::bottle_1_svg),
        )
        .route(
            "/static/icons/wave-divider.svg",
            get(static_assets::wave_divider_svg),
        )
        .route("/auth/2fa", get(totp::totp_page))
        .route("/auth/2fa/setup", post(totp::totp_setup_post))
        .route("/auth/2fa/verify", post(totp::totp_verify_post))
        .layer(middleware::from_fn_with_state(state.clone(), csrf_guard))
        .with_state(state)
}
