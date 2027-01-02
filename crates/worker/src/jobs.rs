//! Payment background jobs: Expiry (1m), Reconciliation (10m), and Relay Heartbeat Watchdog (1m).

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use ayobantu_db::{DbError, ExpiredPaymentOutcome, PaymentRecord, PaymentRepo};
use ayobantu_payment::GatewayPaymentStatus;
use ayobantu_services::{
    RelayHeartbeatRecord, WebhookHandleOutcome, WebhookRuntimeStore, WebhookService,
    WebhookServiceError,
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::json;
use thiserror::Error;
use tokio::sync::Mutex;

/// Errors surfaced by worker jobs.
#[derive(Debug, Error)]
pub enum WorkerError {
    #[error("database error: {0}")]
    Database(#[from] DbError),

    #[error("webhook/reconciliation service error: {0}")]
    WebhookService(#[from] WebhookServiceError),

    #[error("alert notifier error: {0}")]
    Alert(String),
}

/// Repository abstraction for the payment expiry job.
#[async_trait]
pub trait ExpiryStore: Send + Sync {
    async fn expire_overdue_pending_payments(
        &self,
        now: DateTime<Utc>,
        limit: i64,
    ) -> Result<Vec<ExpiredPaymentOutcome>, DbError>;
}

#[async_trait]
impl ExpiryStore for PaymentRepo {
    async fn expire_overdue_pending_payments(
        &self,
        now: DateTime<Utc>,
        limit: i64,
    ) -> Result<Vec<ExpiredPaymentOutcome>, DbError> {
        PaymentRepo::expire_overdue_pending_payments(self, now, limit).await
    }
}

/// Repository abstraction for listing payments eligible for gateway reconciliation.
#[async_trait]
pub trait ReconciliationStore: Send + Sync {
    async fn list_payments_for_reconciliation(
        &self,
        expired_since: DateTime<Utc>,
        limit: i64,
    ) -> Result<Vec<PaymentRecord>, DbError>;
}

#[async_trait]
impl ReconciliationStore for PaymentRepo {
    async fn list_payments_for_reconciliation(
        &self,
        expired_since: DateTime<Utc>,
        limit: i64,
    ) -> Result<Vec<PaymentRecord>, DbError> {
        PaymentRepo::list_payments_for_reconciliation(self, expired_since, limit).await
    }
}

/// Summary returned by a single execution of [`run_expiry_job`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExpiryJobReport {
    pub expired_payments: usize,
    pub expired_orders: usize,
    pub outcomes: Vec<ExpiredPaymentOutcome>,
}

/// Expires `PENDING` payments (and their `PENDING` orders) whose `expired_at <= now`.
pub async fn run_expiry_job(
    store: &dyn ExpiryStore,
    now: DateTime<Utc>,
    batch_limit: i64,
) -> Result<ExpiryJobReport, WorkerError> {
    let outcomes = store
        .expire_overdue_pending_payments(now, batch_limit)
        .await?;
    let expired_payments = outcomes.len();
    let expired_orders = outcomes.iter().filter(|o| o.order_expired).count();

    if expired_payments > 0 {
        tracing::info!(
            expired_payments = expired_payments,
            expired_orders = expired_orders,
            "payment expiry job transitioned overdue pending payments to EXPIRED"
        );
    }

    Ok(ExpiryJobReport {
        expired_payments,
        expired_orders,
        outcomes,
    })
}

/// Summary returned by a single execution of [`run_reconciliation_job`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReconciliationJobReport {
    pub checked: usize,
    pub paid: usize,
    pub late_review: usize,
    pub duplicates: usize,
    pub ignored: usize,
    pub errors: usize,
}

/// Queries `PENDING` and recently `EXPIRED` (`< lookback`) payments against
/// `PaymentGateway::get_status(gateway_ref)` and processes `Paid` outcomes through the
/// exact same idempotent pipeline used by webhooks (`WebhookService::process_reconciled_paid`).
pub async fn run_reconciliation_job(
    store: &dyn ReconciliationStore,
    webhook_service: &WebhookService,
    now: DateTime<Utc>,
    lookback: chrono::Duration,
    batch_limit: i64,
) -> Result<ReconciliationJobReport, WorkerError> {
    let expired_since = now - lookback;
    let candidates = store
        .list_payments_for_reconciliation(expired_since, batch_limit)
        .await?;

    let mut report = ReconciliationJobReport {
        checked: candidates.len(),
        ..ReconciliationJobReport::default()
    };

    let gateway = webhook_service.gateway();

    for payment in candidates {
        let status_res = match gateway.get_status(&payment.gateway_ref).await {
            Ok(res) => res,
            Err(err) => {
                report.errors += 1;
                tracing::warn!(
                    payment_id = %payment.id,
                    gateway_ref = %payment.gateway_ref,
                    error = %err,
                    "qris reconciliation get_status failed"
                );
                continue;
            }
        };

        if status_res.status != GatewayPaymentStatus::Paid {
            report.ignored += 1;
            continue;
        }

        let paid_amount = status_res
            .paid_amount
            .unwrap_or_else(|| payment.amount_rupiah());
        let paid_at = status_res.paid_at.unwrap_or(now);
        let payload = json!({
            "source": "reconciliation_worker",
            "gateway_ref": payment.gateway_ref,
            "status": "PAID",
            "paid_amount": paid_amount.value(),
            "paid_at": paid_at,
            "rrn": status_res.rrn,
        });

        match webhook_service
            .process_reconciled_paid(
                &payment.gateway_ref,
                paid_amount,
                paid_at,
                status_res.rrn,
                payload,
            )
            .await
        {
            Ok(WebhookHandleOutcome::Paid { .. }) => {
                report.paid += 1;
            }
            Ok(WebhookHandleOutcome::LateReview { .. }) => {
                report.late_review += 1;
            }
            Ok(WebhookHandleOutcome::Duplicate { .. }) => {
                report.duplicates += 1;
            }
            Ok(WebhookHandleOutcome::Ignored { .. } | WebhookHandleOutcome::Unmatched { .. }) => {
                report.ignored += 1;
            }
            Err(err) => {
                report.errors += 1;
                tracing::warn!(
                    payment_id = %payment.id,
                    gateway_ref = %payment.gateway_ref,
                    error = %err,
                    "qris reconciliation processing failed"
                );
            }
        }
    }

    if report.checked > 0 {
        tracing::info!(
            checked = report.checked,
            paid = report.paid,
            late_review = report.late_review,
            duplicates = report.duplicates,
            ignored = report.ignored,
            errors = report.errors,
            "qris reconciliation job completed"
        );
    }

    Ok(report)
}

/// Evaluation result for the Merchant Relay heartbeat watchdog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchdogStatus {
    Online {
        device_id: String,
        age_secs: i64,
    },
    OfflineMissing,
    OfflineDisconnected {
        device_id: String,
        age_secs: i64,
    },
    OfflineStale {
        device_id: String,
        age_secs: i64,
        max_age_secs: i64,
    },
}

