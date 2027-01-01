//! Service layer for `story_slides` and public summary statistics (`/home` & `/stats`).

use std::sync::Arc;

use async_trait::async_trait;
use ayobantu_db::{
    CreateStorySlideInput, Cursor, CursorPage, DbError, PublicStatsRecord, StatsRepo,
    StorySlideRecord, StorySlideRepo, UpdateStorySlideInput,
};
use thiserror::Error;
use uuid::Uuid;

/// Errors returned by `HomeService` operations.
#[derive(Debug, Error)]
pub enum HomeServiceError {
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    NotFound(String),
    #[error("database error: {0}")]
    Database(String),
}

impl From<DbError> for HomeServiceError {
    fn from(err: DbError) -> Self {
        match err {
            DbError::InvalidInput(msg) => Self::Validation(msg),
            other => Self::Database(other.to_string()),
        }
    }
}

/// Abstract persistence boundary for `story_slides`.
#[async_trait]
pub trait StorySlideStore: Send + Sync {
    async fn list_active_home(&self) -> Result<Vec<StorySlideRecord>, HomeServiceError>;

    async fn list_active_by_program(
        &self,
        program_id: Uuid,
    ) -> Result<Vec<StorySlideRecord>, HomeServiceError>;

    async fn list(
        &self,
        program_id: Option<Uuid>,
        limit: Option<i64>,
        cursor: Option<&Cursor>,
    ) -> Result<CursorPage<StorySlideRecord>, HomeServiceError>;

    async fn find_by_id(&self, id: Uuid) -> Result<Option<StorySlideRecord>, HomeServiceError>;

    async fn create(
        &self,
        actor_id: Uuid,
        input: &CreateStorySlideInput,
    ) -> Result<StorySlideRecord, HomeServiceError>;

    async fn update(
        &self,
        actor_id: Uuid,
        id: Uuid,
        input: &UpdateStorySlideInput,
    ) -> Result<Option<StorySlideRecord>, HomeServiceError>;

    async fn delete(&self, actor_id: Uuid, id: Uuid) -> Result<bool, HomeServiceError>;
}

/// Abstract persistence boundary for public aggregate statistics.
#[async_trait]
pub trait StatsStore: Send + Sync {
    async fn get_public_stats(&self) -> Result<PublicStatsRecord, HomeServiceError>;
}

#[async_trait]
impl StorySlideStore for StorySlideRepo {
    async fn list_active_home(&self) -> Result<Vec<StorySlideRecord>, HomeServiceError> {
        Ok(StorySlideRepo::list_active_home(self).await?)
    }

    async fn list_active_by_program(
        &self,
        program_id: Uuid,
    ) -> Result<Vec<StorySlideRecord>, HomeServiceError> {
        Ok(StorySlideRepo::list_active_by_program(self, program_id).await?)
    }

    async fn list(
        &self,
        program_id: Option<Uuid>,
        limit: Option<i64>,
        cursor: Option<&Cursor>,
    ) -> Result<CursorPage<StorySlideRecord>, HomeServiceError> {
        Ok(StorySlideRepo::list(self, program_id, limit, cursor).await?)
    }

    async fn find_by_id(&self, id: Uuid) -> Result<Option<StorySlideRecord>, HomeServiceError> {
        Ok(StorySlideRepo::find_by_id(self, id).await?)
    }

    async fn create(
        &self,
        actor_id: Uuid,
        input: &CreateStorySlideInput,
    ) -> Result<StorySlideRecord, HomeServiceError> {
        Ok(StorySlideRepo::create(self, Some(actor_id), input).await?)
    }

    async fn update(
        &self,
        actor_id: Uuid,
        id: Uuid,
        input: &UpdateStorySlideInput,
    ) -> Result<Option<StorySlideRecord>, HomeServiceError> {
        Ok(StorySlideRepo::update(self, Some(actor_id), id, input).await?)
    }

    async fn delete(&self, actor_id: Uuid, id: Uuid) -> Result<bool, HomeServiceError> {
        Ok(StorySlideRepo::delete(self, Some(actor_id), id).await?)
    }
}

#[async_trait]
impl StatsStore for StatsRepo {
    async fn get_public_stats(&self) -> Result<PublicStatsRecord, HomeServiceError> {
        Ok(StatsRepo::get_public_stats(self).await?)
    }
}

