//! Golden Pattern service layer for `hospitals` and `wards`.
//!
//! Enforces domain validation (`daily_quota >= 0`, `capacity >= 0`, non-empty names) before
//! delegating to transactional repositories that write `audit_logs`.

use std::sync::Arc;

use async_trait::async_trait;
use ayobantu_db::{
    CreateHospitalInput, CreateWardInput, Cursor, CursorPage, DbError, HospitalRecord,
    HospitalRepo, UpdateHospitalInput, UpdateWardInput, WardRecord, WardRepo,
};
use thiserror::Error;
use uuid::Uuid;

/// Errors returned by `HospitalService` operations.
#[derive(Debug, Error)]
pub enum HospitalServiceError {
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    NotFound(String),
    #[error("database error: {0}")]
    Database(String),
}

impl From<DbError> for HospitalServiceError {
    fn from(err: DbError) -> Self {
        match err {
            DbError::InvalidInput(msg) => Self::Validation(msg),
            other => Self::Database(other.to_string()),
        }
    }
}

/// Abstract persistence boundary for `hospitals` (implemented by `HospitalRepo` and test doubles).
#[async_trait]
pub trait HospitalStore: Send + Sync {
    async fn list_active(
        &self,
        limit: Option<i64>,
        cursor: Option<&Cursor>,
    ) -> Result<CursorPage<HospitalRecord>, HospitalServiceError>;

    async fn list_all(
        &self,
        limit: Option<i64>,
        cursor: Option<&Cursor>,
    ) -> Result<CursorPage<HospitalRecord>, HospitalServiceError>;

    async fn find_by_id(&self, id: Uuid) -> Result<Option<HospitalRecord>, HospitalServiceError>;

    async fn create(
        &self,
        actor_id: Uuid,
        input: &CreateHospitalInput,
    ) -> Result<HospitalRecord, HospitalServiceError>;

    async fn update(
        &self,
        actor_id: Uuid,
        id: Uuid,
        input: &UpdateHospitalInput,
    ) -> Result<Option<HospitalRecord>, HospitalServiceError>;

    async fn delete(&self, actor_id: Uuid, id: Uuid) -> Result<bool, HospitalServiceError>;
}

/// Abstract persistence boundary for `wards` (implemented by `WardRepo` and test doubles).
#[async_trait]
pub trait WardStore: Send + Sync {
    async fn list(
        &self,
        hospital_id: Option<Uuid>,
        limit: Option<i64>,
        cursor: Option<&Cursor>,
    ) -> Result<CursorPage<WardRecord>, HospitalServiceError>;

    async fn find_by_id(&self, id: Uuid) -> Result<Option<WardRecord>, HospitalServiceError>;

    async fn create(
        &self,
        actor_id: Uuid,
        input: &CreateWardInput,
    ) -> Result<WardRecord, HospitalServiceError>;

    async fn update(
        &self,
        actor_id: Uuid,
        id: Uuid,
        input: &UpdateWardInput,
    ) -> Result<Option<WardRecord>, HospitalServiceError>;

    async fn delete(&self, actor_id: Uuid, id: Uuid) -> Result<bool, HospitalServiceError>;
}

#[async_trait]
impl HospitalStore for HospitalRepo {
    async fn list_active(
        &self,
        limit: Option<i64>,
        cursor: Option<&Cursor>,
    ) -> Result<CursorPage<HospitalRecord>, HospitalServiceError> {
        Ok(HospitalRepo::list_active(self, limit, cursor).await?)
    }

    async fn list_all(
        &self,
        limit: Option<i64>,
        cursor: Option<&Cursor>,
    ) -> Result<CursorPage<HospitalRecord>, HospitalServiceError> {
        Ok(HospitalRepo::list_all(self, limit, cursor).await?)
    }

    async fn find_by_id(&self, id: Uuid) -> Result<Option<HospitalRecord>, HospitalServiceError> {
        Ok(HospitalRepo::find_by_id(self, id).await?)
    }

    async fn create(
        &self,
        actor_id: Uuid,
        input: &CreateHospitalInput,
    ) -> Result<HospitalRecord, HospitalServiceError> {
        Ok(HospitalRepo::create(self, Some(actor_id), input).await?)
    }

    async fn update(
        &self,
        actor_id: Uuid,
        id: Uuid,
        input: &UpdateHospitalInput,
    ) -> Result<Option<HospitalRecord>, HospitalServiceError> {
        Ok(HospitalRepo::update(self, Some(actor_id), id, input).await?)
    }

