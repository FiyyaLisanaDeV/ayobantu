//! Core authentication service: Google Sign-In, SHA-256 opaque API Bearer tokens,
//! Redis Web sessions with CSRF tokens, and rate limiting.

pub mod config;
pub mod google;
pub mod store;
pub mod totp;

use std::sync::Arc;

use async_trait::async_trait;
use ayobantu_db::{DbError, UserRecord, UserRepo};
use ayobantu_domain::UserRole;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Utc};
use rand::RngCore;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use thiserror::Error;
use uuid::Uuid;

pub use config::AuthConfig;
pub use google::{GoogleClaims, GoogleTokenVerifier, JwksGoogleVerifier, MockGoogleVerifier};
pub use store::{ApiTokenSession, AuthStore, InMemoryAuthStore, RedisAuthStore, WebSession};
pub use totp::{
    TOTP_ISSUER, TOTP_KEY_LEN, TotpCipher, TotpSetupOutput, TotpVerifyOutput, build_totp,
    generate_totp_secret, verify_totp_code,
};

/// Cookie name used for Web SSR authenticated sessions.
pub const WEB_SESSION_COOKIE_NAME: &str = "ayobantu_session";

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("invalid google id token: {0}")]
    InvalidGoogleToken(String),

    #[error("google auth provider unavailable: {0}")]
    ProviderUnavailable(String),

    #[error("account is inactive")]
    AccountInactive,

    #[error("forbidden: {0}")]
    Forbidden(String),

    #[error("too many authentication requests")]
    RateLimited,

    #[error("unauthenticated")]
    Unauthenticated,

    #[error("invalid csrf token")]
    InvalidCsrf,

    #[error("totp encryption key is not configured")]
    TotpNotConfigured,

    #[error("totp encryption key is invalid (must be 32 bytes base64 or 64-char hex)")]
    InvalidTotpKey,

    #[error("totp cryptographic operation failed")]
    TotpCryptoError,

    #[error("totp setup has not been initiated for this account")]
    TotpNotSetup,

    #[error("invalid 6-digit totp verification code")]
    InvalidTotpCode,

    #[error("database error: {0}")]
    Database(#[from] DbError),

    #[error("auth store error: {0}")]
    Store(String),
}

/// Authenticated user summary returned after login.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthenticatedUser {
    pub id: Uuid,
    pub email: String,
    pub name: String,
    pub role: UserRole,
    pub totp_enabled: bool,
}

impl From<UserRecord> for AuthenticatedUser {
    fn from(u: UserRecord) -> Self {
        let role = u.parsed_role();
        Self {
            id: u.id,
            email: u.email,
            name: u.name,
            role,
            totp_enabled: u.totp_enabled_at.is_some(),
        }
    }
}

/// Full profile summary returned by `GET /api/v1/me`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserProfile {
    pub id: Uuid,
    pub email: String,
    pub name: String,
    pub phone: Option<String>,
    pub role: UserRole,
    pub totp_enabled: bool,
    pub hospital_ids: Vec<Uuid>,
}

/// Result of `POST /api/v1/auth/google`.
#[derive(Debug, Clone)]
pub struct GoogleLoginOutput {
    pub bearer_token: String,
    pub user: AuthenticatedUser,
}

/// Persistence port for user management, hospital scoping & device tokens (implemented by `UserRepo` and test fakes).
#[async_trait]
pub trait UserStore: Send + Sync {
    async fn find_by_id(&self, user_id: Uuid) -> Result<Option<UserRecord>, AuthError>;

    async fn upsert_from_google(
        &self,
        google_sub: &str,
        email: &str,
        name: &str,
    ) -> Result<UserRecord, AuthError>;

    async fn upsert_device_token(
        &self,
        user_id: Uuid,
        token: &str,
        platform: &str,
    ) -> Result<(), AuthError>;

    async fn list_hospital_ids(&self, user_id: Uuid) -> Result<Vec<Uuid>, AuthError>;

    async fn delete_device_tokens_for_user(&self, user_id: Uuid) -> Result<(), AuthError>;

