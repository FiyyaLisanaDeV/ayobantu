//! Core business modules shared by REST API, Web SSR, and Worker.

pub mod auth;
pub mod home;
pub mod hospitals;
pub mod orders;
pub mod payments;
pub mod programs;
pub mod webhooks;

pub use auth::{
    ApiTokenSession, AuthConfig, AuthError, AuthService, AuthStore, AuthenticatedUser,
    GoogleClaims, GoogleLoginOutput, GoogleTokenVerifier, InMemoryAuthStore, JwksGoogleVerifier,
    MockGoogleVerifier, RedisAuthStore, TOTP_ISSUER, TOTP_KEY_LEN, TotpCipher, TotpSetupOutput,
    TotpVerifyOutput, UserProfile, UserStore, WEB_SESSION_COOKIE_NAME, WebSession, build_totp,
    generate_totp_secret, verify_totp_code,
};
pub use ayobantu_db::{
    CreateHospitalInput, CreateOrderOutcome, CreateOrderParams, CreatePackageInput,
    CreateProgramInput, CreateStorySlideInput, CreateWardInput, Cursor, CursorPage, HospitalRecord,
    OrderItemRecord, OrderRecord, OrderWithItems, PackageRecord, PaymentRecord, ProgramRecord,
    PublicStatsRecord, StorySlideRecord, UpdateHospitalInput, UpdatePackageInput,
    UpdateProgramInput, UpdateStorySlideInput, UpdateWardInput, WardRecord, WebhookMatchKey,
    WebhookProcessOutcome, WebhookProcessRequest,
};
pub use home::{HomeService, HomeServiceError, StatsStore, StorySlideStore};
pub use hospitals::{HospitalService, HospitalServiceError, HospitalStore, WardStore};
pub use orders::{
    CreateOrderInput, MAX_IDEMPOTENCY_KEY_LEN, MAX_ORDER_QTY, MAX_RECIPIENT_MESSAGE_CHARS,
    OrderService, OrderServiceError, OrderStore,
};
pub use payments::{
    CreatePaymentOutput, CustomerPaymentStore, DEFAULT_PAYMENT_EXPIRY_MINUTES,
    InMemoryPaymentEventSubscriber, PaymentEventStream, PaymentEventSubscriber,
    PaymentEventsSubscription, PaymentService, PaymentServiceError, PaymentStatusOutput,
    PgCustomerPaymentStore, RedisPaymentEventSubscriber,
};
pub use programs::{
    PackageStore, ProgramService, ProgramServiceError, ProgramStore, PublicProgramDetail,
};
pub use webhooks::{
    InMemoryAuditEntry, InMemoryPaymentEntry, InMemoryPaymentEventEntry,
    InMemoryWebhookRuntimeStore, InMemoryWebhookStore, PaymentPaidEvent,
    RELAY_HEARTBEAT_KEY_SUFFIX, RELAY_HEARTBEAT_TTL_SECS, RedisWebhookRuntimeStore,
    RelayHeartbeatInput, RelayHeartbeatRecord, WebhookHandleOutcome, WebhookRuntimeStore,
    WebhookService, WebhookServiceError, WebhookStore, payment_paid_channel,
};
