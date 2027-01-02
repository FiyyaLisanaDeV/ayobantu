//! Web SSR 2FA TOTP setup & verification pages and HTMX handlers for Manager/Admin (`/auth/2fa`).

use askama::Template;
use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use ayobantu_domain::UserRole;
use ayobantu_services::WebSession;
use serde::Deserialize;

use crate::WebState;
use crate::csrf::{CSRF_HEADER_NAME, extract_session_cookie};

#[derive(Debug, Deserialize)]
pub struct TotpVerifyForm {
    pub code: String,
}

/// Resolves an authenticated Web session for a `manager` or `admin` that has completed 2FA.
/// Intended for reuse by Dashboard Manager (`T3.6`+) and Dashboard Admin (`T5.4`+) routes.
pub async fn require_web_2fa_session(
    state: &WebState,
    headers: &HeaderMap,
) -> Result<WebSession, Response> {
    let session = resolve_manager_or_admin_session(state, headers).await?;
    let user = state
        .auth
        .find_active_user(session.user_id)
        .await
        .map_err(|_| (StatusCode::UNAUTHORIZED, "Sesi web tidak valid.").into_response())?;

    if user.totp_enabled_at.is_none() || !session.totp_verified {
        return Err((
            StatusCode::FORBIDDEN,
            Html(render_totp_page(
                &session.csrf_token,
                None,
                Some("Verifikasi 2FA TOTP wajib diselesaikan sebelum mengakses dashboard."),
                false,
                user.totp_enabled_at.is_some(),
            )),
        )
            .into_response());
    }

    Ok(session)
}

async fn resolve_manager_or_admin_session(
    state: &WebState,
    headers: &HeaderMap,
) -> Result<WebSession, Response> {
    let Some(session_id) = extract_session_cookie(headers) else {
        return Err((StatusCode::UNAUTHORIZED, "Silakan masuk terlebih dahulu.").into_response());
    };

    let session = state
        .auth
        .get_web_session(&session_id)
        .await
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Gagal memuat sesi web.").into_response())?
        .ok_or_else(|| (StatusCode::UNAUTHORIZED, "Sesi web sudah kedaluwarsa.").into_response())?;

    if !matches!(session.role, UserRole::Manager | UserRole::Admin) {
        return Err((
            StatusCode::FORBIDDEN,
            "Halaman 2FA TOTP hanya berlaku untuk Manajer dan Admin.",
        )
            .into_response());
    }

    Ok(session)
}

/// `GET /auth/2fa` — Renders the Manager/Admin 2FA TOTP setup or verification page.
pub async fn totp_page(State(state): State<WebState>, headers: HeaderMap) -> Response {
    let session = match resolve_manager_or_admin_session(&state, &headers).await {
        Ok(s) => s,
        Err(resp) => return resp,
    };

    let user = match state.auth.find_active_user(session.user_id).await {
        Ok(u) => u,
        Err(_) => return (StatusCode::UNAUTHORIZED, "Akun tidak aktif.").into_response(),
    };

    let html = render_totp_page(
        &session.csrf_token,
        None,
        None,
        session.totp_verified && user.totp_enabled_at.is_some(),
        user.totp_enabled_at.is_some(),
    );
    (StatusCode::OK, Html(html)).into_response()
}

/// `POST /auth/2fa/setup` — Generates an AES-256-GCM encrypted TOTP secret and renders the
/// Base32 key + `otpauth://` URI so the Manager/Admin can scan it into an authenticator app.
pub async fn totp_setup_post(State(state): State<WebState>, headers: HeaderMap) -> Response {
    let session = match resolve_manager_or_admin_session(&state, &headers).await {
        Ok(s) => s,
        Err(resp) => return resp,
    };

    match state.auth.setup_totp(session.user_id).await {
        Ok(setup) => {
            let html = render_totp_page(
                &session.csrf_token,
                Some((&setup.secret_base32, &setup.otpauth_uri)),
                None,
                false,
                false,
            );
            (StatusCode::OK, Html(html)).into_response()
        }
        Err(err) => {
            let html = render_totp_page(
                &session.csrf_token,
                None,
                Some(&format!("Gagal memulai pengaturan 2FA: {err}")),
                false,
                false,
            );
            (StatusCode::INTERNAL_SERVER_ERROR, Html(html)).into_response()
        }
    }
}