    async fn soft_delete_and_anonymize(&self, user_id: Uuid) -> Result<bool, AuthError>;

    async fn get_totp_secret(&self, user_id: Uuid) -> Result<Option<String>, AuthError>;

    async fn save_totp_secret(
        &self,
        user_id: Uuid,
        encrypted_secret: &str,
    ) -> Result<(), AuthError>;

    async fn enable_totp(&self, user_id: Uuid) -> Result<DateTime<Utc>, AuthError>;

    async fn record_totp_verified(&self, user_id: Uuid) -> Result<(), AuthError>;
}

#[async_trait]
impl UserStore for UserRepo {
    async fn find_by_id(&self, user_id: Uuid) -> Result<Option<UserRecord>, AuthError> {
        Ok(self.find_by_id(user_id).await?)
    }

    async fn upsert_from_google(
        &self,
        google_sub: &str,
        email: &str,
        name: &str,
    ) -> Result<UserRecord, AuthError> {
        Ok(self.upsert_from_google(google_sub, email, name).await?)
    }

    async fn upsert_device_token(
        &self,
        user_id: Uuid,
        token: &str,
        platform: &str,
    ) -> Result<(), AuthError> {
        Ok(self.upsert_device_token(user_id, token, platform).await?)
    }

    async fn list_hospital_ids(&self, user_id: Uuid) -> Result<Vec<Uuid>, AuthError> {
        Ok(self.list_hospital_ids(user_id).await?)
    }

    async fn delete_device_tokens_for_user(&self, user_id: Uuid) -> Result<(), AuthError> {
        Ok(self.delete_device_tokens_for_user(user_id).await?)
    }

    async fn soft_delete_and_anonymize(&self, user_id: Uuid) -> Result<bool, AuthError> {
        Ok(self.soft_delete_and_anonymize(user_id).await?)
    }

    async fn get_totp_secret(&self, user_id: Uuid) -> Result<Option<String>, AuthError> {
        Ok(self.get_totp_secret(user_id).await?)
    }

    async fn save_totp_secret(
        &self,
        user_id: Uuid,
        encrypted_secret: &str,
    ) -> Result<(), AuthError> {
        Ok(self.save_totp_secret(user_id, encrypted_secret).await?)
    }

    async fn enable_totp(&self, user_id: Uuid) -> Result<DateTime<Utc>, AuthError> {
        Ok(self.enable_totp(user_id).await?)
    }

    async fn record_totp_verified(&self, user_id: Uuid) -> Result<(), AuthError> {
        Ok(self.record_totp_verified(user_id).await?)
    }
}

#[derive(Clone)]
pub struct AuthService {
    config: AuthConfig,
    users: Arc<dyn UserStore>,
    store: Arc<dyn AuthStore>,
    google: Arc<dyn GoogleTokenVerifier>,
}

impl AuthService {
    pub fn new(
        config: AuthConfig,
        users: Arc<dyn UserStore>,
        store: Arc<dyn AuthStore>,
        google: Arc<dyn GoogleTokenVerifier>,
    ) -> Self {
        Self {
            config,
            users,
            store,
            google,
        }
    }

    pub fn config(&self) -> &AuthConfig {
        &self.config
    }

    /// Enforces per-client rate limiting on authentication endpoints.
    pub async fn check_auth_rate_limit(&self, client_key: &str) -> Result<(), AuthError> {
        let bucket = format!("auth_google:{client_key}");
        self.check_rate_limit(
            &bucket,
            self.config.auth_rate_limit_max,
            self.config.auth_rate_limit_window_secs,
        )
        .await
    }

    /// Enforces a generic sliding-window rate limit using the configured auth store (Redis or in-memory).
    pub async fn check_rate_limit(
        &self,
        bucket: &str,
        max: u64,
        window_secs: u64,
    ) -> Result<(), AuthError> {
        let count = self.store.increment_rate_limit(bucket, window_secs).await?;
        if count > max {
            return Err(AuthError::RateLimited);
        }
        Ok(())
    }

