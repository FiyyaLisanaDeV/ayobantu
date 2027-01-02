//! Role-based access control (RBAC) Axum extractors for `/api/v1/*`.
//!
//! Matches the 5-role matrix in `docs/00-product-and-specs.md` §5:
//! - `AuthUser`: any valid active authenticated user (Bearer token).
//! - `RequireCustomer`: any authenticated active user (customer, courier, manager, admin).
//! - `RequireCourier`: strictly `UserRole::Courier`.
//! - `RequireManager`: `UserRole::Manager` (with `scoped_hospital_ids` from `user_hospitals`) or `UserRole::Admin`, strictly requiring verified 2FA TOTP (`403 TOTP_REQUIRED`).
//! - `RequireAdmin`: strictly `UserRole::Admin`, strictly requiring verified 2FA TOTP (`403 TOTP_REQUIRED`).

use axum::extract::FromRequestParts;
use axum::http::HeaderMap;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use ayobantu_domain::{ApiErrorCode, UserRole};
use uuid::Uuid;

use crate::ApiState;
use crate::error::ApiError;

/// Extracts the raw token from an `Authorization: Bearer <token>` header.
pub fn extract_bearer_token(headers: &HeaderMap) -> Option<&str> {
    let raw = headers.get(AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = raw.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("Bearer") {
        return None;
    }
    let token = token.trim();
    if token.is_empty() { None } else { Some(token) }
}

/// Verified authenticated user resolved from an opaque Bearer token + active DB user check.
#[derive(Debug, Clone)]
pub struct AuthUser {
    pub user_id: Uuid,
    pub role: UserRole,
    pub totp_verified: bool,
    pub totp_enabled: bool,
    pub raw_token: String,
}

impl FromRequestParts<ApiState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &ApiState,
    ) -> Result<Self, Self::Rejection> {
        let raw_token = extract_bearer_token(&parts.headers).ok_or_else(|| {
            ApiError::new(
                ApiErrorCode::Unauthenticated,
                "Header Authorization Bearer wajib disertakan.",
            )
        })?;

        let session = state.auth.authenticate_bearer(raw_token).await?;
        let user = state.auth.find_active_user(session.user_id).await?;

        Ok(Self {
            user_id: user.id,
            role: user.parsed_role(),
            totp_verified: session.totp_verified,
            totp_enabled: user.totp_enabled_at.is_some(),
            raw_token: raw_token.to_string(),
        })
    }
}

/// Extractor for customer-scoped actions (ordering & viewing own orders).
/// Per `docs/00-product-and-specs.md` §5, any authenticated role may buy/order for themselves.
#[derive(Debug, Clone)]
pub struct RequireCustomer(pub AuthUser);

impl FromRequestParts<ApiState> for RequireCustomer {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &ApiState,
    ) -> Result<Self, Self::Rejection> {
        let user = AuthUser::from_request_parts(parts, state).await?;
        Ok(Self(user))
    }
}

/// Extractor restricting access strictly to couriers (`UserRole::Courier`).
#[derive(Debug, Clone)]
pub struct RequireCourier(pub AuthUser);

impl FromRequestParts<ApiState> for RequireCourier {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &ApiState,
    ) -> Result<Self, Self::Rejection> {
        let user = AuthUser::from_request_parts(parts, state).await?;
        if user.role != UserRole::Courier {
            return Err(ApiError::new(
                ApiErrorCode::Forbidden,
                "Akses khusus petugas pengantar.",
            ));
        }
        Ok(Self(user))
    }
}

/// Extractor for hospital managers (loads `scoped_hospital_ids` from `user_hospitals`) and admins.
/// Strictly rejects callers with `403 TOTP_REQUIRED` unless 2FA is enabled AND verified in this session.
#[derive(Debug, Clone)]
pub struct RequireManager {
    pub user: AuthUser,
    pub scoped_hospital_ids: Vec<Uuid>,
}

impl RequireManager {
    /// Returns `true` if the caller is an admin or assigned to `hospital_id`.
    pub fn can_access_hospital(&self, hospital_id: Uuid) -> bool {
        self.user.role == UserRole::Admin || self.scoped_hospital_ids.contains(&hospital_id)
    }
}

