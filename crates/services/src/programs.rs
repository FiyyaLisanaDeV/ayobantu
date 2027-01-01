//! Service layer for `programs` and `packages` (`docs/02-database-erd.md` §3.2–3.3).
//!
//! Enforces domain validation (`price > 0`, `cost_price >= 0`, `daily_stock >= 0`, valid
//! `ProgramStatus`, non-empty names/slugs) before delegating to transactional repositories.

use std::sync::Arc;

use async_trait::async_trait;
use ayobantu_db::{
    CreatePackageInput, CreateProgramInput, Cursor, CursorPage, DbError, PackageRecord,
    PackageRepo, ProgramRecord, ProgramRepo, UpdatePackageInput, UpdateProgramInput,
};
use thiserror::Error;
use uuid::Uuid;

const VALID_PROGRAM_STATUSES: [&str; 4] = ["draft", "coming_soon", "active", "closed"];

/// Errors returned by `ProgramService` operations.
#[derive(Debug, Error)]
pub enum ProgramServiceError {
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    NotFound(String),
    #[error("database error: {0}")]
    Database(String),
}

impl From<DbError> for ProgramServiceError {
    fn from(err: DbError) -> Self {
        match err {
            DbError::InvalidInput(msg) => Self::Validation(msg),
            other => Self::Database(other.to_string()),
        }
    }
}

/// Abstract persistence boundary for `programs`.
#[async_trait]
pub trait ProgramStore: Send + Sync {
    async fn list_active(&self) -> Result<Vec<ProgramRecord>, ProgramServiceError>;

    async fn list_all(
        &self,
        limit: Option<i64>,
        cursor: Option<&Cursor>,
    ) -> Result<CursorPage<ProgramRecord>, ProgramServiceError>;

    async fn find_by_id(&self, id: Uuid) -> Result<Option<ProgramRecord>, ProgramServiceError>;

    async fn find_by_slug(&self, slug: &str) -> Result<Option<ProgramRecord>, ProgramServiceError>;

    async fn delivered_count(&self, program_id: Uuid) -> Result<i64, ProgramServiceError>;

    async fn create(
        &self,
        actor_id: Uuid,
        input: &CreateProgramInput,
    ) -> Result<ProgramRecord, ProgramServiceError>;

    async fn update(
        &self,
        actor_id: Uuid,
        id: Uuid,
        input: &UpdateProgramInput,
    ) -> Result<Option<ProgramRecord>, ProgramServiceError>;

    async fn delete(&self, actor_id: Uuid, id: Uuid) -> Result<bool, ProgramServiceError>;
}

/// Abstract persistence boundary for `packages`.
#[async_trait]
pub trait PackageStore: Send + Sync {
    async fn list_active_by_program(
        &self,
        program_id: Uuid,
    ) -> Result<Vec<PackageRecord>, ProgramServiceError>;

    async fn list(
        &self,
        program_id: Option<Uuid>,
        limit: Option<i64>,
        cursor: Option<&Cursor>,
    ) -> Result<CursorPage<PackageRecord>, ProgramServiceError>;

    async fn find_by_id(&self, id: Uuid) -> Result<Option<PackageRecord>, ProgramServiceError>;

    async fn create(
        &self,
        actor_id: Uuid,
        input: &CreatePackageInput,
    ) -> Result<PackageRecord, ProgramServiceError>;

    async fn update(
        &self,
        actor_id: Uuid,
        id: Uuid,
        input: &UpdatePackageInput,
    ) -> Result<Option<PackageRecord>, ProgramServiceError>;

    async fn delete(&self, actor_id: Uuid, id: Uuid) -> Result<bool, ProgramServiceError>;
}

#[async_trait]
impl ProgramStore for ProgramRepo {
    async fn list_active(&self) -> Result<Vec<ProgramRecord>, ProgramServiceError> {
        Ok(ProgramRepo::list_active(self).await?)
    }

    async fn list_all(
        &self,
        limit: Option<i64>,
        cursor: Option<&Cursor>,
    ) -> Result<CursorPage<ProgramRecord>, ProgramServiceError> {
        Ok(ProgramRepo::list_all(self, limit, cursor).await?)
    }