    /// Verifies Google ID token, auto-registers `customer` on first login, optionally stores FCM token,
    /// and issues a 256-bit opaque API Bearer token (only its SHA-256 hash is stored).
    pub async fn login_with_google(
        &self,
        id_token: &str,
        fcm_token: Option<&str>,
        platform: Option<&str>,
    ) -> Result<GoogleLoginOutput, AuthError> {
        let claims = self.google.verify(id_token).await?;
        let user_rec = self
            .users
            .upsert_from_google(&claims.sub, &claims.email, &claims.name)
            .await?;

        if !user_rec.is_active || user_rec.deleted_at.is_some() {
            return Err(AuthError::AccountInactive);
        }

        if let Some(fcm) = fcm_token.map(str::trim).filter(|s| !s.is_empty()) {
            let plat = platform.unwrap_or("android");
            self.users
                .upsert_device_token(user_rec.id, fcm, plat)
                .await?;
        }

        let user: AuthenticatedUser = user_rec.into();
        let raw_token = generate_random_token();
        let token_hash = hash_token(&raw_token);
        let session = ApiTokenSession {
            user_id: user.id,
            role: user.role,
            totp_verified: false,
        };

        self.store
            .put_api_token(&token_hash, &session, self.config.api_token_ttl_secs)
            .await?;

        Ok(GoogleLoginOutput {
            bearer_token: raw_token,
            user,
        })
    }

    /// Resolves an opaque Bearer token by hashing it with SHA-256 and looking up the session.
    pub async fn authenticate_bearer(&self, raw_token: &str) -> Result<ApiTokenSession, AuthError> {
        let trimmed = raw_token.trim();
        if trimmed.is_empty() {
            return Err(AuthError::Unauthenticated);
        }
        let token_hash = hash_token(trimmed);
        self.store
            .get_api_token(&token_hash)
            .await?
            .ok_or(AuthError::Unauthenticated)
    }

    /// Loads an active, non-deleted user record or returns `Unauthenticated` / `AccountInactive`.
    pub async fn find_active_user(&self, user_id: Uuid) -> Result<UserRecord, AuthError> {
        let user = self
            .users
            .find_by_id(user_id)
            .await?
            .ok_or(AuthError::Unauthenticated)?;
        if user.deleted_at.is_some() {
            return Err(AuthError::Unauthenticated);
        }
        if !user.is_active {
            return Err(AuthError::AccountInactive);
        }
        Ok(user)
    }

    /// Returns the hospital IDs assigned to a user in `user_hospitals`.
    pub async fn list_hospital_ids(&self, user_id: Uuid) -> Result<Vec<Uuid>, AuthError> {
        self.users.list_hospital_ids(user_id).await
    }

    /// Returns the full profile for `GET /api/v1/me` including assigned `hospital_ids`.
    pub async fn get_profile(&self, user_id: Uuid) -> Result<UserProfile, AuthError> {
        let user = self.find_active_user(user_id).await?;
        let role = user.parsed_role();
        let hospital_ids = match role {
            UserRole::Manager | UserRole::Courier => self.users.list_hospital_ids(user_id).await?,
            UserRole::Customer | UserRole::Admin => Vec::new(),
        };
        Ok(UserProfile {
            id: user.id,
            email: user.email,
            name: user.name,
            phone: user.phone,
            role,
            totp_enabled: user.totp_enabled_at.is_some(),
            hospital_ids,
        })
    }

    /// Revokes the active bearer token and removes the user's registered FCM `device_tokens`.
    pub async fn logout_bearer(&self, raw_token: &str, user_id: Uuid) -> Result<(), AuthError> {
        let trimmed = raw_token.trim();
        if !trimmed.is_empty() {
            let token_hash = hash_token(trimmed);
            self.store.delete_api_token(&token_hash).await?;
        }
        self.users.delete_device_tokens_for_user(user_id).await?;
        Ok(())
    }

