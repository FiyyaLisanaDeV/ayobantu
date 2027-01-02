//! REST API handlers for `programs` & `packages` (`docs/03-api-contract.md` §2.2 & §2.7).
//!
//! - Public: `GET /api/v1/programs/{slug}`
//! - Admin (`RequireAdmin` + 2FA TOTP): CRUD `/api/v1/admin/programs` & `/api/v1/admin/packages`

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use ayobantu_domain::{ApiErrorResponse, Rupiah};
use ayobantu_services::{
    CreatePackageInput, CreateProgramInput, PackageRecord, ProgramRecord, StorySlideRecord,
    UpdatePackageInput, UpdateProgramInput,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::ApiState;
use crate::error::ApiError;
use crate::hospitals::PaginationQuery;
use crate::rbac::RequireAdmin;

fn default_true() -> bool {
    true
}

fn default_draft() -> String {
    "draft".to_string()
}

/// Query parameters for listing packages.
#[derive(Debug, Default, Deserialize, IntoParams)]
pub struct PackageListQuery {
    /// Optional program ID filter.
    pub program_id: Option<Uuid>,
    /// Maximum items per page (1..=100, default 20).
    pub limit: Option<i64>,
    /// Opaque base64 cursor returned by the previous page.
    pub cursor: Option<String>,
}

/// Public story slide summary item.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PublicStorySlideItem {
    pub id: Uuid,
    pub program_id: Option<Uuid>,
    pub title: String,
    pub body: String,
    pub image_url: Option<String>,
    pub sort_order: i32,
}

impl From<StorySlideRecord> for PublicStorySlideItem {
    fn from(r: StorySlideRecord) -> Self {
        Self {
            id: r.id,
            program_id: r.program_id,
            title: r.title,
            body: r.body,
            image_url: r.image_url,
            sort_order: r.sort_order,
        }
    }
}

/// Public package summary item (`GET /api/v1/programs/{slug}`).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PublicPackageItem {
    pub id: Uuid,
    pub name: String,
    pub contents: String,
    pub price: Rupiah,
    pub daily_stock: Option<i32>,
}

impl From<PackageRecord> for PublicPackageItem {
    fn from(r: PackageRecord) -> Self {
        Self {
            id: r.id,
            name: r.name,
            contents: r.contents,
            price: Rupiah(r.price),
            daily_stock: r.daily_stock,
        }
    }
}

/// Full program representation for admin endpoints.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProgramResponse {
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: String,
    pub slug: String,
    pub summary: String,
    pub description: String,
    pub cover_url: Option<String>,
    pub sort_order: i32,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<ProgramRecord> for ProgramResponse {
    fn from(r: ProgramRecord) -> Self {
        Self {
            id: r.id,
            parent_id: r.parent_id,
            name: r.name,
            slug: r.slug,
            summary: r.summary,
            description: r.description,
            cover_url: r.cover_url,
            sort_order: r.sort_order,
            status: r.status,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

/// Public program detail response (`GET /api/v1/programs/{slug}`).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PublicProgramDetailResponse {
    pub program: ProgramResponse,
    pub packages: Vec<PublicPackageItem>,
    pub slides: Vec<PublicStorySlideItem>,
    pub delivered_packages: i64,
}

/// Cursor-paginated response for admin program list.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AdminProgramListResponse {
    pub items: Vec<ProgramResponse>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

/// Request body for creating a program.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateProgramRequest {
    pub parent_id: Option<Uuid>,
    pub name: String,
    pub slug: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub description: String,
    pub cover_url: Option<String>,
    #[serde(default)]
    pub sort_order: i32,
    #[serde(default = "default_draft")]
    pub status: String,
}

/// Request body for updating a program.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateProgramRequest {
    pub parent_id: Option<Uuid>,
    pub name: Option<String>,
    pub slug: Option<String>,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub cover_url: Option<String>,
    pub sort_order: Option<i32>,
    pub status: Option<String>,
}

