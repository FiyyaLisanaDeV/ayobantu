//! Core business modules shared by REST API, Web SSR, and Worker.

pub mod auth;

pub use auth::{
    ApiTokenSession, AuthConfig, AuthError, AuthService, AuthStore, AuthenticatedUser,
    GoogleClaims, GoogleLoginOutput, GoogleTokenVerifier, InMemoryAuthStore, JwksGoogleVerifier,
    MockGoogleVerifier, RedisAuthStore, UserProfile, UserStore, WEB_SESSION_COOKIE_NAME,
    WebSession,
};