    /// Soft-deletes the account, anonymizes PII (UU PDP & Play Store), clears `device_tokens`,
    /// and revokes the active bearer token. Financial history remains intact anonymously.
    pub async fn delete_account(&self, raw_token: &str, user_id: Uuid) -> Result<(), AuthError> {
        self.users.soft_delete_and_anonymize(user_id).await?;
        let trimmed = raw_token.trim();
        if !trimmed.is_empty() {
            let token_hash = hash_token(trimmed);
            self.store.delete_api_token(&token_hash).await?;
        }
        Ok(())
    }

    /// Creates a Redis-backed Web SSR session with a dedicated 256-bit CSRF token.
    pub async fn create_web_session(
        &self,
        user_id: Uuid,
        role: UserRole,
    ) -> Result<WebSession, AuthError> {
        let session = WebSession {
            session_id: generate_random_token(),
            user_id,
            role,
            csrf_token: generate_random_token(),
            totp_verified: false,
        };
        self.store
            .put_web_session(&session, self.config.web_session_ttl_secs)
            .await?;
        Ok(session)
    }

    pub async fn get_web_session(&self, session_id: &str) -> Result<Option<WebSession>, AuthError> {
        if session_id.trim().is_empty() {
            return Ok(None);
        }
        self.store.get_web_session(session_id).await
    }

    /// Builds a hardened `Set-Cookie` header value (`HttpOnly; SameSite=Lax; Path=/` + optional `Secure`).
    pub fn build_session_cookie(&self, session_id: &str) -> String {
        let secure = if self.config.session_cookie_secure {
            "; Secure"
        } else {
            ""
        };
        format!(
            "{WEB_SESSION_COOKIE_NAME}={session_id}; HttpOnly; SameSite=Lax; Path=/; Max-Age={}{secure}",
            self.config.web_session_ttl_secs
        )
    }

    /// Constant-time CSRF token comparison against the active Web session.
    pub fn verify_csrf(session: &WebSession, candidate: &str) -> Result<(), AuthError> {
        let expected = session.csrf_token.as_bytes();
        let provided = candidate.as_bytes();
        if expected.len() == provided.len() && bool::from(expected.ct_eq(provided)) {
            Ok(())
        } else {
            Err(AuthError::InvalidCsrf)
        }
    }

    /// Returns the configured AES-256-GCM TOTP cipher or `AuthError::TotpNotConfigured`.
    fn totp_cipher(&self) -> Result<TotpCipher, AuthError> {
        self.config
            .totp_encryption_key
            .map(TotpCipher::from_key_bytes)
            .ok_or(AuthError::TotpNotConfigured)
    }

    /// Rate limits 2FA TOTP verification attempts per user (max 10 per 60 seconds).
    pub async fn check_totp_rate_limit(&self, user_id: Uuid) -> Result<(), AuthError> {
        let bucket = format!("auth_totp:{user_id}");
        let count = self.store.increment_rate_limit(&bucket, 60).await?;
        if count > 10 {
            return Err(AuthError::RateLimited);
        }
        Ok(())
    }

    /// Initiates 2FA TOTP setup for a `manager` or `admin`:
    /// generates a 160-bit CSPRNG secret, encrypts it with AES-256-GCM (AAD = `user_id`),
    /// persists it transactionally with an `audit_logs` entry, and returns the Base32 secret + `otpauth://` URI.
    pub async fn setup_totp(&self, user_id: Uuid) -> Result<TotpSetupOutput, AuthError> {
        let user = self.find_active_user(user_id).await?;
        if !matches!(user.parsed_role(), UserRole::Manager | UserRole::Admin) {
            return Err(AuthError::Forbidden(
                "Pengaturan 2FA TOTP hanya berlaku untuk Manajer dan Admin.".to_string(),
            ));
        }

        let cipher = self.totp_cipher()?;
        let secret_bytes = generate_totp_secret();
        let totp = build_totp(secret_bytes.to_vec(), &user.email)?;
        let secret_base32 = totp.get_secret_base32();
        let otpauth_uri = totp.get_url();

        let encrypted = cipher.encrypt(user.id, &secret_bytes)?;
        self.users.save_totp_secret(user.id, &encrypted).await?;

        Ok(TotpSetupOutput {
            secret_base32,
            otpauth_uri,
        })
    }