    async fn find_by_id(&self, id: Uuid) -> Result<Option<ProgramRecord>, ProgramServiceError> {
        Ok(ProgramRepo::find_by_id(self, id).await?)
    }

    async fn find_by_slug(&self, slug: &str) -> Result<Option<ProgramRecord>, ProgramServiceError> {
        Ok(ProgramRepo::find_by_slug(self, slug).await?)
    }

    async fn delivered_count(&self, program_id: Uuid) -> Result<i64, ProgramServiceError> {
        Ok(ProgramRepo::delivered_count(self, program_id).await?)
    }

    async fn create(
        &self,
        actor_id: Uuid,
        input: &CreateProgramInput,
    ) -> Result<ProgramRecord, ProgramServiceError> {
        Ok(ProgramRepo::create(self, Some(actor_id), input).await?)
    }

    async fn update(
        &self,
        actor_id: Uuid,
        id: Uuid,
        input: &UpdateProgramInput,
    ) -> Result<Option<ProgramRecord>, ProgramServiceError> {
        Ok(ProgramRepo::update(self, Some(actor_id), id, input).await?)
    }

    async fn delete(&self, actor_id: Uuid, id: Uuid) -> Result<bool, ProgramServiceError> {
        Ok(ProgramRepo::delete(self, Some(actor_id), id).await?)
    }
}

#[async_trait]
impl PackageStore for PackageRepo {
    async fn list_active_by_program(
        &self,
        program_id: Uuid,
    ) -> Result<Vec<PackageRecord>, ProgramServiceError> {
        Ok(PackageRepo::list_active_by_program(self, program_id).await?)
    }

    async fn list(
        &self,
        program_id: Option<Uuid>,
        limit: Option<i64>,
        cursor: Option<&Cursor>,
    ) -> Result<CursorPage<PackageRecord>, ProgramServiceError> {
        Ok(PackageRepo::list(self, program_id, limit, cursor).await?)
    }

    async fn find_by_id(&self, id: Uuid) -> Result<Option<PackageRecord>, ProgramServiceError> {
        Ok(PackageRepo::find_by_id(self, id).await?)
    }

    async fn create(
        &self,
        actor_id: Uuid,
        input: &CreatePackageInput,
    ) -> Result<PackageRecord, ProgramServiceError> {
        Ok(PackageRepo::create(self, Some(actor_id), input).await?)
    }

    async fn update(
        &self,
        actor_id: Uuid,
        id: Uuid,
        input: &UpdatePackageInput,
    ) -> Result<Option<PackageRecord>, ProgramServiceError> {
        Ok(PackageRepo::update(self, Some(actor_id), id, input).await?)
    }

    async fn delete(&self, actor_id: Uuid, id: Uuid) -> Result<bool, ProgramServiceError> {
        Ok(PackageRepo::delete(self, Some(actor_id), id).await?)
    }
}

/// Public program detail bundle returned by `GET /api/v1/programs/{slug}`.
#[derive(Debug, Clone)]
pub struct PublicProgramDetail {
    pub program: ProgramRecord,
    pub packages: Vec<PackageRecord>,
    pub delivered_packages: i64,
}

/// Service orchestrating `programs` and `packages` validation and transactional CRUD.
#[derive(Clone)]
pub struct ProgramService {
    programs: Arc<dyn ProgramStore>,
    packages: Arc<dyn PackageStore>,
}

impl ProgramService {
    pub fn new(programs: Arc<dyn ProgramStore>, packages: Arc<dyn PackageStore>) -> Self {
        Self { programs, packages }
    }

    fn parse_cursor(raw: Option<&str>) -> Result<Option<Cursor>, ProgramServiceError> {
        match raw.map(str::trim).filter(|s| !s.is_empty()) {
            Some(token) => Ok(Some(Cursor::decode(token)?)),
            None => Ok(None),
        }
    }

