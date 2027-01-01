//! Pure domain primitives, state machines, error codes, and WITA time helpers for AyoBantu (zero I/O).

pub mod enums;
pub mod error;
pub mod money;
pub mod time;

pub use enums::{
    DistributionStatus, MessageModerationStatus, OrderStatus, PaymentMethod, PaymentStatus,
    ProgramStatus, ProofStatus, RefundStatus, UserRole,
};
pub use error::{ApiErrorCode, ApiErrorResponse};
pub use money::Rupiah;
pub use time::{format_wita_datetime, to_wita, wita_date};
