//! Web SSR 2FA TOTP setup & verification pages and HTMX handlers for Manager/Admin (`/auth/2fa`).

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

fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn render_totp_page(
    csrf_token: &str,
    setup: Option<(&str, &str)>,
    error_message: Option<&str>,
    verified: bool,
    totp_enabled: bool,
) -> String {
    let csrf_escaped = escape_html(csrf_token);
    let alert_html = match error_message {
        Some(msg) => format!(
            r#"<div role="alert" class="rounded-lg border border-red-200 bg-red-50 p-3 text-sm text-red-700">{}</div>"#,
            escape_html(msg)
        ),
        None => String::new(),
    };

    let body_section = if verified {
        r#"<div class="rounded-lg border border-emerald-200 bg-emerald-50 p-4 text-sm text-emerald-800">
            <p class="font-semibold">Verifikasi 2FA TOTP berhasil.</p>
            <p class="mt-1">Sesi Anda telah terverifikasi dan dapat mengakses dashboard operasional.</p>
        </div>"#
            .to_string()
    } else {
        let setup_block = match setup {
            Some((secret, uri)) => format!(
                r#"<div class="rounded-lg border border-slate-200 bg-slate-50 p-4 text-sm">
                    <p class="font-semibold text-slate-800">Tambahkan ke Aplikasi Authenticator</p>
                    <p class="mt-1 text-slate-600">Salin kunci rahasia berikut atau pindai URI otpauth di Google Authenticator / Authy:</p>
                    <p class="mt-2 font-mono text-xs break-all" data-totp-secret>{}</p>
                    <p class="mt-2 font-mono text-xs break-all text-slate-500" data-totp-uri>{}</p>
                </div>"#,
                escape_html(secret),
                escape_html(uri)
            ),
            None if !totp_enabled => format!(
                r#"<form method="post" action="/auth/2fa/setup" hx-post="/auth/2fa/setup" hx-headers='{{"{CSRF_HEADER_NAME}":"{csrf_escaped}"}}' hx-target="body">
                    <button type="submit" class="w-full rounded-full bg-[#08347F] px-4 py-2.5 text-sm font-semibold text-white">Buat Kunci 2FA TOTP</button>
                </form>"#
            ),
            None => String::new(),
        };

        format!(
            r#"{setup_block}
            <form method="post" action="/auth/2fa/verify" hx-post="/auth/2fa/verify" hx-headers='{{"{CSRF_HEADER_NAME}":"{csrf_escaped}"}}' hx-target="body" class="space-y-3">
                <label for="totp-code" class="block text-sm font-medium text-slate-700">Kode 6 Digit Authenticator</label>
                <input id="totp-code" name="code" type="text" inputmode="numeric" pattern="[0-9]{{6}}" maxlength="6" autocomplete="one-time-code" required class="w-full rounded-lg border border-slate-300 px-3 py-2 font-mono text-lg tracking-widest" placeholder="123456" />
                <button type="submit" class="w-full rounded-full bg-[#FFD728] px-4 py-2.5 text-sm font-bold text-[#08347F]">Verifikasi 2FA</button>
            </form>"#
        )
    };

    format!(
        r#"<!DOCTYPE html>
<html lang="id">
<head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1" />
    <meta name="csrf-token" content="{csrf_escaped}" />
    <title>Verifikasi 2FA TOTP · AyoBantu</title>
</head>
<body class="min-h-screen bg-[#EDF2FA] text-slate-900">
    <main class="mx-auto max-w-md px-4 py-12">
        <section class="space-y-4 rounded-2xl bg-white p-6 shadow-sm">
            <h1 class="text-xl font-bold text-[#08347F]">Keamanan 2FA TOTP</h1>
            <p class="text-sm text-slate-600">Akun Manajer dan Admin wajib menyelesaikan verifikasi 2FA TOTP sebelum mengakses dashboard.</p>
            {alert_html}
            {body_section}
        </section>
    </main>
</body>
</html>"#
    )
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
        let app = web_router(WebState { auth: auth.clone() });

        let mgr = users.seed_manager().await;
        let sess = auth.create_web_session(mgr.id, UserRole::Manager).await;
        assert!(sess.is_ok());
        if let Ok(s) = sess {
            let cookie = format!("{WEB_SESSION_COOKIE_NAME}={}", s.session_id);

            // GET /auth/2fa renders setup page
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
            assert_eq!(get_res.ok().map(|r| r.status()), Some(StatusCode::OK));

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