impl FromRequestParts<ApiState> for RequireManager {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &ApiState,
    ) -> Result<Self, Self::Rejection> {
        let user = AuthUser::from_request_parts(parts, state).await?;
        match user.role {
            UserRole::Manager => {
                if !user.totp_enabled || !user.totp_verified {
                    return Err(ApiError::new(
                        ApiErrorCode::TotpRequired,
                        "Verifikasi 2FA TOTP wajib diselesaikan sebelum mengakses fitur manajer.",
                    ));
                }
                let scoped_hospital_ids = state.auth.list_hospital_ids(user.user_id).await?;
                Ok(Self {
                    user,
                    scoped_hospital_ids,
                })
            }
            UserRole::Admin => {
                if !user.totp_enabled || !user.totp_verified {
                    return Err(ApiError::new(
                        ApiErrorCode::TotpRequired,
                        "Verifikasi 2FA TOTP wajib diselesaikan sebelum mengakses fitur manajer.",
                    ));
                }
                Ok(Self {
                    user,
                    scoped_hospital_ids: Vec::new(),
                })
            }
            _ => Err(ApiError::new(
                ApiErrorCode::Forbidden,
                "Akses khusus manajer rumah sakit atau admin.",
            )),
        }
    }
}

/// Extractor restricting access strictly to administrators (`UserRole::Admin`) with verified 2FA TOTP.
#[derive(Debug, Clone)]
pub struct RequireAdmin(pub AuthUser);

