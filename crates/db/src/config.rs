//! Environment-validated configuration for PostgreSQL and Redis connections.

use std::env;
use thiserror::Error;

/// Default Redis key namespace to avoid collisions on shared side-by-side VPS hosts.
pub const DEFAULT_REDIS_KEY_PREFIX: &str = "ayobantu:";

/// Default PostgreSQL connection pool size.
pub const DEFAULT_DATABASE_MAX_CONNECTIONS: u32 = 10;

/// Errors raised when loading or validating database/cache configuration.
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("missing required environment variable `{0}`")]
    MissingVar(&'static str),

    #[error("invalid value for `{name}`: {reason}")]
    InvalidVar { name: &'static str, reason: String },
}

/// PostgreSQL pool configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbConfig {
    pub database_url: String,
    pub max_connections: u32,
}

impl DbConfig {
    /// Reads and validates `DATABASE_URL` and optional `DATABASE_MAX_CONNECTIONS`.
    pub fn from_env() -> Result<Self, ConfigError> {
        let database_url = read_required_var("DATABASE_URL")?;
        let max_connections = match env::var("DATABASE_MAX_CONNECTIONS") {
            Ok(raw) if !raw.trim().is_empty() => {
                raw.trim()
                    .parse::<u32>()
                    .map_err(|_| ConfigError::InvalidVar {
                        name: "DATABASE_MAX_CONNECTIONS",
                        reason: format!("expected positive integer, got `{raw}`"),
                    })?
            }
            _ => DEFAULT_DATABASE_MAX_CONNECTIONS,
        };

        Self::new(database_url, max_connections)
    }

    /// Constructs a validated `DbConfig`.
    pub fn new(database_url: String, max_connections: u32) -> Result<Self, ConfigError> {
        if !database_url.starts_with("postgres://") && !database_url.starts_with("postgresql://") {
            return Err(ConfigError::InvalidVar {
                name: "DATABASE_URL",
                reason: "must start with postgres:// or postgresql://".to_string(),
            });
        }

        if max_connections == 0 {
            return Err(ConfigError::InvalidVar {
                name: "DATABASE_MAX_CONNECTIONS",
                reason: "must be greater than 0".to_string(),
            });
        }

        Ok(Self {
            database_url,
            max_connections,
        })
    }
}

/// Redis pool configuration with mandatory key prefix isolation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedisConfig {
    pub redis_url: String,
    pub key_prefix: String,
}

impl RedisConfig {
    /// Reads and validates `REDIS_URL` and optional `REDIS_KEY_PREFIX`.
    pub fn from_env() -> Result<Self, ConfigError> {
        let redis_url = read_required_var("REDIS_URL")?;
        let key_prefix = match env::var("REDIS_KEY_PREFIX") {
            Ok(raw) if !raw.trim().is_empty() => raw.trim().to_string(),
            _ => DEFAULT_REDIS_KEY_PREFIX.to_string(),
        };

        Self::new(redis_url, key_prefix)
    }

    /// Constructs a validated `RedisConfig`.
    pub fn new(redis_url: String, key_prefix: String) -> Result<Self, ConfigError> {
        if !redis_url.starts_with("redis://") && !redis_url.starts_with("rediss://") {
            return Err(ConfigError::InvalidVar {
                name: "REDIS_URL",
                reason: "must start with redis:// or rediss://".to_string(),
            });
        }

        if key_prefix.is_empty() || key_prefix.chars().any(char::is_whitespace) {
            return Err(ConfigError::InvalidVar {
                name: "REDIS_KEY_PREFIX",
                reason: "must be non-empty and contain no whitespace".to_string(),
            });
        }

        Ok(Self {
            redis_url,
            key_prefix,
        })
    }
}

/// Combined PostgreSQL and Redis infrastructure configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfraConfig {
    pub db: DbConfig,
    pub redis: RedisConfig,
}

impl InfraConfig {
    /// Reads and validates both PostgreSQL and Redis settings from environment variables.
    pub fn from_env() -> Result<Self, ConfigError> {
        Ok(Self {
            db: DbConfig::from_env()?,
            redis: RedisConfig::from_env()?,
        })
    }
}

fn read_required_var(name: &'static str) -> Result<String, ConfigError> {
    let value = env::var(name).map_err(|_| ConfigError::MissingVar(name))?;
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(ConfigError::MissingVar(name));
    }
    Ok(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_db_config() {
        assert!(DbConfig::new("postgres://u:p@127.0.0.1:15432/ayobantu".to_string(), 10).is_ok());
        assert!(DbConfig::new("mysql://u:p@127.0.0.1:3306/db".to_string(), 10).is_err());
        assert!(DbConfig::new("postgres://u:p@127.0.0.1:15432/ayobantu".to_string(), 0).is_err());
    }

    #[test]
    fn validates_redis_config() {
        assert!(
            RedisConfig::new(
                "redis://127.0.0.1:16379".to_string(),
                DEFAULT_REDIS_KEY_PREFIX.to_string()
            )
            .is_ok()
        );
        assert!(
            RedisConfig::new("http://127.0.0.1:16379".to_string(), "ayobantu:".into()).is_err()
        );
        assert!(RedisConfig::new("redis://127.0.0.1:16379".to_string(), String::new()).is_err());
        assert!(
            RedisConfig::new("redis://127.0.0.1:16379".to_string(), "ayo bantu:".into()).is_err()
        );
    }
}
