//! PostgreSQL (`sqlx::PgPool`) and Redis (`deadpool_redis::Pool`) initialization and health checks.

use std::time::Duration;

use deadpool_redis::redis::cmd;
use deadpool_redis::{Config as DeadpoolRedisConfig, CreatePoolError, Pool as RedisPool, Runtime};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use thiserror::Error;

use crate::config::{DbConfig, InfraConfig, RedisConfig};

const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(5);
const HEALTHCHECK_TIMEOUT: Duration = Duration::from_secs(2);

/// Errors produced when creating or probing PostgreSQL/Redis pools.
#[derive(Debug, Error)]
pub enum DbError {
    #[error("postgres error: {0}")]
    Postgres(#[from] sqlx::Error),

    #[error("redis pool creation error: {0}")]
    RedisCreatePool(#[from] CreatePoolError),

    #[error("redis pool checkout error: {0}")]
    RedisPool(#[from] deadpool_redis::PoolError),

    #[error("redis command error: {0}")]
    RedisCommand(#[from] deadpool_redis::redis::RedisError),

    #[error("healthcheck timed out for {0}")]
    HealthcheckTimeout(&'static str),

    #[error("invalid repository input: {0}")]
    InvalidInput(String),

    #[error("resource not found: {0}")]
    NotFound(String),

    #[error("idempotency conflict: {0}")]
    IdempotencyConflict(String),
}

/// Shared database and cache pools passed through application state.
#[derive(Clone)]
pub struct DbPools {
    pub pg: PgPool,
    pub redis: RedisPool,
    pub redis_key_prefix: String,
}

impl DbPools {
    /// Initializes both pools lazily so the server can boot and expose `/healthz` and `/readyz`.
    pub fn from_config_lazy(cfg: &InfraConfig) -> Result<Self, DbError> {
        let pg = create_pg_pool_lazy(&cfg.db)?;
        let redis = create_redis_pool(&cfg.redis)?;
        Ok(Self {
            pg,
            redis,
            redis_key_prefix: cfg.redis.key_prefix.clone(),
        })
    }

    /// Namespaces a Redis key with the configured `REDIS_KEY_PREFIX` (default `ayobantu:`).
    pub fn redis_key(&self, key: &str) -> String {
        prefixed_key(&self.redis_key_prefix, key)
    }
}

/// Creates a lazy `sqlx::PgPool` using validated settings.
pub fn create_pg_pool_lazy(cfg: &DbConfig) -> Result<PgPool, DbError> {
    let pool = PgPoolOptions::new()
        .max_connections(cfg.max_connections)
        .acquire_timeout(ACQUIRE_TIMEOUT)
        .connect_lazy(&cfg.database_url)?;
    Ok(pool)
}

/// Creates a `deadpool_redis::Pool` backed by the Tokio runtime.
pub fn create_redis_pool(cfg: &RedisConfig) -> Result<RedisPool, DbError> {
    let pool = DeadpoolRedisConfig::from_url(&cfg.redis_url).create_pool(Some(Runtime::Tokio1))?;
    Ok(pool)
}

/// Runs a lightweight `SELECT 1` probe against PostgreSQL with a bounded timeout.
pub async fn check_pg_health(pool: &PgPool) -> Result<(), DbError> {
    tokio::time::timeout(
        HEALTHCHECK_TIMEOUT,
        sqlx::query_scalar::<_, i32>("SELECT 1").fetch_one(pool),
    )
    .await
    .map_err(|_| DbError::HealthcheckTimeout("postgres"))??;
    Ok(())
}

/// Runs a lightweight `PING` probe against Redis with a bounded timeout.
pub async fn check_redis_health(pool: &RedisPool) -> Result<(), DbError> {
    tokio::time::timeout(HEALTHCHECK_TIMEOUT, async {
        let mut conn = pool.get().await?;
        let _: String = cmd("PING").query_async(&mut conn).await?;
        Ok::<(), DbError>(())
    })
    .await
    .map_err(|_| DbError::HealthcheckTimeout("redis"))??;
    Ok(())
}

/// Prefixes a Redis key to prevent cross-project collisions on shared Redis instances.
pub fn prefixed_key(prefix: &str, key: &str) -> String {
    format!("{prefix}{}", key.trim_start_matches(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_redis_keys_idempotently() {
        assert_eq!(
            prefixed_key("ayobantu:", "session:123"),
            "ayobantu:session:123"
        );
        assert_eq!(
            prefixed_key("ayobantu:", "ayobantu:session:123"),
            "ayobantu:session:123"
        );
    }

    #[tokio::test]
    async fn builds_lazy_pools_without_live_services() {
        let cfg = InfraConfig {
            db: DbConfig::new(
                "postgres://ayobantu:ayobantu@127.0.0.1:15432/ayobantu".into(),
                5,
            )
            .unwrap_or_else(|e| panic!("valid db config: {e}")),
            redis: RedisConfig::new("redis://127.0.0.1:16379".into(), "ayobantu:".into())
                .unwrap_or_else(|e| panic!("valid redis config: {e}")),
        };

        let pools = DbPools::from_config_lazy(&cfg).unwrap_or_else(|e| panic!("lazy pools: {e}"));
        assert_eq!(pools.redis_key("rate:login"), "ayobantu:rate:login");
    }
}
