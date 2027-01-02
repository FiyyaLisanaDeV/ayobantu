//! Authentication endpoints (`/api/v1/auth/google`) with rate limiting and OpenAPI schema.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use ayobantu_domain::{ApiErrorCode, ApiErrorResponse, UserRole};
use ayobantu_services::{AuthenticatedUser, UserProfile};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::ApiState;
use crate::error::ApiError;
use crate::rbac::AuthUser;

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

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct MeResponse {
    pub id: Uuid,
    pub email: String,
    pub name: String,
    pub phone: Option<String>,
    pub role: UserRole,
    pub totp_enabled: bool,
    pub hospital_ids: Vec<Uuid>,
}

impl From<UserProfile> for MeResponse {
    fn from(p: UserProfile) -> Self {
        Self {
            id: p.id,
            email: p.email,
            name: p.name,
            phone: p.phone,
            role: p.role,
            totp_enabled: p.totp_enabled,
            hospital_ids: p.hospital_ids,
        }
    }
}

/// Mengambil profil pengguna aktif, peran, status 2FA, dan cakupan rumah sakit.
#[utoipa::path(
    get,
    path = "/api/v1/me",
    tag = "Auth",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Profil pengguna aktif", body = MeResponse),
        (status = 401, description = "Belum terautentikasi", body = ApiErrorResponse),
        (status = 403, description = "Akun tidak aktif", body = ApiErrorResponse)
    )
)]
pub async fn get_me(
    State(state): State<ApiState>,
    auth: AuthUser,
) -> Result<Json<MeResponse>, ApiError> {
    let profile = state.auth.get_profile(auth.user_id).await?;
    Ok(Json(profile.into()))
}

