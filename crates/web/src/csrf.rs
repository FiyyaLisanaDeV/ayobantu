//! Web SSR session cookie extractor and CSRF guard middleware for all state-changing Web/HTMX routes.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use ayobantu_services::{AuthService, WEB_SESSION_COOKIE_NAME};

use crate::WebState;

/// Header name accepted for HTMX / AJAX CSRF tokens.
pub const CSRF_HEADER_NAME: &str = "x-csrf-token";

/// Extracts the `ayobantu_session` cookie value from a `Cookie` header.
pub fn extract_session_cookie(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for pair in raw.split(';') {
        let mut parts = pair.trim().splitn(2, '=');
        let key = parts.next()?.trim();
        let val = parts.next()?.trim();
        if key == WEB_SESSION_COOKIE_NAME && !val.is_empty() {
            return Some(val.to_string());
        }
    }
    None
}

/// Axum middleware enforcing CSRF validation on all Web/HTMX state-changing methods
/// (`POST`, `PUT`, `PATCH`, `DELETE`) whenever a Web session cookie is present or required.
pub async fn csrf_guard(State(state): State<WebState>, req: Request, next: Next) -> Response {
    let is_safe = matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    if is_safe {
        return next.run(req).await;
    }

    let Some(session_id) = extract_session_cookie(req.headers()) else {
        return (
            StatusCode::FORBIDDEN,
            "Sesi web atau token CSRF tidak ditemukan.",
        )
            .into_response();
    };

    let Some(provided_csrf) = req
        .headers()
        .get(CSRF_HEADER_NAME)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return (StatusCode::FORBIDDEN, "Header X-CSRF-Token wajib diisi.").into_response();
    };

    match state.auth.get_web_session(&session_id).await {
        Ok(Some(session)) => {
            if AuthService::verify_csrf(&session, provided_csrf).is_ok() {
                next.run(req).await
            } else {
                (StatusCode::FORBIDDEN, "Token CSRF tidak valid.").into_response()
            }
        }
        Ok(None) => (StatusCode::UNAUTHORIZED, "Sesi web sudah kedaluwarsa.").into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Gagal memverifikasi sesi web.",
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use async_trait::async_trait;
    use axum::Router;
    use axum::body::Body;
    use axum::middleware;
    use axum::routing::{get, post};
    use ayobantu_db::UserRecord;
    use ayobantu_domain::UserRole;
    use ayobantu_services::{
        AuthConfig, AuthError, InMemoryAuthStore, MockGoogleVerifier, UserStore,
    };
    use tower::ServiceExt;
    use uuid::Uuid;

    struct DummyUserStore;

    #[async_trait]
    impl UserStore for DummyUserStore {
        async fn find_by_id(&self, _u: Uuid) -> Result<Option<UserRecord>, AuthError> {
            Ok(None)
        }
        async fn upsert_from_google(
            &self,
            _s: &str,
            _e: &str,
            _n: &str,
        ) -> Result<UserRecord, AuthError> {
            Err(AuthError::Unauthenticated)
        }
        async fn upsert_device_token(&self, _u: Uuid, _t: &str, _p: &str) -> Result<(), AuthError> {
            Ok(())
        }
        async fn list_hospital_ids(&self, _u: Uuid) -> Result<Vec<Uuid>, AuthError> {
            Ok(Vec::new())
        }
        async fn delete_device_tokens_for_user(&self, _u: Uuid) -> Result<(), AuthError> {
            Ok(())
        }
        async fn soft_delete_and_anonymize(&self, _u: Uuid) -> Result<bool, AuthError> {
            Ok(false)
        }
        async fn get_totp_secret(&self, _u: Uuid) -> Result<Option<String>, AuthError> {
            Ok(None)
        }
        async fn save_totp_secret(&self, _u: Uuid, _s: &str) -> Result<(), AuthError> {
            Ok(())
        }
        async fn enable_totp(&self, _u: Uuid) -> Result<chrono::DateTime<chrono::Utc>, AuthError> {
            Ok(chrono::Utc::now())
        }
        async fn record_totp_verified(&self, _u: Uuid) -> Result<(), AuthError> {
            Ok(())
        }
    }

    fn build_web_app() -> (Router, AuthService) {
        let cfg = AuthConfig {
            google_client_id: "test".into(),
            google_jwks_url: "https://example.invalid/certs".into(),
            google_auth_mock_enabled: true,
            session_cookie_secure: false,
            api_token_ttl_secs: 3600,
            web_session_ttl_secs: 3600,
            auth_rate_limit_max: 20,
            auth_rate_limit_window_secs: 60,
            totp_encryption_key: None,
        };
        let auth = AuthService::new(
            cfg,
            Arc::new(DummyUserStore),
            Arc::new(InMemoryAuthStore::default()),
            Arc::new(MockGoogleVerifier),
        );
        let state = WebState {
            auth: auth.clone(),
            home: crate::home::test_support::empty_home_service(),
        };
        let app = Router::new()
            .route("/web-ping", get(|| async { "ok" }))
            .route("/web-mutate", post(|| async { "mutated" }))
            .layer(middleware::from_fn_with_state(state.clone(), csrf_guard))
            .with_state(state);
        (app, auth)
    }

    #[tokio::test]
    async fn csrf_guard_allows_get_rejects_missing_csrf_and_accepts_valid_csrf() {
        let (app, auth) = build_web_app();

        // Safe GET passes without session or CSRF
        let get_req = Request::builder()
            .method("GET")
            .uri("/web-ping")
            .body(Body::empty());
        if let Ok(r) = get_req {
            let resp = app.clone().oneshot(r).await;
            assert_eq!(resp.ok().map(|r| r.status()), Some(StatusCode::OK));
        }

        // Create web session
        let sess = auth
            .create_web_session(Uuid::new_v4(), UserRole::Customer)
            .await;
        assert!(sess.is_ok());
        if let Ok(s) = sess {
            // POST without CSRF -> 403
            let bad_post = Request::builder()
                .method("POST")
                .uri("/web-mutate")
                .header(
                    header::COOKIE,
                    format!("{WEB_SESSION_COOKIE_NAME}={}", s.session_id),
                )
                .body(Body::empty());
            if let Ok(r) = bad_post {
                let resp = app.clone().oneshot(r).await;
                assert_eq!(resp.ok().map(|r| r.status()), Some(StatusCode::FORBIDDEN));
            }

            // POST with valid CSRF -> 200
            let good_post = Request::builder()
                .method("POST")
                .uri("/web-mutate")
                .header(
                    header::COOKIE,
                    format!("{WEB_SESSION_COOKIE_NAME}={}", s.session_id),
                )
                .header(CSRF_HEADER_NAME, &s.csrf_token)
                .body(Body::empty());
            if let Ok(r) = good_post {
                let resp = app.oneshot(r).await;
                assert_eq!(resp.ok().map(|r| r.status()), Some(StatusCode::OK));
            }
        }
    }
}