impl WatchdogStatus {
    pub const fn is_offline(&self) -> bool {
        !matches!(self, Self::Online { .. })
    }

    pub const fn reason_code(&self) -> &'static str {
        match self {
            Self::Online { .. } => "ONLINE",
            Self::OfflineMissing => "HEARTBEAT_MISSING",
            Self::OfflineDisconnected { .. } => "LISTENER_DISCONNECTED",
            Self::OfflineStale { .. } => "HEARTBEAT_STALE",
        }
    }
}

/// Structured operational alert payload sent to `ALERT_WEBHOOK_URL` when configured.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WatchdogAlert {
    pub component: &'static str,
    pub severity: &'static str,
    pub reason: &'static str,
    pub message: String,
    pub device_id: Option<String>,
    pub age_secs: Option<i64>,
    pub detected_at: DateTime<Utc>,
}

/// Anti-spam cooldown tracker for watchdog alerts.
#[derive(Debug, Default)]
pub struct AlertCooldownState {
    last_alert_at: Mutex<Option<DateTime<Utc>>>,
}

impl AlertCooldownState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `true` and records `now` if an alert is permitted under `cooldown`.
    pub async fn try_mark_sent(&self, now: DateTime<Utc>, cooldown: chrono::Duration) -> bool {
        let mut guard = self.last_alert_at.lock().await;
        if let Some(prev) = *guard
            && now.signed_duration_since(prev) < cooldown
        {
            return false;
        }
        *guard = Some(now);
        true
    }

    /// Clears cooldown state once the relay recovers to `Online`.
    pub async fn reset(&self) {
        *self.last_alert_at.lock().await = None;
    }
}

