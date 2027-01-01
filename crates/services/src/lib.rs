//! Core business modules shared by REST API, Web SSR, and Worker.

pub mod auth;
pub mod home;
pub mod hospitals;
pub mod programs;

pub use auth::{
    ApiTokenSession, AuthConfig, AuthError, AuthService, AuthStore, AuthenticatedUser,
    GoogleClaims, GoogleLoginOutput, GoogleTokenVerifier, InMemoryAuthStore, JwksGoogleVerifier,
    MockGoogleVerifier, RedisAuthStore, TOTP_ISSUER, TOTP_KEY_LEN, TotpCipher, TotpSetupOutput,
    TotpVerifyOutput, UserProfile, UserStore, WEB_SESSION_COOKIE_NAME, WebSession, build_totp,
    generate_totp_secret, verify_totp_code,
};
pub use ayobantu_db::{
    CreateHospitalInput, CreatePackageInput, CreateProgramInput, CreateStorySlideInput,
    CreateWardInput, Cursor, CursorPage, HospitalRecord, PackageRecord, ProgramRecord,
    PublicStatsRecord, StorySlideRecord, UpdateHospitalInput, UpdatePackageInput,
    UpdateProgramInput, UpdateStorySlideInput, UpdateWardInput, WardRecord,
};
pub use home::{HomeService, HomeServiceError, StatsStore, StorySlideStore};
pub use hospitals::{HospitalService, HospitalServiceError, HospitalStore, WardStore};
pub use programs::{
    PackageStore, ProgramService, ProgramServiceError, ProgramStore, PublicProgramDetail,
};
