//! SQLx repositories for `story_slides` and public summary statistics (`docs/02-database-erd.md` §3.4).
//!
//! All mutating operations run inside an explicit PostgreSQL transaction and record an
//! append-only entry via `AuditLogRepo::record`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::audit::AuditLogRepo;
use crate::pagination::{Cursor, CursorPage, clamp_limit};
use crate::pool::DbError;

/// Row representation of `story_slides`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, FromRow)]
pub struct StorySlideRecord {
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

/// Public aggregate statistics shown on `/api/v1/home` and `/api/v1/stats`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PublicStatsRecord {
    pub total_sold_packages: i64,
    pub total_delivered_packages: i64,
    pub active_hospitals: i64,
}

/// Input payload for creating a story slide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateStorySlideInput {
    pub program_id: Option<Uuid>,
    pub title: String,
    pub body: String,
    pub image_url: Option<String>,
    pub sort_order: i32,
    pub is_active: bool,
}

/// Input payload for updating a story slide.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UpdateStorySlideInput {
    pub program_id: Option<Uuid>,
    pub title: Option<String>,
    pub body: Option<String>,
    pub image_url: Option<String>,
    pub sort_order: Option<i32>,
    pub is_active: Option<bool>,
}

/// SQLx repository for `story_slides`.
#[derive(Debug, Clone)]
pub struct StorySlideRepo {
    pool: PgPool,
}

