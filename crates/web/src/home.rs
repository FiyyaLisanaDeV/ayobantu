//! Public landing page SSR handler (`GET /`) — Guest-First Golden Pattern.

use askama::Template;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use ayobantu_services::PublicStatsRecord;

use crate::WebState;

const FEATURED_PROGRAM_SLUG: &str = "bantujaga";

/// View model for a single story slide in the public carousel.
#[derive(Debug, Clone)]
pub struct HomeSlideView {
    pub title: String,
    pub body: String,
}

/// Askama template for `GET /`.
#[derive(Template)]
#[template(path = "home.html")]
pub struct HomeTemplate {
    pub featured_program_slug: &'static str,
    pub slides: Vec<HomeSlideView>,
    pub stats: PublicStatsRecord,
}

fn default_slides() -> Vec<HomeSlideView> {
    vec![
        HomeSlideView {
            title: "Paket Jelas, Harga Tetap Rp30.000".into(),
            body: "Setiap paket berisi 3 botol air mineral 1,5 L dengan nota transaksi resmi dan tanpa biaya tersembunyi.".into(),
        },
        HomeSlideView {
            title: "Diantar Langsung ke Bangsal RSUD".into(),
            body: "Petugas mengantar sesuai jadwal harian RSUD Abunawas Kendari dan mengunggah foto serah terima tanpa wajah pasien.".into(),
        },
        HomeSlideView {
            title: "Pantau Status Pengantaran Secara Transparan".into(),
            body: "Lacak setiap tahap mulai dari dibayar, dijadwalkan, hingga diterima oleh petugas bangsal dalam waktu WITA.".into(),
        },
    ]
}

