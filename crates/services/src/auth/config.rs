//! Authentication configuration loaded from environment variables.

use std::env;

/// Default API Bearer token lifetime (30 days).
pub const DEFAULT_API_TOKEN_TTL_SECS: u64 = 30 * 24 * 60 * 60;
/// Default Web session cookie lifetime (7 days).
pub const DEFAULT_WEB_SESSION_TTL_SECS: u64 = 7 * 24 * 60 * 60;
/// Default rate limit for `/api/v1/auth/google` (20 attempts per 60 seconds per client).
pub const DEFAULT_AUTH_RATE_LIMIT_MAX: u64 = 20;
pub const DEFAULT_AUTH_RATE_LIMIT_WINDOW_SECS: u64 = 60;
/// Official Google OAuth2 JWKS endpoint.
pub const DEFAULT_GOOGLE_JWKS_URL: &str = "https://www.googleapis.com/oauth2/v3/certs";

#[derive(Debug, Clone)]
pub struct AuthConfig {
    pub google_client_id: String,
    pub google_jwks_url: String,
    pub google_auth_mock_enabled: bool,
    pub session_cookie_secure: bool,
    pub api_token_ttl_secs: u64,
    pub web_session_ttl_secs: u64,
    pub auth_rate_limit_max: u64,
    pub auth_rate_limit_window_secs: u64,
    /// Optional 32-byte AES-256-GCM key decoded from `TOTP_ENCRYPTION_KEY` (never hardcoded).
    pub totp_encryption_key: Option<[u8; 32]>,
}

impl AuthConfig {
    pub fn from_env() -> Self {
        let google_client_id = env::var("GOOGLE_CLIENT_ID")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "dev-google-client-id".to_string());

        let google_jwks_url = env::var("GOOGLE_JWKS_URL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_GOOGLE_JWKS_URL.to_string());

        let google_auth_mock_enabled = read_bool("GOOGLE_AUTH_MOCK_ENABLED", false);
        let session_cookie_secure = read_bool("SESSION_COOKIE_SECURE", true);

        let api_token_ttl_secs = read_u64("AUTH_TOKEN_TTL_SECONDS", DEFAULT_API_TOKEN_TTL_SECS);
        let web_session_ttl_secs =
            read_u64("WEB_SESSION_TTL_SECONDS", DEFAULT_WEB_SESSION_TTL_SECS);
        let auth_rate_limit_max = read_u64("AUTH_RATE_LIMIT_MAX", DEFAULT_AUTH_RATE_LIMIT_MAX);
        let auth_rate_limit_window_secs = read_u64(
            "AUTH_RATE_LIMIT_WINDOW_SECS",
            DEFAULT_AUTH_RATE_LIMIT_WINDOW_SECS,
        );

        let totp_encryption_key = env::var("TOTP_ENCRYPTION_KEY")
            .ok()
            .and_then(|raw| crate::auth::totp::TotpCipher::parse_key_str(&raw).ok());

        Self {
            google_client_id,
            google_jwks_url,
            google_auth_mock_enabled,
            session_cookie_secure,
            api_token_ttl_secs,
            web_session_ttl_secs,
            auth_rate_limit_max,
            auth_rate_limit_window_secs,
            totp_encryption_key,
        }
    }
}

fn read_bool(name: &str, default: bool) -> bool {
    match env::var(name) {
        Ok(raw) => matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        ),
        Err(_) => default,
    }
}

fn read_u64(name: &str, default: u64) -> u64 {
    env::var(name)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .filter(|&v| v > 0)
        .unwrap_or(default)
}