impl StorySlideRepo {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Lists active home slides (`program_id IS NULL`) ordered by `sort_order ASC, created_at ASC`.
    pub async fn list_active_home(&self) -> Result<Vec<StorySlideRecord>, DbError> {
        let rows = sqlx::query_as::<_, StorySlideRecord>(
            r#"
            SELECT id, program_id, title, body, image_url, sort_order, is_active, created_at, updated_at
            FROM story_slides
            WHERE is_active = TRUE AND program_id IS NULL
            ORDER BY sort_order ASC, created_at ASC
            "#,
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// Lists active slides for a specific program ordered by `sort_order ASC, created_at ASC`.
    pub async fn list_active_by_program(
        &self,
        program_id: Uuid,
    ) -> Result<Vec<StorySlideRecord>, DbError> {
        let rows = sqlx::query_as::<_, StorySlideRecord>(
            r#"
            SELECT id, program_id, title, body, image_url, sort_order, is_active, created_at, updated_at
            FROM story_slides
            WHERE is_active = TRUE AND program_id = $1
            ORDER BY sort_order ASC, created_at ASC
            "#,
        )
        .bind(program_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// Lists all slides (optionally filtered by `program_id`) using cursor pagination.
    pub async fn list(
        &self,
        program_id: Option<Uuid>,
        limit: Option<i64>,
        cursor: Option<&Cursor>,
    ) -> Result<CursorPage<StorySlideRecord>, DbError> {
        let bounded = clamp_limit(limit);
        let fetch_limit = bounded.saturating_add(1);
        let rows = match (program_id, cursor) {
            (Some(pid), Some(c)) => {
                sqlx::query_as::<_, StorySlideRecord>(
                    r#"
                    SELECT id, program_id, title, body, image_url, sort_order, is_active, created_at, updated_at
                    FROM story_slides
                    WHERE program_id = $1
                      AND (created_at, id) < ($2, $3)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $4
                    "#,
                )
                .bind(pid)
                .bind(c.created_at)
                .bind(c.id)
                .bind(fetch_limit)
                .fetch_all(&self.pool)
                .await?
            }
            (Some(pid), None) => {
                sqlx::query_as::<_, StorySlideRecord>(
                    r#"
                    SELECT id, program_id, title, body, image_url, sort_order, is_active, created_at, updated_at
                    FROM story_slides
                    WHERE program_id = $1
                    ORDER BY created_at DESC, id DESC
                    LIMIT $2
                    "#,
                )
                .bind(pid)
                .bind(fetch_limit)
                .fetch_all(&self.pool)
                .await?
            }
            (None, Some(c)) => {
                sqlx::query_as::<_, StorySlideRecord>(
                    r#"
                    SELECT id, program_id, title, body, image_url, sort_order, is_active, created_at, updated_at
                    FROM story_slides
                    WHERE (created_at, id) < ($1, $2)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $3
                    "#,
                )
                .bind(c.created_at)
                .bind(c.id)
                .bind(fetch_limit)
                .fetch_all(&self.pool)
                .await?
            }
            (None, None) => {
                sqlx::query_as::<_, StorySlideRecord>(
                    r#"
                    SELECT id, program_id, title, body, image_url, sort_order, is_active, created_at, updated_at
                    FROM story_slides
                    ORDER BY created_at DESC, id DESC
                    LIMIT $1
                    "#,
                )
                .bind(fetch_limit)
                .fetch_all(&self.pool)
                .await?
            }
        };
        CursorPage::from_rows(rows, bounded, |s| Cursor::new(s.created_at, s.id))
    }

    /// Finds a single story slide by ID.
    pub async fn find_by_id(&self, id: Uuid) -> Result<Option<StorySlideRecord>, DbError> {
        let row = sqlx::query_as::<_, StorySlideRecord>(
            r#"
            SELECT id, program_id, title, body, image_url, sort_order, is_active, created_at, updated_at
            FROM story_slides
            WHERE id = $1
            "#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }

    /// Inserts a new story slide and records `SLIDE_CREATED` in the same transaction.
    pub async fn create(
        &self,
        actor_id: Option<Uuid>,
        input: &CreateStorySlideInput,
    ) -> Result<StorySlideRecord, DbError> {
        let mut tx = self.pool.begin().await?;
        let created = sqlx::query_as::<_, StorySlideRecord>(
            r#"
            INSERT INTO story_slides (program_id, title, body, image_url, sort_order, is_active)
            VALUES ($1, $2, $3, $4, $5, $6)
            RETURNING id, program_id, title, body, image_url, sort_order, is_active, created_at, updated_at
            "#,
        )
        .bind(input.program_id)
        .bind(input.title.trim())
        .bind(input.body.trim())
        .bind(input.image_url.as_deref().map(str::trim))
        .bind(input.sort_order)
        .bind(input.is_active)
        .fetch_one(&mut *tx)
        .await?;

        let after_json = serde_json::to_value(&created).ok();
        AuditLogRepo::record(
            &mut tx,
            actor_id,
            "SLIDE_CREATED",
            "story_slides",
            created.id,
            None,
            after_json,
        )
        .await?;

        tx.commit().await?;
        Ok(created)
    }

    /// Updates a story slide using `FOR UPDATE` locking and records `SLIDE_UPDATED`.
    pub async fn update(
        &self,
        actor_id: Option<Uuid>,
        id: Uuid,
        input: &UpdateStorySlideInput,
    ) -> Result<Option<StorySlideRecord>, DbError> {
        let mut tx = self.pool.begin().await?;
        let Some(before) = sqlx::query_as::<_, StorySlideRecord>(
            r#"
            SELECT id, program_id, title, body, image_url, sort_order, is_active, created_at, updated_at
            FROM story_slides
            WHERE id = $1
            FOR UPDATE
            "#,
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        else {
            tx.rollback().await?;
            return Ok(None);
        };

        let next_program_id = input.program_id.or(before.program_id);
        let next_title = input
            .title
            .as_deref()
            .map(str::trim)
            .unwrap_or(&before.title);
        let next_body = input.body.as_deref().map(str::trim).unwrap_or(&before.body);
        let next_image_url = input
            .image_url
            .as_deref()
            .map(str::trim)
            .or(before.image_url.as_deref());
        let next_sort_order = input.sort_order.unwrap_or(before.sort_order);
        let next_active = input.is_active.unwrap_or(before.is_active);

        let updated = sqlx::query_as::<_, StorySlideRecord>(
            r#"
            UPDATE story_slides
            SET program_id = $2,
                title = $3,
                body = $4,
                image_url = $5,
                sort_order = $6,
                is_active = $7,
                updated_at = NOW()
            WHERE id = $1
            RETURNING id, program_id, title, body, image_url, sort_order, is_active, created_at, updated_at
            "#,
        )
        .bind(id)
        .bind(next_program_id)
        .bind(next_title)
        .bind(next_body)
        .bind(next_image_url)
        .bind(next_sort_order)
        .bind(next_active)
        .fetch_one(&mut *tx)
        .await?;

        let before_json = serde_json::to_value(&before).ok();
        let after_json = serde_json::to_value(&updated).ok();
        AuditLogRepo::record(
            &mut tx,
            actor_id,
            "SLIDE_UPDATED",
            "story_slides",
            updated.id,
            before_json,
            after_json,
        )
        .await?;

        tx.commit().await?;
        Ok(Some(updated))
    }

    /// Soft-deactivates a story slide (`is_active = FALSE`) and records `SLIDE_DELETED`.
    pub async fn delete(&self, actor_id: Option<Uuid>, id: Uuid) -> Result<bool, DbError> {
        let mut tx = self.pool.begin().await?;
        let Some(before) = sqlx::query_as::<_, StorySlideRecord>(
            r#"
            SELECT id, program_id, title, body, image_url, sort_order, is_active, created_at, updated_at
            FROM story_slides
            WHERE id = $1
            FOR UPDATE
            "#,
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        else {
            tx.rollback().await?;
            return Ok(false);
        };

        let after = sqlx::query_as::<_, StorySlideRecord>(
            r#"
            UPDATE story_slides
            SET is_active = FALSE, updated_at = NOW()
            WHERE id = $1
            RETURNING id, program_id, title, body, image_url, sort_order, is_active, created_at, updated_at
            "#,
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;

        let before_json = serde_json::to_value(&before).ok();
        let after_json = serde_json::to_value(&after).ok();
        AuditLogRepo::record(
            &mut tx,
            actor_id,
            "SLIDE_DELETED",
            "story_slides",
            after.id,
            before_json,
            after_json,
        )
        .await?;

        tx.commit().await?;
        Ok(true)
    }
}

/// SQLx repository for public aggregate statistics.
#[derive(Debug, Clone)]
pub struct StatsRepo {
    pool: PgPool,
}

impl StatsRepo {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Computes live public summary statistics from PostgreSQL.
    pub async fn get_public_stats(&self) -> Result<PublicStatsRecord, DbError> {
        let total_sold_packages: i64 = sqlx::query_scalar(
            r#"
            SELECT COALESCE(SUM(qty), 0)::BIGINT
            FROM orders
            WHERE status IN ('PAID', 'ALLOCATED', 'DELIVERED')
            "#,
        )
        .fetch_one(&self.pool)
        .await?;

        let total_delivered_packages: i64 = sqlx::query_scalar(
            r#"
            SELECT COALESCE(SUM(delivered_qty), 0)::BIGINT
            FROM allocations
            "#,
        )
        .fetch_one(&self.pool)
        .await?;

        let active_hospitals: i64 = sqlx::query_scalar(
            r#"
            SELECT COUNT(*)::BIGINT
            FROM hospitals
            WHERE is_active = TRUE
            "#,
        )
        .fetch_one(&self.pool)
        .await?;

        Ok(PublicStatsRecord {
            total_sold_packages,
            total_delivered_packages,
            active_hospitals,
        })
    }
}
