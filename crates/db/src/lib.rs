//! PostgreSQL persistence, SQLx migrations, locking repositories, and audit logs.

pub mod audit;
pub mod config;
pub mod hospitals;
pub mod orders;
pub mod pagination;
pub mod payments;
pub mod pool;
pub mod programs;
pub mod seed;
pub mod slides;
pub mod users;

pub use audit::{AuditLogRecord, AuditLogRepo, INSERT_AUDIT_LOG_SQL};
pub use config::{
    ConfigError, DEFAULT_DATABASE_MAX_CONNECTIONS, DEFAULT_REDIS_KEY_PREFIX, DbConfig, InfraConfig,
    RedisConfig,
};
pub use hospitals::{
    CreateHospitalInput, CreateWardInput, HospitalRecord, HospitalRepo, UpdateHospitalInput,
    UpdateWardInput, WardRecord, WardRepo,
};
pub use orders::{
    CreateOrderOutcome, CreateOrderParams, OrderItemRecord, OrderRecord, OrderRepo, OrderWithItems,
    generate_order_code, order_matches_params,
};
pub use pagination::{Cursor, CursorPage, DEFAULT_PAGE_LIMIT, MAX_PAGE_LIMIT, clamp_limit};
pub use payments::{
    CreatePaymentInput, ExpiredPaymentOutcome, InsertPendingPaymentOutcome, PaymentEventRecord,
    PaymentRecord, PaymentRepo, UQ_PAYMENTS_PENDING_AMOUNT, WebhookMatchKey, WebhookProcessOutcome,
    WebhookProcessRequest,
};
pub use pool::{
    DbError, DbPools, check_pg_health, check_redis_health, create_pg_pool_lazy, create_redis_pool,
    prefixed_key,
};
pub use programs::{
    CreatePackageInput, CreateProgramInput, PackageRecord, PackageRepo, ProgramRecord, ProgramRepo,
    UpdatePackageInput, UpdateProgramInput,
};
pub use seed::{DEV_SEED_SQL, run_migrations, seed_dev_data};
pub use slides::{
    CreateStorySlideInput, PublicStatsRecord, StatsRepo, StorySlideRecord, StorySlideRepo,
    UpdateStorySlideInput,
};
pub use users::{UserRecord, UserRepo};