/// Abstraction for dispatching operational alerts (e.g., Slack/Discord/Telegram relay webhook).
#[async_trait]
pub trait AlertNotifier: Send + Sync {
    async fn send_alert(&self, alert: &WatchdogAlert) -> Result<(), WorkerError>;
}

/// No-op alert notifier used when `ALERT_WEBHOOK_URL` is not configured.
#[derive(Debug, Default, Clone)]
pub struct NoopAlertNotifier;

#[async_trait]
impl AlertNotifier for NoopAlertNotifier {
    async fn send_alert(&self, _alert: &WatchdogAlert) -> Result<(), WorkerError> {
        Ok(())
    }
}

/// HTTP webhook notifier that POSTs JSON alerts to `ALERT_WEBHOOK_URL`.
#[derive(Clone)]
pub struct WebhookAlertNotifier {
    client: reqwest::Client,
    url: String,
}

impl WebhookAlertNotifier {
    pub fn new(url: impl Into<String>) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            client,
            url: url.into(),
        }
    }
}

#[async_trait]
impl AlertNotifier for WebhookAlertNotifier {
    async fn send_alert(&self, alert: &WatchdogAlert) -> Result<(), WorkerError> {
        let resp = self
            .client
            .post(&self.url)
            .json(alert)
            .send()
            .await
            .map_err(|e| WorkerError::Alert(format!("alert webhook request failed: {e}")))?;

        if !resp.status().is_success() {
            return Err(WorkerError::Alert(format!(
                "alert webhook returned HTTP {}",
                resp.status()
            )));
        }
        Ok(())
    }
}

/// Pure heartbeat evaluator checking presence, `listener_connected`, and ping freshness.
pub fn evaluate_heartbeat(
    record: Option<&RelayHeartbeatRecord>,
    now: DateTime<Utc>,
    max_age: chrono::Duration,
) -> WatchdogStatus {
    let Some(rec) = record else {
        return WatchdogStatus::OfflineMissing;
    };

    let age_secs = now
        .signed_duration_since(rec.received_at)
        .num_seconds()
        .max(0);
    if !rec.listener_connected {
        return WatchdogStatus::OfflineDisconnected {
            device_id: rec.device_id.clone(),
            age_secs,
        };
    }

    if now.signed_duration_since(rec.received_at) > max_age {
        return WatchdogStatus::OfflineStale {
            device_id: rec.device_id.clone(),
            age_secs,
            max_age_secs: max_age.num_seconds(),
        };
    }

    WatchdogStatus::Online {
        device_id: rec.device_id.clone(),
        age_secs,
    }
}

