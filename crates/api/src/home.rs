//! REST API handlers for `story_slides`, `/api/v1/home`, and `/api/v1/stats`
//! (`docs/03-api-contract.md` §2.2 & §2.7).

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use ayobantu_domain::ApiErrorResponse;
use ayobantu_services::{
    CreateStorySlideInput, ProgramRecord, PublicStatsRecord, StorySlideRecord,
    UpdateStorySlideInput,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::ApiState;
use crate::error::ApiError;
use crate::programs::PublicStorySlideItem;
use crate::rbac::RequireAdmin;

fn default_true() -> bool {
    true
}

/// Query parameters for listing story slides.
#[derive(Debug, Default, Deserialize, IntoParams)]
pub struct SlideListQuery {
    /// Optional program ID filter.
    pub program_id: Option<Uuid>,
    /// Maximum items per page (1..=100, default 20).
    pub limit: Option<i64>,
    /// Opaque base64 cursor returned by the previous page.
    pub cursor: Option<String>,
}

/// Public program card shown on `GET /api/v1/home`.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProgramCard {
    pub id: Uuid,
    pub name: String,
    pub slug: String,
    pub summary: String,
    pub cover_url: Option<String>,
    pub sort_order: i32,
}

impl From<ProgramRecord> for ProgramCard {
    fn from(r: ProgramRecord) -> Self {
        Self {
            id: r.id,
            name: r.name,
            slug: r.slug,
            summary: r.summary,
            cover_url: r.cover_url,
            sort_order: r.sort_order,
        }
    }
}

/// Public aggregate statistics response (`GET /api/v1/stats`).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PublicStatsResponse {
    pub total_sold_packages: i64,
    pub total_delivered_packages: i64,
    pub active_hospitals: i64,
}

impl From<PublicStatsRecord> for PublicStatsResponse {
    fn from(r: PublicStatsRecord) -> Self {
        Self {
            total_sold_packages: r.total_sold_packages,
            total_delivered_packages: r.total_delivered_packages,
            active_hospitals: r.active_hospitals,
        }
    }
}

/// Public home bundle response (`GET /api/v1/home`).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct HomeResponse {
    pub slides: Vec<PublicStorySlideItem>,
    pub programs: Vec<ProgramCard>,
    pub stats: PublicStatsResponse,
}

/// Full story slide representation for admin endpoints.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct StorySlideResponse {
    pub id: Uuid,
    pub program_id: Option<Uuid>,
    pub title: String,
    pub body: String,
    pub image_url: Option<String>,
    pub sort_order: i32,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<StorySlideRecord> for StorySlideResponse {
    fn from(r: StorySlideRecord) -> Self {
        Self {
            id: r.id,
            program_id: r.program_id,
            title: r.title,
            body: r.body,
            image_url: r.image_url,
            sort_order: r.sort_order,
            is_active: r.is_active,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

/// Cursor-paginated response for admin story slide list.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct StorySlideListResponse {
    pub items: Vec<StorySlideResponse>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

/// Request body for creating a story slide.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateStorySlideRequest {
    pub program_id: Option<Uuid>,
    pub title: String,
    #[serde(default)]
    pub body: String,
    pub image_url: Option<String>,
    #[serde(default)]
    pub sort_order: i32,
    #[serde(default = "default_true")]
    pub is_active: bool,
}

/// Request body for updating a story slide.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateStorySlideRequest {
    pub program_id: Option<Uuid>,
    pub title: Option<String>,
    pub body: Option<String>,
    pub image_url: Option<String>,
    pub sort_order: Option<i32>,
    pub is_active: Option<bool>,
}

/// `GET /api/v1/home` — Public home payload with active slides, active programs, and stats.
#[utoipa::path(
    get,
    path = "/api/v1/home",
    tag = "public",
    responses(
        (status = 200, description = "Data beranda publik", body = HomeResponse)
    )
)]
pub async fn get_public_home(
    State(state): State<ApiState>,
) -> Result<Json<HomeResponse>, ApiError> {
    let slides = state.home.list_active_home_slides().await?;
    let programs = state.programs.list_active_programs().await?;
    let stats = state.home.get_public_stats().await?;
    Ok(Json(HomeResponse {
        slides: slides.into_iter().map(Into::into).collect(),
        programs: programs.into_iter().map(Into::into).collect(),
        stats: stats.into(),
    }))
}

