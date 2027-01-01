//! Error types for `crates/payment` with deterministic mapping to `ApiErrorCode`.

use ayobantu_db::DbError;
use ayobantu_domain::ApiErrorCode;
use thiserror::Error;

/// Unified error type returned by EMVCo QRIS, HMAC verification, gateway, and unique-code allocator.
#[derive(Debug, Error)]
pub enum PaymentError {
    #[error("validation error: {0}")]
    Validation(String),

    #[error("invalid webhook signature: {0}")]
    InvalidWebhookSignature(String),

    #[error("unique payment code exhausted: {0}")]
    UniqueCodeExhausted(String),

    #[error("payment amount mismatch: expected Rp{expected}, got Rp{actual}")]
    AmountMismatch { expected: i64, actual: i64 },

    #[error("payment not found: {0}")]
    NotFound(String),

    #[error("payment configuration error: {0}")]
    Config(String),

    #[error("payment gateway error: {0}")]
    Gateway(String),

    #[error("database error: {0}")]
    Database(#[from] DbError),
}

impl PaymentError {
    /// Maps a payment error to the standard public API error code contract.
    pub const fn api_error_code(&self) -> ApiErrorCode {
        match self {
            Self::Validation(_) => ApiErrorCode::ValidationError,
            Self::InvalidWebhookSignature(_) => ApiErrorCode::InvalidWebhookSignature,
            Self::UniqueCodeExhausted(_) => ApiErrorCode::PaymentUniqueCodeExhausted,
            Self::AmountMismatch { .. } => ApiErrorCode::AmountMismatch,
            Self::NotFound(_) => ApiErrorCode::NotFound,
            Self::Config(_) | Self::Gateway(_) | Self::Database(_) => ApiErrorCode::InternalError,
        }
    }
}