/// `POST /auth/2fa/verify` — Verifies the 6-digit TOTP code and marks the active Web session verified.
pub async fn totp_verify_post(
    State(state): State<WebState>,
    headers: HeaderMap,
    Form(form): Form<TotpVerifyForm>,
) -> Response {
    let session = match resolve_manager_or_admin_session(&state, &headers).await {
        Ok(s) => s,
        Err(resp) => return resp,
    };

    match state
        .auth
        .verify_totp_for_web_session(&session.session_id, session.user_id, &form.code)
        .await
    {
        Ok(_) => {
            let html = render_totp_page(&session.csrf_token, None, None, true, true);
            (StatusCode::OK, Html(html)).into_response()
        }
        Err(_) => {
            let html = render_totp_page(
                &session.csrf_token,
                None,
                Some("Kode 2FA TOTP 6 digit tidak valid atau sudah kedaluwarsa."),
                false,
                false,
            );
            (StatusCode::BAD_REQUEST, Html(html)).into_response()
        }
    }
}

#[derive(Template)]
#[template(path = "totp.html")]
struct TotpTemplate<'a> {
    csrf_header_name: &'static str,
    csrf_token: &'a str,
    setup_secret: Option<&'a str>,
    setup_uri: Option<&'a str>,
    error_message: Option<&'a str>,
    verified: bool,
    totp_enabled: bool,
}

