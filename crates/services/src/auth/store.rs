//! Auth session, opaque API bearer token, and rate-limit storage backed by Redis (with `ayobantu:` prefix)
//! plus an in-memory implementation for fast unit & router tests.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use ayobantu_db::{DbPools, prefixed_key};
use ayobantu_domain::UserRole;
use deadpool_redis::redis::cmd;
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;
use uuid::Uuid;

use crate::auth::AuthError;

/// Payload stored under `ayobantu:api_token:<sha256_hex>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiTokenSession {
    pub user_id: Uuid,
    pub role: UserRole,
    pub totp_verified: bool,
}

/// Payload stored under `ayobantu:web_sess:<session_id>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebSession {
    pub session_id: String,
    pub user_id: Uuid,
    pub role: UserRole,
    pub csrf_token: String,
    pub totp_verified: bool,
}

#[async_trait]
pub trait AuthStore: Send + Sync {
    async fn put_api_token(
        &self,
        token_hash: &str,
        session: &ApiTokenSession,
        ttl_secs: u64,
    ) -> Result<(), AuthError>;

    async fn get_api_token(&self, token_hash: &str) -> Result<Option<ApiTokenSession>, AuthError>;

    async fn delete_api_token(&self, token_hash: &str) -> Result<(), AuthError>;

    async fn put_web_session(&self, session: &WebSession, ttl_secs: u64) -> Result<(), AuthError>;

    async fn get_web_session(&self, session_id: &str) -> Result<Option<WebSession>, AuthError>;

    async fn delete_web_session(&self, session_id: &str) -> Result<(), AuthError>;

    /// Increments the rate-limit counter for `bucket_key` and returns the new count.
    async fn increment_rate_limit(
        &self,
        bucket_key: &str,
        window_secs: u64,
    ) -> Result<u64, AuthError>;
}

/// Production Redis store that namespaces every key with `REDIS_KEY_PREFIX` (`ayobantu:`).
#[derive(Clone)]
pub struct RedisAuthStore {
    pools: DbPools,
}

impl RedisAuthStore {
    pub fn new(pools: DbPools) -> Self {
        Self { pools }
    }

    fn key(&self, suffix: &str) -> String {
        prefixed_key(&self.pools.redis_key_prefix, suffix)
    }
}

#[async_trait]
impl AuthStore for RedisAuthStore {
    async fn put_api_token(
        &self,
        token_hash: &str,
        session: &ApiTokenSession,
        ttl_secs: u64,
    ) -> Result<(), AuthError> {
        let mut conn = self
            .pools
            .redis
            .get()
            .await
            .map_err(|e| AuthError::Store(e.to_string()))?;
        let payload =
            serde_json::to_string(session).map_err(|e| AuthError::Store(e.to_string()))?;
        let key = self.key(&format!("api_token:{token_hash}"));
        let _: () = cmd("SET")
            .arg(&key)
            .arg(&payload)
            .arg("EX")
            .arg(ttl_secs)
            .query_async(&mut conn)
            .await
            .map_err(|e| AuthError::Store(e.to_string()))?;
        Ok(())
    }

    async fn get_api_token(&self, token_hash: &str) -> Result<Option<ApiTokenSession>, AuthError> {
        let mut conn = self
            .pools
            .redis
            .get()
            .await
            .map_err(|e| AuthError::Store(e.to_string()))?;
        let key = self.key(&format!("api_token:{token_hash}"));
        let raw: Option<String> = cmd("GET")
            .arg(&key)
            .query_async(&mut conn)
            .await
            .map_err(|e| AuthError::Store(e.to_string()))?;
        raw.map(|s| serde_json::from_str(&s).map_err(|e| AuthError::Store(e.to_string())))
            .transpose()
    }

    async fn delete_api_token(&self, token_hash: &str) -> Result<(), AuthError> {
        let mut conn = self
            .pools
            .redis
            .get()
            .await
            .map_err(|e| AuthError::Store(e.to_string()))?;
        let key = self.key(&format!("api_token:{token_hash}"));
        let _: () = cmd("DEL")
            .arg(&key)
            .query_async(&mut conn)
            .await
            .map_err(|e| AuthError::Store(e.to_string()))?;
        Ok(())
    }

    async fn put_web_session(&self, session: &WebSession, ttl_secs: u64) -> Result<(), AuthError> {
        let mut conn = self
            .pools
            .redis
            .get()
            .await
            .map_err(|e| AuthError::Store(e.to_string()))?;
        let payload =
            serde_json::to_string(session).map_err(|e| AuthError::Store(e.to_string()))?;
        let key = self.key(&format!("web_sess:{}", session.session_id));
        let _: () = cmd("SET")
            .arg(&key)
            .arg(&payload)
            .arg("EX")
            .arg(ttl_secs)
            .query_async(&mut conn)
            .await
            .map_err(|e| AuthError::Store(e.to_string()))?;
        Ok(())
    }