/// Mencabut token bearer aktif dan menghapus token perangkat FCM terkait.
#[utoipa::path(
    post,
    path = "/api/v1/auth/logout",
    tag = "Auth",
    security(("bearer_auth" = [])),
    responses(
        (status = 204, description = "Berhasil keluar"),
        (status = 401, description = "Belum terautentikasi", body = ApiErrorResponse)
    )
)]
pub async fn logout(State(state): State<ApiState>, auth: AuthUser) -> Result<StatusCode, ApiError> {
    state
        .auth
        .logout_bearer(&auth.raw_token, auth.user_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Menghapus (soft-delete) dan menganonimkan data pribadi akun sesuai UU PDP & syarat Play Store.
/// Riwayat transaksi finansial tetap disimpan secara anonim.
#[utoipa::path(
    delete,
    path = "/api/v1/me",
    tag = "Auth",
    security(("bearer_auth" = [])),
    responses(
        (status = 204, description = "Akun berhasil dihapus dan dianonimkan"),
        (status = 401, description = "Belum terautentikasi", body = ApiErrorResponse),
        (status = 403, description = "Akun tidak aktif", body = ApiErrorResponse)
    )
)]
pub async fn delete_me(
    State(state): State<ApiState>,
    auth: AuthUser,
) -> Result<StatusCode, ApiError> {
    state
        .auth
        .delete_account(&auth.raw_token, auth.user_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct TotpSetupResponse {
    pub secret: String,
    pub otpauth_uri: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TotpVerifyRequest {
    pub code: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct TotpVerifyResponse {
    pub totp_enabled: bool,
    pub totp_verified: bool,
}

/// Menghasilkan secret TOTP terenkripsi AES-256-GCM dan URI `otpauth://` untuk Manajer atau Admin.
#[utoipa::path(
    post,
    path = "/api/v1/auth/2fa/setup",
    tag = "Auth",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Secret TOTP dan URI otpauth berhasil dibuat", body = TotpSetupResponse),
        (status = 401, description = "Belum terautentikasi", body = ApiErrorResponse),
        (status = 403, description = "Hanya berlaku untuk Manajer atau Admin", body = ApiErrorResponse)
    )
)]
pub async fn totp_setup(
    State(state): State<ApiState>,
    auth: AuthUser,
) -> Result<Json<TotpSetupResponse>, ApiError> {
    let output = state.auth.setup_totp(auth.user_id).await?;
    Ok(Json(TotpSetupResponse {
        secret: output.secret_base32,
        otpauth_uri: output.otpauth_uri,
    }))
}

/// Memverifikasi kode 6 digit TOTP, mengaktifkan 2FA akun, dan menandai sesi/token aktif lolos 2FA.
#[utoipa::path(
    post,
    path = "/api/v1/auth/2fa/verify",
    tag = "Auth",
    security(("bearer_auth" = [])),
    request_body = TotpVerifyRequest,
    responses(
        (status = 200, description = "2FA TOTP berhasil diverifikasi untuk sesi aktif", body = TotpVerifyResponse),
        (status = 400, description = "Kode TOTP tidak valid atau setup belum dimulai", body = ApiErrorResponse),
        (status = 401, description = "Belum terautentikasi", body = ApiErrorResponse),
        (status = 403, description = "Hanya berlaku untuk Manajer atau Admin", body = ApiErrorResponse),
        (status = 429, description = "Terlalu banyak percobaan verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn totp_verify(
    State(state): State<ApiState>,
    auth: AuthUser,
    Json(payload): Json<TotpVerifyRequest>,
) -> Result<Json<TotpVerifyResponse>, ApiError> {
    if payload.code.trim().is_empty() {
        return Err(ApiError::new(
            ApiErrorCode::ValidationError,
            "Kode verifikasi 2FA TOTP 6 digit wajib diisi.",
        ));
    }

    let output = state
        .auth
        .verify_totp_for_bearer(&auth.raw_token, auth.user_id, &payload.code)
        .await?;

    Ok(Json(TotpVerifyResponse {
        totp_enabled: output.totp_enabled,
        totp_verified: output.totp_verified,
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
        async fn find_by_id(&self, user_id: Uuid) -> Result<Option<UserRecord>, AuthError> {
            let map = self.users.read().await;
            Ok(map
                .values()
                .find(|u| u.id == user_id && u.deleted_at.is_none())
                .cloned())
        }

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

        async fn list_hospital_ids(&self, _user_id: Uuid) -> Result<Vec<Uuid>, AuthError> {
            Ok(Vec::new())
        }

        async fn delete_device_tokens_for_user(&self, _user_id: Uuid) -> Result<(), AuthError> {
            Ok(())
        }

        async fn soft_delete_and_anonymize(&self, user_id: Uuid) -> Result<bool, AuthError> {
            let mut map = self.users.write().await;
            let mut found = false;
            for u in map.values_mut() {
                if u.id == user_id && u.deleted_at.is_none() {
                    u.google_sub = None;
                    u.email = format!("deleted-{user_id}@anonymized.invalid");
                    u.name = "Akun Dihapus".to_string();
                    u.phone = None;
                    u.is_active = false;
                    u.deleted_at = Some(Utc::now());
                    found = true;
                }
            }
            Ok(found)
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

        async fn enable_totp(
            &self,
            _user_id: Uuid,
        ) -> Result<chrono::DateTime<chrono::Utc>, AuthError> {
            Ok(Utc::now())
        }

        async fn record_totp_verified(&self, _user_id: Uuid) -> Result<(), AuthError> {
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
            totp_encryption_key: Some([11u8; ayobantu_services::TOTP_KEY_LEN]),
        };
        let auth = AuthService::new(
            cfg,
            Arc::new(TestUserStore::default()),
            Arc::new(InMemoryAuthStore::default()),
            Arc::new(MockGoogleVerifier),
        );
        crate::api_router(ApiState {
            auth,
            hospitals: crate::hospitals::tests::noop_hospital_service(),
            programs: crate::programs::tests::noop_program_service(),
            home: crate::home::tests::noop_home_service(),
            orders: crate::orders::tests::noop_order_service(),
            payments: crate::payments::tests::noop_payment_service(),
            webhooks: ayobantu_services::WebhookService::noop_for_test(),
        })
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
