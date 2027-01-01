//! Standard API error codes and response envelope (see `docs/03-api-contract.md` §1).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiErrorCode {
    ValidationError,
    Unauthenticated,
    InvalidWebhookSignature,
    Forbidden,
    TotpRequired,
    SelfVerificationForbidden,
    NotFound,
    IdempotencyConflict,
    InvalidStateTransition,
    AllocationExceedsQty,
    QuotaExceeded,
    AmountMismatch,
    PaymentUniqueCodeExhausted,
    RateLimited,
    InternalError,
}

impl ApiErrorCode {
    pub const fn http_status(self) -> u16 {
        match self {
            Self::ValidationError => 400,
            Self::Unauthenticated | Self::InvalidWebhookSignature => 401,
            Self::Forbidden | Self::TotpRequired | Self::SelfVerificationForbidden => 403,
            Self::NotFound => 404,
            Self::IdempotencyConflict
            | Self::InvalidStateTransition
            | Self::AllocationExceedsQty
            | Self::QuotaExceeded
            | Self::AmountMismatch => 409,
            Self::PaymentUniqueCodeExhausted => 422,
            Self::RateLimited => 429,
            Self::InternalError => 500,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct ApiErrorResponse {
    pub code: ApiErrorCode,
    pub message: String,
    #[serde(default)]
    pub errors: BTreeMap<String, Value>,
}

impl ApiErrorResponse {
    pub fn new(code: ApiErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            errors: BTreeMap::new(),
        }
    }

    pub fn with_field_error(mut self, field: impl Into<String>, detail: impl Into<String>) -> Self {
        self.errors
            .insert(field.into(), Value::String(detail.into()));
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_code_status_mapping_matches_contract() {
        assert_eq!(ApiErrorCode::ValidationError.http_status(), 400);
        assert_eq!(ApiErrorCode::InvalidWebhookSignature.http_status(), 401);
        assert_eq!(ApiErrorCode::TotpRequired.http_status(), 403);
        assert_eq!(ApiErrorCode::SelfVerificationForbidden.http_status(), 403);
        assert_eq!(ApiErrorCode::NotFound.http_status(), 404);
        assert_eq!(ApiErrorCode::QuotaExceeded.http_status(), 409);
        assert_eq!(ApiErrorCode::PaymentUniqueCodeExhausted.http_status(), 422);
        assert_eq!(ApiErrorCode::RateLimited.http_status(), 429);
    }

    #[test]
    fn error_response_serializes_expected_shape() {
        let resp = ApiErrorResponse::new(ApiErrorCode::QuotaExceeded, "Kuota penuh")
            .with_field_error("scheduled_at", "Penuh pada tanggal ini");
        let val = serde_json::to_value(&resp);
        assert_eq!(
            val.as_ref()
                .ok()
                .and_then(|v| v.get("code"))
                .and_then(Value::as_str),
            Some("QUOTA_EXCEEDED")
        );
    }
}
