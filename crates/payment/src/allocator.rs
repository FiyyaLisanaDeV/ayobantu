//! Additive unique-code (`+Rp1–999`) payment allocator with 24-hour cooldown and
//! bounded retry on PostgreSQL `23505` (`uq_payments_pending_amount`) collisions.
//!
//! Reference: `docs/adr/ADR-002-qris-own-gateway-unique-code.md` &
//! `.agents/skills/qris-payment-integrity/SKILL.md` §2.

use async_trait::async_trait;
use ayobantu_db::{CreatePaymentInput, InsertPendingPaymentOutcome, PaymentRecord, PaymentRepo};
use ayobantu_domain::Rupiah;
use chrono::{DateTime, Duration, Utc};
use rand::RngCore;
use rand::rngs::OsRng;
use uuid::Uuid;

use crate::emvco::{
    DEFAULT_UNIQUE_CODE_MAX, DEFAULT_UNIQUE_CODE_MIN, QRIS_MAX_AMOUNT_IDR, QRIS_MIN_AMOUNT_IDR,
    UniqueCodeStrategy, allocate_unique_code_in_memory,
};
use crate::error::PaymentError;
use crate::gateway::{CreateChargeRequest, PaymentGateway};

/// Cooldown default 24 jam agar nominal+kode unik yang sama tidak dipakai ulang terlalu cepat.
pub const DEFAULT_COOLDOWN_HOURS: i64 = 24;

/// Batas maksimum percobaan ulang saat terjadi collision `23505` (`uq_payments_pending_amount`).
pub const DEFAULT_MAX_COLLISION_RETRIES: usize = 10;

/// Konfigurasi alokator kode unik QRIS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UniqueCodeAllocatorConfig {
    pub strategy: UniqueCodeStrategy,
    pub cooldown_hours: i64,
    pub max_collision_retries: usize,
}

impl Default for UniqueCodeAllocatorConfig {
    fn default() -> Self {
        Self {
            strategy: UniqueCodeStrategy::ayobantu_default(),
            cooldown_hours: DEFAULT_COOLDOWN_HOURS,
            max_collision_retries: DEFAULT_MAX_COLLISION_RETRIES,
        }
    }
}

impl UniqueCodeAllocatorConfig {
    /// Membangun konfigurasi dari variabel lingkungan standar (`.env.example`):
    /// `QRIS_UNIQUE_CODE_ENABLED`, `QRIS_UNIQUE_CODE_MODE`, `QRIS_UNIQUE_CODE_MIN`, `QRIS_UNIQUE_CODE_MAX`.
    pub fn from_env() -> Result<Self, PaymentError> {
        let enabled = std::env::var("QRIS_UNIQUE_CODE_ENABLED")
            .map(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "false" | "0" | "no"))
            .unwrap_or(true);
        let mode = std::env::var("QRIS_UNIQUE_CODE_MODE").unwrap_or_else(|_| "add".into());
        let min = parse_env_i64("QRIS_UNIQUE_CODE_MIN", DEFAULT_UNIQUE_CODE_MIN)?;
        let max = parse_env_i64("QRIS_UNIQUE_CODE_MAX", DEFAULT_UNIQUE_CODE_MAX)?;

        let strategy = UniqueCodeStrategy::from_config(enabled, &mode, min, max)?;
        Ok(Self {
            strategy,
            cooldown_hours: DEFAULT_COOLDOWN_HOURS,
            max_collision_retries: DEFAULT_MAX_COLLISION_RETRIES,
        })
    }

    /// Memvalidasi parameter konfigurasi alokator.
    pub fn validate(self) -> Result<(), PaymentError> {
        self.strategy.validate()?;
        if self.cooldown_hours < 0 {
            return Err(PaymentError::Config(
                "cooldown_hours tidak boleh negatif".into(),
            ));
        }
        if self.max_collision_retries == 0 {
            return Err(PaymentError::Config(
                "max_collision_retries minimal 1".into(),
            ));
        }
        Ok(())
    }
}

fn parse_env_i64(key: &str, default_value: i64) -> Result<i64, PaymentError> {
    match std::env::var(key) {
        Ok(raw) if !raw.trim().is_empty() => raw.trim().parse::<i64>().map_err(|_| {
            PaymentError::Config(format!(
                "Variabel lingkungan {key} bukan angka valid: '{raw}'"
            ))
        }),
        _ => Ok(default_value),
    }
}