/// Full package representation for admin endpoints (includes `cost_price` and `daily_stock`).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PackageResponse {
    pub id: Uuid,
    pub program_id: Uuid,
    pub name: String,
    pub contents: String,
    pub price: Rupiah,
    pub cost_price: Rupiah,
    pub daily_stock: Option<i32>,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<PackageRecord> for PackageResponse {
    fn from(r: PackageRecord) -> Self {
        Self {
            id: r.id,
            program_id: r.program_id,
            name: r.name,
            contents: r.contents,
            price: Rupiah(r.price),
            cost_price: Rupiah(r.cost_price),
            daily_stock: r.daily_stock,
            is_active: r.is_active,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

/// Cursor-paginated response for admin package list.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PackageListResponse {
    pub items: Vec<PackageResponse>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

/// Request body for creating a package.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreatePackageRequest {
    pub program_id: Uuid,
    pub name: String,
    pub contents: String,
    pub price: Rupiah,
    #[serde(default)]
    pub cost_price: Rupiah,
    pub daily_stock: Option<i32>,
    #[serde(default = "default_true")]
    pub is_active: bool,
}

/// Request body for updating a package.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdatePackageRequest {
    pub name: Option<String>,
    pub contents: Option<String>,
    pub price: Option<Rupiah>,
    pub cost_price: Option<Rupiah>,
    pub daily_stock: Option<i32>,
    pub is_active: Option<bool>,
}

/// `GET /api/v1/programs/{slug}` — Public detail of a program with active packages and delivered count.
#[utoipa::path(
    get,
    path = "/api/v1/programs/{slug}",
    tag = "public",
    params(("slug" = String, Path, description = "Slug program, contoh: bantujaga")),
    responses(
        (status = 200, description = "Detail program publik", body = PublicProgramDetailResponse),
        (status = 404, description = "Program tidak ditemukan", body = ApiErrorResponse)
    )
)]
pub async fn get_public_program(
    State(state): State<ApiState>,
    Path(slug): Path<String>,
) -> Result<Json<PublicProgramDetailResponse>, ApiError> {
    let detail = state.programs.get_public_program_by_slug(&slug).await?;
    let slides = state
        .home
        .list_active_program_slides(detail.program.id)
        .await?;
    Ok(Json(PublicProgramDetailResponse {
        program: detail.program.into(),
        packages: detail.packages.into_iter().map(Into::into).collect(),
        slides: slides.into_iter().map(Into::into).collect(),
        delivered_packages: detail.delivered_packages,
    }))
}

