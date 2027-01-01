//! Validated runtime configuration for `ayobantu-server`.

use std::env;
use std::net::SocketAddr;

use anyhow::{Context, Result};
use ayobantu_db::InfraConfig;

const DEFAULT_APP_ENV: &str = "local";
const DEFAULT_APP_HOST: &str = "127.0.0.1";
const DEFAULT_APP_PORT: u16 = 18080;

/// Server startup configuration loaded from environment variables.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub app_env: String,
    pub host: String,
    pub port: u16,
    pub infra: InfraConfig,
}

impl ServerConfig {
    /// Reads and validates server, PostgreSQL, and Redis configuration from the environment.
    pub fn from_env() -> Result<Self> {
        let app_env = env::var("APP_ENV")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_APP_ENV.to_string());

        let host = env::var("APP_HOST")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_APP_HOST.to_string());

        let port = match env::var("APP_PORT") {
            Ok(raw) if !raw.trim().is_empty() => raw
                .trim()
                .parse::<u16>()
                .with_context(|| format!("invalid APP_PORT value `{raw}`"))?,
            _ => DEFAULT_APP_PORT,
        };

        let infra = InfraConfig::from_env().context("failed to load database/redis config")?;

        Ok(Self {
            app_env,
            host,
            port,
            infra,
        })
    }

    /// Parses the configured bind address (`host:port`).
    pub fn socket_addr(&self) -> Result<SocketAddr> {
        format!("{}:{}", self.host, self.port)
            .parse::<SocketAddr>()
            .with_context(|| format!("invalid bind address `{}:{}`", self.host, self.port))
    }

    /// Returns `true` when running in production mode (enables JSON structured logs).
    pub fn is_production(&self) -> bool {
        self.app_env.eq_ignore_ascii_case("production")
    }
}