/// `GET /` — Renders the public Guest-First AyoBantu · BantuJaga landing page.
pub async fn home_page(State(state): State<WebState>) -> Response {
    let slides_res = state.home.list_active_home_slides().await;
    let stats_res = state.home.get_public_stats().await;

    let (raw_slides, stats) = match (slides_res, stats_res) {
        (Ok(s), Ok(st)) => (s, st),
        _ => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Gagal memuat data beranda.",
            )
                .into_response();
        }
    };

    let slides: Vec<HomeSlideView> = if raw_slides.is_empty() {
        default_slides()
    } else {
        raw_slides
            .into_iter()
            .map(|s| HomeSlideView {
                title: s.title,
                body: s.body,
            })
            .collect()
    };

    let template = HomeTemplate {
        featured_program_slug: FEATURED_PROGRAM_SLUG,
        slides,
        stats,
    };

    match template.render() {
        Ok(html) => (StatusCode::OK, Html(html)).into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Gagal merender halaman beranda.",
        )
            .into_response(),
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::sync::Arc;

    use async_trait::async_trait;
    use ayobantu_db::{
        CreateStorySlideInput, Cursor, CursorPage, PublicStatsRecord, StorySlideRecord,
        UpdateStorySlideInput,
    };
    use ayobantu_services::{HomeService, HomeServiceError, StatsStore, StorySlideStore};
    use uuid::Uuid;

    pub struct StubSlideStore {
        pub slides: Vec<StorySlideRecord>,
    }

    #[async_trait]
    impl StorySlideStore for StubSlideStore {
        async fn list_active_home(&self) -> Result<Vec<StorySlideRecord>, HomeServiceError> {
            Ok(self.slides.clone())
        }

        async fn list_active_by_program(
            &self,
            _program_id: Uuid,
        ) -> Result<Vec<StorySlideRecord>, HomeServiceError> {
            Ok(Vec::new())
        }

        async fn list(
            &self,
            _program_id: Option<Uuid>,
            _limit: Option<i64>,
            _cursor: Option<&Cursor>,
        ) -> Result<CursorPage<StorySlideRecord>, HomeServiceError> {
            Ok(CursorPage {
                items: Vec::new(),
                next_cursor: None,
                has_more: false,
            })
        }

        async fn find_by_id(
            &self,
            _id: Uuid,
        ) -> Result<Option<StorySlideRecord>, HomeServiceError> {
            Ok(None)
        }

        async fn create(
            &self,
            _actor_id: Uuid,
            _input: &CreateStorySlideInput,
        ) -> Result<StorySlideRecord, HomeServiceError> {
            Err(HomeServiceError::Validation("not implemented".into()))
        }

        async fn update(
            &self,
            _actor_id: Uuid,
            _id: Uuid,
            _input: &UpdateStorySlideInput,
        ) -> Result<Option<StorySlideRecord>, HomeServiceError> {
            Ok(None)
        }

        async fn delete(&self, _actor_id: Uuid, _id: Uuid) -> Result<bool, HomeServiceError> {
            Ok(false)
        }
    }

    pub struct StubStatsStore {
        pub stats: PublicStatsRecord,
    }

    #[async_trait]
    impl StatsStore for StubStatsStore {
        async fn get_public_stats(&self) -> Result<PublicStatsRecord, HomeServiceError> {
            Ok(self.stats.clone())
        }
    }

    pub fn stub_home_service(
        slides: Vec<StorySlideRecord>,
        stats: PublicStatsRecord,
    ) -> HomeService {
        HomeService::new(
            Arc::new(StubSlideStore { slides }),
            Arc::new(StubStatsStore { stats }),
        )
    }

    pub fn empty_home_service() -> HomeService {
        stub_home_service(
            Vec::new(),
            PublicStatsRecord {
                total_sold_packages: 0,
                total_delivered_packages: 0,
                active_hospitals: 0,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use async_trait::async_trait;
    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use ayobantu_db::{PublicStatsRecord, StorySlideRecord, UserRecord};
    use ayobantu_services::{
        AuthConfig, AuthError, AuthService, InMemoryAuthStore, MockGoogleVerifier, UserStore,
    };
    use chrono::Utc;
    use tower::ServiceExt;
    use uuid::Uuid;

    use super::test_support::stub_home_service;
    use crate::{WebState, web_router};

    struct NoopUserStore;

    #[async_trait]
    impl UserStore for NoopUserStore {
        async fn find_by_id(&self, _u: Uuid) -> Result<Option<UserRecord>, AuthError> {
            Ok(None)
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
        async fn get_totp_secret(&self, _u: Uuid) -> Result<Option<String>, AuthError> {
            Ok(None)
        }
        async fn save_totp_secret(&self, _u: Uuid, _s: &str) -> Result<(), AuthError> {
            Ok(())
        }
        async fn enable_totp(&self, _u: Uuid) -> Result<chrono::DateTime<Utc>, AuthError> {
            Ok(Utc::now())
        }
        async fn record_totp_verified(&self, _u: Uuid) -> Result<(), AuthError> {
            Ok(())
        }
    }

    fn build_app(slides: Vec<StorySlideRecord>, stats: PublicStatsRecord) -> axum::Router {
        let cfg = AuthConfig {
            google_client_id: "test".into(),
            google_jwks_url: "https://example.invalid/certs".into(),
            google_auth_mock_enabled: true,
            session_cookie_secure: false,
            api_token_ttl_secs: 3600,
            web_session_ttl_secs: 3600,
            auth_rate_limit_max: 20,
            auth_rate_limit_window_secs: 60,
            totp_encryption_key: None,
        };
        let auth = AuthService::new(
            cfg,
            Arc::new(NoopUserStore),
            Arc::new(InMemoryAuthStore::default()),
            Arc::new(MockGoogleVerifier),
        );
        let home = stub_home_service(slides, stats);
        web_router(WebState { auth, home })
    }

    #[tokio::test]
    async fn home_page_renders_slides_stats_links_and_modern_web_tags() {
        let now = Utc::now();
        let slides = vec![
            StorySlideRecord {
                id: Uuid::new_v4(),
                program_id: None,
                title: "Pengantaran Pagi RSUD".into(),
                body: "Air mineral <script>alert(1)</script> sampai tepat waktu.".into(),
                image_url: None,
                sort_order: 1,
                is_active: true,
                created_at: now,
                updated_at: now,
            },
            StorySlideRecord {
                id: Uuid::new_v4(),
                program_id: None,
                title: "Bukti Tanpa Wajah Pasien".into(),
                body: "Privasi penjaga dan pasien tetap terjaga.".into(),
                image_url: None,
                sort_order: 2,
                is_active: true,
                created_at: now,
                updated_at: now,
            },
        ];
        let stats = PublicStatsRecord {
            total_sold_packages: 128,
            total_delivered_packages: 95,
            active_hospitals: 2,
        };
        let app = build_app(slides, stats);

        let res = app
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/")
                    .body(Body::empty())
                    .unwrap_or_default(),
            )
            .await;

        let Ok(resp) = res;
        assert_eq!(resp.status(), StatusCode::OK);

        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap_or_default();
        let html = String::from_utf8_lossy(&body);

        // Modern Web Guidance & static assets
        assert!(html.contains(r#"<meta name="color-scheme" content="light dark""#));
        assert!(html.contains("/static/app.css"));
        assert!(html.contains("/static/htmx.min.js"));
        assert!(html.contains("/static/icons/bottles-3.svg"));
        assert!(html.contains("/static/icons/bottle-1.svg"));
        assert!(html.contains(r#"aria-roledescription="carousel""#));

        // Stats & links
        assert!(html.contains("128"));
        assert!(html.contains("95"));
        assert!(html.contains("/program/bantujaga"));
        assert!(html.contains("/permintaan-khusus"));

        // Auto-escaping works (no raw script injection from slide body)
        assert!(html.contains("Pengantaran Pagi RSUD"));
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));

        // Anti-PUB guardrail using concat!() to avoid CI grep false positives
        let lower = html.to_lowercase();
        let forbidden = [
            concat!("don", "asi"),
            concat!("sumbang", "an"),
            concat!("nominal", " bebas"),
        ];
        for word in forbidden {
            assert!(!lower.contains(word), "forbidden word found: {word}");
        }
    }

    #[tokio::test]
    async fn home_static_assets_and_favicon_return_ok() {
        let app = build_app(
            Vec::new(),
            PublicStatsRecord {
                total_sold_packages: 0,
                total_delivered_packages: 0,
                active_hospitals: 0,
            },
        );

        let checks = [
            ("/static/app.css", "text/css"),
            ("/static/htmx.min.js", "application/javascript"),
            ("/static/icons/bottles-3.svg", "image/svg+xml"),
            ("/static/icons/bottle-1.svg", "image/svg+xml"),
            ("/static/icons/wave-divider.svg", "image/svg+xml"),
            ("/favicon.ico", "image/svg+xml"),
        ];

        for (uri, expected_ct) in checks {
            let res = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("GET")
                        .uri(uri)
                        .body(Body::empty())
                        .unwrap_or_default(),
                )
                .await;
            let Ok(resp) = res;
            assert_eq!(resp.status(), StatusCode::OK, "unexpected status for {uri}");
            let ct = resp
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default();
            assert!(
                ct.starts_with(expected_ct),
                "unexpected content-type for {uri}: {ct}"
            );
        }

        // Verify Board 11 exact palette tokens are in app.css
        let css_res = app
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/static/app.css")
                    .body(Body::empty())
                    .unwrap_or_default(),
            )
            .await;
        let Ok(css_resp) = css_res;
        let css_body = axum::body::to_bytes(css_resp.into_body(), usize::MAX)
            .await
            .unwrap_or_default();
        let css = String::from_utf8_lossy(&css_body);
        assert!(css.contains("#08347F"));
        assert!(css.contains("#0B63CE"));
        assert!(css.contains("#7FE3F0"));
        assert!(css.contains("#CFF4FA"));
        assert!(css.contains("#FFC93C"));
        assert!(css.contains("#EEF7FF"));
        assert!(css.contains("light-dark("));
        assert!(css.contains("@view-transition"));
        assert!(css.contains("forced-colors: active"));
    }
}