    fn validate_non_empty(value: &str, label: &str) -> Result<String, ProgramServiceError> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(ProgramServiceError::Validation(format!(
                "{label} tidak boleh kosong."
            )));
        }
        Ok(trimmed.to_string())
    }

    fn validate_status(status: &str) -> Result<String, ProgramServiceError> {
        let normalized = status.trim().to_ascii_lowercase();
        if !VALID_PROGRAM_STATUSES.contains(&normalized.as_str()) {
            return Err(ProgramServiceError::Validation(
                "Status program harus salah satu dari: draft, coming_soon, active, closed.".into(),
            ));
        }
        Ok(normalized)
    }

    fn validate_price(price: i64) -> Result<i64, ProgramServiceError> {
        if price <= 0 {
            return Err(ProgramServiceError::Validation(
                "Harga paket harus lebih dari Rp0.".into(),
            ));
        }
        Ok(price)
    }

    fn validate_cost_price(cost_price: i64) -> Result<i64, ProgramServiceError> {
        if cost_price < 0 {
            return Err(ProgramServiceError::Validation(
                "Harga modal (HPP) paket tidak boleh negatif.".into(),
            ));
        }
        Ok(cost_price)
    }

    fn validate_daily_stock(stock: i32) -> Result<i32, ProgramServiceError> {
        if stock < 0 {
            return Err(ProgramServiceError::Validation(
                "Stok harian paket tidak boleh negatif.".into(),
            ));
        }
        Ok(stock)
    }

    /// Lists active programs ordered for public display.
    pub async fn list_active_programs(&self) -> Result<Vec<ProgramRecord>, ProgramServiceError> {
        self.programs.list_active().await
    }

    /// Admin listing of all programs with opaque cursor pagination.
    pub async fn list_all_programs(
        &self,
        limit: Option<i64>,
        cursor: Option<&str>,
    ) -> Result<CursorPage<ProgramRecord>, ProgramServiceError> {
        let decoded = Self::parse_cursor(cursor)?;
        self.programs.list_all(limit, decoded.as_ref()).await
    }

    /// Retrieves a single program by ID or returns `NotFound`.
    pub async fn get_program(&self, id: Uuid) -> Result<ProgramRecord, ProgramServiceError> {
        self.programs
            .find_by_id(id)
            .await?
            .ok_or_else(|| ProgramServiceError::NotFound("Program tidak ditemukan.".into()))
    }

    /// Public detail for a program by slug including active packages and delivered count.
    pub async fn get_public_program_by_slug(
        &self,
        slug: &str,
    ) -> Result<PublicProgramDetail, ProgramServiceError> {
        let program = self
            .programs
            .find_by_slug(slug)
            .await?
            .ok_or_else(|| ProgramServiceError::NotFound("Program tidak ditemukan.".into()))?;
        let packages = self.packages.list_active_by_program(program.id).await?;
        let delivered_packages = self.programs.delivered_count(program.id).await?;
        Ok(PublicProgramDetail {
            program,
            packages,
            delivered_packages,
        })
    }

    /// Validates and creates a program with transactional audit logging.
    pub async fn create_program(
        &self,
        actor_id: Uuid,
        input: CreateProgramInput,
    ) -> Result<ProgramRecord, ProgramServiceError> {
        let validated = CreateProgramInput {
            parent_id: input.parent_id,
            name: Self::validate_non_empty(&input.name, "Nama program")?,
            slug: Self::validate_non_empty(&input.slug, "Slug program")?,
            summary: input.summary.trim().to_string(),
            description: input.description.trim().to_string(),
            cover_url: input.cover_url.map(|u| u.trim().to_string()),
            sort_order: input.sort_order,
            status: Self::validate_status(&input.status)?,
        };
        self.programs.create(actor_id, &validated).await
    }

    /// Validates and updates a program with transactional audit logging.
    pub async fn update_program(
        &self,
        actor_id: Uuid,
        id: Uuid,
        input: UpdateProgramInput,
    ) -> Result<ProgramRecord, ProgramServiceError> {
        let validated = UpdateProgramInput {
            parent_id: input.parent_id,
            name: input
                .name
                .as_deref()
                .map(|v| Self::validate_non_empty(v, "Nama program"))
                .transpose()?,
            slug: input
                .slug
                .as_deref()
                .map(|v| Self::validate_non_empty(v, "Slug program"))
                .transpose()?,
            summary: input.summary.as_deref().map(|v| v.trim().to_string()),
            description: input.description.as_deref().map(|v| v.trim().to_string()),
            cover_url: input.cover_url.as_deref().map(|v| v.trim().to_string()),
            sort_order: input.sort_order,
            status: input
                .status
                .as_deref()
                .map(Self::validate_status)
                .transpose()?,
        };
        self.programs
            .update(actor_id, id, &validated)
            .await?
            .ok_or_else(|| ProgramServiceError::NotFound("Program tidak ditemukan.".into()))
    }

    /// Soft-closes a program with transactional audit logging.
    pub async fn delete_program(
        &self,
        actor_id: Uuid,
        id: Uuid,
    ) -> Result<(), ProgramServiceError> {
        if !self.programs.delete(actor_id, id).await? {
            return Err(ProgramServiceError::NotFound(
                "Program tidak ditemukan.".into(),
            ));
        }
        Ok(())
    }

    /// Lists packages optionally filtered by `program_id` with opaque cursor pagination.
    pub async fn list_packages(
        &self,
        program_id: Option<Uuid>,
        limit: Option<i64>,
        cursor: Option<&str>,
    ) -> Result<CursorPage<PackageRecord>, ProgramServiceError> {
        let decoded = Self::parse_cursor(cursor)?;
        self.packages
            .list(program_id, limit, decoded.as_ref())
            .await
    }

    /// Retrieves a single package by ID or returns `NotFound`.
    pub async fn get_package(&self, id: Uuid) -> Result<PackageRecord, ProgramServiceError> {
        self.packages
            .find_by_id(id)
            .await?
            .ok_or_else(|| ProgramServiceError::NotFound("Paket tidak ditemukan.".into()))
    }

    /// Validates and creates a package ensuring its parent program exists.
    pub async fn create_package(
        &self,
        actor_id: Uuid,
        input: CreatePackageInput,
    ) -> Result<PackageRecord, ProgramServiceError> {
        if self.programs.find_by_id(input.program_id).await?.is_none() {
            return Err(ProgramServiceError::NotFound(
                "Program induk tidak ditemukan.".into(),
            ));
        }
        let validated = CreatePackageInput {
            program_id: input.program_id,
            name: Self::validate_non_empty(&input.name, "Nama paket")?,
            contents: Self::validate_non_empty(&input.contents, "Isi paket")?,
            price: Self::validate_price(input.price)?,
            cost_price: Self::validate_cost_price(input.cost_price)?,
            daily_stock: input
                .daily_stock
                .map(Self::validate_daily_stock)
                .transpose()?,
            is_active: input.is_active,
        };
        self.packages.create(actor_id, &validated).await
    }

    /// Validates and updates a package with transactional audit logging.
    pub async fn update_package(
        &self,
        actor_id: Uuid,
        id: Uuid,
        input: UpdatePackageInput,
    ) -> Result<PackageRecord, ProgramServiceError> {
        let validated = UpdatePackageInput {
            name: input
                .name
                .as_deref()
                .map(|v| Self::validate_non_empty(v, "Nama paket"))
                .transpose()?,
            contents: input
                .contents
                .as_deref()
                .map(|v| Self::validate_non_empty(v, "Isi paket"))
                .transpose()?,
            price: input.price.map(Self::validate_price).transpose()?,
            cost_price: input
                .cost_price
                .map(Self::validate_cost_price)
                .transpose()?,
            daily_stock: input
                .daily_stock
                .map(Self::validate_daily_stock)
                .transpose()?,
            is_active: input.is_active,
        };
        self.packages
            .update(actor_id, id, &validated)
            .await?
            .ok_or_else(|| ProgramServiceError::NotFound("Paket tidak ditemukan.".into()))
    }

    /// Soft-deactivates a package with transactional audit logging.
    pub async fn delete_package(
        &self,
        actor_id: Uuid,
        id: Uuid,
    ) -> Result<(), ProgramServiceError> {
        if !self.packages.delete(actor_id, id).await? {
            return Err(ProgramServiceError::NotFound(
                "Paket tidak ditemukan.".into(),
            ));
        }
        Ok(())
    }
}