/// Checks `ayobantu:qris:relay:heartbeat`, logs structured warnings when offline,
/// and sends an alert webhook respecting anti-spam `cooldown`.
pub async fn check_relay_heartbeat(
    runtime: &dyn WebhookRuntimeStore,
    notifier: &dyn AlertNotifier,
    cooldown_state: &AlertCooldownState,
    now: DateTime<Utc>,
    max_age: chrono::Duration,
    cooldown: chrono::Duration,
) -> Result<WatchdogStatus, WorkerError> {
    let record = runtime.get_relay_heartbeat().await?;
    let status = evaluate_heartbeat(record.as_ref(), now, max_age);

    match &status {
        WatchdogStatus::Online { .. } => {
            cooldown_state.reset().await;
        }
        WatchdogStatus::OfflineMissing => {
            tracing::warn!(
                reason = status.reason_code(),
                max_age_secs = max_age.num_seconds(),
                "QRIS Merchant Relay heartbeat hilang — relay dianggap OFFLINE"
            );
            maybe_send_alert(
                notifier,
                cooldown_state,
                now,
                cooldown,
                WatchdogAlert {
                    component: "qris_relay_watchdog",
                    severity: "warning",
                    reason: status.reason_code(),
                    message: "Heartbeat QRIS Merchant Relay tidak ditemukan di Redis.".into(),
                    device_id: None,
                    age_secs: None,
                    detected_at: now,
                },
            )
            .await;
        }
        WatchdogStatus::OfflineDisconnected {
            device_id,
            age_secs,
        } => {
            tracing::warn!(
                reason = status.reason_code(),
                device_id = %device_id,
                age_secs = age_secs,
                "QRIS Merchant Relay listener terputus — relay dianggap OFFLINE"
            );
            maybe_send_alert(
                notifier,
                cooldown_state,
                now,
                cooldown,
                WatchdogAlert {
                    component: "qris_relay_watchdog",
                    severity: "warning",
                    reason: status.reason_code(),
                    message: format!(
                        "Listener notifikasi QRIS Relay ({device_id}) terputus (ping terakhir {age_secs} dtk lalu)."
                    ),
                    device_id: Some(device_id.clone()),
                    age_secs: Some(*age_secs),
                    detected_at: now,
                },
            )
            .await;
        }
        WatchdogStatus::OfflineStale {
            device_id,
            age_secs,
            max_age_secs,
        } => {
            tracing::warn!(
                reason = status.reason_code(),
                device_id = %device_id,
                age_secs = age_secs,
                max_age_secs = max_age_secs,
                "QRIS Merchant Relay heartbeat melewati batas waktu — relay dianggap OFFLINE"
            );
            maybe_send_alert(
                notifier,
                cooldown_state,
                now,
                cooldown,
                WatchdogAlert {
                    component: "qris_relay_watchdog",
                    severity: "warning",
                    reason: status.reason_code(),
                    message: format!(
                        "Heartbeat QRIS Relay ({device_id}) tidak diterima selama {age_secs} dtk (batas {max_age_secs} dtk)."
                    ),
                    device_id: Some(device_id.clone()),
                    age_secs: Some(*age_secs),
                    detected_at: now,
                },
            )
            .await;
        }
    }

    Ok(status)
}

async fn maybe_send_alert(
    notifier: &dyn AlertNotifier,
    cooldown_state: &AlertCooldownState,
    now: DateTime<Utc>,
    cooldown: chrono::Duration,
    alert: WatchdogAlert,
) {
    if !cooldown_state.try_mark_sent(now, cooldown).await {
        tracing::debug!(
            reason = alert.reason,
            "skipping watchdog alert webhook due to active anti-spam cooldown"
        );
        return;
    }

    if let Err(err) = notifier.send_alert(&alert).await {
        tracing::warn!(
            reason = alert.reason,
            error = %err,
            "failed to deliver watchdog alert webhook"
        );
    }
}

/// Helper to build the configured [`AlertNotifier`] from an optional webhook URL.
pub fn build_alert_notifier(alert_webhook_url: Option<&str>) -> Arc<dyn AlertNotifier> {
    match alert_webhook_url.map(str::trim).filter(|s| !s.is_empty()) {
        Some(url) => Arc::new(WebhookAlertNotifier::new(url)),
        None => Arc::new(NoopAlertNotifier),
    }
}