/// Parameter pembuatan pembayaran baru yang membutuhkan alokasi kode unik.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllocatePaymentParams {
    pub order_id: Uuid,
    pub order_code: String,
    pub order_total: Rupiah,
    pub mdr_fee: Rupiah,
    pub expired_at: DateTime<Utc>,
    pub now: DateTime<Utc>,
}

/// Abstraksi penyimpanan untuk query nominal terblokir (aktif + cooldown 24 jam) dan insert `PENDING`.
///
/// Diimplementasikan untuk [`PaymentRepo`] di produksi, dan dapat di-mock deterministik pada unit test.
#[async_trait]
pub trait PaymentAllocationStore: Send + Sync {
    async fn list_blocked_amounts(
        &self,
        min_amount: i64,
        max_amount: i64,
        cooldown_since: DateTime<Utc>,
    ) -> Result<Vec<i64>, PaymentError>;

    async fn try_insert_pending_payment(
        &self,
        input: &CreatePaymentInput,
    ) -> Result<InsertPendingPaymentOutcome, PaymentError>;
}

#[async_trait]
impl PaymentAllocationStore for PaymentRepo {
    async fn list_blocked_amounts(
        &self,
        min_amount: i64,
        max_amount: i64,
        cooldown_since: DateTime<Utc>,
    ) -> Result<Vec<i64>, PaymentError> {
        let blocked =
            PaymentRepo::list_blocked_amounts(self, min_amount, max_amount, cooldown_since).await?;
        Ok(blocked)
    }

    async fn try_insert_pending_payment(
        &self,
        input: &CreatePaymentInput,
    ) -> Result<InsertPendingPaymentOutcome, PaymentError> {
        let outcome = PaymentRepo::insert_pending_payment(self, input).await?;
        Ok(outcome)
    }
}

/// Alokator kode unik QRIS dengan cooldown 24 jam & retry collision `23505` (maks 10×).
#[derive(Debug, Clone)]
pub struct UniqueCodeAllocator<S> {
    store: S,
    config: UniqueCodeAllocatorConfig,
}

impl<S: PaymentAllocationStore> UniqueCodeAllocator<S> {
    pub fn new(store: S, config: UniqueCodeAllocatorConfig) -> Result<Self, PaymentError> {
        config.validate()?;
        Ok(Self { store, config })
    }

    pub const fn config(&self) -> UniqueCodeAllocatorConfig {
        self.config
    }

    /// Mengalokasikan `unique_code` bebas bentrok, membuat QRIS dinamis melalui [`PaymentGateway`],
    /// dan menyimpannya ke tabel `payments` dengan retry collision `23505` maksimal
    /// `config.max_collision_retries` kali (default 10×).
    ///
    /// Bila seluruh slot terpakai atau collision berulang melampaui batas retry, mengembalikan
    /// [`PaymentError::UniqueCodeExhausted`] (`ApiErrorCode::PaymentUniqueCodeExhausted`, HTTP 422).
    pub async fn allocate_and_create_payment(
        &self,
        gateway: &dyn PaymentGateway,
        params: AllocatePaymentParams,
    ) -> Result<PaymentRecord, PaymentError> {
        let base_amount = params.order_total.value();
        if !(QRIS_MIN_AMOUNT_IDR..=QRIS_MAX_AMOUNT_IDR).contains(&base_amount) {
            return Err(PaymentError::Validation(format!(
                "Nominal pesanan Rp{base_amount} di luar batas QRIS BI (Rp{QRIS_MIN_AMOUNT_IDR} - Rp{QRIS_MAX_AMOUNT_IDR})"
            )));
        }
        if params.mdr_fee.value() < 0 {
            return Err(PaymentError::Validation(
                "Biaya MDR tidak boleh bernilai negatif".into(),
            ));
        }

        let (min_amount, max_amount) = amount_window(base_amount, self.config.strategy)?;
        let cooldown_since = params.now - Duration::hours(self.config.cooldown_hours);
        let mut local_collisions: Vec<i64> = Vec::new();

        for _attempt in 0..self.config.max_collision_retries {
            let mut blocked = self
                .store
                .list_blocked_amounts(min_amount, max_amount, cooldown_since)
                .await?;
            blocked.extend_from_slice(&local_collisions);

            let entropy = OsRng.next_u64();
            let allocation = allocate_unique_code_in_memory(
                base_amount,
                self.config.strategy,
                &blocked,
                entropy,
            )?;

            let unique_code_i32 = i32::try_from(allocation.unique_code).map_err(|_| {
                PaymentError::Validation("Nilai kode unik di luar rentang integer".into())
            })?;

            let charge = gateway
                .create_charge(CreateChargeRequest {
                    order_code: params.order_code.clone(),
                    amount: Rupiah(allocation.payable_amount),
                    expired_at: params.expired_at,
                })
                .await?;

            let input = CreatePaymentInput {
                order_id: params.order_id,
                gateway_ref: charge.gateway_ref,
                method: "QRIS".into(),
                unique_code: unique_code_i32,
                amount: allocation.payable_amount,
                mdr_fee: params.mdr_fee.value(),
                qr_string: Some(charge.qr_string),
                expired_at: params.expired_at,
            };

            match self.store.try_insert_pending_payment(&input).await? {
                InsertPendingPaymentOutcome::Inserted(record) => return Ok(*record),
                InsertPendingPaymentOutcome::AmountCollision => {
                    local_collisions.push(allocation.payable_amount);
                }
            }
        }

        Err(PaymentError::UniqueCodeExhausted(format!(
            "Gagal mengalokasikan nominal pembayaran unik setelah {} percobaan akibat bentrok bersamaan",
            self.config.max_collision_retries
        )))
    }
}

