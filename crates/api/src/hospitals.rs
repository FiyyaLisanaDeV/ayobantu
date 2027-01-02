//! Golden Pattern REST API handlers for `hospitals` & `wards` (`docs/03-api-contract.md` §2.2 & §2.7).
//!
//! - Public: `GET /api/v1/hospitals`
//! - Admin (`RequireAdmin` + 2FA TOTP): CRUD `/api/v1/admin/hospitals` & `/api/v1/admin/wards`

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use ayobantu_domain::ApiErrorResponse;
use ayobantu_services::{
    CreateHospitalInput, CreateWardInput, HospitalRecord, UpdateHospitalInput, UpdateWardInput,
    WardRecord,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::ApiState;
use crate::error::ApiError;
use crate::rbac::RequireAdmin;

/// Query parameters for cursor-paginated listings.
#[derive(Debug, Default, Deserialize, IntoParams)]
pub struct PaginationQuery {
    /// Maximum items per page (1..=100, default 20).
    pub limit: Option<i64>,
    /// Opaque base64 cursor returned by the previous page.
    pub cursor: Option<String>,
}

/// Query parameters for listing wards.
#[derive(Debug, Default, Deserialize, IntoParams)]
pub struct WardListQuery {
    /// Optional hospital ID filter.
    pub hospital_id: Option<Uuid>,
    /// Maximum items per page (1..=100, default 20).
    pub limit: Option<i64>,
    /// Opaque base64 cursor returned by the previous page.
    pub cursor: Option<String>,
}

/// Public hospital summary item (`GET /api/v1/hospitals`).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PublicHospitalItem {
    pub id: Uuid,
    pub name: String,
    pub city: String,
    pub daily_quota: i32,
}

impl From<HospitalRecord> for PublicHospitalItem {
    fn from(r: HospitalRecord) -> Self {
        Self {
            id: r.id,
            name: r.name,
            city: r.city,
            daily_quota: r.daily_quota,
        }
    }
}

/// Cursor-paginated response for public hospital list.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PublicHospitalListResponse {
    pub items: Vec<PublicHospitalItem>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

/// Full hospital representation for admin endpoints.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct HospitalResponse {
    pub id: Uuid,
    pub name: String,
    pub city: String,
    pub address: String,
    pub daily_quota: i32,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<HospitalRecord> for HospitalResponse {
    fn from(r: HospitalRecord) -> Self {
        Self {
            id: r.id,
            name: r.name,
            city: r.city,
            address: r.address,
            daily_quota: r.daily_quota,
            is_active: r.is_active,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

/// Cursor-paginated response for admin hospital list.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AdminHospitalListResponse {
    pub items: Vec<HospitalResponse>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

fn default_true() -> bool {
    true
}

/// Request body for creating a hospital.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateHospitalRequest {
    pub name: String,
    pub city: String,
    #[serde(default)]
    pub address: String,
    pub daily_quota: i32,
    #[serde(default = "default_true")]
    pub is_active: bool,
}

/// Request body for updating a hospital.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateHospitalRequest {
    pub name: Option<String>,
    pub city: Option<String>,
    pub address: Option<String>,
    pub daily_quota: Option<i32>,
    pub is_active: Option<bool>,
}

/// Full ward representation for admin endpoints.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct WardResponse {
    pub id: Uuid,
    pub hospital_id: Uuid,
    pub name: String,
    pub capacity: i32,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<WardRecord> for WardResponse {
    fn from(r: WardRecord) -> Self {
        Self {
            id: r.id,
            hospital_id: r.hospital_id,
            name: r.name,
            capacity: r.capacity,
            is_active: r.is_active,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

/// Cursor-paginated response for admin ward list.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct WardListResponse {
    pub items: Vec<WardResponse>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

/// Request body for creating a ward.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateWardRequest {
    pub hospital_id: Uuid,
    pub name: String,
    #[serde(default)]
    pub capacity: i32,
    #[serde(default = "default_true")]
    pub is_active: bool,
}

/// Request body for updating a ward.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateWardRequest {
    pub name: Option<String>,
    pub capacity: Option<i32>,
    pub is_active: Option<bool>,
}

/// `GET /api/v1/hospitals` — Public listing of active partner hospitals.
#[utoipa::path(
    get,
    path = "/api/v1/hospitals",
    tag = "public",
    params(PaginationQuery),
    responses(
        (status = 200, description = "Daftar rumah sakit aktif", body = PublicHospitalListResponse),
        (status = 422, description = "Cursor tidak valid", body = ApiErrorResponse)
    )
)]
pub async fn list_public_hospitals(
    State(state): State<ApiState>,
    Query(query): Query<PaginationQuery>,
) -> Result<Json<PublicHospitalListResponse>, ApiError> {
    let page = state
        .hospitals
        .list_active_hospitals(query.limit, query.cursor.as_deref())
        .await?;
    Ok(Json(PublicHospitalListResponse {
        items: page.items.into_iter().map(Into::into).collect(),
        next_cursor: page.next_cursor,
        has_more: page.has_more,
    }))
}