    /// Verifies a 6-digit TOTP code for a `manager` or `admin`, activates `totp_enabled_at`
    /// on first verification (with transactional `audit_logs`), or records `TOTP_VERIFIED`.
    async fn verify_totp_code_for_user(
        &self,
        user_id: Uuid,
        code: &str,
    ) -> Result<UserRecord, AuthError> {
        self.check_totp_rate_limit(user_id).await?;

        let user = self.find_active_user(user_id).await?;
        if !matches!(user.parsed_role(), UserRole::Manager | UserRole::Admin) {
            return Err(AuthError::Forbidden(
                "Verifikasi 2FA TOTP hanya berlaku untuk Manajer dan Admin.".to_string(),
            ));
        }

        let cipher = self.totp_cipher()?;
        let encrypted = self
            .users
            .get_totp_secret(user.id)
            .await?
            .ok_or(AuthError::TotpNotSetup)?;
        let secret_bytes = cipher.decrypt(user.id, &encrypted)?;

        let valid = verify_totp_code(secret_bytes, &user.email, code)?;
        if !valid {
            return Err(AuthError::InvalidTotpCode);
        }

        if user.totp_enabled_at.is_none() {
            self.users.enable_totp(user.id).await?;
        } else {
            self.users.record_totp_verified(user.id).await?;
        }

        Ok(user)
    }

    /// Verifies 6-digit TOTP and marks the active API Bearer token session as `totp_verified = true`.
    pub async fn verify_totp_for_bearer(
        &self,
        raw_token: &str,
        user_id: Uuid,
        code: &str,
    ) -> Result<TotpVerifyOutput, AuthError> {
        let user = self.verify_totp_code_for_user(user_id, code).await?;

        let trimmed = raw_token.trim();
        if trimmed.is_empty() {
            return Err(AuthError::Unauthenticated);
        }
        let token_hash = hash_token(trimmed);
        let mut session = self
            .store
            .get_api_token(&token_hash)
            .await?
            .ok_or(AuthError::Unauthenticated)?;
        session.role = user.parsed_role();
        session.totp_verified = true;

        self.store
            .put_api_token(&token_hash, &session, self.config.api_token_ttl_secs)
            .await?;

        Ok(TotpVerifyOutput {
            totp_enabled: true,
            totp_verified: true,
        })
    }

    /// Verifies 6-digit TOTP and marks the active Web SSR session as `totp_verified = true`.
    pub async fn verify_totp_for_web_session(
        &self,
        session_id: &str,
        user_id: Uuid,
        code: &str,
    ) -> Result<TotpVerifyOutput, AuthError> {
        let user = self.verify_totp_code_for_user(user_id, code).await?;

        let mut session = self
            .store
            .get_web_session(session_id)
            .await?
            .ok_or(AuthError::Unauthenticated)?;
        session.role = user.parsed_role();
        session.totp_verified = true;

        self.store
            .put_web_session(&session, self.config.web_session_ttl_secs)
            .await?;

        Ok(TotpVerifyOutput {
            totp_enabled: true,
            totp_verified: true,
        })
    }
}