impl FromRequestParts<ApiState> for RequireAdmin {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &ApiState,
    ) -> Result<Self, Self::Rejection> {
        let user = AuthUser::from_request_parts(parts, state).await?;
        if user.role != UserRole::Admin {
            return Err(ApiError::new(
                ApiErrorCode::Forbidden,
                "Akses khusus admin.",
            ));
        }
        if !user.totp_enabled || !user.totp_verified {
            return Err(ApiError::new(
                ApiErrorCode::TotpRequired,
                "Verifikasi 2FA TOTP wajib diselesaikan sebelum mengakses fitur admin.",
            ));
        }
        Ok(Self(user))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Arc;

    use async_trait::async_trait;
    use axum::Router;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use axum::routing::{get, post};
    use ayobantu_db::UserRecord;
    use ayobantu_services::{
        ApiTokenSession, AuthConfig, AuthError, AuthService, AuthStore, InMemoryAuthStore,
        MockGoogleVerifier, TOTP_KEY_LEN, TotpCipher, UserStore, auth::hash_token, build_totp,
    };
    use chrono::{DateTime, Utc};
    use tokio::sync::RwLock;
    use tower::ServiceExt;

    const TEST_TOTP_KEY: [u8; TOTP_KEY_LEN] = [17u8; TOTP_KEY_LEN];

    #[derive(Default)]
    struct RbacTestUserStore {
        users: RwLock<HashMap<Uuid, UserRecord>>,
        devices: RwLock<Vec<(Uuid, String, String)>>,
        hospitals: RwLock<HashMap<Uuid, Vec<Uuid>>>,
        totp_secrets: RwLock<HashMap<Uuid, String>>,
        audit_events: RwLock<Vec<(Uuid, String)>>,
    }

    impl RbacTestUserStore {
        async fn seed_user(&self, role: &str, email: &str, hospital_ids: Vec<Uuid>) -> UserRecord {
            self.seed_user_with_totp(role, email, hospital_ids, false)
                .await
        }

        async fn seed_user_with_totp(
            &self,
            role: &str,
            email: &str,
            hospital_ids: Vec<Uuid>,
            totp_enabled: bool,
        ) -> UserRecord {
            let now = Utc::now();
            let rec = UserRecord {
                id: Uuid::new_v4(),
                google_sub: Some(format!("sub-{email}")),
                email: email.to_string(),
                name: format!("User {role}"),
                phone: Some("081234567890".to_string()),
                role: role.to_string(),
                totp_enabled_at: if totp_enabled { Some(now) } else { None },
                is_active: true,
                deleted_at: None,
                created_at: now,
                updated_at: now,
            };
            self.users.write().await.insert(rec.id, rec.clone());
            self.devices
                .write()
                .await
                .push((rec.id, format!("fcm-{role}"), "android".to_string()));
            if !hospital_ids.is_empty() {
                self.hospitals.write().await.insert(rec.id, hospital_ids);
            }
            rec
        }
    }

    #[async_trait]
    impl UserStore for RbacTestUserStore {
        async fn find_by_id(&self, user_id: Uuid) -> Result<Option<UserRecord>, AuthError> {
            Ok(self
                .users
                .read()
                .await
                .get(&user_id)
                .filter(|u| u.deleted_at.is_none())
                .cloned())
        }

        async fn upsert_from_google(
            &self,
            google_sub: &str,
            email: &str,
            name: &str,
        ) -> Result<UserRecord, AuthError> {
            let mut map = self.users.write().await;
            if let Some(existing) = map
                .values()
                .find(|u| u.google_sub.as_deref() == Some(google_sub))
            {
                return Ok(existing.clone());
            }
            let now = Utc::now();
            let rec = UserRecord {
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
            };
            map.insert(rec.id, rec.clone());
            Ok(rec)
        }

        async fn upsert_device_token(
            &self,
            user_id: Uuid,
            token: &str,
            platform: &str,
        ) -> Result<(), AuthError> {
            self.devices
                .write()
                .await
                .push((user_id, token.to_string(), platform.to_string()));
            Ok(())
        }

        async fn list_hospital_ids(&self, user_id: Uuid) -> Result<Vec<Uuid>, AuthError> {
            Ok(self
                .hospitals
                .read()
                .await
                .get(&user_id)
                .cloned()
                .unwrap_or_default())
        }

        async fn delete_device_tokens_for_user(&self, user_id: Uuid) -> Result<(), AuthError> {
            self.devices
                .write()
                .await
                .retain(|(uid, _, _)| *uid != user_id);
            Ok(())
        }

        async fn soft_delete_and_anonymize(&self, user_id: Uuid) -> Result<bool, AuthError> {
            let mut map = self.users.write().await;
            let Some(u) = map.get_mut(&user_id) else {
                return Ok(false);
            };
            if u.deleted_at.is_some() {
                return Ok(false);
            }
            u.google_sub = None;
            u.email = format!("deleted-{user_id}@anonymized.invalid");
            u.name = "Akun Dihapus".to_string();
            u.phone = None;
            u.totp_enabled_at = None;
            u.is_active = false;
            u.deleted_at = Some(Utc::now());
            u.updated_at = Utc::now();
            drop(map);
            self.devices
                .write()
                .await
                .retain(|(uid, _, _)| *uid != user_id);
            self.hospitals.write().await.remove(&user_id);
            self.totp_secrets.write().await.remove(&user_id);
            Ok(true)
        }

        async fn get_totp_secret(&self, user_id: Uuid) -> Result<Option<String>, AuthError> {
            Ok(self.totp_secrets.read().await.get(&user_id).cloned())
        }

        async fn save_totp_secret(
            &self,
            user_id: Uuid,
            encrypted_secret: &str,
        ) -> Result<(), AuthError> {
            self.totp_secrets
                .write()
                .await
                .insert(user_id, encrypted_secret.to_string());
            self.audit_events
                .write()
                .await
                .push((user_id, "TOTP_SETUP_INITIATED".to_string()));
            Ok(())
        }

        async fn enable_totp(&self, user_id: Uuid) -> Result<DateTime<Utc>, AuthError> {
            let now = Utc::now();
            if let Some(u) = self.users.write().await.get_mut(&user_id) {
                u.totp_enabled_at = Some(now);
            }
            self.audit_events
                .write()
                .await
                .push((user_id, "TOTP_ENABLED".to_string()));
            Ok(now)
        }

        async fn record_totp_verified(&self, user_id: Uuid) -> Result<(), AuthError> {
            self.audit_events
                .write()
                .await
                .push((user_id, "TOTP_VERIFIED".to_string()));
            Ok(())
        }
    }

    async fn issue_token(store: &InMemoryAuthStore, user: &UserRecord, raw_token: &str) {
        issue_token_with_totp(store, user, raw_token, false).await;
    }

    async fn issue_token_with_totp(
        store: &InMemoryAuthStore,
        user: &UserRecord,
        raw_token: &str,
        totp_verified: bool,
    ) {
        let session = ApiTokenSession {
            user_id: user.id,
            role: user.parsed_role(),
            totp_verified,
        };
        let _ = store
            .put_api_token(&hash_token(raw_token), &session, 3600)
            .await;
    }

    fn build_rbac_test_app() -> (Router, Arc<RbacTestUserStore>, Arc<InMemoryAuthStore>) {
        let users = Arc::new(RbacTestUserStore::default());
        let store = Arc::new(InMemoryAuthStore::default());
        let cfg = AuthConfig {
            google_client_id: "test-client".into(),
            google_jwks_url: "https://example.invalid/certs".into(),
            google_auth_mock_enabled: true,
            session_cookie_secure: false,
            api_token_ttl_secs: 3600,
            web_session_ttl_secs: 3600,
            auth_rate_limit_max: 50,
            auth_rate_limit_window_secs: 60,
            totp_encryption_key: Some(TEST_TOTP_KEY),
        };
        let auth = AuthService::new(
            cfg,
            users.clone(),
            store.clone(),
            Arc::new(MockGoogleVerifier),
        );
        let state = ApiState {
            auth,
            hospitals: crate::hospitals::tests::noop_hospital_service(),
            programs: crate::programs::tests::noop_program_service(),
            home: crate::home::tests::noop_home_service(),
            orders: crate::orders::tests::noop_order_service(),
            payments: crate::payments::tests::noop_payment_service(),
            webhooks: ayobantu_services::WebhookService::noop_for_test(),
        };

        let app = crate::api_router(state.clone()).merge(
            Router::new()
                .route(
                    "/test/customer",
                    get(|_: RequireCustomer| async { StatusCode::OK }),
                )
                .route(
                    "/test/courier",
                    get(|_: RequireCourier| async { StatusCode::OK }),
                )
                .route(
                    "/test/manager",
                    get(|m: RequireManager| async move {
                        let count = m.scoped_hospital_ids.len();
                        (StatusCode::OK, count.to_string())
                    }),
                )
                .route(
                    "/test/manager/hospital",
                    post(|m: RequireManager, body: String| async move {
                        let Ok(hid) = body.parse::<Uuid>() else {
                            return StatusCode::BAD_REQUEST;
                        };
                        if m.can_access_hospital(hid) {
                            StatusCode::OK
                        } else {
                            StatusCode::FORBIDDEN
                        }
                    }),
                )
                .route(
                    "/test/admin",
                    get(|_: RequireAdmin| async { StatusCode::OK }),
                )
                .with_state(state),
        );

        (app, users, store)
    }

    #[tokio::test]
    async fn rbac_extractors_enforce_role_matrix_and_hospital_scoping() {
        let (app, users, store) = build_rbac_test_app();
        let rs_a = Uuid::new_v4();
        let rs_b = Uuid::new_v4();

        let customer = users.seed_user("customer", "c@example.com", vec![]).await;
        let courier = users
            .seed_user("courier", "k@example.com", vec![rs_a])
            .await;
        let manager = users
            .seed_user_with_totp("manager", "m@example.com", vec![rs_a], true)
            .await;
        let admin = users
            .seed_user_with_totp("admin", "a@example.com", vec![], true)
            .await;

        issue_token(&store, &customer, "tok-customer").await;
        issue_token(&store, &courier, "tok-courier").await;
        issue_token_with_totp(&store, &manager, "tok-manager", true).await;
        issue_token_with_totp(&store, &admin, "tok-admin", true).await;

        // Missing header -> 401
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/test/customer")
                    .body(Body::empty())
                    .unwrap_or_default(),
            )
            .await;
        assert_eq!(res.ok().map(|r| r.status()), Some(StatusCode::UNAUTHORIZED));

        // RequireCustomer allows all authenticated roles
        for tok in ["tok-customer", "tok-courier", "tok-manager", "tok-admin"] {
            let res = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri("/test/customer")
                        .header(AUTHORIZATION, format!("Bearer {tok}"))
                        .body(Body::empty())
                        .unwrap_or_default(),
                )
                .await;
            assert_eq!(res.ok().map(|r| r.status()), Some(StatusCode::OK));
        }

        // RequireCourier allows only courier
        let cases = [
            ("tok-courier", StatusCode::OK),
            ("tok-customer", StatusCode::FORBIDDEN),
            ("tok-manager", StatusCode::FORBIDDEN),
            ("tok-admin", StatusCode::FORBIDDEN),
        ];
        for (tok, expected) in cases {
            let res = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri("/test/courier")
                        .header(AUTHORIZATION, format!("Bearer {tok}"))
                        .body(Body::empty())
                        .unwrap_or_default(),
                )
                .await;
            assert_eq!(res.ok().map(|r| r.status()), Some(expected));
        }

        // RequireManager scoping check
        let res_allowed = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/test/manager/hospital")
                    .header(AUTHORIZATION, "Bearer tok-manager")
                    .body(Body::from(rs_a.to_string()))
                    .unwrap_or_default(),
            )
            .await;
        assert_eq!(res_allowed.ok().map(|r| r.status()), Some(StatusCode::OK));

        let res_denied = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/test/manager/hospital")
                    .header(AUTHORIZATION, "Bearer tok-manager")
                    .body(Body::from(rs_b.to_string()))
                    .unwrap_or_default(),
            )
            .await;
        assert_eq!(
            res_denied.ok().map(|r| r.status()),
            Some(StatusCode::FORBIDDEN)
        );

        // Admin passes RequireManager for any hospital
        let res_admin_rs_b = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/test/manager/hospital")
                    .header(AUTHORIZATION, "Bearer tok-admin")
                    .body(Body::from(rs_b.to_string()))
                    .unwrap_or_default(),
            )
            .await;
        assert_eq!(
            res_admin_rs_b.ok().map(|r| r.status()),
            Some(StatusCode::OK)
        );

        // RequireAdmin allows only admin
        for (tok, expected) in [
            ("tok-admin", StatusCode::OK),
            ("tok-manager", StatusCode::FORBIDDEN),
            ("tok-courier", StatusCode::FORBIDDEN),
            ("tok-customer", StatusCode::FORBIDDEN),
        ] {
            let res = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri("/test/admin")
                        .header(AUTHORIZATION, format!("Bearer {tok}"))
                        .body(Body::empty())
                        .unwrap_or_default(),
                )
                .await;
            assert_eq!(res.ok().map(|r| r.status()), Some(expected));
        }
    }

    #[tokio::test]
    async fn rbac_me_and_logout_revoke_token_and_clear_device_tokens() {
        let (app, users, store) = build_rbac_test_app();
        let rs_a = Uuid::new_v4();
        let manager = users
            .seed_user("manager", "mgr@example.com", vec![rs_a])
            .await;
        issue_token(&store, &manager, "tok-mgr").await;

        // GET /api/v1/me returns profile + hospital_ids
        let me_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/me")
                    .header(AUTHORIZATION, "Bearer tok-mgr")
                    .body(Body::empty())
                    .unwrap_or_default(),
            )
            .await;
        let Ok(me_resp) = me_res;
        assert_eq!(me_resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(me_resp.into_body(), usize::MAX)
            .await
            .unwrap_or_default();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();
        assert_eq!(json["role"], "manager");
        assert_eq!(json["totp_enabled"], false);
        assert_eq!(json["hospital_ids"][0], rs_a.to_string());

        // POST /api/v1/auth/logout revokes token + removes device_tokens
        let logout_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/auth/logout")
                    .header(AUTHORIZATION, "Bearer tok-mgr")
                    .body(Body::empty())
                    .unwrap_or_default(),
            )
            .await;
        assert_eq!(
            logout_res.ok().map(|r| r.status()),
            Some(StatusCode::NO_CONTENT)
        );
        assert!(users.devices.read().await.is_empty());

        // Token is now rejected with 401
        let after_logout = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/me")
                    .header(AUTHORIZATION, "Bearer tok-mgr")
                    .body(Body::empty())
                    .unwrap_or_default(),
            )
            .await;
        assert_eq!(
            after_logout.ok().map(|r| r.status()),
            Some(StatusCode::UNAUTHORIZED)
        );
    }

    #[tokio::test]
    async fn rbac_delete_me_soft_deletes_anonymizes_pii_and_blocks_all_tokens() {
        let (app, users, store) = build_rbac_test_app();
        let customer = users
            .seed_user("customer", "budi@example.com", vec![])
            .await;
        issue_token(&store, &customer, "tok-dev1").await;
        issue_token(&store, &customer, "tok-dev2").await;

        let del_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/api/v1/me")
                    .header(AUTHORIZATION, "Bearer tok-dev1")
                    .body(Body::empty())
                    .unwrap_or_default(),
            )
            .await;
        assert_eq!(
            del_res.ok().map(|r| r.status()),
            Some(StatusCode::NO_CONTENT)
        );

        // PII is anonymized and user is soft-deleted
        let users_map = users.users.read().await;
        let stored = users_map.get(&customer.id);
        assert!(stored.is_some());
        if let Some(u) = stored {
            assert!(u.google_sub.is_none());
            assert_eq!(u.name, "Akun Dihapus");
            assert!(u.phone.is_none());
            assert!(u.email.ends_with("@anonymized.invalid"));
            assert!(!u.is_active);
            assert!(u.deleted_at.is_some());
        }
        drop(users_map);
        assert!(users.devices.read().await.is_empty());

        // Both active device token and second device token are rejected with 401
        for tok in ["tok-dev1", "tok-dev2"] {
            let res = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/v1/me")
                        .header(AUTHORIZATION, format!("Bearer {tok}"))
                        .body(Body::empty())
                        .unwrap_or_default(),
                )
                .await;
            assert_eq!(res.ok().map(|r| r.status()), Some(StatusCode::UNAUTHORIZED));
        }
    }

    #[tokio::test]
    async fn totp_required_blocks_unverified_manager_and_admin() {
        let (app, users, store) = build_rbac_test_app();
        let rs_a = Uuid::new_v4();

        // Manager without 2FA setup at all
        let mgr_no_2fa = users
            .seed_user_with_totp("manager", "mgr-no2fa@example.com", vec![rs_a], false)
            .await;
        // Manager with 2FA enabled in DB, but current session not yet verified
        let mgr_unverified = users
            .seed_user_with_totp("manager", "mgr-unver@example.com", vec![rs_a], true)
            .await;
        // Admin without 2FA verified in current session
        let admin_unverified = users
            .seed_user_with_totp("admin", "adm-unver@example.com", vec![], true)
            .await;

        issue_token_with_totp(&store, &mgr_no_2fa, "tok-mgr-no2fa", false).await;
        issue_token_with_totp(&store, &mgr_unverified, "tok-mgr-unver", false).await;
        issue_token_with_totp(&store, &admin_unverified, "tok-adm-unver", false).await;

        for (uri, tok) in [
            ("/test/manager", "tok-mgr-no2fa"),
            ("/test/manager", "tok-mgr-unver"),
            ("/test/manager", "tok-adm-unver"),
            ("/test/admin", "tok-adm-unver"),
        ] {
            let res = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(uri)
                        .header(AUTHORIZATION, format!("Bearer {tok}"))
                        .body(Body::empty())
                        .unwrap_or_default(),
                )
                .await;
            let Ok(resp) = res;
            assert_eq!(resp.status(), StatusCode::FORBIDDEN);
            let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
                .await
                .unwrap_or_default();
            let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();
            assert_eq!(json["code"], "TOTP_REQUIRED");
        }
    }

    #[tokio::test]
    async fn totp_setup_and_verify_unlocks_access_and_records_audit() {
        let (app, users, store) = build_rbac_test_app();
        let rs_a = Uuid::new_v4();

        let admin = users
            .seed_user_with_totp("admin", "admin-2fa@ayobantu.local", vec![rs_a], false)
            .await;
        issue_token_with_totp(&store, &admin, "tok-adm-flow", false).await;

        // Before 2FA setup, /test/admin is blocked with 403 TOTP_REQUIRED
        let blocked = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/test/admin")
                    .header(AUTHORIZATION, "Bearer tok-adm-flow")
                    .body(Body::empty())
                    .unwrap_or_default(),
            )
            .await;
        assert_eq!(
            blocked.ok().map(|r| r.status()),
            Some(StatusCode::FORBIDDEN)
        );

        // 1. POST /api/v1/auth/2fa/setup
        let setup_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/auth/2fa/setup")
                    .header(AUTHORIZATION, "Bearer tok-adm-flow")
                    .body(Body::empty())
                    .unwrap_or_default(),
            )
            .await;
        let Ok(setup_resp) = setup_res;
        assert_eq!(setup_resp.status(), StatusCode::OK);
        let setup_bytes = axum::body::to_bytes(setup_resp.into_body(), usize::MAX)
            .await
            .unwrap_or_default();
        let setup_json: serde_json::Value =
            serde_json::from_slice(&setup_bytes).unwrap_or_default();
        assert!(
            setup_json["otpauth_uri"]
                .as_str()
                .is_some_and(|u| u.starts_with("otpauth://totp/"))
        );
        assert!(setup_json["secret"].as_str().is_some_and(|s| !s.is_empty()));

        // Stored ciphertext is encrypted (v1:...), never plaintext Base32
        let stored_enc = users.totp_secrets.read().await.get(&admin.id).cloned();
        assert!(stored_enc.as_deref().is_some_and(|s| s.starts_with("v1:")));

        // 2. Invalid 6-digit code -> 400 VALIDATION_ERROR
        let bad_verify = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/auth/2fa/verify")
                    .header(AUTHORIZATION, "Bearer tok-adm-flow")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"code":"000000"}"#))
                    .unwrap_or_default(),
            )
            .await;
        assert_eq!(
            bad_verify.ok().map(|r| r.status()),
            Some(StatusCode::BAD_REQUEST)
        );

        // 3. Decrypt stored ciphertext and generate valid 6-digit code -> 200 OK
        if let Some(enc) = stored_enc {
            let cipher = TotpCipher::from_key_bytes(TEST_TOTP_KEY);
            let raw_secret = cipher.decrypt(admin.id, &enc);
            assert!(raw_secret.is_ok());
            if let Ok(secret_bytes) = raw_secret {
                let totp = build_totp(secret_bytes, &admin.email);
                assert!(totp.is_ok());
                if let Ok(t) = totp {
                    let valid_code = t.generate_current().unwrap_or_default();
                    let verify_res = app
                        .clone()
                        .oneshot(
                            Request::builder()
                                .method("POST")
                                .uri("/api/v1/auth/2fa/verify")
                                .header(AUTHORIZATION, "Bearer tok-adm-flow")
                                .header("content-type", "application/json")
                                .body(Body::from(format!(r#"{{"code":"{valid_code}"}}"#)))
                                .unwrap_or_default(),
                        )
                        .await;
                    let Ok(verify_resp) = verify_res;
                    assert_eq!(verify_resp.status(), StatusCode::OK);
                    let v_bytes = axum::body::to_bytes(verify_resp.into_body(), usize::MAX)
                        .await
                        .unwrap_or_default();
                    let v_json: serde_json::Value =
                        serde_json::from_slice(&v_bytes).unwrap_or_default();
                    assert_eq!(v_json["totp_enabled"], true);
                    assert_eq!(v_json["totp_verified"], true);

                    // 4. Now /test/admin AND /test/manager succeed with 200 OK
                    let allowed_admin = app
                        .clone()
                        .oneshot(
                            Request::builder()
                                .uri("/test/admin")
                                .header(AUTHORIZATION, "Bearer tok-adm-flow")
                                .body(Body::empty())
                                .unwrap_or_default(),
                        )
                        .await;
                    assert_eq!(allowed_admin.ok().map(|r| r.status()), Some(StatusCode::OK));

                    let allowed_mgr = app
                        .clone()
                        .oneshot(
                            Request::builder()
                                .uri("/test/manager")
                                .header(AUTHORIZATION, "Bearer tok-adm-flow")
                                .body(Body::empty())
                                .unwrap_or_default(),
                        )
                        .await;
                    assert_eq!(allowed_mgr.ok().map(|r| r.status()), Some(StatusCode::OK));

                    // 5. Audit events recorded for setup and enable
                    let events = users.audit_events.read().await;
                    assert!(
                        events
                            .iter()
                            .any(|(uid, act)| *uid == admin.id && act == "TOTP_SETUP_INITIATED")
                    );
                    assert!(
                        events
                            .iter()
                            .any(|(uid, act)| *uid == admin.id && act == "TOTP_ENABLED")
                    );
                }
            }
        }
    }

    #[tokio::test]
    async fn totp_setup_rejects_customer_and_courier() {
        let (app, users, store) = build_rbac_test_app();
        let customer = users.seed_user("customer", "c2@example.com", vec![]).await;
        let courier = users.seed_user("courier", "k2@example.com", vec![]).await;
        issue_token(&store, &customer, "tok-c2").await;
        issue_token(&store, &courier, "tok-k2").await;

        for tok in ["tok-c2", "tok-k2"] {
            let res = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/v1/auth/2fa/setup")
                        .header(AUTHORIZATION, format!("Bearer {tok}"))
                        .body(Body::empty())
                        .unwrap_or_default(),
                )
                .await;
            let Ok(resp) = res;
            assert_eq!(resp.status(), StatusCode::FORBIDDEN);
            let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
                .await
                .unwrap_or_default();
            let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();
            assert_eq!(json["code"], "FORBIDDEN");
        }
    }
}