/// `GET /api/v1/admin/programs` — Admin listing of all programs.
#[utoipa::path(
    get,
    path = "/api/v1/admin/programs",
    tag = "admin-programs",
    security(("bearer_auth" = [])),
    params(PaginationQuery),
    responses(
        (status = 200, description = "Daftar seluruh program", body = AdminProgramListResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_list_programs(
    _admin: RequireAdmin,
    State(state): State<ApiState>,
    Query(query): Query<PaginationQuery>,
) -> Result<Json<AdminProgramListResponse>, ApiError> {
    let page = state
        .programs
        .list_all_programs(query.limit, query.cursor.as_deref())
        .await?;
    Ok(Json(AdminProgramListResponse {
        items: page.items.into_iter().map(Into::into).collect(),
        next_cursor: page.next_cursor,
        has_more: page.has_more,
    }))
}

/// `GET /api/v1/admin/programs/{id}` — Admin get program detail.
#[utoipa::path(
    get,
    path = "/api/v1/admin/programs/{id}",
    tag = "admin-programs",
    security(("bearer_auth" = [])),
    params(("id" = Uuid, Path, description = "ID program")),
    responses(
        (status = 200, description = "Detail program", body = ProgramResponse),
        (status = 404, description = "Program tidak ditemukan", body = ApiErrorResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_get_program(
    _admin: RequireAdmin,
    State(state): State<ApiState>,
    Path(id): Path<Uuid>,
) -> Result<Json<ProgramResponse>, ApiError> {
    let rec = state.programs.get_program(id).await?;
    Ok(Json(rec.into()))
}

/// `POST /api/v1/admin/programs` — Admin create program.
#[utoipa::path(
    post,
    path = "/api/v1/admin/programs",
    tag = "admin-programs",
    security(("bearer_auth" = [])),
    request_body = CreateProgramRequest,
    responses(
        (status = 201, description = "Program dibuat", body = ProgramResponse),
        (status = 400, description = "Validasi gagal", body = ApiErrorResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_create_program(
    RequireAdmin(admin): RequireAdmin,
    State(state): State<ApiState>,
    Json(req): Json<CreateProgramRequest>,
) -> Result<(StatusCode, Json<ProgramResponse>), ApiError> {
    let rec = state
        .programs
        .create_program(
            admin.user_id,
            CreateProgramInput {
                parent_id: req.parent_id,
                name: req.name,
                slug: req.slug,
                summary: req.summary,
                description: req.description,
                cover_url: req.cover_url,
                sort_order: req.sort_order,
                status: req.status,
            },
        )
        .await?;
    Ok((StatusCode::CREATED, Json(rec.into())))
}

/// `PUT /api/v1/admin/programs/{id}` — Admin update program.
#[utoipa::path(
    put,
    path = "/api/v1/admin/programs/{id}",
    tag = "admin-programs",
    security(("bearer_auth" = [])),
    params(("id" = Uuid, Path, description = "ID program")),
    request_body = UpdateProgramRequest,
    responses(
        (status = 200, description = "Program diperbarui", body = ProgramResponse),
        (status = 404, description = "Program tidak ditemukan", body = ApiErrorResponse),
        (status = 400, description = "Validasi gagal", body = ApiErrorResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_update_program(
    RequireAdmin(admin): RequireAdmin,
    State(state): State<ApiState>,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateProgramRequest>,
) -> Result<Json<ProgramResponse>, ApiError> {
    let rec = state
        .programs
        .update_program(
            admin.user_id,
            id,
            UpdateProgramInput {
                parent_id: req.parent_id,
                name: req.name,
                slug: req.slug,
                summary: req.summary,
                description: req.description,
                cover_url: req.cover_url,
                sort_order: req.sort_order,
                status: req.status,
            },
        )
        .await?;
    Ok(Json(rec.into()))
}

/// `DELETE /api/v1/admin/programs/{id}` — Admin soft-close program.
#[utoipa::path(
    delete,
    path = "/api/v1/admin/programs/{id}",
    tag = "admin-programs",
    security(("bearer_auth" = [])),
    params(("id" = Uuid, Path, description = "ID program")),
    responses(
        (status = 204, description = "Program ditutup"),
        (status = 404, description = "Program tidak ditemukan", body = ApiErrorResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_delete_program(
    RequireAdmin(admin): RequireAdmin,
    State(state): State<ApiState>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    state.programs.delete_program(admin.user_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/v1/admin/packages` — Admin listing of packages optionally filtered by `program_id`.
#[utoipa::path(
    get,
    path = "/api/v1/admin/packages",
    tag = "admin-packages",
    security(("bearer_auth" = [])),
    params(PackageListQuery),
    responses(
        (status = 200, description = "Daftar paket", body = PackageListResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_list_packages(
    _admin: RequireAdmin,
    State(state): State<ApiState>,
    Query(query): Query<PackageListQuery>,
) -> Result<Json<PackageListResponse>, ApiError> {
    let page = state
        .programs
        .list_packages(query.program_id, query.limit, query.cursor.as_deref())
        .await?;
    Ok(Json(PackageListResponse {
        items: page.items.into_iter().map(Into::into).collect(),
        next_cursor: page.next_cursor,
        has_more: page.has_more,
    }))
}

/// `GET /api/v1/admin/packages/{id}` — Admin get package detail.
#[utoipa::path(
    get,
    path = "/api/v1/admin/packages/{id}",
    tag = "admin-packages",
    security(("bearer_auth" = [])),
    params(("id" = Uuid, Path, description = "ID paket")),
    responses(
        (status = 200, description = "Detail paket", body = PackageResponse),
        (status = 404, description = "Paket tidak ditemukan", body = ApiErrorResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_get_package(
    _admin: RequireAdmin,
    State(state): State<ApiState>,
    Path(id): Path<Uuid>,
) -> Result<Json<PackageResponse>, ApiError> {
    let rec = state.programs.get_package(id).await?;
    Ok(Json(rec.into()))
}

/// `POST /api/v1/admin/packages` — Admin create package.
#[utoipa::path(
    post,
    path = "/api/v1/admin/packages",
    tag = "admin-packages",
    security(("bearer_auth" = [])),
    request_body = CreatePackageRequest,
    responses(
        (status = 201, description = "Paket dibuat", body = PackageResponse),
        (status = 404, description = "Program induk tidak ditemukan", body = ApiErrorResponse),
        (status = 400, description = "Validasi gagal", body = ApiErrorResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_create_package(
    RequireAdmin(admin): RequireAdmin,
    State(state): State<ApiState>,
    Json(req): Json<CreatePackageRequest>,
) -> Result<(StatusCode, Json<PackageResponse>), ApiError> {
    let rec = state
        .programs
        .create_package(
            admin.user_id,
            CreatePackageInput {
                program_id: req.program_id,
                name: req.name,
                contents: req.contents,
                price: req.price.value(),
                cost_price: req.cost_price.value(),
                daily_stock: req.daily_stock,
                is_active: req.is_active,
            },
        )
        .await?;
    Ok((StatusCode::CREATED, Json(rec.into())))
}

/// `PUT /api/v1/admin/packages/{id}` — Admin update package.
#[utoipa::path(
    put,
    path = "/api/v1/admin/packages/{id}",
    tag = "admin-packages",
    security(("bearer_auth" = [])),
    params(("id" = Uuid, Path, description = "ID paket")),
    request_body = UpdatePackageRequest,
    responses(
        (status = 200, description = "Paket diperbarui", body = PackageResponse),
        (status = 404, description = "Paket tidak ditemukan", body = ApiErrorResponse),
        (status = 400, description = "Validasi gagal", body = ApiErrorResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_update_package(
    RequireAdmin(admin): RequireAdmin,
    State(state): State<ApiState>,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdatePackageRequest>,
) -> Result<Json<PackageResponse>, ApiError> {
    let rec = state
        .programs
        .update_package(
            admin.user_id,
            id,
            UpdatePackageInput {
                name: req.name,
                contents: req.contents,
                price: req.price.map(Rupiah::value),
                cost_price: req.cost_price.map(Rupiah::value),
                daily_stock: req.daily_stock,
                is_active: req.is_active,
            },
        )
        .await?;
    Ok(Json(rec.into()))
}

/// `DELETE /api/v1/admin/packages/{id}` — Admin soft-deactivate package.
#[utoipa::path(
    delete,
    path = "/api/v1/admin/packages/{id}",
    tag = "admin-packages",
    security(("bearer_auth" = [])),
    params(("id" = Uuid, Path, description = "ID paket")),
    responses(
        (status = 204, description = "Paket dinonaktifkan"),
        (status = 404, description = "Paket tidak ditemukan", body = ApiErrorResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_delete_package(
    RequireAdmin(admin): RequireAdmin,
    State(state): State<ApiState>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    state.programs.delete_package(admin.user_id, id).await?;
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
        ApiTokenSession, AuthConfig, AuthError, AuthService, AuthStore, InMemoryAuthStore,
        MockGoogleVerifier, PackageStore, ProgramService, ProgramServiceError, ProgramStore,
        TOTP_KEY_LEN, UserStore, auth::hash_token,
    };
    use chrono::Duration;
    use serde_json::json;
    use tokio::sync::RwLock;
    use tower::ServiceExt;

    use crate::home::tests::noop_home_service;
    use crate::hospitals::tests::noop_hospital_service;

    const TEST_TOTP_KEY: [u8; TOTP_KEY_LEN] = [42u8; TOTP_KEY_LEN];

    pub(crate) struct NoopProgramStore;

    #[async_trait]
    impl ProgramStore for NoopProgramStore {
        async fn list_active(&self) -> Result<Vec<ProgramRecord>, ProgramServiceError> {
            Ok(Vec::new())
        }
        async fn list_all(
            &self,
            _limit: Option<i64>,
            _cursor: Option<&Cursor>,
        ) -> Result<CursorPage<ProgramRecord>, ProgramServiceError> {
            Ok(CursorPage {
                items: Vec::new(),
                next_cursor: None,
                has_more: false,
            })
        }
        async fn find_by_id(
            &self,
            _id: Uuid,
        ) -> Result<Option<ProgramRecord>, ProgramServiceError> {
            Ok(None)
        }
        async fn find_by_slug(
            &self,
            _slug: &str,
        ) -> Result<Option<ProgramRecord>, ProgramServiceError> {
            Ok(None)
        }
        async fn delivered_count(&self, _program_id: Uuid) -> Result<i64, ProgramServiceError> {
            Ok(0)
        }
        async fn create(
            &self,
            _actor_id: Uuid,
            _input: &CreateProgramInput,
        ) -> Result<ProgramRecord, ProgramServiceError> {
            Err(ProgramServiceError::NotFound("noop".into()))
        }
        async fn update(
            &self,
            _actor_id: Uuid,
            _id: Uuid,
            _input: &UpdateProgramInput,
        ) -> Result<Option<ProgramRecord>, ProgramServiceError> {
            Ok(None)
        }
        async fn delete(&self, _actor_id: Uuid, _id: Uuid) -> Result<bool, ProgramServiceError> {
            Ok(false)
        }
    }

    #[async_trait]
    impl PackageStore for NoopProgramStore {
        async fn list_active_by_program(
            &self,
            _program_id: Uuid,
        ) -> Result<Vec<PackageRecord>, ProgramServiceError> {
            Ok(Vec::new())
        }
        async fn list(
            &self,
            _program_id: Option<Uuid>,
            _limit: Option<i64>,
            _cursor: Option<&Cursor>,
        ) -> Result<CursorPage<PackageRecord>, ProgramServiceError> {
            Ok(CursorPage {
                items: Vec::new(),
                next_cursor: None,
                has_more: false,
            })
        }
        async fn find_by_id(
            &self,
            _id: Uuid,
        ) -> Result<Option<PackageRecord>, ProgramServiceError> {
            Ok(None)
        }
        async fn create(
            &self,
            _actor_id: Uuid,
            _input: &CreatePackageInput,
        ) -> Result<PackageRecord, ProgramServiceError> {
            Err(ProgramServiceError::NotFound("noop".into()))
        }
        async fn update(
            &self,
            _actor_id: Uuid,
            _id: Uuid,
            _input: &UpdatePackageInput,
        ) -> Result<Option<PackageRecord>, ProgramServiceError> {
            Ok(None)
        }
        async fn delete(&self, _actor_id: Uuid, _id: Uuid) -> Result<bool, ProgramServiceError> {
            Ok(false)
        }
    }

    pub(crate) fn noop_program_service() -> ProgramService {
        let noop = Arc::new(NoopProgramStore);
        ProgramService::new(noop.clone(), noop)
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
    struct InMemoryCatalogStore {
        programs: RwLock<Vec<ProgramRecord>>,
        packages: RwLock<Vec<PackageRecord>>,
        tick: RwLock<i64>,
    }

    impl InMemoryCatalogStore {
        async fn next_ts(&self) -> DateTime<Utc> {
            let mut t = self.tick.write().await;
            *t += 1;
            Utc::now() + Duration::milliseconds(*t)
        }
    }

    #[async_trait]
    impl ProgramStore for InMemoryCatalogStore {
        async fn list_active(&self) -> Result<Vec<ProgramRecord>, ProgramServiceError> {
            Ok(self
                .programs
                .read()
                .await
                .iter()
                .filter(|p| p.status == "active")
                .cloned()
                .collect())
        }
        async fn list_all(
            &self,
            limit: Option<i64>,
            cursor: Option<&Cursor>,
        ) -> Result<CursorPage<ProgramRecord>, ProgramServiceError> {
            let bounded = clamp_limit(limit);
            let mut items: Vec<ProgramRecord> = self
                .programs
                .read()
                .await
                .iter()
                .filter(|p| match cursor {
                    Some(c) => (p.created_at, p.id) < (c.created_at, c.id),
                    None => true,
                })
                .cloned()
                .collect();
            items.sort_by_key(|a| std::cmp::Reverse((a.created_at, a.id)));
            items.truncate(usize::try_from(bounded.saturating_add(1)).unwrap_or(21));
            Ok(CursorPage::from_rows(items, bounded, |p| {
                Cursor::new(p.created_at, p.id)
            })?)
        }
        async fn find_by_id(&self, id: Uuid) -> Result<Option<ProgramRecord>, ProgramServiceError> {
            Ok(self
                .programs
                .read()
                .await
                .iter()
                .find(|p| p.id == id)
                .cloned())
        }
        async fn find_by_slug(
            &self,
            slug: &str,
        ) -> Result<Option<ProgramRecord>, ProgramServiceError> {
            Ok(self
                .programs
                .read()
                .await
                .iter()
                .find(|p| p.slug == slug)
                .cloned())
        }
        async fn delivered_count(&self, _program_id: Uuid) -> Result<i64, ProgramServiceError> {
            Ok(12)
        }
        async fn create(
            &self,
            _actor_id: Uuid,
            input: &CreateProgramInput,
        ) -> Result<ProgramRecord, ProgramServiceError> {
            let now = self.next_ts().await;
            let rec = ProgramRecord {
                id: Uuid::new_v4(),
                parent_id: input.parent_id,
                name: input.name.clone(),
                slug: input.slug.clone(),
                summary: input.summary.clone(),
                description: input.description.clone(),
                cover_url: input.cover_url.clone(),
                sort_order: input.sort_order,
                status: input.status.clone(),
                created_at: now,
                updated_at: now,
            };
            self.programs.write().await.push(rec.clone());
            Ok(rec)
        }
        async fn update(
            &self,
            _actor_id: Uuid,
            id: Uuid,
            input: &UpdateProgramInput,
        ) -> Result<Option<ProgramRecord>, ProgramServiceError> {
            let mut list = self.programs.write().await;
            let Some(p) = list.iter_mut().find(|p| p.id == id) else {
                return Ok(None);
            };
            if let Some(v) = &input.name {
                p.name = v.clone();
            }
            if let Some(v) = &input.status {
                p.status = v.clone();
            }
            p.updated_at = self.next_ts().await;
            Ok(Some(p.clone()))
        }
        async fn delete(&self, _actor_id: Uuid, id: Uuid) -> Result<bool, ProgramServiceError> {
            let mut list = self.programs.write().await;
            let Some(p) = list.iter_mut().find(|p| p.id == id) else {
                return Ok(false);
            };
            p.status = "closed".into();
            Ok(true)
        }
    }

    #[async_trait]
    impl PackageStore for InMemoryCatalogStore {
        async fn list_active_by_program(
            &self,
            program_id: Uuid,
        ) -> Result<Vec<PackageRecord>, ProgramServiceError> {
            Ok(self
                .packages
                .read()
                .await
                .iter()
                .filter(|p| p.program_id == program_id && p.is_active)
                .cloned()
                .collect())
        }
        async fn list(
            &self,
            program_id: Option<Uuid>,
            limit: Option<i64>,
            cursor: Option<&Cursor>,
        ) -> Result<CursorPage<PackageRecord>, ProgramServiceError> {
            let bounded = clamp_limit(limit);
            let mut items: Vec<PackageRecord> = self
                .packages
                .read()
                .await
                .iter()
                .filter(|p| program_id.is_none_or(|pid| p.program_id == pid))
                .filter(|p| match cursor {
                    Some(c) => (p.created_at, p.id) < (c.created_at, c.id),
                    None => true,
                })
                .cloned()
                .collect();
            items.sort_by_key(|a| std::cmp::Reverse((a.created_at, a.id)));
            items.truncate(usize::try_from(bounded.saturating_add(1)).unwrap_or(21));
            Ok(CursorPage::from_rows(items, bounded, |p| {
                Cursor::new(p.created_at, p.id)
            })?)
        }
        async fn find_by_id(&self, id: Uuid) -> Result<Option<PackageRecord>, ProgramServiceError> {
            Ok(self
                .packages
                .read()
                .await
                .iter()
                .find(|p| p.id == id)
                .cloned())
        }
        async fn create(
            &self,
            _actor_id: Uuid,
            input: &CreatePackageInput,
        ) -> Result<PackageRecord, ProgramServiceError> {
            let now = self.next_ts().await;
            let rec = PackageRecord {
                id: Uuid::new_v4(),
                program_id: input.program_id,
                name: input.name.clone(),
                contents: input.contents.clone(),
                price: input.price,
                cost_price: input.cost_price,
                daily_stock: input.daily_stock,
                is_active: input.is_active,
                created_at: now,
                updated_at: now,
            };
            self.packages.write().await.push(rec.clone());
            Ok(rec)
        }
        async fn update(
            &self,
            _actor_id: Uuid,
            id: Uuid,
            input: &UpdatePackageInput,
        ) -> Result<Option<PackageRecord>, ProgramServiceError> {
            let mut list = self.packages.write().await;
            let Some(p) = list.iter_mut().find(|p| p.id == id) else {
                return Ok(None);
            };
            if let Some(v) = input.price {
                p.price = v;
            }
            if let Some(v) = input.cost_price {
                p.cost_price = v;
            }
            if let Some(v) = input.daily_stock {
                p.daily_stock = Some(v);
            }
            p.updated_at = self.next_ts().await;
            Ok(Some(p.clone()))
        }
        async fn delete(&self, _actor_id: Uuid, id: Uuid) -> Result<bool, ProgramServiceError> {
            let mut list = self.packages.write().await;
            let Some(p) = list.iter_mut().find(|p| p.id == id) else {
                return Ok(false);
            };
            p.is_active = false;
            Ok(true)
        }
    }

    async fn setup_app() -> (axum::Router, String, String) {
        let user_store = Arc::new(TestUserStore::default());
        let auth_store = Arc::new(InMemoryAuthStore::default());
        let admin = user_store.seed("admin", "admin@ayobantu.id", true).await;
        let customer = user_store
            .seed("customer", "nasabah@ayobantu.id", false)
            .await;

        let admin_token = "tok-admin-programs".to_string();
        let customer_token = "tok-customer-programs".to_string();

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
        auth_store
            .put_api_token(
                &hash_token(&customer_token),
                &ApiTokenSession {
                    user_id: customer.id,
                    role: customer.parsed_role(),
                    totp_verified: false,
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

        let catalog = Arc::new(InMemoryCatalogStore::default());
        let programs = ProgramService::new(catalog.clone(), catalog);
        let router = crate::api_router(ApiState {
            auth,
            hospitals: noop_hospital_service(),
            programs,
            home: noop_home_service(),
            orders: crate::orders::tests::noop_order_service(),
            payments: crate::payments::tests::noop_payment_service(),
            webhooks: ayobantu_services::WebhookService::noop_for_test(),
        });
        (router, admin_token, customer_token)
    }

    #[tokio::test]
    async fn programs_and_packages_crud_and_public_slug() {
        let (app, admin_token, customer_token) = setup_app().await;

        // Customer forbidden on admin create program
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/admin/programs")
                    .header(AUTHORIZATION, format!("Bearer {customer_token}"))
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({"name":"BantuJaga","slug":"bantujaga","status":"active"})
                            .to_string(),
                    ))
                    .unwrap_or_default(),
            )
            .await;
        assert_eq!(resp.map(|r| r.status()).ok(), Some(StatusCode::FORBIDDEN));

        // Admin creates program
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/admin/programs")
                    .header(AUTHORIZATION, format!("Bearer {admin_token}"))
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "name": "BantuJaga",
                            "slug": "bantujaga",
                            "summary": "Air mineral untuk penjaga pasien",
                            "status": "active"
                        })
                        .to_string(),
                    ))
                    .unwrap_or_default(),
            )
            .await;
        let Some(resp) = resp.ok() else {
            panic!("request failed");
        };
        assert_eq!(resp.status(), StatusCode::CREATED);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap_or_default();
        let Ok(prog): Result<ProgramResponse, _> = serde_json::from_slice(&bytes) else {
            panic!("valid program json");
        };

        // Admin creates package with cost_price & daily_stock
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/admin/packages")
                    .header(AUTHORIZATION, format!("Bearer {admin_token}"))
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "program_id": prog.id,
                            "name": "Paket Air Penjaga Pasien",
                            "contents": "3 botol × 1,5 L",
                            "price": 30000,
                            "cost_price": 19000,
                            "daily_stock": 50
                        })
                        .to_string(),
                    ))
                    .unwrap_or_default(),
            )
            .await;
        let Some(resp) = resp.ok() else {
            panic!("request failed");
        };
        assert_eq!(resp.status(), StatusCode::CREATED);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap_or_default();
        let Ok(pkg): Result<PackageResponse, _> = serde_json::from_slice(&bytes) else {
            panic!("valid package json");
        };
        assert_eq!(pkg.price, Rupiah(30000));
        assert_eq!(pkg.cost_price, Rupiah(19000));
        assert_eq!(pkg.daily_stock, Some(50));

        // Public GET /api/v1/programs/{slug} includes delivered_packages & active packages
        let resp = app
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/v1/programs/bantujaga")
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
        let Ok(detail): Result<PublicProgramDetailResponse, _> = serde_json::from_slice(&bytes)
        else {
            panic!("valid public program json");
        };
        assert_eq!(detail.program.slug, "bantujaga");
        assert_eq!(detail.packages.len(), 1);
        assert_eq!(detail.delivered_packages, 12);
    }

    #[tokio::test]
    async fn programs_validation_rejects_negative_cost_and_zero_price() {
        let (app, admin_token, _) = setup_app().await;

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/admin/programs")
                    .header(AUTHORIZATION, format!("Bearer {admin_token}"))
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({"name":"BantuJaga","slug":"bj","status":"active"}).to_string(),
                    ))
                    .unwrap_or_default(),
            )
            .await;
        let Some(resp) = resp.ok() else {
            panic!("request failed");
        };
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap_or_default();
        let Ok(prog): Result<ProgramResponse, _> = serde_json::from_slice(&bytes) else {
            panic!("valid program json");
        };

        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/admin/packages")
                    .header(AUTHORIZATION, format!("Bearer {admin_token}"))
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "program_id": prog.id,
                            "name": "Paket Invalid",
                            "contents": "1 botol",
                            "price": 0,
                            "cost_price": -1000
                        })
                        .to_string(),
                    ))
                    .unwrap_or_default(),
            )
            .await;
        assert_eq!(resp.map(|r| r.status()).ok(), Some(StatusCode::BAD_REQUEST));
    }
}
