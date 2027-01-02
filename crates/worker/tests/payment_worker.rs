//! Unit & integration tests for `ayobantu-worker` payment jobs (`T2.4`).

use std::sync::Arc;

use async_trait::async_trait;
use ayobantu_db::{DbError, ExpiredPaymentOutcome, PaymentRecord};
use ayobantu_domain::{OrderStatus, PaymentStatus, Rupiah};
use ayobantu_payment::{
    CreateChargeRequest, DEFAULT_WEBHOOK_TOLERANCE_SECONDS, MockQrisGateway, PaymentGateway,
};
use ayobantu_services::{
    InMemoryPaymentEntry, InMemoryWebhookRuntimeStore, InMemoryWebhookStore, RelayHeartbeatRecord,
    WebhookService,
};
use ayobantu_worker::{
    AlertCooldownState, AlertNotifier, ExpiryStore, ReconciliationStore, WatchdogAlert,
    WatchdogStatus, WorkerError, check_relay_heartbeat, evaluate_heartbeat, run_expiry_job,
    run_reconciliation_job,
};
use chrono::{DateTime, Duration, Utc};
use tokio::sync::Mutex;
use uuid::Uuid;

struct MockExpiryRow {
    payment_id: Uuid,
    order_id: Uuid,
    order_code: String,
    amount: i64,
    payment_status: PaymentStatus,
    order_status: OrderStatus,
    expired_at: DateTime<Utc>,
}

#[derive(Clone, Default)]
struct MockExpiryStore {
    payments: Arc<Mutex<Vec<MockExpiryRow>>>,
}

#[async_trait]
impl ExpiryStore for MockExpiryStore {
    async fn expire_overdue_pending_payments(
        &self,
        now: DateTime<Utc>,
        limit: i64,
    ) -> Result<Vec<ExpiredPaymentOutcome>, DbError> {
        let mut guard = self.payments.lock().await;
        let max_items = usize::try_from(limit.max(1)).unwrap_or(1);
        let mut outcomes = Vec::new();

        for item in guard.iter_mut() {
            if outcomes.len() >= max_items {
                break;
            }
            if item.payment_status == PaymentStatus::Pending && item.expired_at <= now {
                item.payment_status = PaymentStatus::Expired;
                let order_expired = if item.order_status == OrderStatus::Pending {
                    item.order_status = OrderStatus::Expired;
                    true
                } else {
                    false
                };
                outcomes.push(ExpiredPaymentOutcome {
                    payment_id: item.payment_id,
                    order_id: item.order_id,
                    order_code: item.order_code.clone(),
                    amount: item.amount,
                    expired_at: item.expired_at,
                    order_expired,
                });
            }
        }

        Ok(outcomes)
    }
}

#[derive(Clone, Default)]
struct MockReconciliationStore {
    records: Arc<Mutex<Vec<PaymentRecord>>>,
}

#[async_trait]
impl ReconciliationStore for MockReconciliationStore {
    async fn list_payments_for_reconciliation(
        &self,
        expired_since: DateTime<Utc>,
        limit: i64,
    ) -> Result<Vec<PaymentRecord>, DbError> {
        let guard = self.records.lock().await;
        let max_items = usize::try_from(limit.max(1)).unwrap_or(1);
        Ok(guard
            .iter()
            .filter(|p| {
                p.status == "PENDING" || (p.status == "EXPIRED" && p.expired_at >= expired_since)
            })
            .take(max_items)
            .cloned()
            .collect())
    }
}

#[derive(Clone, Default)]
struct RecordingAlertNotifier {
    alerts: Arc<Mutex<Vec<WatchdogAlert>>>,
}

impl RecordingAlertNotifier {
    async fn recorded(&self) -> Vec<WatchdogAlert> {
        self.alerts.lock().await.clone()
    }
}

#[async_trait]
impl AlertNotifier for RecordingAlertNotifier {
    async fn send_alert(&self, alert: &WatchdogAlert) -> Result<(), WorkerError> {
        self.alerts.lock().await.push(alert.clone());
        Ok(())
    }
}

