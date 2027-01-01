//! PostgreSQL persistence, SQLx migrations, locking repositories, and audit logs.

pub mod config;
pub mod pool;

pub use config::{
    ConfigError, DEFAULT_DATABASE_MAX_CONNECTIONS, DEFAULT_REDIS_KEY_PREFIX, DbConfig, InfraConfig,
    RedisConfig,
};
pub use pool::{
    DbError, DbPools, check_pg_health, check_redis_health, create_pg_pool_lazy, create_redis_pool,
    prefixed_key,
};