/// `GET /api/v1/stats` — Public aggregate package & hospital stats.
#[utoipa::path(
    get,
    path = "/api/v1/stats",
    tag = "public",
    responses(
        (status = 200, description = "Statistik publik", body = PublicStatsResponse)
    )
)]
pub async fn get_public_stats(
    State(state): State<ApiState>,
) -> Result<Json<PublicStatsResponse>, ApiError> {
    let stats = state.home.get_public_stats().await?;
    Ok(Json(stats.into()))
}

/// `GET /api/v1/admin/slides` — Admin listing of story slides.
#[utoipa::path(
    get,
    path = "/api/v1/admin/slides",
    tag = "admin-slides",
    security(("bearer_auth" = [])),
    params(SlideListQuery),
    responses(
        (status = 200, description = "Daftar slide cerita", body = StorySlideListResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_list_slides(
    _admin: RequireAdmin,
    State(state): State<ApiState>,
    Query(query): Query<SlideListQuery>,
) -> Result<Json<StorySlideListResponse>, ApiError> {
    let page = state
        .home
        .list_slides(query.program_id, query.limit, query.cursor.as_deref())
        .await?;
    Ok(Json(StorySlideListResponse {
        items: page.items.into_iter().map(Into::into).collect(),
        next_cursor: page.next_cursor,
        has_more: page.has_more,
    }))
}

/// `GET /api/v1/admin/slides/{id}` — Admin get story slide detail.
#[utoipa::path(
    get,
    path = "/api/v1/admin/slides/{id}",
    tag = "admin-slides",
    security(("bearer_auth" = [])),
    params(("id" = Uuid, Path, description = "ID slide")),
    responses(
        (status = 200, description = "Detail slide", body = StorySlideResponse),
        (status = 404, description = "Slide tidak ditemukan", body = ApiErrorResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_get_slide(
    _admin: RequireAdmin,
    State(state): State<ApiState>,
    Path(id): Path<Uuid>,
) -> Result<Json<StorySlideResponse>, ApiError> {
    let rec = state.home.get_slide(id).await?;
    Ok(Json(rec.into()))
}

/// `POST /api/v1/admin/slides` — Admin create story slide.
#[utoipa::path(
    post,
    path = "/api/v1/admin/slides",
    tag = "admin-slides",
    security(("bearer_auth" = [])),
    request_body = CreateStorySlideRequest,
    responses(
        (status = 201, description = "Slide dibuat", body = StorySlideResponse),
        (status = 400, description = "Validasi gagal", body = ApiErrorResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_create_slide(
    RequireAdmin(admin): RequireAdmin,
    State(state): State<ApiState>,
    Json(req): Json<CreateStorySlideRequest>,
) -> Result<(StatusCode, Json<StorySlideResponse>), ApiError> {
    let rec = state
        .home
        .create_slide(
            admin.user_id,
            CreateStorySlideInput {
                program_id: req.program_id,
                title: req.title,
                body: req.body,
                image_url: req.image_url,
                sort_order: req.sort_order,
                is_active: req.is_active,
            },
        )
        .await?;
    Ok((StatusCode::CREATED, Json(rec.into())))
}

/// `PUT /api/v1/admin/slides/{id}` — Admin update story slide.
#[utoipa::path(
    put,
    path = "/api/v1/admin/slides/{id}",
    tag = "admin-slides",
    security(("bearer_auth" = [])),
    params(("id" = Uuid, Path, description = "ID slide")),
    request_body = UpdateStorySlideRequest,
    responses(
        (status = 200, description = "Slide diperbarui", body = StorySlideResponse),
        (status = 404, description = "Slide tidak ditemukan", body = ApiErrorResponse),
        (status = 400, description = "Validasi gagal", body = ApiErrorResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_update_slide(
    RequireAdmin(admin): RequireAdmin,
    State(state): State<ApiState>,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateStorySlideRequest>,
) -> Result<Json<StorySlideResponse>, ApiError> {
    let rec = state
        .home
        .update_slide(
            admin.user_id,
            id,
            UpdateStorySlideInput {
                program_id: req.program_id,
                title: req.title,
                body: req.body,
                image_url: req.image_url,
                sort_order: req.sort_order,
                is_active: req.is_active,
            },
        )
        .await?;
    Ok(Json(rec.into()))
}

/// `DELETE /api/v1/admin/slides/{id}` — Admin soft-deactivate story slide.
#[utoipa::path(
    delete,
    path = "/api/v1/admin/slides/{id}",
    tag = "admin-slides",
    security(("bearer_auth" = [])),
    params(("id" = Uuid, Path, description = "ID slide")),
    responses(
        (status = 204, description = "Slide dinonaktifkan"),
        (status = 404, description = "Slide tidak ditemukan", body = ApiErrorResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_delete_slide(
    RequireAdmin(admin): RequireAdmin,
    State(state): State<ApiState>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    state.home.delete_slide(admin.user_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Arc;

    use async_trait::async_trait;
    use axum::body::Body;
    use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
    use axum::http::{Request, StatusCode};
    use ayobantu_db::{Cursor, CursorPage, UserRecord, clamp_limit};
    use ayobantu_services::{
        ApiTokenSession, AuthConfig, AuthError, AuthService, AuthStore, HomeService,
        HomeServiceError, InMemoryAuthStore, MockGoogleVerifier, StatsStore, StorySlideStore,
        TOTP_KEY_LEN, UserStore, auth::hash_token,
    };
    use chrono::Duration;
    use serde_json::json;
    use tokio::sync::RwLock;
    use tower::ServiceExt;

    use crate::hospitals::tests::noop_hospital_service;
    use crate::programs::tests::noop_program_service;

    const TEST_TOTP_KEY: [u8; TOTP_KEY_LEN] = [42u8; TOTP_KEY_LEN];

    pub(crate) struct NoopHomeStore;

    #[async_trait]
    impl StorySlideStore for NoopHomeStore {
        async fn list_active_home(&self) -> Result<Vec<StorySlideRecord>, HomeServiceError> {
            Ok(Vec::new())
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
            Err(HomeServiceError::NotFound("noop".into()))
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

    #[async_trait]
    impl StatsStore for NoopHomeStore {
        async fn get_public_stats(&self) -> Result<PublicStatsRecord, HomeServiceError> {
            Ok(PublicStatsRecord {
                total_sold_packages: 0,
                total_delivered_packages: 0,
                active_hospitals: 0,
            })
        }
    }

    pub(crate) fn noop_home_service() -> HomeService {
        let noop = Arc::new(NoopHomeStore);
        HomeService::new(noop.clone(), noop)
    }

    #[derive(Default)]
    struct TestUserStore {
        users: RwLock<HashMap<Uuid, UserRecord>>,
    }

    impl TestUserStore {
        async fn seed(&self, role: &str, email: &str, totp_enabled: bool) -> UserRecord {
            let now = Utc::now();
            let rec = UserRecord {
                id: Uuid::new_v4(),
                google_sub: Some(format!("sub-{email}")),
                email: email.to_string(),
                name: format!("Test {role}"),
                phone: None,
                role: role.to_string(),
                totp_enabled_at: if totp_enabled { Some(now) } else { None },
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
    impl UserStore for TestUserStore {
        async fn find_by_id(&self, user_id: Uuid) -> Result<Option<UserRecord>, AuthError> {
            Ok(self.users.read().await.get(&user_id).cloned())
        }
        async fn upsert_from_google(
            &self,
            _google_sub: &str,
            _email: &str,
            _name: &str,
        ) -> Result<UserRecord, AuthError> {
            Err(AuthError::Unauthenticated)
        }
        async fn upsert_device_token(
            &self,
            _user_id: Uuid,
            _token: &str,
            _platform: &str,
        ) -> Result<(), AuthError> {
            Ok(())
        }
        async fn list_hospital_ids(&self, _user_id: Uuid) -> Result<Vec<Uuid>, AuthError> {
            Ok(Vec::new())
        }
        async fn delete_device_tokens_for_user(&self, _user_id: Uuid) -> Result<(), AuthError> {
            Ok(())
        }
        async fn soft_delete_and_anonymize(&self, _user_id: Uuid) -> Result<bool, AuthError> {
            Ok(false)
        }
        async fn get_totp_secret(&self, _user_id: Uuid) -> Result<Option<String>, AuthError> {
            Ok(None)
        }
        async fn save_totp_secret(
            &self,
            _user_id: Uuid,
            _encrypted_secret: &str,
        ) -> Result<(), AuthError> {
            Ok(())
        }
        async fn enable_totp(&self, _user_id: Uuid) -> Result<DateTime<Utc>, AuthError> {
            Ok(Utc::now())
        }
        async fn record_totp_verified(&self, _user_id: Uuid) -> Result<(), AuthError> {
            Ok(())
        }
    }

    #[derive(Default)]
    struct InMemoryHomeStore {
        slides: RwLock<Vec<StorySlideRecord>>,
        tick: RwLock<i64>,
    }

    impl InMemoryHomeStore {
        async fn next_ts(&self) -> DateTime<Utc> {
            let mut t = self.tick.write().await;
            *t += 1;
            Utc::now() + Duration::milliseconds(*t)
        }
    }

    #[async_trait]
    impl StorySlideStore for InMemoryHomeStore {
        async fn list_active_home(&self) -> Result<Vec<StorySlideRecord>, HomeServiceError> {
            let mut items: Vec<StorySlideRecord> = self
                .slides
                .read()
                .await
                .iter()
                .filter(|s| s.is_active && s.program_id.is_none())
                .cloned()
                .collect();
            items.sort_by_key(|s| s.sort_order);
            Ok(items)
        }
        async fn list_active_by_program(
            &self,
            program_id: Uuid,
        ) -> Result<Vec<StorySlideRecord>, HomeServiceError> {
            Ok(self
                .slides
                .read()
                .await
                .iter()
                .filter(|s| s.is_active && s.program_id == Some(program_id))
                .cloned()
                .collect())
        }
        async fn list(
            &self,
            program_id: Option<Uuid>,
            limit: Option<i64>,
            cursor: Option<&Cursor>,
        ) -> Result<CursorPage<StorySlideRecord>, HomeServiceError> {
            let bounded = clamp_limit(limit);
            let mut items: Vec<StorySlideRecord> = self
                .slides
                .read()
                .await
                .iter()
                .filter(|s| program_id.is_none_or(|pid| s.program_id == Some(pid)))
                .filter(|s| match cursor {
                    Some(c) => (s.created_at, s.id) < (c.created_at, c.id),
                    None => true,
                })
                .cloned()
                .collect();
            items.sort_by_key(|a| std::cmp::Reverse((a.created_at, a.id)));
            items.truncate(usize::try_from(bounded.saturating_add(1)).unwrap_or(21));
            Ok(CursorPage::from_rows(items, bounded, |s| {
                Cursor::new(s.created_at, s.id)
            })?)
        }
        async fn find_by_id(&self, id: Uuid) -> Result<Option<StorySlideRecord>, HomeServiceError> {
            Ok(self
                .slides
                .read()
                .await
                .iter()
                .find(|s| s.id == id)
                .cloned())
        }
        async fn create(
            &self,
            _actor_id: Uuid,
            input: &CreateStorySlideInput,
        ) -> Result<StorySlideRecord, HomeServiceError> {
            let now = self.next_ts().await;
            let rec = StorySlideRecord {
                id: Uuid::new_v4(),
                program_id: input.program_id,
                title: input.title.clone(),
                body: input.body.clone(),
                image_url: input.image_url.clone(),
                sort_order: input.sort_order,
                is_active: input.is_active,
                created_at: now,
                updated_at: now,
            };
            self.slides.write().await.push(rec.clone());
            Ok(rec)
        }
        async fn update(
            &self,
            _actor_id: Uuid,
            id: Uuid,
            input: &UpdateStorySlideInput,
        ) -> Result<Option<StorySlideRecord>, HomeServiceError> {
            let mut list = self.slides.write().await;
            let Some(s) = list.iter_mut().find(|s| s.id == id) else {
                return Ok(None);
            };
            if let Some(v) = &input.title {
                s.title = v.clone();
            }
            if let Some(v) = input.sort_order {
                s.sort_order = v;
            }
            if let Some(v) = input.is_active {
                s.is_active = v;
            }
            s.updated_at = self.next_ts().await;
            Ok(Some(s.clone()))
        }
        async fn delete(&self, _actor_id: Uuid, id: Uuid) -> Result<bool, HomeServiceError> {
            let mut list = self.slides.write().await;
            let Some(s) = list.iter_mut().find(|s| s.id == id) else {
                return Ok(false);
            };
            s.is_active = false;
            Ok(true)
        }
    }

    #[async_trait]
    impl StatsStore for InMemoryHomeStore {
        async fn get_public_stats(&self) -> Result<PublicStatsRecord, HomeServiceError> {
            Ok(PublicStatsRecord {
                total_sold_packages: 15,
                total_delivered_packages: 9,
                active_hospitals: 1,
            })
        }
    }

    async fn setup_app() -> (axum::Router, String) {
        let user_store = Arc::new(TestUserStore::default());
        let auth_store = Arc::new(InMemoryAuthStore::default());
        let admin = user_store.seed("admin", "admin@ayobantu.id", true).await;
        let admin_token = "tok-admin-home".to_string();
        auth_store
            .put_api_token(
                &hash_token(&admin_token),
                &ApiTokenSession {
                    user_id: admin.id,
                    role: admin.parsed_role(),
                    totp_verified: true,
                },
                3600,
            )
            .await
            .ok();

        let auth = AuthService::new(
            AuthConfig {
                totp_encryption_key: Some(TEST_TOTP_KEY),
                ..AuthConfig::from_env()
            },
            user_store,
            auth_store,
            Arc::new(MockGoogleVerifier),
        );

        let store = Arc::new(InMemoryHomeStore::default());
        let home = HomeService::new(store.clone(), store);
        let router = crate::api_router(ApiState {
            auth,
            hospitals: noop_hospital_service(),
            programs: noop_program_service(),
            home,
            orders: crate::orders::tests::noop_order_service(),
            payments: crate::payments::tests::noop_payment_service(),
            webhooks: ayobantu_services::WebhookService::noop_for_test(),
        });
        (router, admin_token)
    }

    #[tokio::test]
    async fn home_slides_crud_and_public_stats() {
        let (app, admin_token) = setup_app().await;

        // Admin creates a home slide
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/admin/slides")
                    .header(AUTHORIZATION, format!("Bearer {admin_token}"))
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "title": "Seteguk segar untuk yang setia menjaga",
                            "body": "Kirim paket air mineral langsung ke bangsal RSUD.",
                            "sort_order": 1
                        })
                        .to_string(),
                    ))
                    .unwrap_or_default(),
            )
            .await;
        assert_eq!(resp.map(|r| r.status()).ok(), Some(StatusCode::CREATED));

        // Public GET /api/v1/home returns slide + stats
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/v1/home")
                    .body(Body::empty())
                    .unwrap_or_default(),
            )
            .await;
        let Some(resp) = resp.ok() else {
            panic!("request failed");
        };
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap_or_default();
        let Ok(home): Result<HomeResponse, _> = serde_json::from_slice(&bytes) else {
            panic!("valid home json");
        };
        assert_eq!(home.slides.len(), 1);
        assert_eq!(home.stats.total_sold_packages, 15);
        assert_eq!(home.stats.total_delivered_packages, 9);
        assert_eq!(home.stats.active_hospitals, 1);

        // Public GET /api/v1/stats
        let resp = app
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/v1/stats")
                    .body(Body::empty())
                    .unwrap_or_default(),
            )
            .await;
        let Some(resp) = resp.ok() else {
            panic!("request failed");
        };
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap_or_default();
        let Ok(stats): Result<PublicStatsResponse, _> = serde_json::from_slice(&bytes) else {
            panic!("valid stats json");
        };
        assert_eq!(stats.active_hospitals, 1);
    }
}