/// Service orchestrating `story_slides` CRUD and public summary stats.
#[derive(Clone)]
pub struct HomeService {
    slides: Arc<dyn StorySlideStore>,
    stats: Arc<dyn StatsStore>,
}

impl HomeService {
    pub fn new(slides: Arc<dyn StorySlideStore>, stats: Arc<dyn StatsStore>) -> Self {
        Self { slides, stats }
    }

    fn parse_cursor(raw: Option<&str>) -> Result<Option<Cursor>, HomeServiceError> {
        match raw.map(str::trim).filter(|s| !s.is_empty()) {
            Some(token) => Ok(Some(Cursor::decode(token)?)),
            None => Ok(None),
        }
    }

    fn validate_non_empty(value: &str, label: &str) -> Result<String, HomeServiceError> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(HomeServiceError::Validation(format!(
                "{label} tidak boleh kosong."
            )));
        }
        Ok(trimmed.to_string())
    }

    /// Lists active home slides ordered by `sort_order ASC`.
    pub async fn list_active_home_slides(&self) -> Result<Vec<StorySlideRecord>, HomeServiceError> {
        self.slides.list_active_home().await
    }

    /// Lists active slides for a specific program ordered by `sort_order ASC`.
    pub async fn list_active_program_slides(
        &self,
        program_id: Uuid,
    ) -> Result<Vec<StorySlideRecord>, HomeServiceError> {
        self.slides.list_active_by_program(program_id).await
    }

    /// Returns live public aggregate stats.
    pub async fn get_public_stats(&self) -> Result<PublicStatsRecord, HomeServiceError> {
        self.stats.get_public_stats().await
    }

    /// Admin listing of slides optionally filtered by `program_id`.
    pub async fn list_slides(
        &self,
        program_id: Option<Uuid>,
        limit: Option<i64>,
        cursor: Option<&str>,
    ) -> Result<CursorPage<StorySlideRecord>, HomeServiceError> {
        let decoded = Self::parse_cursor(cursor)?;
        self.slides.list(program_id, limit, decoded.as_ref()).await
    }

    /// Retrieves a single slide by ID or returns `NotFound`.
    pub async fn get_slide(&self, id: Uuid) -> Result<StorySlideRecord, HomeServiceError> {
        self.slides
            .find_by_id(id)
            .await?
            .ok_or_else(|| HomeServiceError::NotFound("Slide cerita tidak ditemukan.".into()))
    }

    /// Validates and creates a story slide with transactional audit logging.
    pub async fn create_slide(
        &self,
        actor_id: Uuid,
        input: CreateStorySlideInput,
    ) -> Result<StorySlideRecord, HomeServiceError> {
        let validated = CreateStorySlideInput {
            program_id: input.program_id,
            title: Self::validate_non_empty(&input.title, "Judul slide")?,
            body: input.body.trim().to_string(),
            image_url: input.image_url.map(|u| u.trim().to_string()),
            sort_order: input.sort_order,
            is_active: input.is_active,
        };
        self.slides.create(actor_id, &validated).await
    }

    /// Validates and updates a story slide with transactional audit logging.
    pub async fn update_slide(
        &self,
        actor_id: Uuid,
        id: Uuid,
        input: UpdateStorySlideInput,
    ) -> Result<StorySlideRecord, HomeServiceError> {
        let validated = UpdateStorySlideInput {
            program_id: input.program_id,
            title: input
                .title
                .as_deref()
                .map(|v| Self::validate_non_empty(v, "Judul slide"))
                .transpose()?,
            body: input.body.as_deref().map(|v| v.trim().to_string()),
            image_url: input.image_url.as_deref().map(|v| v.trim().to_string()),
            sort_order: input.sort_order,
            is_active: input.is_active,
        };
        self.slides
            .update(actor_id, id, &validated)
            .await?
            .ok_or_else(|| HomeServiceError::NotFound("Slide cerita tidak ditemukan.".into()))
    }

    /// Soft-deactivates a story slide with transactional audit logging.
    pub async fn delete_slide(&self, actor_id: Uuid, id: Uuid) -> Result<(), HomeServiceError> {
        if !self.slides.delete(actor_id, id).await? {
            return Err(HomeServiceError::NotFound(
                "Slide cerita tidak ditemukan.".into(),
            ));
        }
        Ok(())
    }
}