/// Generates a 256-bit cryptographically random URL-safe opaque token.
pub fn generate_random_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Computes the hex-encoded SHA-256 digest of an opaque Bearer token.
pub fn hash_token(raw_token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw_token.as_bytes());
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use std::collections::HashMap;
    use tokio::sync::RwLock;

    #[derive(Default)]
    struct FakeUserStore {
        users: RwLock<HashMap<String, UserRecord>>,
        devices: RwLock<Vec<(Uuid, String, String)>>,
        hospitals: RwLock<HashMap<Uuid, Vec<Uuid>>>,
        totp_secrets: RwLock<HashMap<Uuid, String>>,
        audit_events: RwLock<Vec<(Uuid, String)>>,
    }

    #[async_trait]
    impl UserStore for FakeUserStore {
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
            let entry = map
                .entry(google_sub.to_string())
                .and_modify(|u| {
                    u.email = email.to_string();
                    u.name = name.to_string();
                    u.updated_at = now;
                })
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
            Ok(entry.clone())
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
            let mut found = false;
            for u in map.values_mut() {
                if u.id == user_id && u.deleted_at.is_none() {
                    u.google_sub = None;
                    u.email = format!("deleted-{user_id}@anonymized.invalid");
                    u.name = "Akun Dihapus".to_string();
                    u.phone = None;
                    u.totp_enabled_at = None;
                    u.is_active = false;
                    u.deleted_at = Some(Utc::now());
                    u.updated_at = Utc::now();
                    found = true;
                }
            }
            drop(map);
            if found {
                self.devices
                    .write()
                    .await
                    .retain(|(uid, _, _)| *uid != user_id);
                self.hospitals.write().await.remove(&user_id);
                self.totp_secrets.write().await.remove(&user_id);
            }
            Ok(found)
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
            let mut map = self.users.write().await;
            for u in map.values_mut() {
                if u.id == user_id {
                    u.totp_enabled_at = Some(now);
                }
            }
            drop(map);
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

    fn test_service(
        rate_limit_max: u64,
    ) -> (AuthService, Arc<FakeUserStore>, Arc<InMemoryAuthStore>) {
        let users = Arc::new(FakeUserStore::default());
        let store = Arc::new(InMemoryAuthStore::default());
        let cfg = AuthConfig {
            google_client_id: "test-client".into(),
            google_jwks_url: "https://example.invalid/certs".into(),
            google_auth_mock_enabled: true,
            session_cookie_secure: true,
            api_token_ttl_secs: 3600,
            web_session_ttl_secs: 3600,
            auth_rate_limit_max: rate_limit_max,
            auth_rate_limit_window_secs: 60,
            totp_encryption_key: Some([7u8; TOTP_KEY_LEN]),
        };
        let svc = AuthService::new(
            cfg,
            users.clone(),
            store.clone(),
            Arc::new(MockGoogleVerifier),
        );
        (svc, users, store)
    }

    #[tokio::test]
    async fn google_login_auto_creates_customer_and_hashes_bearer_token() {
        let (svc, users, store) = test_service(10);
        let out = svc
            .login_with_google(
                "mock:sub-123:nasabah@example.com:Budi Santoso",
                Some("fcm-token-abc"),
                Some("android"),
            )
            .await;

        assert!(out.is_ok());
        if let Ok(res) = out {
            assert_eq!(res.user.role, UserRole::Customer);
            assert_eq!(res.user.email, "nasabah@example.com");

            // Raw token is NOT stored directly; only its SHA-256 hash resolves.
            assert!(
                store
                    .get_api_token(&res.bearer_token)
                    .await
                    .ok()
                    .flatten()
                    .is_none()
            );
            let resolved = svc.authenticate_bearer(&res.bearer_token).await;
            assert!(resolved.is_ok());
            assert_eq!(resolved.ok().map(|s| s.user_id), Some(res.user.id));
            assert_eq!(users.devices.read().await.len(), 1);
        }
    }

    #[tokio::test]
    async fn web_session_cookie_and_csrf_verification() {
        let (svc, _, _) = test_service(10);
        let uid = Uuid::new_v4();
        let sess = svc.create_web_session(uid, UserRole::Customer).await;
        assert!(sess.is_ok());
        if let Ok(s) = sess {
            let cookie = svc.build_session_cookie(&s.session_id);
            assert!(cookie.contains("HttpOnly"));
            assert!(cookie.contains("SameSite=Lax"));
            assert!(cookie.contains("Secure"));
            assert!(AuthService::verify_csrf(&s, &s.csrf_token).is_ok());
            assert!(AuthService::verify_csrf(&s, "wrong-csrf").is_err());
        }
    }

    #[tokio::test]
    async fn auth_rate_limit_blocks_after_threshold() {
        let (svc, _, _) = test_service(2);
        assert!(svc.check_auth_rate_limit("127.0.0.1").await.is_ok());
        assert!(svc.check_auth_rate_limit("127.0.0.1").await.is_ok());
        assert!(matches!(
            svc.check_auth_rate_limit("127.0.0.1").await,
            Err(AuthError::RateLimited)
        ));
    }
}