fn sample_payment_record(
    payment_id: Uuid,
    order_id: Uuid,
    gateway_ref: &str,
    amount: i64,
    status: &str,
    expired_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> PaymentRecord {
    PaymentRecord {
        id: payment_id,
        order_id,
        gateway_ref: gateway_ref.to_string(),
        method: "QRIS".to_string(),
        unique_code: 137,
        amount,
        mdr_fee: 0,
        qr_string: Some("000201".to_string()),
        status: status.to_string(),
        confirmation_source: None,
        customer_reported_paid_at: None,
        rrn: None,
        expired_at,
        paid_at: None,
        created_at: now - Duration::minutes(20),
        updated_at: now - Duration::minutes(20),
    }
}

#[tokio::test]
async fn payment_expiry_transitions_only_overdue_pending_items() {
    let now = Utc::now();
    let overdue_pay_id = Uuid::new_v4();
    let overdue_ord_id = Uuid::new_v4();
    let fresh_pay_id = Uuid::new_v4();
    let fresh_ord_id = Uuid::new_v4();
    let overdue_already_paid_ord_pay_id = Uuid::new_v4();
    let overdue_already_paid_ord_id = Uuid::new_v4();

    let store = MockExpiryStore {
        payments: Arc::new(Mutex::new(vec![
            MockExpiryRow {
                payment_id: overdue_pay_id,
                order_id: overdue_ord_id,
                order_code: "AB-270102-EXP001".to_string(),
                amount: 60_137,
                payment_status: PaymentStatus::Pending,
                order_status: OrderStatus::Pending,
                expired_at: now - Duration::seconds(10),
            },
            MockExpiryRow {
                payment_id: fresh_pay_id,
                order_id: fresh_ord_id,
                order_code: "AB-270102-FRSH01".to_string(),
                amount: 60_255,
                payment_status: PaymentStatus::Pending,
                order_status: OrderStatus::Pending,
                expired_at: now + Duration::minutes(10),
            },
            MockExpiryRow {
                payment_id: overdue_already_paid_ord_pay_id,
                order_id: overdue_already_paid_ord_id,
                order_code: "AB-270102-PAID01".to_string(),
                amount: 30_042,
                payment_status: PaymentStatus::Pending,
                order_status: OrderStatus::Paid,
                expired_at: now - Duration::minutes(2),
            },
        ])),
    };

    let report = run_expiry_job(&store, now, 100).await;
    let Ok(report) = report else {
        panic!("expiry job should succeed");
    };

    assert_eq!(report.expired_payments, 2);
    assert_eq!(report.expired_orders, 1);

    let state = store.payments.lock().await;
    assert_eq!(state[0].payment_status, PaymentStatus::Expired);
    assert_eq!(state[0].order_status, OrderStatus::Expired);
    assert_eq!(state[1].payment_status, PaymentStatus::Pending);
    assert_eq!(state[1].order_status, OrderStatus::Pending);
    assert_eq!(state[2].payment_status, PaymentStatus::Expired);
    assert_eq!(state[2].order_status, OrderStatus::Paid);
}

#[tokio::test]
async fn payment_reconciliation_settles_paid_is_idempotent_and_flags_late_review() {
    let now = Utc::now();
    let secret = "test-worker-qris-secret";
    let gateway = Arc::new(MockQrisGateway::new(secret));
    let webhook_store = Arc::new(InMemoryWebhookStore::new());
    let runtime_store = Arc::new(InMemoryWebhookRuntimeStore::new());

    let webhook_service = WebhookService::new(
        gateway.clone(),
        secret,
        DEFAULT_WEBHOOK_TOLERANCE_SECONDS,
        webhook_store.clone(),
        runtime_store.clone(),
    );

    // Case 1: PENDING payment confirmed Paid by gateway.
    let pending_pay_id = Uuid::new_v4();
    let pending_ord_id = Uuid::new_v4();
    let pending_ref = "AYB-RECON-PENDING-001";
    webhook_store
        .seed_payment(InMemoryPaymentEntry {
            payment_id: pending_pay_id,
            order_id: pending_ord_id,
            order_code: "AB-270102-REC001".to_string(),
            gateway_ref: pending_ref.to_string(),
            order_total: 60_000,
            unique_code: 137,
            amount: 60_137,
            payment_status: PaymentStatus::Pending,
            order_status: OrderStatus::Pending,
            confirmation_source: None,
            rrn: None,
            paid_at: None,
        })
        .await;
    gateway.simulate_paid(
        pending_ref,
        Rupiah::new(60_137),
        now,
        Some("RRN-REC-001".to_string()),
    );

    // Case 2: Recently EXPIRED payment (< 24h) confirmed Paid by gateway -> LATE_REVIEW.
    let expired_pay_id = Uuid::new_v4();
    let expired_ord_id = Uuid::new_v4();
    let expired_ref = "AYB-RECON-EXPIRED-002";
    webhook_store
        .seed_payment(InMemoryPaymentEntry {
            payment_id: expired_pay_id,
            order_id: expired_ord_id,
            order_code: "AB-270102-REC002".to_string(),
            gateway_ref: expired_ref.to_string(),
            order_total: 30_000,
            unique_code: 211,
            amount: 30_211,
            payment_status: PaymentStatus::Expired,
            order_status: OrderStatus::Expired,
            confirmation_source: None,
            rrn: None,
            paid_at: None,
        })
        .await;
    gateway.simulate_paid(
        expired_ref,
        Rupiah::new(30_211),
        now,
        Some("RRN-REC-002".to_string()),
    );

    // Case 3: Old EXPIRED payment (> 24h) must NOT be polled by reconciliation.
    let old_expired_pay_id = Uuid::new_v4();
    let old_expired_ord_id = Uuid::new_v4();
    let old_expired_ref = "AYB-RECON-OLD-003";

    // Case 4: PENDING payment still waiting on gateway -> ignored.
    let waiting_pay_id = Uuid::new_v4();
    let waiting_ord_id = Uuid::new_v4();
    let waiting_charge = gateway
        .create_charge(CreateChargeRequest {
            order_code: "AB-270102-WAIT04".to_string(),
            amount: Rupiah::new(30_444),
            expired_at: now + Duration::minutes(5),
        })
        .await;
    let Ok(waiting_charge) = waiting_charge else {
        panic!("mock create_charge should succeed");
    };
    let waiting_ref = waiting_charge.gateway_ref;

    // Case 5: PENDING payment with amount mismatch -> error, state stays PENDING.
    let mismatch_pay_id = Uuid::new_v4();
    let mismatch_ord_id = Uuid::new_v4();
    let mismatch_ref = "AYB-RECON-MISMATCH-005";
    webhook_store
        .seed_payment(InMemoryPaymentEntry {
            payment_id: mismatch_pay_id,
            order_id: mismatch_ord_id,
            order_code: "AB-270102-REC005".to_string(),
            gateway_ref: mismatch_ref.to_string(),
            order_total: 90_000,
            unique_code: 333,
            amount: 90_333,
            payment_status: PaymentStatus::Pending,
            order_status: OrderStatus::Pending,
            confirmation_source: None,
            rrn: None,
            paid_at: None,
        })
        .await;
    gateway.simulate_paid(
        mismatch_ref,
        Rupiah::new(90_000), // missing unique code!
        now,
        Some("RRN-REC-005".to_string()),
    );

    let recon_store = MockReconciliationStore {
        records: Arc::new(Mutex::new(vec![
            sample_payment_record(
                pending_pay_id,
                pending_ord_id,
                pending_ref,
                60_137,
                "PENDING",
                now + Duration::minutes(10),
                now,
            ),
            sample_payment_record(
                expired_pay_id,
                expired_ord_id,
                expired_ref,
                30_211,
                "EXPIRED",
                now - Duration::hours(2),
                now,
            ),
            sample_payment_record(
                old_expired_pay_id,
                old_expired_ord_id,
                old_expired_ref,
                30_111,
                "EXPIRED",
                now - Duration::hours(30),
                now,
            ),
            sample_payment_record(
                waiting_pay_id,
                waiting_ord_id,
                &waiting_ref,
                30_444,
                "PENDING",
                now + Duration::minutes(5),
                now,
            ),
            sample_payment_record(
                mismatch_pay_id,
                mismatch_ord_id,
                mismatch_ref,
                90_333,
                "PENDING",
                now + Duration::minutes(8),
                now,
            ),
        ])),
    };

    // First run
    let first = run_reconciliation_job(
        &recon_store,
        &webhook_service,
        now,
        Duration::hours(24),
        100,
    )
    .await;
    let Ok(first) = first else {
        panic!("first reconciliation run should succeed");
    };
    assert_eq!(first.checked, 4);
    assert_eq!(first.paid, 1);
    assert_eq!(first.late_review, 1);
    assert_eq!(first.duplicates, 0);
    assert_eq!(first.ignored, 1);
    assert_eq!(first.errors, 1);

    let pending_after = webhook_store.get_payment(pending_pay_id).await;
    let Some(pending_after) = pending_after else {
        panic!("pending payment should exist");
    };
    assert_eq!(pending_after.payment_status, PaymentStatus::Paid);
    assert_eq!(pending_after.order_status, OrderStatus::Paid);
    assert_eq!(
        pending_after.confirmation_source.as_deref(),
        Some("AUTO_RECONCILE")
    );

    let expired_after = webhook_store.get_payment(expired_pay_id).await;
    let Some(expired_after) = expired_after else {
        panic!("expired payment should exist");
    };
    assert_eq!(expired_after.payment_status, PaymentStatus::LateReview);
    assert_eq!(expired_after.order_status, OrderStatus::Expired);

    let mismatch_after = webhook_store.get_payment(mismatch_pay_id).await;
    let Some(mismatch_after) = mismatch_after else {
        panic!("mismatch payment should exist");
    };
    assert_eq!(mismatch_after.payment_status, PaymentStatus::Pending);
    assert_eq!(mismatch_after.order_status, OrderStatus::Pending);

    assert_eq!(runtime_store.published_events().await.len(), 1);
    let audit_count_after_first = webhook_store.audits().await.len();

    // Second run with the same gateway state MUST be idempotent.
    let second = run_reconciliation_job(
        &recon_store,
        &webhook_service,
        now + Duration::minutes(10),
        Duration::hours(24),
        100,
    )
    .await;
    let Ok(second) = second else {
        panic!("second reconciliation run should succeed");
    };
    assert_eq!(second.paid, 0);
    assert_eq!(second.late_review, 0);
    assert_eq!(second.duplicates, 3);
    assert_eq!(second.ignored, 1);
    assert_eq!(second.errors, 0);
    assert_eq!(runtime_store.published_events().await.len(), 1);
    assert_eq!(webhook_store.audits().await.len(), audit_count_after_first);
}

#[tokio::test]
async fn payment_watchdog_detects_missing_disconnected_stale_and_respects_cooldown() {
    let now = Utc::now();
    let max_age = Duration::seconds(300);
    let cooldown = Duration::seconds(600);

    // Pure evaluator checks
    assert_eq!(
        evaluate_heartbeat(None, now, max_age),
        WatchdogStatus::OfflineMissing
    );

    let disconnected = RelayHeartbeatRecord {
        device_id: "relay-hp-01".into(),
        listener_connected: false,
        battery_pct: Some(80),
        app_version: "1.0.0".into(),
        received_at: now - Duration::seconds(30),
    };
    assert!(matches!(
        evaluate_heartbeat(Some(&disconnected), now, max_age),
        WatchdogStatus::OfflineDisconnected { .. }
    ));

    let stale = RelayHeartbeatRecord {
        device_id: "relay-hp-01".into(),
        listener_connected: true,
        battery_pct: Some(65),
        app_version: "1.0.0".into(),
        received_at: now - Duration::seconds(301),
    };
    assert!(matches!(
        evaluate_heartbeat(Some(&stale), now, max_age),
        WatchdogStatus::OfflineStale { .. }
    ));

    let online = RelayHeartbeatRecord {
        device_id: "relay-hp-01".into(),
        listener_connected: true,
        battery_pct: Some(92),
        app_version: "1.0.0".into(),
        received_at: now - Duration::seconds(60),
    };
    assert!(matches!(
        evaluate_heartbeat(Some(&online), now, max_age),
        WatchdogStatus::Online { .. }
    ));

    // Integration check with anti-spam cooldown & recovery reset
    let runtime = InMemoryWebhookRuntimeStore::new();
    let notifier = RecordingAlertNotifier::default();
    let cooldown_state = AlertCooldownState::new();

    // Missing heartbeat -> triggers alert #1
    let st1 = check_relay_heartbeat(&runtime, &notifier, &cooldown_state, now, max_age, cooldown)
        .await
        .unwrap_or(WatchdogStatus::OfflineMissing);
    assert!(st1.is_offline());
    assert_eq!(notifier.recorded().await.len(), 1);
    assert_eq!(notifier.recorded().await[0].reason, "HEARTBEAT_MISSING");

    // 2 minutes later (inside 10m cooldown) -> suppressed
    let _ = check_relay_heartbeat(
        &runtime,
        &notifier,
        &cooldown_state,
        now + Duration::minutes(2),
        max_age,
        cooldown,
    )
    .await;
    assert_eq!(notifier.recorded().await.len(), 1);

    // 11 minutes later (cooldown expired) -> triggers alert #2
    let _ = check_relay_heartbeat(
        &runtime,
        &notifier,
        &cooldown_state,
        now + Duration::minutes(11),
        max_age,
        cooldown,
    )
    .await;
    assert_eq!(notifier.recorded().await.len(), 2);

    // Relay comes back online -> resets cooldown
    let recovered = RelayHeartbeatRecord {
        device_id: "relay-hp-01".into(),
        listener_connected: true,
        battery_pct: Some(88),
        app_version: "1.0.0".into(),
        received_at: now + Duration::minutes(12),
    };
    let _ = ayobantu_services::WebhookRuntimeStore::save_relay_heartbeat(&runtime, &recovered, 600)
        .await;
    let st_online = check_relay_heartbeat(
        &runtime,
        &notifier,
        &cooldown_state,
        now + Duration::minutes(12) + Duration::seconds(15),
        max_age,
        cooldown,
    )
    .await;
    assert!(matches!(st_online, Ok(WatchdogStatus::Online { .. })));

    // Goes disconnected immediately after recovery -> alert #3 fires immediately!
    let offline_again = RelayHeartbeatRecord {
        device_id: "relay-hp-01".into(),
        listener_connected: false,
        battery_pct: Some(87),
        app_version: "1.0.0".into(),
        received_at: now + Duration::minutes(13),
    };
    let _ =
        ayobantu_services::WebhookRuntimeStore::save_relay_heartbeat(&runtime, &offline_again, 600)
            .await;
    let st_disc = check_relay_heartbeat(
        &runtime,
        &notifier,
        &cooldown_state,
        now + Duration::minutes(13) + Duration::seconds(5),
        max_age,
        cooldown,
    )
    .await;
    assert!(matches!(
        st_disc,
        Ok(WatchdogStatus::OfflineDisconnected { .. })
    ));
    let recorded = notifier.recorded().await;
    assert_eq!(recorded.len(), 3);
    assert_eq!(recorded[2].reason, "LISTENER_DISCONNECTED");
}

#[test]
fn worker_sources_contain_no_forbidden_anti_pub_words() {
    let sources = [
        include_str!("../src/lib.rs"),
        include_str!("../src/config.rs"),
        include_str!("../src/lock.rs"),
        include_str!("../src/jobs.rs"),
        include_str!("../src/scheduler.rs"),
    ];

    for (idx, src) in sources.iter().enumerate() {
        let lower = src.to_lowercase();
        for forbidden in [
            concat!("don", "asi"),
            concat!("sum", "bangan"),
            concat!("berdon", "asi"),
            concat!("nominal ", "bebas"),
        ] {
            assert!(
                !lower.contains(forbidden),
                "forbidden anti-PUB word found in worker source #{idx}: {forbidden}"
            );
        }
    }
}
