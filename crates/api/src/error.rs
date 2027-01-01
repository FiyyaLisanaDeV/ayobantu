//! Standardized JSON API error responses matching `docs/03-api-contract.md` §1.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use ayobantu_domain::{ApiErrorCode, ApiErrorResponse};
use ayobantu_services::AuthError;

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
            AuthError::InvalidCsrf => {
                Self::new(ApiErrorCode::Forbidden, "Token keamanan CSRF tidak valid.")
            }
            AuthError::RateLimited => Self::new(
                ApiErrorCode::RateLimited,
                "Terlalu banyak percobaan masuk. Silakan coba lagi sebentar lagi.",
            ),
            AuthError::ProviderUnavailable(_) | AuthError::Database(_) | AuthError::Store(_) => {
                Self::new(
                    ApiErrorCode::InternalError,
                    "Layanan autentikasi sedang sibuk. Silakan coba kembali.",
                )
            }
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(self.body)).into_response()
    }
}
