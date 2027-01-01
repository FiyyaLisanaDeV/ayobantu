//! Google ID token verification via Google JWKS (RS256) with in-memory key caching and a local/test mock verifier.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde::Deserialize;
use tokio::sync::RwLock;

use crate::auth::AuthError;

const JWKS_CACHE_TTL: Duration = Duration::from_secs(60 * 60);

/// Verified identity claims extracted from a Google ID token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoogleClaims {
    pub sub: String,
    pub email: String,
    pub name: String,
}

#[async_trait]
pub trait GoogleTokenVerifier: Send + Sync {
    async fn verify(&self, id_token: &str) -> Result<GoogleClaims, AuthError>;
}

#[derive(Debug, Deserialize)]
struct JwksResponse {
    keys: Vec<JwkKey>,
}

#[derive(Debug, Deserialize)]
struct JwkKey {
    kid: String,
    n: String,
    e: String,
}

#[derive(Debug, Deserialize)]
struct RawGoogleJwtClaims {
    sub: String,
    email: String,
    #[serde(default)]
    email_verified: Option<bool>,
    #[serde(default)]
    name: Option<String>,
    iss: String,
}

struct CachedJwks {
    keys: HashMap<String, DecodingKey>,
    fetched_at: Instant,
}

/// Production Google ID token verifier backed by Google's RS256 JWKS endpoint.
pub struct JwksGoogleVerifier {
    client_id: String,
    jwks_url: String,
    http: reqwest::Client,
    cache: Arc<RwLock<Option<CachedJwks>>>,
}

impl JwksGoogleVerifier {
    pub fn new(client_id: String, jwks_url: String) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(8))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            client_id,
            jwks_url,
            http,
            cache: Arc::new(RwLock::new(None)),
        }
    }

    async fn get_key(&self, kid: &str) -> Result<DecodingKey, AuthError> {
        {
            let guard = self.cache.read().await;
            if let Some(cached) = guard.as_ref()
                && cached.fetched_at.elapsed() < JWKS_CACHE_TTL
                && let Some(key) = cached.keys.get(kid)
            {
                return Ok(key.clone());
            }
        }

        let resp: JwksResponse = self
            .http
            .get(&self.jwks_url)
            .send()
            .await
            .map_err(|e| AuthError::ProviderUnavailable(e.to_string()))?
            .error_for_status()
            .map_err(|e| AuthError::ProviderUnavailable(e.to_string()))?
            .json()
            .await
            .map_err(|e| AuthError::ProviderUnavailable(e.to_string()))?;

        let mut map = HashMap::with_capacity(resp.keys.len());
        for k in resp.keys {
            if let Ok(dk) = DecodingKey::from_rsa_components(&k.n, &k.e) {
                map.insert(k.kid, dk);
            }
        }

        let found = map.get(kid).cloned();
        {
            let mut guard = self.cache.write().await;
            *guard = Some(CachedJwks {
                keys: map,
                fetched_at: Instant::now(),
            });
        }

        found.ok_or_else(|| AuthError::InvalidGoogleToken("unknown signing key id".into()))
    }
}

#[async_trait]
impl GoogleTokenVerifier for JwksGoogleVerifier {
    async fn verify(&self, id_token: &str) -> Result<GoogleClaims, AuthError> {
        let header = decode_header(id_token)
            .map_err(|_| AuthError::InvalidGoogleToken("malformed jwt header".into()))?;
        if header.alg != Algorithm::RS256 {
            return Err(AuthError::InvalidGoogleToken(
                "unsupported jwt algorithm".into(),
            ));
        }
        let kid = header
            .kid
            .ok_or_else(|| AuthError::InvalidGoogleToken("missing kid header".into()))?;

        let key = self.get_key(&kid).await?;

        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_audience(&[&self.client_id]);
        validation.set_issuer(&["https://accounts.google.com", "accounts.google.com"]);
        validation.validate_exp = true;

        let token_data = decode::<RawGoogleJwtClaims>(id_token, &key, &validation)
            .map_err(|_| AuthError::InvalidGoogleToken("token verification failed".into()))?;

        let claims = token_data.claims;
        if claims.email_verified == Some(false) {
            return Err(AuthError::InvalidGoogleToken(
                "google email is not verified".into(),
            ));
        }
        if claims.iss != "https://accounts.google.com" && claims.iss != "accounts.google.com" {
            return Err(AuthError::InvalidGoogleToken("invalid issuer".into()));
        }

        let name = claims
            .name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| claims.email.clone());

        Ok(GoogleClaims {
            sub: claims.sub,
            email: claims.email,
            name,
        })
    }
}

/// Deterministic mock verifier for local development and automated tests (`GOOGLE_AUTH_MOCK_ENABLED=true`).
/// Accepts `mock:<google_sub>:<email>:<name>` tokens.
#[derive(Debug, Default, Clone)]
pub struct MockGoogleVerifier;

#[async_trait]
impl GoogleTokenVerifier for MockGoogleVerifier {
    async fn verify(&self, id_token: &str) -> Result<GoogleClaims, AuthError> {
        let mut parts = id_token.splitn(4, ':');
        let prefix = parts.next();
        let sub = parts.next();
        let email = parts.next();
        let name = parts.next();

        match (prefix, sub, email, name) {
            (Some("mock"), Some(s), Some(e), Some(n))
                if !s.trim().is_empty() && e.contains('@') && !n.trim().is_empty() =>
            {
                Ok(GoogleClaims {
                    sub: s.trim().to_string(),
                    email: e.trim().to_lowercase(),
                    name: n.trim().to_string(),
                })
            }
            _ => Err(AuthError::InvalidGoogleToken(
                "invalid mock google token".into(),
            )),
        }
    }
}