    async fn get_web_session(&self, session_id: &str) -> Result<Option<WebSession>, AuthError> {
        let mut conn = self
            .pools
            .redis
            .get()
            .await
            .map_err(|e| AuthError::Store(e.to_string()))?;
        let key = self.key(&format!("web_sess:{session_id}"));
        let raw: Option<String> = cmd("GET")
            .arg(&key)
            .query_async(&mut conn)
            .await
            .map_err(|e| AuthError::Store(e.to_string()))?;
        raw.map(|s| serde_json::from_str(&s).map_err(|e| AuthError::Store(e.to_string())))
            .transpose()
    }

    async fn delete_web_session(&self, session_id: &str) -> Result<(), AuthError> {
        let mut conn = self
            .pools
            .redis
            .get()
            .await
            .map_err(|e| AuthError::Store(e.to_string()))?;
        let key = self.key(&format!("web_sess:{session_id}"));
        let _: () = cmd("DEL")
            .arg(&key)
            .query_async(&mut conn)
            .await
            .map_err(|e| AuthError::Store(e.to_string()))?;
        Ok(())
    }

    async fn increment_rate_limit(
        &self,
        bucket_key: &str,
        window_secs: u64,
    ) -> Result<u64, AuthError> {
        let mut conn = self
            .pools
            .redis
            .get()
            .await
            .map_err(|e| AuthError::Store(e.to_string()))?;
        let key = self.key(&format!("rl:{bucket_key}"));
        let count: u64 = cmd("INCR")
            .arg(&key)
            .query_async(&mut conn)
            .await
            .map_err(|e| AuthError::Store(e.to_string()))?;
        if count == 1 {
            let _: () = cmd("EXPIRE")
                .arg(&key)
                .arg(window_secs)
                .query_async(&mut conn)
                .await
                .map_err(|e| AuthError::Store(e.to_string()))?;
        }
        Ok(count)
    }
}

/// Thread-safe in-memory `AuthStore` for fast unit & Axum router tests without a live Redis server.
#[derive(Default, Clone)]
pub struct InMemoryAuthStore {
    api_tokens: Arc<RwLock<HashMap<String, (ApiTokenSession, Instant)>>>,
    web_sessions: Arc<RwLock<HashMap<String, (WebSession, Instant)>>>,
    rate_limits: Arc<RwLock<HashMap<String, (u64, Instant)>>>,
}

#[async_trait]
impl AuthStore for InMemoryAuthStore {
    async fn put_api_token(
        &self,
        token_hash: &str,
        session: &ApiTokenSession,
        ttl_secs: u64,
    ) -> Result<(), AuthError> {
        let exp = Instant::now() + Duration::from_secs(ttl_secs);
        self.api_tokens
            .write()
            .await
            .insert(token_hash.to_string(), (session.clone(), exp));
        Ok(())
    }

    async fn get_api_token(&self, token_hash: &str) -> Result<Option<ApiTokenSession>, AuthError> {
        let guard = self.api_tokens.read().await;
        Ok(guard.get(token_hash).and_then(|(s, exp)| {
            if Instant::now() < *exp {
                Some(s.clone())
            } else {
                None
            }
        }))
    }

    async fn delete_api_token(&self, token_hash: &str) -> Result<(), AuthError> {
        self.api_tokens.write().await.remove(token_hash);
        Ok(())
    }

    async fn put_web_session(&self, session: &WebSession, ttl_secs: u64) -> Result<(), AuthError> {
        let exp = Instant::now() + Duration::from_secs(ttl_secs);
        self.web_sessions
            .write()
            .await
            .insert(session.session_id.clone(), (session.clone(), exp));
        Ok(())
    }

    async fn get_web_session(&self, session_id: &str) -> Result<Option<WebSession>, AuthError> {
        let guard = self.web_sessions.read().await;
        Ok(guard.get(session_id).and_then(|(s, exp)| {
            if Instant::now() < *exp {
                Some(s.clone())
            } else {
                None
            }
        }))
    }

    async fn delete_web_session(&self, session_id: &str) -> Result<(), AuthError> {
        self.web_sessions.write().await.remove(session_id);
        Ok(())
    }

    async fn increment_rate_limit(
        &self,
        bucket_key: &str,
        window_secs: u64,
    ) -> Result<u64, AuthError> {
        let mut guard = self.rate_limits.write().await;
        let now = Instant::now();
        let entry = guard
            .entry(bucket_key.to_string())
            .or_insert_with(|| (0, now + Duration::from_secs(window_secs)));
        if now >= entry.1 {
            entry.0 = 0;
            entry.1 = now + Duration::from_secs(window_secs);
        }
        entry.0 += 1;
        Ok(entry.0)
    }
}