    async fn delete(&self, actor_id: Uuid, id: Uuid) -> Result<bool, HospitalServiceError> {
        Ok(HospitalRepo::delete(self, Some(actor_id), id).await?)
    }
}

#[async_trait]
impl WardStore for WardRepo {
    async fn list(
        &self,
        hospital_id: Option<Uuid>,
        limit: Option<i64>,
        cursor: Option<&Cursor>,
    ) -> Result<CursorPage<WardRecord>, HospitalServiceError> {
        Ok(WardRepo::list(self, hospital_id, limit, cursor).await?)
    }

    async fn find_by_id(&self, id: Uuid) -> Result<Option<WardRecord>, HospitalServiceError> {
        Ok(WardRepo::find_by_id(self, id).await?)
    }

    async fn create(
        &self,
        actor_id: Uuid,
        input: &CreateWardInput,
    ) -> Result<WardRecord, HospitalServiceError> {
        Ok(WardRepo::create(self, Some(actor_id), input).await?)
    }

    async fn update(
        &self,
        actor_id: Uuid,
        id: Uuid,
        input: &UpdateWardInput,
    ) -> Result<Option<WardRecord>, HospitalServiceError> {
        Ok(WardRepo::update(self, Some(actor_id), id, input).await?)
    }

    async fn delete(&self, actor_id: Uuid, id: Uuid) -> Result<bool, HospitalServiceError> {
        Ok(WardRepo::delete(self, Some(actor_id), id).await?)
    }
}

/// Service orchestrating `hospitals` and `wards` validation and transactional CRUD.
#[derive(Clone)]
pub struct HospitalService {
    hospitals: Arc<dyn HospitalStore>,
    wards: Arc<dyn WardStore>,
}

impl HospitalService {
    pub fn new(hospitals: Arc<dyn HospitalStore>, wards: Arc<dyn WardStore>) -> Self {
        Self { hospitals, wards }
    }

    fn parse_cursor(raw: Option<&str>) -> Result<Option<Cursor>, HospitalServiceError> {
        match raw.map(str::trim).filter(|s| !s.is_empty()) {
            Some(token) => Ok(Some(Cursor::decode(token)?)),
            None => Ok(None),
        }
    }