fn render_totp_page(
    csrf_token: &str,
    setup: Option<(&str, &str)>,
    error_message: Option<&str>,
    verified: bool,
    totp_enabled: bool,
) -> String {
    let (setup_secret, setup_uri) = match setup {
        Some((secret, uri)) => (Some(secret), Some(uri)),
        None => (None, None),
    };
    let template = TotpTemplate {
        csrf_header_name: CSRF_HEADER_NAME,
        csrf_token,
        setup_secret,
        setup_uri,
        error_message,
        verified,
        totp_enabled,
    };
    template
        .render()
        .unwrap_or_else(|_| "Gagal merender halaman verifikasi 2FA TOTP.".to_string())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use async_trait::async_trait;
    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use ayobantu_db::UserRecord;
    use ayobantu_domain::UserRole;
    use ayobantu_services::{
        AuthConfig, AuthError, AuthService, InMemoryAuthStore, MockGoogleVerifier, TOTP_KEY_LEN,
        TotpCipher, UserStore, WEB_SESSION_COOKIE_NAME, build_totp,
    };
    use chrono::{DateTime, Utc};
    use tokio::sync::RwLock;
    use tower::ServiceExt;
    use uuid::Uuid;

    use crate::csrf::CSRF_HEADER_NAME;
    use crate::{WebState, web_router};

    #[derive(Default)]
    struct WebTotpUserStore {
        users: RwLock<HashMap<Uuid, UserRecord>>,
        secrets: RwLock<HashMap<Uuid, String>>,
    }

    impl WebTotpUserStore {
        async fn seed_manager(&self) -> UserRecord {
            let now = Utc::now();
            let rec = UserRecord {
                id: Uuid::new_v4(),
                google_sub: Some("sub-web-mgr".into()),
                email: "web-manager@ayobantu.local".into(),
                name: "Manajer Web".into(),
                phone: None,
                role: "manager".into(),
                totp_enabled_at: None,
                is_active: true,
                deleted_at: None,
                created_at: now,
                updated_at: now,
            };
            self.users.write().await.insert(rec.id, rec.clone());
            rec
        }
    }

    #[async_trait]
    impl UserStore for WebTotpUserStore {
        async fn find_by_id(&self, user_id: Uuid) -> Result<Option<UserRecord>, AuthError> {
            Ok(self.users.read().await.get(&user_id).cloned())
        }
        async fn upsert_from_google(
            &self,
            _s: &str,
            _e: &str,
            _n: &str,
        ) -> Result<UserRecord, AuthError> {
            Err(AuthError::Unauthenticated)
        }
        async fn upsert_device_token(&self, _u: Uuid, _t: &str, _p: &str) -> Result<(), AuthError> {
            Ok(())
        }
        async fn list_hospital_ids(&self, _u: Uuid) -> Result<Vec<Uuid>, AuthError> {
            Ok(Vec::new())
        }
        async fn delete_device_tokens_for_user(&self, _u: Uuid) -> Result<(), AuthError> {
            Ok(())
        }
        async fn soft_delete_and_anonymize(&self, _u: Uuid) -> Result<bool, AuthError> {
            Ok(false)
        }
        async fn get_totp_secret(&self, user_id: Uuid) -> Result<Option<String>, AuthError> {
            Ok(self.secrets.read().await.get(&user_id).cloned())
        }
        async fn save_totp_secret(
            &self,
            user_id: Uuid,
            encrypted_secret: &str,
        ) -> Result<(), AuthError> {
            self.secrets
                .write()
                .await
                .insert(user_id, encrypted_secret.to_string());
            Ok(())
        }
        async fn enable_totp(&self, user_id: Uuid) -> Result<DateTime<Utc>, AuthError> {
            let now = Utc::now();
            if let Some(u) = self.users.write().await.get_mut(&user_id) {
                u.totp_enabled_at = Some(now);
            }
            Ok(now)
        }
        async fn record_totp_verified(&self, _user_id: Uuid) -> Result<(), AuthError> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn web_totp_setup_and_verify_flow_marks_web_session_verified() {
        let users = Arc::new(WebTotpUserStore::default());
        let key = [9u8; TOTP_KEY_LEN];
        let cfg = AuthConfig {
            google_client_id: "test".into(),
            google_jwks_url: "https://example.invalid/certs".into(),
            google_auth_mock_enabled: true,
            session_cookie_secure: false,
            api_token_ttl_secs: 3600,
            web_session_ttl_secs: 3600,
            auth_rate_limit_max: 20,
            auth_rate_limit_window_secs: 60,
            totp_encryption_key: Some(key),
        };
        let auth = AuthService::new(
            cfg,
            users.clone(),
            Arc::new(InMemoryAuthStore::default()),
            Arc::new(MockGoogleVerifier),
        );
        let app = web_router(WebState {
            auth: auth.clone(),
            home: crate::home::test_support::empty_home_service(),
        });

        let mgr = users.seed_manager().await;
        let sess = auth.create_web_session(mgr.id, UserRole::Manager).await;
        assert!(sess.is_ok());
        if let Ok(s) = sess {
            let cookie = format!("{WEB_SESSION_COOKIE_NAME}={}", s.session_id);

            // GET /auth/2fa renders setup page with HTMX & Board 11 stylesheet (F-01 & F-03)
            let get_res = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("GET")
                        .uri("/auth/2fa")
                        .header(header::COOKIE, &cookie)
                        .body(Body::empty())
                        .unwrap_or_default(),
                )
                .await;
            let Ok(get_resp) = get_res;
            assert_eq!(get_resp.status(), StatusCode::OK);
            let get_body = axum::body::to_bytes(get_resp.into_body(), usize::MAX)
                .await
                .unwrap_or_default();
            let get_html = String::from_utf8_lossy(&get_body);
            assert!(get_html.contains("/static/htmx.min.js"));
            assert!(get_html.contains("/static/app.css"));
            assert!(get_html.contains(r#"name="_csrf""#));
            assert!(!get_html.contains("#FFD728"));
            assert!(!get_html.contains("#EDF2FA"));

            // POST /auth/2fa/setup with CSRF generates secret & otpauth URI
            let setup_res = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/auth/2fa/setup")
                        .header(header::COOKIE, &cookie)
                        .header(CSRF_HEADER_NAME, &s.csrf_token)
                        .body(Body::empty())
                        .unwrap_or_default(),
                )
                .await;
            let Ok(setup_resp) = setup_res;
            assert_eq!(setup_resp.status(), StatusCode::OK);
            let setup_body = axum::body::to_bytes(setup_resp.into_body(), usize::MAX)
                .await
                .unwrap_or_default();
            let setup_html = String::from_utf8_lossy(&setup_body);
            assert!(setup_html.contains("otpauth://totp/"));

            // Decrypt stored secret to compute a valid 6-digit TOTP code
            let enc = users.secrets.read().await.get(&mgr.id).cloned();
            assert!(enc.is_some());
            if let Some(enc_str) = enc {
                let cipher = TotpCipher::from_key_bytes(key);
                let raw_secret = cipher.decrypt(mgr.id, &enc_str);
                assert!(raw_secret.is_ok());
                if let Ok(secret_bytes) = raw_secret {
                    let totp = build_totp(secret_bytes, &mgr.email);
                    assert!(totp.is_ok());
                    if let Ok(t) = totp {
                        let code = t.generate_current().unwrap_or_default();

                        // POST /auth/2fa/verify marks session totp_verified = true
                        let verify_res = app
                            .oneshot(
                                Request::builder()
                                    .method("POST")
                                    .uri("/auth/2fa/verify")
                                    .header(header::COOKIE, &cookie)
                                    .header(CSRF_HEADER_NAME, &s.csrf_token)
                                    .header(
                                        header::CONTENT_TYPE,
                                        "application/x-www-form-urlencoded",
                                    )
                                    .body(Body::from(format!("code={code}")))
                                    .unwrap_or_default(),
                            )
                            .await;
                        assert_eq!(verify_res.ok().map(|r| r.status()), Some(StatusCode::OK));

                        let updated = auth.get_web_session(&s.session_id).await.ok().flatten();
                        assert_eq!(updated.map(|u| u.totp_verified), Some(true));
                    }
                }
            }
        }
    }
}
