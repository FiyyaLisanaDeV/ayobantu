//! Tokio background scheduler for payment expiry, QRIS reconciliation, and Relay watchdog (`T2.4`).

use std::future::Future;
use std::sync::Arc;

use ayobantu_db::PaymentRepo;
use ayobantu_services::WebhookService;
use chrono::Utc;
use sqlx::PgPool;
use tokio::sync::watch;
use tokio::time::{Instant, MissedTickBehavior, interval_at};

use crate::config::WorkerConfig;
use crate::jobs::{
    AlertCooldownState, AlertNotifier, build_alert_notifier, check_relay_heartbeat, run_expiry_job,
    run_reconciliation_job,
};
use crate::lock::{AdvisoryLockGuard, LOCK_ID_EXPIRY, LOCK_ID_RECONCILE, LOCK_ID_WATCHDOG};

/// Coordinates background payment jobs with PostgreSQL advisory locks and graceful shutdown.
#[derive(Clone)]
pub struct PaymentWorker {
    pg: PgPool,
    payment_repo: Arc<PaymentRepo>,
    webhook_service: WebhookService,
    notifier: Arc<dyn AlertNotifier>,
    cooldown_state: Arc<AlertCooldownState>,
    cfg: WorkerConfig,
}

impl PaymentWorker {
    pub fn new(pg: PgPool, webhook_service: WebhookService, cfg: WorkerConfig) -> Self {
        let payment_repo = Arc::new(PaymentRepo::new(pg.clone()));
        let notifier = build_alert_notifier(cfg.alert_webhook_url.as_deref());
        Self {
            pg,
            payment_repo,
            webhook_service,
            notifier,
            cooldown_state: Arc::new(AlertCooldownState::new()),
            cfg,
        }
    }

    /// Runs the expiry (1m), reconciliation (10m), and relay watchdog (1m) loops until
    /// `shutdown` receives `true` (or its sender is dropped).
    pub async fn run(self, mut shutdown: watch::Receiver<bool>) {
        let start = Instant::now();

        let mut expiry_ticker =
            interval_at(start + self.cfg.expiry_interval, self.cfg.expiry_interval);
        expiry_ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);

        let mut reconcile_ticker = interval_at(
            start + self.cfg.reconciliation_interval,
            self.cfg.reconciliation_interval,
        );
        reconcile_ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);

        let mut watchdog_ticker = interval_at(
            start + self.cfg.watchdog_interval,
            self.cfg.watchdog_interval,
        );
        watchdog_ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);

        tracing::info!(
            expiry_secs = self.cfg.expiry_interval.as_secs(),
            reconciliation_secs = self.cfg.reconciliation_interval.as_secs(),
            watchdog_secs = self.cfg.watchdog_interval.as_secs(),
            alert_webhook_enabled = self.cfg.alert_webhook_url.is_some(),
            "payment background worker started"
        );

        loop {
            tokio::select! {
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        tracing::info!("payment background worker shutting down gracefully");
                        break;
                    }
                }
                _ = expiry_ticker.tick() => {
                    self.run_with_lock(LOCK_ID_EXPIRY, "expiry", || async {
                        if let Err(err) = run_expiry_job(
                            self.payment_repo.as_ref(),
                            Utc::now(),
                            self.cfg.batch_limit,
                        )
                        .await
                        {
                            tracing::warn!(error = %err, "payment expiry job failed");
                        }
                    })
                    .await;
                }
                _ = reconcile_ticker.tick() => {
                    self.run_with_lock(LOCK_ID_RECONCILE, "reconciliation", || async {
                        if let Err(err) = run_reconciliation_job(
                            self.payment_repo.as_ref(),
                            &self.webhook_service,
                            Utc::now(),
                            self.cfg.reconciliation_lookback,
                            self.cfg.batch_limit,
                        )
                        .await
                        {
                            tracing::warn!(error = %err, "qris reconciliation job failed");
                        }
                    })
                    .await;
                }
                _ = watchdog_ticker.tick() => {
                    self.run_with_lock(LOCK_ID_WATCHDOG, "relay_watchdog", || async {
                        if let Err(err) = check_relay_heartbeat(
                            self.webhook_service.runtime().as_ref(),
                            self.notifier.as_ref(),
                            self.cooldown_state.as_ref(),
                            Utc::now(),
                            self.cfg.relay_heartbeat_max_age,
                            self.cfg.alert_cooldown,
                        )
                        .await
                        {
                            tracing::warn!(error = %err, "relay heartbeat watchdog job failed");
                        }
                    })
                    .await;
                }
            }
        }
    }

    async fn run_with_lock<F, Fut>(&self, lock_id: i64, job_name: &'static str, job: F)
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = ()>,
    {
        let guard = match AdvisoryLockGuard::try_acquire(&self.pg, lock_id).await {
            Ok(Some(guard)) => guard,
            Ok(None) => {
                tracing::debug!(
                    job = job_name,
                    lock_id = lock_id,
                    "skipping worker tick because another instance holds the advisory lock"
                );
                return;
            }
            Err(err) => {
                tracing::warn!(
                    job = job_name,
                    lock_id = lock_id,
                    error = %err,
                    "failed to acquire postgres advisory lock for worker job"
                );
                return;
            }
        };

        job().await;
        guard.release().await;
    }
}
