//! Configuration for background payment worker jobs (`T2.4`).

use std::time::Duration;

/// Default expiry job polling interval (1 minute).
pub const DEFAULT_EXPIRY_INTERVAL_SECS: u64 = 60;

/// Default QRIS gateway reconciliation polling interval (10 minutes).
pub const DEFAULT_RECONCILIATION_INTERVAL_SECS: u64 = 600;

/// Default Merchant Relay heartbeat watchdog polling interval (1 minute).
pub const DEFAULT_WATCHDOG_INTERVAL_SECS: u64 = 60;

/// Default maximum age before a Relay heartbeat is considered offline (5 minutes).
pub const DEFAULT_RELAY_HEARTBEAT_MAX_AGE_SECS: i64 = 300;

/// Default lookback window for recently `EXPIRED` payments during reconciliation (24 hours).
pub const DEFAULT_RECONCILIATION_LOOKBACK_HOURS: i64 = 24;

/// Default cooldown between consecutive operational alert webhook notifications (10 minutes).
pub const DEFAULT_ALERT_COOLDOWN_SECS: i64 = 600;

/// Default batch size for expiry and reconciliation SQL queries.
pub const DEFAULT_BATCH_LIMIT: i64 = 100;

/// Runtime configuration for [`crate::PaymentWorker`].
#[derive(Debug, Clone)]
pub struct WorkerConfig {
    pub expiry_interval: Duration,
    pub reconciliation_interval: Duration,
    pub watchdog_interval: Duration,
    pub relay_heartbeat_max_age: chrono::Duration,
    pub reconciliation_lookback: chrono::Duration,
    pub alert_cooldown: chrono::Duration,
    pub alert_webhook_url: Option<String>,
    pub batch_limit: i64,
}

impl Default for WorkerConfig {
    fn default() -> Self {
        Self {
            expiry_interval: Duration::from_secs(DEFAULT_EXPIRY_INTERVAL_SECS),
            reconciliation_interval: Duration::from_secs(DEFAULT_RECONCILIATION_INTERVAL_SECS),
            watchdog_interval: Duration::from_secs(DEFAULT_WATCHDOG_INTERVAL_SECS),
            relay_heartbeat_max_age: chrono::Duration::seconds(
                DEFAULT_RELAY_HEARTBEAT_MAX_AGE_SECS,
            ),
            reconciliation_lookback: chrono::Duration::hours(DEFAULT_RECONCILIATION_LOOKBACK_HOURS),
            alert_cooldown: chrono::Duration::seconds(DEFAULT_ALERT_COOLDOWN_SECS),
            alert_webhook_url: None,
            batch_limit: DEFAULT_BATCH_LIMIT,
        }
    }
}

impl WorkerConfig {
    /// Loads worker configuration from environment variables with safe defaults.
    pub fn from_env() -> Self {
        let expiry_secs = parse_env_u64("WORKER_EXPIRY_INTERVAL_SECS", 10)
            .unwrap_or(DEFAULT_EXPIRY_INTERVAL_SECS);
        let reconcile_secs = parse_env_u64("WORKER_RECONCILIATION_INTERVAL_SECS", 30)
            .unwrap_or(DEFAULT_RECONCILIATION_INTERVAL_SECS);
        let watchdog_secs = parse_env_u64("WORKER_WATCHDOG_INTERVAL_SECS", 15)
            .unwrap_or(DEFAULT_WATCHDOG_INTERVAL_SECS);
        let max_age_secs = parse_env_i64("WORKER_RELAY_HEARTBEAT_MAX_AGE_SECS", 60)
            .unwrap_or(DEFAULT_RELAY_HEARTBEAT_MAX_AGE_SECS);
        let lookback_hours = parse_env_i64("WORKER_RECONCILIATION_LOOKBACK_HOURS", 1)
            .unwrap_or(DEFAULT_RECONCILIATION_LOOKBACK_HOURS);
        let cooldown_secs =
            parse_env_i64("WORKER_ALERT_COOLDOWN_SECS", 30).unwrap_or(DEFAULT_ALERT_COOLDOWN_SECS);
        let batch_limit = parse_env_i64("WORKER_BATCH_LIMIT", 1)
            .unwrap_or(DEFAULT_BATCH_LIMIT)
            .clamp(1, 500);
        let alert_webhook_url = std::env::var("ALERT_WEBHOOK_URL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        Self {
            expiry_interval: Duration::from_secs(expiry_secs),
            reconciliation_interval: Duration::from_secs(reconcile_secs),
            watchdog_interval: Duration::from_secs(watchdog_secs),
            relay_heartbeat_max_age: chrono::Duration::seconds(max_age_secs),
            reconciliation_lookback: chrono::Duration::hours(lookback_hours),
            alert_cooldown: chrono::Duration::seconds(cooldown_secs),
            alert_webhook_url,
            batch_limit,
        }
    }
}

fn parse_env_u64(key: &str, min_val: u64) -> Option<u64> {
    std::env::var(key)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&v| v >= min_val)
}

fn parse_env_i64(key: &str, min_val: i64) -> Option<i64> {
    std::env::var(key)
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .filter(|&v| v >= min_val)
}
