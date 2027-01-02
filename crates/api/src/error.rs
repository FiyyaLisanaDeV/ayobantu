//! Standardized JSON API error responses matching `docs/03-api-contract.md` §1.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use ayobantu_domain::{ApiErrorCode, ApiErrorResponse};
use ayobantu_services::{
    AuthError, HomeServiceError, HospitalServiceError, OrderServiceError, PaymentServiceError,
    ProgramServiceError, WebhookServiceError,
};

#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub body: ApiErrorResponse,
}

impl ApiError {
    pub fn new(code: ApiErrorCode, message: impl Into<String>) -> Self {
        let status =
            StatusCode::from_u16(code.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        Self {
            status,
            body: ApiErrorResponse::new(code, message),
        }
    }
}

impl From<AuthError> for ApiError {
    fn from(err: AuthError) -> Self {
        match err {
            AuthError::InvalidGoogleToken(_) | AuthError::Unauthenticated => Self::new(
                ApiErrorCode::Unauthenticated,
                "Token autentikasi tidak valid atau sudah kedaluwarsa.",
            ),
            AuthError::AccountInactive => {
                Self::new(ApiErrorCode::Forbidden, "Akun Anda sedang tidak aktif.")
            }
            AuthError::Forbidden(msg) => Self::new(ApiErrorCode::Forbidden, msg),
            AuthError::InvalidCsrf => {
                Self::new(ApiErrorCode::Forbidden, "Token keamanan CSRF tidak valid.")
            }
            AuthError::TotpNotSetup => Self::new(
                ApiErrorCode::ValidationError,
                "Pengaturan 2FA TOTP belum dimulai. Silakan jalankan setup 2FA terlebih dahulu.",
            ),
            AuthError::InvalidTotpCode => Self::new(
                ApiErrorCode::ValidationError,
                "Kode 2FA TOTP 6 digit tidak valid atau sudah kedaluwarsa.",
            ),
            AuthError::RateLimited => Self::new(
                ApiErrorCode::RateLimited,
                "Terlalu banyak percobaan. Silakan coba lagi sebentar lagi.",
            ),
            AuthError::TotpNotConfigured
            | AuthError::InvalidTotpKey
            | AuthError::TotpCryptoError
            | AuthError::ProviderUnavailable(_)
            | AuthError::Database(_)
            | AuthError::Store(_) => Self::new(
                ApiErrorCode::InternalError,
                "Layanan autentikasi sedang sibuk. Silakan coba kembali.",
            ),
        }
    }
}

impl From<HospitalServiceError> for ApiError {
    fn from(err: HospitalServiceError) -> Self {
        match err {
            HospitalServiceError::Validation(msg) => Self::new(ApiErrorCode::ValidationError, msg),
            HospitalServiceError::NotFound(msg) => Self::new(ApiErrorCode::NotFound, msg),
            HospitalServiceError::Database(_) => Self::new(
                ApiErrorCode::InternalError,
                "Terjadi kesalahan saat memproses data rumah sakit atau bangsal.",
            ),
        }
    }
}

impl From<ProgramServiceError> for ApiError {
    fn from(err: ProgramServiceError) -> Self {
        match err {
            ProgramServiceError::Validation(msg) => Self::new(ApiErrorCode::ValidationError, msg),
            ProgramServiceError::NotFound(msg) => Self::new(ApiErrorCode::NotFound, msg),
            ProgramServiceError::Database(_) => Self::new(
                ApiErrorCode::InternalError,
                "Terjadi kesalahan saat memproses data program atau paket.",
            ),
        }
    }
}

impl From<HomeServiceError> for ApiError {
    fn from(err: HomeServiceError) -> Self {
        match err {
            HomeServiceError::Validation(msg) => Self::new(ApiErrorCode::ValidationError, msg),
            HomeServiceError::NotFound(msg) => Self::new(ApiErrorCode::NotFound, msg),
            HomeServiceError::Database(_) => Self::new(
                ApiErrorCode::InternalError,
                "Terjadi kesalahan saat memproses data beranda atau slide.",
            ),
        }
    }
}

impl From<OrderServiceError> for ApiError {
    fn from(err: OrderServiceError) -> Self {
        match err {
            OrderServiceError::Validation(msg) => Self::new(ApiErrorCode::ValidationError, msg),
            OrderServiceError::NotFound(msg) => Self::new(ApiErrorCode::NotFound, msg),
            OrderServiceError::IdempotencyConflict(msg) => {
                Self::new(ApiErrorCode::IdempotencyConflict, msg)
            }
            OrderServiceError::Database(_) => Self::new(
                ApiErrorCode::InternalError,
                "Terjadi kesalahan saat memproses pesanan.",
            ),
        }
    }
}

impl From<WebhookServiceError> for ApiError {
    fn from(err: WebhookServiceError) -> Self {
        match err {
            WebhookServiceError::InvalidSignature(msg) => {
                Self::new(ApiErrorCode::InvalidWebhookSignature, msg)
            }
            WebhookServiceError::Validation(msg) => Self::new(ApiErrorCode::ValidationError, msg),
            WebhookServiceError::AmountMismatch { expected, actual } => Self::new(
                ApiErrorCode::AmountMismatch,
                format!(
                    "Nominal pembayaran tidak cocok: diharapkan Rp{expected}, diterima Rp{actual}."
                ),
            ),
            WebhookServiceError::Database(_) | WebhookServiceError::RuntimeStore(_) => Self::new(
                ApiErrorCode::InternalError,
                "Terjadi kesalahan saat memproses webhook pembayaran QRIS.",
            ),
        }
    }
}

impl From<PaymentServiceError> for ApiError {
    fn from(err: PaymentServiceError) -> Self {
        match err {
            PaymentServiceError::Validation(msg) => Self::new(ApiErrorCode::ValidationError, msg),
            PaymentServiceError::NotFound(msg) => Self::new(ApiErrorCode::NotFound, msg),
            PaymentServiceError::InvalidStateTransition(msg) => {
                Self::new(ApiErrorCode::InvalidStateTransition, msg)
            }
            PaymentServiceError::UniqueCodeExhausted(msg) => {
                Self::new(ApiErrorCode::PaymentUniqueCodeExhausted, msg)
            }
            PaymentServiceError::Database(_)
            | PaymentServiceError::Gateway(_)
            | PaymentServiceError::RuntimeStore(_) => Self::new(
                ApiErrorCode::InternalError,
                "Terjadi kesalahan saat memproses pembayaran QRIS.",
            ),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(self.body)).into_response()
    }
}