    fn validate_non_empty(value: &str, label: &str) -> Result<String, HospitalServiceError> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(HospitalServiceError::Validation(format!(
                "{label} tidak boleh kosong."
            )));
        }
        Ok(trimmed.to_string())
    }

    fn validate_daily_quota(quota: i32) -> Result<i32, HospitalServiceError> {
        if quota < 0 {
            return Err(HospitalServiceError::Validation(
                "Kuota harian rumah sakit tidak boleh negatif.".into(),
            ));
        }
        Ok(quota)
    }

    fn validate_capacity(capacity: i32) -> Result<i32, HospitalServiceError> {
        if capacity < 0 {
            return Err(HospitalServiceError::Validation(
                "Kapasitas bangsal tidak boleh negatif.".into(),
            ));
        }
        Ok(capacity)
    }

    /// Public listing of active hospitals with opaque cursor pagination.
    pub async fn list_active_hospitals(
        &self,
        limit: Option<i64>,
        cursor: Option<&str>,
    ) -> Result<CursorPage<HospitalRecord>, HospitalServiceError> {
        let decoded = Self::parse_cursor(cursor)?;
        self.hospitals.list_active(limit, decoded.as_ref()).await
    }

    /// Admin listing of all hospitals with opaque cursor pagination.
    pub async fn list_all_hospitals(
        &self,
        limit: Option<i64>,
        cursor: Option<&str>,
    ) -> Result<CursorPage<HospitalRecord>, HospitalServiceError> {
        let decoded = Self::parse_cursor(cursor)?;
        self.hospitals.list_all(limit, decoded.as_ref()).await
    }

    /// Retrieves a single hospital or returns `NotFound`.
    pub async fn get_hospital(&self, id: Uuid) -> Result<HospitalRecord, HospitalServiceError> {
        self.hospitals
            .find_by_id(id)
            .await?
            .ok_or_else(|| HospitalServiceError::NotFound("Rumah sakit tidak ditemukan.".into()))
    }

    /// Validates and creates a hospital with transactional audit logging.
    pub async fn create_hospital(
        &self,
        actor_id: Uuid,
        input: CreateHospitalInput,
    ) -> Result<HospitalRecord, HospitalServiceError> {
        let validated = CreateHospitalInput {
            name: Self::validate_non_empty(&input.name, "Nama rumah sakit")?,
            city: Self::validate_non_empty(&input.city, "Kota rumah sakit")?,
            address: input.address.trim().to_string(),
            daily_quota: Self::validate_daily_quota(input.daily_quota)?,
            is_active: input.is_active,
        };
        self.hospitals.create(actor_id, &validated).await
    }

    /// Validates and updates a hospital with transactional audit logging.
    pub async fn update_hospital(
        &self,
        actor_id: Uuid,
        id: Uuid,
        input: UpdateHospitalInput,
    ) -> Result<HospitalRecord, HospitalServiceError> {
        let validated = UpdateHospitalInput {
            name: input
                .name
                .as_deref()
                .map(|v| Self::validate_non_empty(v, "Nama rumah sakit"))
                .transpose()?,
            city: input
                .city
                .as_deref()
                .map(|v| Self::validate_non_empty(v, "Kota rumah sakit"))
                .transpose()?,
            address: input.address.as_deref().map(|v| v.trim().to_string()),
            daily_quota: input
                .daily_quota
                .map(Self::validate_daily_quota)
                .transpose()?,
            is_active: input.is_active,
        };
        self.hospitals
            .update(actor_id, id, &validated)
            .await?
            .ok_or_else(|| HospitalServiceError::NotFound("Rumah sakit tidak ditemukan.".into()))
    }

    /// Soft-deactivates a hospital with transactional audit logging.
    pub async fn delete_hospital(
        &self,
        actor_id: Uuid,
        id: Uuid,
    ) -> Result<(), HospitalServiceError> {
        if !self.hospitals.delete(actor_id, id).await? {
            return Err(HospitalServiceError::NotFound(
                "Rumah sakit tidak ditemukan.".into(),
            ));
        }
        Ok(())
    }

    /// Lists wards optionally filtered by `hospital_id` with opaque cursor pagination.
    pub async fn list_wards(
        &self,
        hospital_id: Option<Uuid>,
        limit: Option<i64>,
        cursor: Option<&str>,
    ) -> Result<CursorPage<WardRecord>, HospitalServiceError> {
        let decoded = Self::parse_cursor(cursor)?;
        self.wards.list(hospital_id, limit, decoded.as_ref()).await
    }

    /// Retrieves a single ward or returns `NotFound`.
    pub async fn get_ward(&self, id: Uuid) -> Result<WardRecord, HospitalServiceError> {
        self.wards
            .find_by_id(id)
            .await?
            .ok_or_else(|| HospitalServiceError::NotFound("Bangsal tidak ditemukan.".into()))
    }

    /// Validates and creates a ward ensuring its parent hospital exists.
    pub async fn create_ward(
        &self,
        actor_id: Uuid,
        input: CreateWardInput,
    ) -> Result<WardRecord, HospitalServiceError> {
        if self
            .hospitals
            .find_by_id(input.hospital_id)
            .await?
            .is_none()
        {
            return Err(HospitalServiceError::NotFound(
                "Rumah sakit induk tidak ditemukan.".into(),
            ));
        }
        let validated = CreateWardInput {
            hospital_id: input.hospital_id,
            name: Self::validate_non_empty(&input.name, "Nama bangsal")?,
            capacity: Self::validate_capacity(input.capacity)?,
            is_active: input.is_active,
        };
        self.wards.create(actor_id, &validated).await
    }

    /// Validates and updates a ward with transactional audit logging.
    pub async fn update_ward(
        &self,
        actor_id: Uuid,
        id: Uuid,
        input: UpdateWardInput,
    ) -> Result<WardRecord, HospitalServiceError> {
        let validated = UpdateWardInput {
            name: input
                .name
                .as_deref()
                .map(|v| Self::validate_non_empty(v, "Nama bangsal"))
                .transpose()?,
            capacity: input.capacity.map(Self::validate_capacity).transpose()?,
            is_active: input.is_active,
        };
        self.wards
            .update(actor_id, id, &validated)
            .await?
            .ok_or_else(|| HospitalServiceError::NotFound("Bangsal tidak ditemukan.".into()))
    }

    /// Soft-deactivates a ward with transactional audit logging.
    pub async fn delete_ward(&self, actor_id: Uuid, id: Uuid) -> Result<(), HospitalServiceError> {
        if !self.wards.delete(actor_id, id).await? {
            return Err(HospitalServiceError::NotFound(
                "Bangsal tidak ditemukan.".into(),
            ));
        }
        Ok(())
    }
}
