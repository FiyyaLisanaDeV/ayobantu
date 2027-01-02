//! Background worker jobs (QRIS reconciliation, payment expiry, relay heartbeat watchdog, SLA alerts, FCM dispatch).

pub mod config;
pub mod jobs;
pub mod lock;
pub mod scheduler;

pub use config::{
    DEFAULT_ALERT_COOLDOWN_SECS, DEFAULT_BATCH_LIMIT, DEFAULT_EXPIRY_INTERVAL_SECS,
    DEFAULT_RECONCILIATION_INTERVAL_SECS, DEFAULT_RECONCILIATION_LOOKBACK_HOURS,
    DEFAULT_RELAY_HEARTBEAT_MAX_AGE_SECS, DEFAULT_WATCHDOG_INTERVAL_SECS, WorkerConfig,
};
pub use jobs::{
    AlertCooldownState, AlertNotifier, ExpiryJobReport, ExpiryStore, NoopAlertNotifier,
    ReconciliationJobReport, ReconciliationStore, WatchdogAlert, WatchdogStatus,
    WebhookAlertNotifier, WorkerError, build_alert_notifier, check_relay_heartbeat,
    evaluate_heartbeat, run_expiry_job, run_reconciliation_job,
};
pub use lock::{AdvisoryLockGuard, LOCK_ID_EXPIRY, LOCK_ID_RECONCILE, LOCK_ID_WATCHDOG};
pub use scheduler::PaymentWorker;