/// `GET /api/v1/admin/hospitals` — Admin listing of all hospitals (including inactive).
#[utoipa::path(
    get,
    path = "/api/v1/admin/hospitals",
    tag = "admin-hospitals",
    security(("bearer_auth" = [])),
    params(PaginationQuery),
    responses(
        (status = 200, description = "Daftar seluruh rumah sakit", body = AdminHospitalListResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_list_hospitals(
    _admin: RequireAdmin,
    State(state): State<ApiState>,
    Query(query): Query<PaginationQuery>,
) -> Result<Json<AdminHospitalListResponse>, ApiError> {
    let page = state
        .hospitals
        .list_all_hospitals(query.limit, query.cursor.as_deref())
        .await?;
    Ok(Json(AdminHospitalListResponse {
        items: page.items.into_iter().map(Into::into).collect(),
        next_cursor: page.next_cursor,
        has_more: page.has_more,
    }))
}

/// `GET /api/v1/admin/hospitals/{id}` — Admin get hospital detail.
#[utoipa::path(
    get,
    path = "/api/v1/admin/hospitals/{id}",
    tag = "admin-hospitals",
    security(("bearer_auth" = [])),
    params(("id" = Uuid, Path, description = "ID rumah sakit")),
    responses(
        (status = 200, description = "Detail rumah sakit", body = HospitalResponse),
        (status = 404, description = "Rumah sakit tidak ditemukan", body = ApiErrorResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_get_hospital(
    _admin: RequireAdmin,
    State(state): State<ApiState>,
    Path(id): Path<Uuid>,
) -> Result<Json<HospitalResponse>, ApiError> {
    let rec = state.hospitals.get_hospital(id).await?;
    Ok(Json(rec.into()))
}

/// `POST /api/v1/admin/hospitals` — Admin create hospital (transactional + audit log).
#[utoipa::path(
    post,
    path = "/api/v1/admin/hospitals",
    tag = "admin-hospitals",
    security(("bearer_auth" = [])),
    request_body = CreateHospitalRequest,
    responses(
        (status = 201, description = "Rumah sakit dibuat", body = HospitalResponse),
        (status = 400, description = "Validasi gagal", body = ApiErrorResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_create_hospital(
    RequireAdmin(admin): RequireAdmin,
    State(state): State<ApiState>,
    Json(req): Json<CreateHospitalRequest>,
) -> Result<(StatusCode, Json<HospitalResponse>), ApiError> {
    let rec = state
        .hospitals
        .create_hospital(
            admin.user_id,
            CreateHospitalInput {
                name: req.name,
                city: req.city,
                address: req.address,
                daily_quota: req.daily_quota,
                is_active: req.is_active,
            },
        )
        .await?;
    Ok((StatusCode::CREATED, Json(rec.into())))
}

/// `PUT /api/v1/admin/hospitals/{id}` — Admin update hospital (transactional + audit log).
#[utoipa::path(
    put,
    path = "/api/v1/admin/hospitals/{id}",
    tag = "admin-hospitals",
    security(("bearer_auth" = [])),
    params(("id" = Uuid, Path, description = "ID rumah sakit")),
    request_body = UpdateHospitalRequest,
    responses(
        (status = 200, description = "Rumah sakit diperbarui", body = HospitalResponse),
        (status = 404, description = "Rumah sakit tidak ditemukan", body = ApiErrorResponse),
        (status = 400, description = "Validasi gagal", body = ApiErrorResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_update_hospital(
    RequireAdmin(admin): RequireAdmin,
    State(state): State<ApiState>,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateHospitalRequest>,
) -> Result<Json<HospitalResponse>, ApiError> {
    let rec = state
        .hospitals
        .update_hospital(
            admin.user_id,
            id,
            UpdateHospitalInput {
                name: req.name,
                city: req.city,
                address: req.address,
                daily_quota: req.daily_quota,
                is_active: req.is_active,
            },
        )
        .await?;
    Ok(Json(rec.into()))
}

/// `DELETE /api/v1/admin/hospitals/{id}` — Admin soft-deactivate hospital (transactional + audit log).
#[utoipa::path(
    delete,
    path = "/api/v1/admin/hospitals/{id}",
    tag = "admin-hospitals",
    security(("bearer_auth" = [])),
    params(("id" = Uuid, Path, description = "ID rumah sakit")),
    responses(
        (status = 204, description = "Rumah sakit dinonaktifkan"),
        (status = 404, description = "Rumah sakit tidak ditemukan", body = ApiErrorResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_delete_hospital(
    RequireAdmin(admin): RequireAdmin,
    State(state): State<ApiState>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    state.hospitals.delete_hospital(admin.user_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/v1/admin/wards` — Admin listing of wards optionally filtered by `hospital_id`.
#[utoipa::path(
    get,
    path = "/api/v1/admin/wards",
    tag = "admin-wards",
    security(("bearer_auth" = [])),
    params(WardListQuery),
    responses(
        (status = 200, description = "Daftar bangsal", body = WardListResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_list_wards(
    _admin: RequireAdmin,
    State(state): State<ApiState>,
    Query(query): Query<WardListQuery>,
) -> Result<Json<WardListResponse>, ApiError> {
    let page = state
        .hospitals
        .list_wards(query.hospital_id, query.limit, query.cursor.as_deref())
        .await?;
    Ok(Json(WardListResponse {
        items: page.items.into_iter().map(Into::into).collect(),
        next_cursor: page.next_cursor,
        has_more: page.has_more,
    }))
}

/// `GET /api/v1/admin/wards/{id}` — Admin get ward detail.
#[utoipa::path(
    get,
    path = "/api/v1/admin/wards/{id}",
    tag = "admin-wards",
    security(("bearer_auth" = [])),
    params(("id" = Uuid, Path, description = "ID bangsal")),
    responses(
        (status = 200, description = "Detail bangsal", body = WardResponse),
        (status = 404, description = "Bangsal tidak ditemukan", body = ApiErrorResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_get_ward(
    _admin: RequireAdmin,
    State(state): State<ApiState>,
    Path(id): Path<Uuid>,
) -> Result<Json<WardResponse>, ApiError> {
    let rec = state.hospitals.get_ward(id).await?;
    Ok(Json(rec.into()))
}

/// `POST /api/v1/admin/wards` — Admin create ward (transactional + audit log).
#[utoipa::path(
    post,
    path = "/api/v1/admin/wards",
    tag = "admin-wards",
    security(("bearer_auth" = [])),
    request_body = CreateWardRequest,
    responses(
        (status = 201, description = "Bangsal dibuat", body = WardResponse),
        (status = 404, description = "Rumah sakit induk tidak ditemukan", body = ApiErrorResponse),
        (status = 400, description = "Validasi gagal", body = ApiErrorResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_create_ward(
    RequireAdmin(admin): RequireAdmin,
    State(state): State<ApiState>,
    Json(req): Json<CreateWardRequest>,
) -> Result<(StatusCode, Json<WardResponse>), ApiError> {
    let rec = state
        .hospitals
        .create_ward(
            admin.user_id,
            CreateWardInput {
                hospital_id: req.hospital_id,
                name: req.name,
                capacity: req.capacity,
                is_active: req.is_active,
            },
        )
        .await?;
    Ok((StatusCode::CREATED, Json(rec.into())))
}

/// `PUT /api/v1/admin/wards/{id}` — Admin update ward (transactional + audit log).
#[utoipa::path(
    put,
    path = "/api/v1/admin/wards/{id}",
    tag = "admin-wards",
    security(("bearer_auth" = [])),
    params(("id" = Uuid, Path, description = "ID bangsal")),
    request_body = UpdateWardRequest,
    responses(
        (status = 200, description = "Bangsal diperbarui", body = WardResponse),
        (status = 404, description = "Bangsal tidak ditemukan", body = ApiErrorResponse),
        (status = 400, description = "Validasi gagal", body = ApiErrorResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_update_ward(
    RequireAdmin(admin): RequireAdmin,
    State(state): State<ApiState>,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateWardRequest>,
) -> Result<Json<WardResponse>, ApiError> {
    let rec = state
        .hospitals
        .update_ward(
            admin.user_id,
            id,
            UpdateWardInput {
                name: req.name,
                capacity: req.capacity,
                is_active: req.is_active,
            },
        )
        .await?;
    Ok(Json(rec.into()))
}

/// `DELETE /api/v1/admin/wards/{id}` — Admin soft-deactivate ward (transactional + audit log).
#[utoipa::path(
    delete,
    path = "/api/v1/admin/wards/{id}",
    tag = "admin-wards",
    security(("bearer_auth" = [])),
    params(("id" = Uuid, Path, description = "ID bangsal")),
    responses(
        (status = 204, description = "Bangsal dinonaktifkan"),
        (status = 404, description = "Bangsal tidak ditemukan", body = ApiErrorResponse),
        (status = 401, description = "Belum login", body = ApiErrorResponse),
        (status = 403, description = "Bukan admin atau belum verifikasi 2FA", body = ApiErrorResponse)
    )
)]
pub async fn admin_delete_ward(
    RequireAdmin(admin): RequireAdmin,
    State(state): State<ApiState>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    state.hospitals.delete_ward(admin.user_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Arc;

    use async_trait::async_trait;
    use axum::Router;
    use axum::body::Body;
    use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
    use axum::http::{Request, StatusCode};
    use ayobantu_db::{Cursor, CursorPage, UserRecord, clamp_limit};
    use ayobantu_services::{
        ApiTokenSession, AuthConfig, AuthError, AuthService, AuthStore, HospitalService,
        HospitalServiceError, HospitalStore, InMemoryAuthStore, MockGoogleVerifier, TOTP_KEY_LEN,
        UserStore, WardStore, auth::hash_token,
    };
    use chrono::Duration;
    use serde_json::json;
    use tokio::sync::RwLock;
    use tower::ServiceExt;

    const TEST_TOTP_KEY: [u8; TOTP_KEY_LEN] = [42u8; TOTP_KEY_LEN];

    pub(crate) struct NoopHospitalStore;

    #[async_trait]
    impl HospitalStore for NoopHospitalStore {
        async fn list_active(
            &self,
            _limit: Option<i64>,
            _cursor: Option<&Cursor>,
        ) -> Result<CursorPage<HospitalRecord>, HospitalServiceError> {
            Ok(CursorPage {
                items: Vec::new(),
                next_cursor: None,
                has_more: false,
            })
        }
        async fn list_all(
            &self,
            _limit: Option<i64>,
            _cursor: Option<&Cursor>,
        ) -> Result<CursorPage<HospitalRecord>, HospitalServiceError> {
            Ok(CursorPage {
                items: Vec::new(),
                next_cursor: None,
                has_more: false,
            })
        }
        async fn find_by_id(
            &self,
            _id: Uuid,
        ) -> Result<Option<HospitalRecord>, HospitalServiceError> {
            Ok(None)
        }
        async fn create(
            &self,
            _actor_id: Uuid,
            _input: &CreateHospitalInput,
        ) -> Result<HospitalRecord, HospitalServiceError> {
            Err(HospitalServiceError::NotFound("noop".into()))
        }
        async fn update(
            &self,
            _actor_id: Uuid,
            _id: Uuid,
            _input: &UpdateHospitalInput,
        ) -> Result<Option<HospitalRecord>, HospitalServiceError> {
            Ok(None)
        }
        async fn delete(&self, _actor_id: Uuid, _id: Uuid) -> Result<bool, HospitalServiceError> {
            Ok(false)
        }
    }

    #[async_trait]
    impl WardStore for NoopHospitalStore {
        async fn list(
            &self,
            _hospital_id: Option<Uuid>,
            _limit: Option<i64>,
            _cursor: Option<&Cursor>,
        ) -> Result<CursorPage<WardRecord>, HospitalServiceError> {
            Ok(CursorPage {
                items: Vec::new(),
                next_cursor: None,
                has_more: false,
            })
        }
        async fn find_by_id(&self, _id: Uuid) -> Result<Option<WardRecord>, HospitalServiceError> {
            Ok(None)
        }
        async fn create(
            &self,
            _actor_id: Uuid,
            _input: &CreateWardInput,
        ) -> Result<WardRecord, HospitalServiceError> {
            Err(HospitalServiceError::NotFound("noop".into()))
        }
        async fn update(
            &self,
            _actor_id: Uuid,
            _id: Uuid,
            _input: &UpdateWardInput,
        ) -> Result<Option<WardRecord>, HospitalServiceError> {
            Ok(None)
        }
        async fn delete(&self, _actor_id: Uuid, _id: Uuid) -> Result<bool, HospitalServiceError> {
            Ok(false)
        }
    }

    pub(crate) fn noop_hospital_service() -> HospitalService {
        let noop = Arc::new(NoopHospitalStore);
        HospitalService::new(noop.clone(), noop)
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
    struct InMemoryMasterStore {
        hospitals: RwLock<Vec<HospitalRecord>>,
        wards: RwLock<Vec<WardRecord>>,
        audits: RwLock<Vec<(Uuid, String, String, Uuid)>>,
        tick: RwLock<i64>,
    }

    impl InMemoryMasterStore {
        async fn next_ts(&self) -> DateTime<Utc> {
            let mut t = self.tick.write().await;
            *t += 1;
            Utc::now() + Duration::milliseconds(*t)
        }
    }

    #[async_trait]
    impl HospitalStore for InMemoryMasterStore {
        async fn list_active(
            &self,
            limit: Option<i64>,
            cursor: Option<&Cursor>,
        ) -> Result<CursorPage<HospitalRecord>, HospitalServiceError> {
            let bounded = clamp_limit(limit);
            let mut items: Vec<HospitalRecord> = self
                .hospitals
                .read()
                .await
                .iter()
                .filter(|h| h.is_active)
                .filter(|h| match cursor {
                    Some(c) => (h.created_at, h.id) < (c.created_at, c.id),
                    None => true,
                })
                .cloned()
                .collect();
            items.sort_by_key(|a| std::cmp::Reverse((a.created_at, a.id)));
            items.truncate(usize::try_from(bounded.saturating_add(1)).unwrap_or(21));
            Ok(CursorPage::from_rows(items, bounded, |h| {
                Cursor::new(h.created_at, h.id)
            })?)
        }

        async fn list_all(
            &self,
            limit: Option<i64>,
            cursor: Option<&Cursor>,
        ) -> Result<CursorPage<HospitalRecord>, HospitalServiceError> {
            let bounded = clamp_limit(limit);
            let mut items: Vec<HospitalRecord> = self
                .hospitals
                .read()
                .await
                .iter()
                .filter(|h| match cursor {
                    Some(c) => (h.created_at, h.id) < (c.created_at, c.id),
                    None => true,
                })
                .cloned()
                .collect();
            items.sort_by_key(|a| std::cmp::Reverse((a.created_at, a.id)));
            items.truncate(usize::try_from(bounded.saturating_add(1)).unwrap_or(21));
            Ok(CursorPage::from_rows(items, bounded, |h| {
                Cursor::new(h.created_at, h.id)
            })?)
        }

        async fn find_by_id(
            &self,
            id: Uuid,
        ) -> Result<Option<HospitalRecord>, HospitalServiceError> {
            Ok(self
                .hospitals
                .read()
                .await
                .iter()
                .find(|h| h.id == id)
                .cloned())
        }

        async fn create(
            &self,
            actor_id: Uuid,
            input: &CreateHospitalInput,
        ) -> Result<HospitalRecord, HospitalServiceError> {
            let now = self.next_ts().await;
            let rec = HospitalRecord {
                id: Uuid::new_v4(),
                name: input.name.clone(),
                city: input.city.clone(),
                address: input.address.clone(),
                daily_quota: input.daily_quota,
                is_active: input.is_active,
                created_at: now,
                updated_at: now,
            };
            self.hospitals.write().await.push(rec.clone());
            self.audits.write().await.push((
                actor_id,
                "HOSPITAL_CREATED".into(),
                "hospitals".into(),
                rec.id,
            ));
            Ok(rec)
        }

        async fn update(
            &self,
            actor_id: Uuid,
            id: Uuid,
            input: &UpdateHospitalInput,
        ) -> Result<Option<HospitalRecord>, HospitalServiceError> {
            let mut list = self.hospitals.write().await;
            let Some(h) = list.iter_mut().find(|h| h.id == id) else {
                return Ok(None);
            };
            if let Some(v) = &input.name {
                h.name = v.clone();
            }
            if let Some(v) = &input.city {
                h.city = v.clone();
            }
            if let Some(v) = &input.address {
                h.address = v.clone();
            }
            if let Some(v) = input.daily_quota {
                h.daily_quota = v;
            }
            if let Some(v) = input.is_active {
                h.is_active = v;
            }
            h.updated_at = Utc::now();
            let updated = h.clone();
            drop(list);
            self.audits.write().await.push((
                actor_id,
                "HOSPITAL_UPDATED".into(),
                "hospitals".into(),
                id,
            ));
            Ok(Some(updated))
        }

        async fn delete(&self, actor_id: Uuid, id: Uuid) -> Result<bool, HospitalServiceError> {
            let mut list = self.hospitals.write().await;
            let Some(h) = list.iter_mut().find(|h| h.id == id) else {
                return Ok(false);
            };
            h.is_active = false;
            h.updated_at = Utc::now();
            drop(list);
            self.audits.write().await.push((
                actor_id,
                "HOSPITAL_DELETED".into(),
                "hospitals".into(),
                id,
            ));
            Ok(true)
        }
    }

    #[async_trait]
    impl WardStore for InMemoryMasterStore {
        async fn list(
            &self,
            hospital_id: Option<Uuid>,
            limit: Option<i64>,
            cursor: Option<&Cursor>,
        ) -> Result<CursorPage<WardRecord>, HospitalServiceError> {
            let bounded = clamp_limit(limit);
            let mut items: Vec<WardRecord> = self
                .wards
                .read()
                .await
                .iter()
                .filter(|w| hospital_id.is_none_or(|hid| w.hospital_id == hid))
                .filter(|w| match cursor {
                    Some(c) => (w.created_at, w.id) < (c.created_at, c.id),
                    None => true,
                })
                .cloned()
                .collect();
            items.sort_by_key(|a| std::cmp::Reverse((a.created_at, a.id)));
            items.truncate(usize::try_from(bounded.saturating_add(1)).unwrap_or(21));
            Ok(CursorPage::from_rows(items, bounded, |w| {
                Cursor::new(w.created_at, w.id)
            })?)
        }

        async fn find_by_id(&self, id: Uuid) -> Result<Option<WardRecord>, HospitalServiceError> {
            Ok(self.wards.read().await.iter().find(|w| w.id == id).cloned())
        }

        async fn create(
            &self,
            actor_id: Uuid,
            input: &CreateWardInput,
        ) -> Result<WardRecord, HospitalServiceError> {
            let now = self.next_ts().await;
            let rec = WardRecord {
                id: Uuid::new_v4(),
                hospital_id: input.hospital_id,
                name: input.name.clone(),
                capacity: input.capacity,
                is_active: input.is_active,
                created_at: now,
                updated_at: now,
            };
            self.wards.write().await.push(rec.clone());
            self.audits.write().await.push((
                actor_id,
                "WARD_CREATED".into(),
                "wards".into(),
                rec.id,
            ));
            Ok(rec)
        }

        async fn update(
            &self,
            actor_id: Uuid,
            id: Uuid,
            input: &UpdateWardInput,
        ) -> Result<Option<WardRecord>, HospitalServiceError> {
            let mut list = self.wards.write().await;
            let Some(w) = list.iter_mut().find(|w| w.id == id) else {
                return Ok(None);
            };
            if let Some(v) = &input.name {
                w.name = v.clone();
            }
            if let Some(v) = input.capacity {
                w.capacity = v;
            }
            if let Some(v) = input.is_active {
                w.is_active = v;
            }
            w.updated_at = Utc::now();
            let updated = w.clone();
            drop(list);
            self.audits
                .write()
                .await
                .push((actor_id, "WARD_UPDATED".into(), "wards".into(), id));
            Ok(Some(updated))
        }

        async fn delete(&self, actor_id: Uuid, id: Uuid) -> Result<bool, HospitalServiceError> {
            let mut list = self.wards.write().await;
            let Some(w) = list.iter_mut().find(|w| w.id == id) else {
                return Ok(false);
            };
            w.is_active = false;
            w.updated_at = Utc::now();
            drop(list);
            self.audits
                .write()
                .await
                .push((actor_id, "WARD_DELETED".into(), "wards".into(), id));
            Ok(true)
        }
    }

    async fn setup_app() -> (
        Router,
        Arc<TestUserStore>,
        Arc<InMemoryAuthStore>,
        Arc<InMemoryMasterStore>,
    ) {
        let users = Arc::new(TestUserStore::default());
        let auth_store = Arc::new(InMemoryAuthStore::default());
        let master = Arc::new(InMemoryMasterStore::default());
        let auth = AuthService::new(
            AuthConfig {
                google_client_id: "test-client".into(),
                google_jwks_url: "https://example.invalid/certs".into(),
                google_auth_mock_enabled: true,
                session_cookie_secure: false,
                api_token_ttl_secs: 3600,
                web_session_ttl_secs: 3600,
                auth_rate_limit_max: 50,
                auth_rate_limit_window_secs: 60,
                totp_encryption_key: Some(TEST_TOTP_KEY),
            },
            users.clone(),
            auth_store.clone(),
            Arc::new(MockGoogleVerifier),
        );
        let hospitals = HospitalService::new(master.clone(), master.clone());
        let app = crate::api_router(ApiState {
            auth,
            hospitals,
            programs: crate::programs::tests::noop_program_service(),
            home: crate::home::tests::noop_home_service(),
            orders: crate::orders::tests::noop_order_service(),
            payments: crate::payments::tests::noop_payment_service(),
            webhooks: ayobantu_services::WebhookService::noop_for_test(),
        });
        (app, users, auth_store, master)
    }

    async fn issue(store: &InMemoryAuthStore, user: &UserRecord, token: &str, totp_verified: bool) {
        let _ = store
            .put_api_token(
                &hash_token(token),
                &ApiTokenSession {
                    user_id: user.id,
                    role: user.parsed_role(),
                    totp_verified,
                },
                3600,
            )
            .await;
    }

    #[tokio::test]
    async fn hospitals_and_wards_crud_happy_path_pagination_and_audit() {
        let (app, users, auth_store, master) = setup_app().await;
        let admin = users.seed("admin", "admin@ayobantu.local", true).await;
        issue(&auth_store, &admin, "tok-admin-ok", true).await;

        // Create 2 hospitals
        let create_1 = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/admin/hospitals")
                    .header(AUTHORIZATION, "Bearer tok-admin-ok")
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "name": "RSUD Abunawas Kendari",
                            "city": "Kendari",
                            "address": "Jl. Kapten Piere Tendean",
                            "daily_quota": 50
                        })
                        .to_string(),
                    ))
                    .unwrap_or_default(),
            )
            .await;
        let Ok(resp_1) = create_1;
        assert_eq!(resp_1.status(), StatusCode::CREATED);
        let h1_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(resp_1.into_body(), usize::MAX)
                .await
                .unwrap_or_default(),
        )
        .unwrap_or_default();
        let h1_id = h1_json["id"].as_str().unwrap_or_default().to_string();

        let create_2 = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/admin/hospitals")
                    .header(AUTHORIZATION, "Bearer tok-admin-ok")
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "name": "RSUD Bahteramas",
                            "city": "Kendari",
                            "daily_quota": 30
                        })
                        .to_string(),
                    ))
                    .unwrap_or_default(),
            )
            .await;
        assert_eq!(create_2.ok().map(|r| r.status()), Some(StatusCode::CREATED));

        // Public GET /api/v1/hospitals with cursor pagination (limit=1)
        let page1 = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/hospitals?limit=1")
                    .body(Body::empty())
                    .unwrap_or_default(),
            )
            .await;
        let Ok(p1_resp) = page1;
        assert_eq!(p1_resp.status(), StatusCode::OK);
        let p1_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(p1_resp.into_body(), usize::MAX)
                .await
                .unwrap_or_default(),
        )
        .unwrap_or_default();
        assert_eq!(p1_json["items"].as_array().map(Vec::len), Some(1));
        assert_eq!(p1_json["has_more"], true);
        let next_cursor = p1_json["next_cursor"].as_str().unwrap_or_default();
        assert!(!next_cursor.is_empty());

        let page2 = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/hospitals?limit=1&cursor={next_cursor}"))
                    .body(Body::empty())
                    .unwrap_or_default(),
            )
            .await;
        let Ok(p2_resp) = page2;
        assert_eq!(p2_resp.status(), StatusCode::OK);
        let p2_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(p2_resp.into_body(), usize::MAX)
                .await
                .unwrap_or_default(),
        )
        .unwrap_or_default();
        assert_eq!(p2_json["items"].as_array().map(Vec::len), Some(1));
        assert_eq!(p2_json["has_more"], false);

        // Update hospital daily_quota
        let update_h = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/v1/admin/hospitals/{h1_id}"))
                    .header(AUTHORIZATION, "Bearer tok-admin-ok")
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(json!({ "daily_quota": 75 }).to_string()))
                    .unwrap_or_default(),
            )
            .await;
        let Ok(upd_resp) = update_h;
        assert_eq!(upd_resp.status(), StatusCode::OK);
        let upd_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(upd_resp.into_body(), usize::MAX)
                .await
                .unwrap_or_default(),
        )
        .unwrap_or_default();
        assert_eq!(upd_json["daily_quota"], 75);

        // Create, list, update, delete ward
        let create_w = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/admin/wards")
                    .header(AUTHORIZATION, "Bearer tok-admin-ok")
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "hospital_id": h1_id,
                            "name": "Bangsal Melati",
                            "capacity": 20
                        })
                        .to_string(),
                    ))
                    .unwrap_or_default(),
            )
            .await;
        let Ok(w_resp) = create_w;
        assert_eq!(w_resp.status(), StatusCode::CREATED);
        let w_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(w_resp.into_body(), usize::MAX)
                .await
                .unwrap_or_default(),
        )
        .unwrap_or_default();
        let w_id = w_json["id"].as_str().unwrap_or_default().to_string();

        let list_w = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/admin/wards?hospital_id={h1_id}"))
                    .header(AUTHORIZATION, "Bearer tok-admin-ok")
                    .body(Body::empty())
                    .unwrap_or_default(),
            )
            .await;
        let Ok(lw_resp) = list_w;
        assert_eq!(lw_resp.status(), StatusCode::OK);
        let lw_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(lw_resp.into_body(), usize::MAX)
                .await
                .unwrap_or_default(),
        )
        .unwrap_or_default();
        assert_eq!(lw_json["items"].as_array().map(Vec::len), Some(1));

        let upd_w = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/v1/admin/wards/{w_id}"))
                    .header(AUTHORIZATION, "Bearer tok-admin-ok")
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(json!({ "capacity": 28 }).to_string()))
                    .unwrap_or_default(),
            )
            .await;
        assert_eq!(upd_w.ok().map(|r| r.status()), Some(StatusCode::OK));

        let del_w = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/v1/admin/wards/{w_id}"))
                    .header(AUTHORIZATION, "Bearer tok-admin-ok")
                    .body(Body::empty())
                    .unwrap_or_default(),
            )
            .await;
        assert_eq!(del_w.ok().map(|r| r.status()), Some(StatusCode::NO_CONTENT));

        let del_h = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/v1/admin/hospitals/{h1_id}"))
                    .header(AUTHORIZATION, "Bearer tok-admin-ok")
                    .body(Body::empty())
                    .unwrap_or_default(),
            )
            .await;
        assert_eq!(del_h.ok().map(|r| r.status()), Some(StatusCode::NO_CONTENT));

        // Verify audit trail recorded for create/update/delete
        let actions: Vec<String> = master
            .audits
            .read()
            .await
            .iter()
            .map(|(_, a, _, _)| a.clone())
            .collect();
        assert_eq!(
            actions,
            vec![
                "HOSPITAL_CREATED",
                "HOSPITAL_CREATED",
                "HOSPITAL_UPDATED",
                "WARD_CREATED",
                "WARD_UPDATED",
                "WARD_DELETED",
                "HOSPITAL_DELETED",
            ]
        );
    }

    #[tokio::test]
    async fn hospitals_validation_rejects_negative_daily_quota_and_capacity() {
        let (app, users, auth_store, _master) = setup_app().await;
        let admin = users.seed("admin", "admin-val@ayobantu.local", true).await;
        issue(&auth_store, &admin, "tok-admin-val", true).await;

        let bad_hospital = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/admin/hospitals")
                    .header(AUTHORIZATION, "Bearer tok-admin-val")
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "name": "RS Kuota Negatif",
                            "city": "Kendari",
                            "daily_quota": -5
                        })
                        .to_string(),
                    ))
                    .unwrap_or_default(),
            )
            .await;
        let Ok(resp) = bad_hospital;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(resp.into_body(), usize::MAX)
                .await
                .unwrap_or_default(),
        )
        .unwrap_or_default();
        assert_eq!(body["code"], "VALIDATION_ERROR");

        // Create valid hospital then reject negative ward capacity
        let ok_h = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/admin/hospitals")
                    .header(AUTHORIZATION, "Bearer tok-admin-val")
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "name": "RS Valid",
                            "city": "Kendari",
                            "daily_quota": 0
                        })
                        .to_string(),
                    ))
                    .unwrap_or_default(),
            )
            .await;
        let Ok(ok_h_resp) = ok_h;
        assert_eq!(ok_h_resp.status(), StatusCode::CREATED);
        let h_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(ok_h_resp.into_body(), usize::MAX)
                .await
                .unwrap_or_default(),
        )
        .unwrap_or_default();
        let hid = h_json["id"].as_str().unwrap_or_default();

        let bad_ward = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/admin/wards")
                    .header(AUTHORIZATION, "Bearer tok-admin-val")
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "hospital_id": hid,
                            "name": "Bangsal Negatif",
                            "capacity": -1
                        })
                        .to_string(),
                    ))
                    .unwrap_or_default(),
            )
            .await;
        assert_eq!(
            bad_ward.ok().map(|r| r.status()),
            Some(StatusCode::BAD_REQUEST)
        );
    }

    #[tokio::test]
    async fn hospitals_admin_routes_enforce_rbac_and_2fa() {
        let (app, users, auth_store, _master) = setup_app().await;
        let customer = users.seed("customer", "cust@ayobantu.local", false).await;
        let manager = users.seed("manager", "mgr@ayobantu.local", true).await;
        let admin_no_2fa = users.seed("admin", "adm-no2fa@ayobantu.local", true).await;

        issue(&auth_store, &customer, "tok-cust", false).await;
        issue(&auth_store, &manager, "tok-mgr", true).await;
        issue(&auth_store, &admin_no_2fa, "tok-adm-no2fa", false).await;

        // Public GET works without auth
        let pub_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/hospitals")
                    .body(Body::empty())
                    .unwrap_or_default(),
            )
            .await;
        assert_eq!(pub_res.ok().map(|r| r.status()), Some(StatusCode::OK));

        // Admin routes reject missing token (401)
        let unauth = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/admin/hospitals")
                    .body(Body::empty())
                    .unwrap_or_default(),
            )
            .await;
        assert_eq!(
            unauth.ok().map(|r| r.status()),
            Some(StatusCode::UNAUTHORIZED)
        );

        // Non-admin roles rejected with 403 FORBIDDEN
        for tok in ["tok-cust", "tok-mgr"] {
            let res = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/v1/admin/hospitals")
                        .header(AUTHORIZATION, format!("Bearer {tok}"))
                        .body(Body::empty())
                        .unwrap_or_default(),
                )
                .await;
            assert_eq!(res.ok().map(|r| r.status()), Some(StatusCode::FORBIDDEN));
        }

        // Admin without verified 2FA rejected with 403 TOTP_REQUIRED
        let no_2fa = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/admin/wards")
                    .header(AUTHORIZATION, "Bearer tok-adm-no2fa")
                    .body(Body::empty())
                    .unwrap_or_default(),
            )
            .await;
        let Ok(resp) = no_2fa;
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
        let body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(resp.into_body(), usize::MAX)
                .await
                .unwrap_or_default(),
        )
        .unwrap_or_default();
        assert_eq!(body["code"], "TOTP_REQUIRED");
    }
}