fn amount_window(
    base_amount: i64,
    strategy: UniqueCodeStrategy,
) -> Result<(i64, i64), PaymentError> {
    match strategy {
        UniqueCodeStrategy::Add { min, max } => {
            let low = base_amount.checked_add(min).ok_or_else(|| {
                PaymentError::Validation("Perhitungan batas bawah nominal meluap".into())
            })?;
            if low > QRIS_MAX_AMOUNT_IDR {
                return Err(PaymentError::Validation(format!(
                    "Nominal tagihan ditambah kode unik minimum (Rp{low}) melebihi batas QRIS BI Rp{QRIS_MAX_AMOUNT_IDR}"
                )));
            }
            let high = base_amount.saturating_add(max).min(QRIS_MAX_AMOUNT_IDR);
            Ok((low, high))
        }
        UniqueCodeStrategy::Subtract { min, max } => {
            let low = base_amount.saturating_sub(max).max(QRIS_MIN_AMOUNT_IDR);
            let high = base_amount.saturating_sub(min).max(QRIS_MIN_AMOUNT_IDR);
            Ok((low.min(base_amount), high.max(base_amount)))
        }
        UniqueCodeStrategy::Disabled => Ok((base_amount, base_amount)),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use ayobantu_domain::ApiErrorCode;

    use super::*;
    use crate::emvco::parse_and_validate_qris;
    use crate::gateway::MockQrisGateway;

    #[derive(Debug, Clone)]
    struct StoredRow {
        record: PaymentRecord,
    }

    #[derive(Debug, Clone)]
    struct InMemoryAllocationStore {
        rows: Arc<Mutex<Vec<StoredRow>>>,
        forced_collisions_remaining: Arc<AtomicUsize>,
        insert_attempts: Arc<AtomicUsize>,
    }

    impl InMemoryAllocationStore {
        fn new(forced_collisions: usize) -> Self {
            Self {
                rows: Arc::new(Mutex::new(Vec::new())),
                forced_collisions_remaining: Arc::new(AtomicUsize::new(forced_collisions)),
                insert_attempts: Arc::new(AtomicUsize::new(0)),
            }
        }

        fn seed_row(&self, amount: i64, status: &str, created_at: DateTime<Utc>) {
            let mut guard = self
                .rows
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.push(StoredRow {
                record: PaymentRecord {
                    id: Uuid::new_v4(),
                    order_id: Uuid::new_v4(),
                    gateway_ref: format!("SEED-{}", Uuid::new_v4().simple()),
                    method: "QRIS".into(),
                    unique_code: 1,
                    amount,
                    mdr_fee: 0,
                    qr_string: None,
                    status: status.into(),
                    confirmation_source: None,
                    customer_reported_paid_at: None,
                    rrn: None,
                    expired_at: created_at + Duration::minutes(15),
                    paid_at: None,
                    created_at,
                    updated_at: created_at,
                },
            });
        }

        fn attempts(&self) -> usize {
            self.insert_attempts.load(Ordering::SeqCst)
        }
    }

    #[async_trait]
    impl PaymentAllocationStore for InMemoryAllocationStore {
        async fn list_blocked_amounts(
            &self,
            min_amount: i64,
            max_amount: i64,
            cooldown_since: DateTime<Utc>,
        ) -> Result<Vec<i64>, PaymentError> {
            let guard = self
                .rows
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let mut blocked: Vec<i64> = guard
                .iter()
                .filter(|r| {
                    r.record.amount >= min_amount
                        && r.record.amount <= max_amount
                        && (r.record.status == "PENDING" || r.record.created_at >= cooldown_since)
                })
                .map(|r| r.record.amount)
                .collect();
            blocked.sort_unstable();
            blocked.dedup();
            Ok(blocked)
        }

        async fn try_insert_pending_payment(
            &self,
            input: &CreatePaymentInput,
        ) -> Result<InsertPendingPaymentOutcome, PaymentError> {
            self.insert_attempts.fetch_add(1, Ordering::SeqCst);

            let prev_forced = self.forced_collisions_remaining.load(Ordering::SeqCst);
            if prev_forced > 0
                && self
                    .forced_collisions_remaining
                    .compare_exchange(
                        prev_forced,
                        prev_forced - 1,
                        Ordering::SeqCst,
                        Ordering::SeqCst,
                    )
                    .is_ok()
            {
                return Ok(InsertPendingPaymentOutcome::AmountCollision);
            }

            let mut guard = self
                .rows
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());

            // Enforce partial unique index `uq_payments_pending_amount` (`WHERE status = 'PENDING'`).
            let collides = guard
                .iter()
                .any(|r| r.record.status == "PENDING" && r.record.amount == input.amount);
            if collides {
                return Ok(InsertPendingPaymentOutcome::AmountCollision);
            }

            let now = Utc::now();
            let rec = PaymentRecord {
                id: Uuid::new_v4(),
                order_id: input.order_id,
                gateway_ref: input.gateway_ref.clone(),
                method: input.method.clone(),
                unique_code: input.unique_code,
                amount: input.amount,
                mdr_fee: input.mdr_fee,
                qr_string: input.qr_string.clone(),
                status: "PENDING".into(),
                confirmation_source: None,
                customer_reported_paid_at: None,
                rrn: None,
                expired_at: input.expired_at,
                paid_at: None,
                created_at: now,
                updated_at: now,
            };
            guard.push(StoredRow {
                record: rec.clone(),
            });
            Ok(InsertPendingPaymentOutcome::Inserted(Box::new(rec)))
        }
    }

    #[tokio::test]
    async fn two_identical_orders_receive_distinct_additive_unique_codes() {
        let store = InMemoryAllocationStore::new(0);
        let allocator = UniqueCodeAllocator::new(store, UniqueCodeAllocatorConfig::default())
            .unwrap_or_else(|e| panic!("allocator init: {e}"));
        let gateway = MockQrisGateway::new("test-secret");
        let now = Utc::now();

        let p1 = allocator
            .allocate_and_create_payment(
                &gateway,
                AllocatePaymentParams {
                    order_id: Uuid::new_v4(),
                    order_code: "AB-270101-ORD001".into(),
                    order_total: Rupiah(60_000),
                    mdr_fee: Rupiah(420),
                    expired_at: now + Duration::minutes(15),
                    now,
                },
            )
            .await
            .unwrap_or_else(|e| panic!("payment 1: {e}"));

        let p2 = allocator
            .allocate_and_create_payment(
                &gateway,
                AllocatePaymentParams {
                    order_id: Uuid::new_v4(),
                    order_code: "AB-270101-ORD002".into(),
                    order_total: Rupiah(60_000),
                    mdr_fee: Rupiah(420),
                    expired_at: now + Duration::minutes(15),
                    now,
                },
            )
            .await
            .unwrap_or_else(|e| panic!("payment 2: {e}"));

        assert_ne!(p1.amount, p2.amount);
        assert_ne!(p1.unique_code, p2.unique_code);
        assert!((60_001..=60_999).contains(&p1.amount));
        assert!((60_001..=60_999).contains(&p2.amount));
        assert_eq!(p1.amount, 60_000 + i64::from(p1.unique_code));
        assert_eq!(p2.amount, 60_000 + i64::from(p2.unique_code));

        // Verify QR payload embeds the exact additive payable_amount.
        let qr1 = p1
            .qr_string
            .as_deref()
            .unwrap_or_else(|| panic!("qr_string must be populated"));
        let parsed1 =
            parse_and_validate_qris(qr1).unwrap_or_else(|e| panic!("valid dynamic QRIS: {e}"));
        assert_eq!(
            parsed1.existing_amount.as_deref(),
            Some(p1.amount.to_string().as_str())
        );
    }

    #[tokio::test]
    async fn enforces_24_hour_cooldown_for_recently_used_amounts() {
        let store = InMemoryAllocationStore::new(0);
        let now = Utc::now();
        // Slot 60_001 used 2 hours ago (EXPIRED, still within 24h cooldown -> blocked).
        store.seed_row(60_001, "EXPIRED", now - Duration::hours(2));
        // Slot 60_002 used 25 hours ago (EXPIRED, past 24h cooldown -> reusable!).
        store.seed_row(60_002, "EXPIRED", now - Duration::hours(25));

        let config = UniqueCodeAllocatorConfig {
            strategy: UniqueCodeStrategy::Add { min: 1, max: 2 },
            cooldown_hours: 24,
            max_collision_retries: 10,
        };
        let allocator = UniqueCodeAllocator::new(store, config)
            .unwrap_or_else(|e| panic!("allocator init: {e}"));
        let gateway = MockQrisGateway::new("test-secret");

        let payment = allocator
            .allocate_and_create_payment(
                &gateway,
                AllocatePaymentParams {
                    order_id: Uuid::new_v4(),
                    order_code: "AB-270101-COOL01".into(),
                    order_total: Rupiah(60_000),
                    mdr_fee: Rupiah(0),
                    expired_at: now + Duration::minutes(15),
                    now,
                },
            )
            .await
            .unwrap_or_else(|e| panic!("should pick expired slot past 24h cooldown: {e}"));

        assert_eq!(payment.unique_code, 2);
        assert_eq!(payment.amount, 60_002);
    }

    #[tokio::test]
    async fn retries_on_23505_collision_and_succeeds_within_10_attempts() {
        let store = InMemoryAllocationStore::new(3);
        let allocator =
            UniqueCodeAllocator::new(store.clone(), UniqueCodeAllocatorConfig::default())
                .unwrap_or_else(|e| panic!("allocator init: {e}"));
        let gateway = MockQrisGateway::new("test-secret");
        let now = Utc::now();

        let payment = allocator
            .allocate_and_create_payment(
                &gateway,
                AllocatePaymentParams {
                    order_id: Uuid::new_v4(),
                    order_code: "AB-270101-RTRY01".into(),
                    order_total: Rupiah(30_000),
                    mdr_fee: Rupiah(0),
                    expired_at: now + Duration::minutes(15),
                    now,
                },
            )
            .await
            .unwrap_or_else(|e| panic!("should succeed on 4th attempt after 3 collisions: {e}"));

        assert_eq!(store.attempts(), 4);
        assert!((30_001..=30_999).contains(&payment.amount));
    }

    #[tokio::test]
    async fn returns_payment_unique_code_exhausted_after_10_consecutive_collisions() {
        let store = InMemoryAllocationStore::new(20);
        let allocator =
            UniqueCodeAllocator::new(store.clone(), UniqueCodeAllocatorConfig::default())
                .unwrap_or_else(|e| panic!("allocator init: {e}"));
        let gateway = MockQrisGateway::new("test-secret");
        let now = Utc::now();

        let err = allocator
            .allocate_and_create_payment(
                &gateway,
                AllocatePaymentParams {
                    order_id: Uuid::new_v4(),
                    order_code: "AB-270101-EXH001".into(),
                    order_total: Rupiah(30_000),
                    mdr_fee: Rupiah(0),
                    expired_at: now + Duration::minutes(15),
                    now,
                },
            )
            .await;

        assert_eq!(store.attempts(), DEFAULT_MAX_COLLISION_RETRIES);
        let Err(payment_err) = err else {
            panic!("must return UniqueCodeExhausted after 10 collisions");
        };
        assert!(matches!(payment_err, PaymentError::UniqueCodeExhausted(_)));
        assert_eq!(
            payment_err.api_error_code(),
            ApiErrorCode::PaymentUniqueCodeExhausted
        );
        assert_eq!(payment_err.api_error_code().http_status(), 422);
    }

    #[tokio::test]
    async fn rejects_order_total_that_cannot_fit_unique_code_under_bi_10m_cap() {
        let store = InMemoryAllocationStore::new(0);
        let allocator = UniqueCodeAllocator::new(store, UniqueCodeAllocatorConfig::default())
            .unwrap_or_else(|e| panic!("allocator init: {e}"));
        let gateway = MockQrisGateway::new("test-secret");
        let now = Utc::now();

        let res = allocator
            .allocate_and_create_payment(
                &gateway,
                AllocatePaymentParams {
                    order_id: Uuid::new_v4(),
                    order_code: "AB-270101-CAP001".into(),
                    order_total: Rupiah(10_000_000),
                    mdr_fee: Rupiah(0),
                    expired_at: now + Duration::minutes(15),
                    now,
                },
            )
            .await;

        assert!(matches!(res, Err(PaymentError::Validation(_))));
    }
}
