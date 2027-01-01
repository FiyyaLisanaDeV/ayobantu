//! Authentication endpoints (`/api/v1/auth/google`) with rate limiting and OpenAPI schema.

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use ayobantu_domain::{ApiErrorCode, ApiErrorResponse, UserRole};
use ayobantu_services::AuthenticatedUser;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::ApiState;
use crate::error::ApiError;

#[derive(Debug, Deserialize, ToSchema)]
pub struct GoogleLoginRequest {
    pub id_token: String,
    #[serde(default)]
    pub fcm_token: Option<String>,
    #[serde(default)]
    pub platform: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct AuthUserDto {
    pub id: Uuid,
    pub email: String,
    pub name: String,
    pub role: UserRole,
    pub totp_enabled: bool,
}

impl From<AuthenticatedUser> for AuthUserDto {
    fn from(u: AuthenticatedUser) -> Self {
        Self {
            id: u.id,
            email: u.email,
            name: u.name,
            role: u.role,
            totp_enabled: u.totp_enabled,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct GoogleLoginResponse {
    pub token: String,
    pub user: AuthUserDto,
}

/// Login atau registrasi otomatis nasabah menggunakan Google ID Token.
#[utoipa::path(
    post,
    path = "/api/v1/auth/google",
    tag = "Auth",
    request_body = GoogleLoginRequest,
    responses(
        (status = 200, description = "Berhasil masuk dan menerbitkan token API", body = GoogleLoginResponse),
        (status = 400, description = "Input tidak valid", body = ApiErrorResponse),
        (status = 401, description = "Token Google tidak valid", body = ApiErrorResponse),
        (status = 429, description = "Melebihi batas percobaan masuk", body = ApiErrorResponse)
    )
)]
pub async fn google_login(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Json(payload): Json<GoogleLoginRequest>,
) -> Result<Json<GoogleLoginResponse>, ApiError> {
    let client_key = extract_client_key(&headers);
    state.auth.check_auth_rate_limit(&client_key).await?;

    if payload.id_token.trim().is_empty() {
        return Err(ApiError::new(
            ApiErrorCode::ValidationError,
            "id_token Google wajib diisi.",
        ));
    }

    let output = state
        .auth
        .login_with_google(
            &payload.id_token,
            payload.fcm_token.as_deref(),
            payload.platform.as_deref(),
        )
        .await?;

    Ok(Json(GoogleLoginResponse {
        token: output.bearer_token,
        user: output.user.into(),
    }))
}

fn extract_client_key(headers: &HeaderMap) -> String {
    if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok())
        && let Some(first) = xff
            .split(',')
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    {
        return first.to_string();
    }
    if let Some(real_ip) = headers.get("x-real-ip").and_then(|v| v.to_str().ok())
        && !real_ip.trim().is_empty()
    {
        return real_ip.trim().to_string();
    }
    "unknown".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Arc;

    use async_trait::async_trait;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use ayobantu_db::UserRecord;
    use ayobantu_services::{
        AuthConfig, AuthError, AuthService, InMemoryAuthStore, MockGoogleVerifier, UserStore,
    };
    use chrono::Utc;
    use tokio::sync::RwLock;
    use tower::ServiceExt;

    #[derive(Default)]
    struct TestUserStore {
        users: RwLock<HashMap<String, UserRecord>>,
    }

    #[async_trait]
    impl UserStore for TestUserStore {
        async fn upsert_from_google(
            &self,
            google_sub: &str,
            email: &str,
            name: &str,
        ) -> Result<UserRecord, AuthError> {
            let mut map = self.users.write().await;
            let now = Utc::now();
            let rec = map
                .entry(google_sub.to_string())
                .or_insert_with(|| UserRecord {
                    id: Uuid::new_v4(),
                    google_sub: Some(google_sub.to_string()),
                    email: email.to_string(),
                    name: name.to_string(),
                    phone: None,
                    role: "customer".to_string(),
                    totp_enabled_at: None,
                    is_active: true,
                    deleted_at: None,
                    created_at: now,
                    updated_at: now,
                });
            Ok(rec.clone())
        }

        async fn upsert_device_token(
            &self,
            _user_id: Uuid,
            _token: &str,
            _platform: &str,
        ) -> Result<(), AuthError> {
            Ok(())
        }
    }

    fn build_test_router(rate_limit_max: u64) -> axum::Router {
        let cfg = AuthConfig {
            google_client_id: "test-client".into(),
            google_jwks_url: "https://example.invalid/certs".into(),
            google_auth_mock_enabled: true,
            session_cookie_secure: false,
            api_token_ttl_secs: 3600,
            web_session_ttl_secs: 3600,
            auth_rate_limit_max: rate_limit_max,
            auth_rate_limit_window_secs: 60,
        };
        let auth = AuthService::new(
            cfg,
            Arc::new(TestUserStore::default()),
            Arc::new(InMemoryAuthStore::default()),
            Arc::new(MockGoogleVerifier),
        );
        crate::api_router(ApiState { auth })
    }

    #[tokio::test]
    async fn google_login_returns_token_and_enforces_rate_limit() {
        let app = build_test_router(2);

        let req = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/google")
            .header("content-type", "application/json")
            .header("x-forwarded-for", "203.0.113.10")
            .body(Body::from(
                r#"{"id_token":"mock:sub-1:andi@example.com:Andi","platform":"android"}"#,
            ));
        assert!(req.is_ok());
        if let Ok(r) = req {
            let Ok(res) = app.clone().oneshot(r).await;
            assert_eq!(res.status(), StatusCode::OK);
        }

        // Second request with invalid token -> 401
        let req2 = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/google")
            .header("content-type", "application/json")
            .header("x-forwarded-for", "203.0.113.10")
            .body(Body::from(r#"{"id_token":"invalid-token"}"#));
        if let Ok(r) = req2 {
            let resp = app.clone().oneshot(r).await;
            assert_eq!(
                resp.ok().map(|r| r.status()),
                Some(StatusCode::UNAUTHORIZED)
            );
        }

        // Third request from same IP exceeds rate limit -> 429
        let req3 = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/google")
            .header("content-type", "application/json")
            .header("x-forwarded-for", "203.0.113.10")
            .body(Body::from(
                r#"{"id_token":"mock:sub-1:andi@example.com:Andi"}"#,
            ));
        if let Ok(r) = req3 {
            let resp = app.oneshot(r).await;
            assert_eq!(
                resp.ok().map(|r| r.status()),
                Some(StatusCode::TOO_MANY_REQUESTS)
            );
        }
    }
}
