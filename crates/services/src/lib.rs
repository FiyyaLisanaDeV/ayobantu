//! Core business modules shared by REST API, Web SSR, and Worker.

pub mod auth;
pub mod hospitals;

pub use auth::{
    ApiTokenSession, AuthConfig, AuthError, AuthService, AuthStore, AuthenticatedUser,
    GoogleClaims, GoogleLoginOutput, GoogleTokenVerifier, InMemoryAuthStore, JwksGoogleVerifier,
    MockGoogleVerifier, RedisAuthStore, TOTP_ISSUER, TOTP_KEY_LEN, TotpCipher, TotpSetupOutput,
    TotpVerifyOutput, UserProfile, UserStore, WEB_SESSION_COOKIE_NAME, WebSession, build_totp,
    generate_totp_secret, verify_totp_code,
};
pub use ayobantu_db::{
    CreateHospitalInput, CreateWardInput, Cursor, CursorPage, HospitalRecord, UpdateHospitalInput,
    UpdateWardInput, WardRecord,
};
pub use hospitals::{HospitalService, HospitalServiceError, HospitalStore, WardStore};
