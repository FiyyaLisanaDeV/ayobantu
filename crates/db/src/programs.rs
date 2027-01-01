//! SQLx repositories for `programs` and `packages` (`docs/02-database-erd.md` §3.2–3.3).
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

/// Row representation of `programs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, FromRow)]
pub struct ProgramRecord {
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

/// Row representation of `packages`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, FromRow)]
pub struct PackageRecord {
    pub id: Uuid,
    pub program_id: Uuid,
    pub name: String,
    pub contents: String,
    pub price: i64,
    pub cost_price: i64,
    pub daily_stock: Option<i32>,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Input payload for creating a program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateProgramInput {
    pub parent_id: Option<Uuid>,
    pub name: String,
    pub slug: String,
    pub summary: String,
    pub description: String,
    pub cover_url: Option<String>,
    pub sort_order: i32,
    pub status: String,
}

/// Input payload for updating a program.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UpdateProgramInput {
    pub parent_id: Option<Uuid>,
    pub name: Option<String>,
    pub slug: Option<String>,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub cover_url: Option<String>,
    pub sort_order: Option<i32>,
    pub status: Option<String>,
}

/// Input payload for creating a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatePackageInput {
    pub program_id: Uuid,
    pub name: String,
    pub contents: String,
    pub price: i64,
    pub cost_price: i64,
    pub daily_stock: Option<i32>,
    pub is_active: bool,
}

/// Input payload for updating a package.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UpdatePackageInput {
    pub name: Option<String>,
    pub contents: Option<String>,
    pub price: Option<i64>,
    pub cost_price: Option<i64>,
    pub daily_stock: Option<i32>,
    pub is_active: Option<bool>,
}

/// SQLx repository for `programs`.
#[derive(Debug, Clone)]
pub struct ProgramRepo {
    pool: PgPool,
}

impl ProgramRepo {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Lists active programs ordered by `sort_order ASC, created_at ASC`.
    pub async fn list_active(&self) -> Result<Vec<ProgramRecord>, DbError> {
        let rows = sqlx::query_as::<_, ProgramRecord>(
            r#"
            SELECT id, parent_id, name, slug, summary, description, cover_url, sort_order, status, created_at, updated_at
            FROM programs
            WHERE status = 'active'
            ORDER BY sort_order ASC, created_at ASC
            "#,
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// Lists all programs (for admin views) using cursor pagination.
    pub async fn list_all(
        &self,
        limit: Option<i64>,
        cursor: Option<&Cursor>,
    ) -> Result<CursorPage<ProgramRecord>, DbError> {
        let bounded = clamp_limit(limit);
        let fetch_limit = bounded.saturating_add(1);
        let rows = match cursor {
            Some(c) => {
                sqlx::query_as::<_, ProgramRecord>(
                    r#"
                    SELECT id, parent_id, name, slug, summary, description, cover_url, sort_order, status, created_at, updated_at
                    FROM programs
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
            None => {
                sqlx::query_as::<_, ProgramRecord>(
                    r#"
                    SELECT id, parent_id, name, slug, summary, description, cover_url, sort_order, status, created_at, updated_at
                    FROM programs
                    ORDER BY created_at DESC, id DESC
                    LIMIT $1
                    "#,
                )
                .bind(fetch_limit)
                .fetch_all(&self.pool)
                .await?
            }
        };
        CursorPage::from_rows(rows, bounded, |p| Cursor::new(p.created_at, p.id))
    }

    /// Finds a single program by ID.
    pub async fn find_by_id(&self, id: Uuid) -> Result<Option<ProgramRecord>, DbError> {
        let row = sqlx::query_as::<_, ProgramRecord>(
            r#"
            SELECT id, parent_id, name, slug, summary, description, cover_url, sort_order, status, created_at, updated_at
            FROM programs
            WHERE id = $1
            "#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }

    /// Finds a single program by slug.
    pub async fn find_by_slug(&self, slug: &str) -> Result<Option<ProgramRecord>, DbError> {
        let row = sqlx::query_as::<_, ProgramRecord>(
            r#"
            SELECT id, parent_id, name, slug, summary, description, cover_url, sort_order, status, created_at, updated_at
            FROM programs
            WHERE slug = $1
            "#,
        )
        .bind(slug.trim())
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }

    /// Counts total delivered packages for a given program.
    pub async fn delivered_count(&self, program_id: Uuid) -> Result<i64, DbError> {
        let count: i64 = sqlx::query_scalar(
            r#"
            SELECT COALESCE(SUM(a.delivered_qty), 0)::BIGINT
            FROM allocations a
            INNER JOIN orders o ON o.id = a.order_id
            INNER JOIN packages p ON p.id = o.package_id
            WHERE p.program_id = $1
            "#,
        )
        .bind(program_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(count)
    }

    /// Inserts a new program and records `PROGRAM_CREATED` in the same transaction.
    pub async fn create(
        &self,
        actor_id: Option<Uuid>,
        input: &CreateProgramInput,
    ) -> Result<ProgramRecord, DbError> {
        let mut tx = self.pool.begin().await?;
        let created = sqlx::query_as::<_, ProgramRecord>(
            r#"
            INSERT INTO programs (parent_id, name, slug, summary, description, cover_url, sort_order, status)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
            RETURNING id, parent_id, name, slug, summary, description, cover_url, sort_order, status, created_at, updated_at
            "#,
        )
        .bind(input.parent_id)
        .bind(input.name.trim())
        .bind(input.slug.trim())
        .bind(input.summary.trim())
        .bind(input.description.trim())
        .bind(input.cover_url.as_deref().map(str::trim))
        .bind(input.sort_order)
        .bind(input.status.trim())
        .fetch_one(&mut *tx)
        .await?;

        let after_json = serde_json::to_value(&created).ok();
        AuditLogRepo::record(
            &mut tx,
            actor_id,
            "PROGRAM_CREATED",
            "programs",
            created.id,
            None,
            after_json,
        )
        .await?;

        tx.commit().await?;
        Ok(created)
    }

    /// Updates a program using `FOR UPDATE` locking and records `PROGRAM_UPDATED`.
    pub async fn update(
        &self,
        actor_id: Option<Uuid>,
        id: Uuid,
        input: &UpdateProgramInput,
    ) -> Result<Option<ProgramRecord>, DbError> {
        let mut tx = self.pool.begin().await?;
        let Some(before) = sqlx::query_as::<_, ProgramRecord>(
            r#"
            SELECT id, parent_id, name, slug, summary, description, cover_url, sort_order, status, created_at, updated_at
            FROM programs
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

        let next_parent_id = input.parent_id.or(before.parent_id);
        let next_name = input.name.as_deref().map(str::trim).unwrap_or(&before.name);
        let next_slug = input.slug.as_deref().map(str::trim).unwrap_or(&before.slug);
        let next_summary = input
            .summary
            .as_deref()
            .map(str::trim)
            .unwrap_or(&before.summary);
        let next_description = input
            .description
            .as_deref()
            .map(str::trim)
            .unwrap_or(&before.description);
        let next_cover_url = input
            .cover_url
            .as_deref()
            .map(str::trim)
            .or(before.cover_url.as_deref());
        let next_sort_order = input.sort_order.unwrap_or(before.sort_order);
        let next_status = input
            .status
            .as_deref()
            .map(str::trim)
            .unwrap_or(&before.status);

        let updated = sqlx::query_as::<_, ProgramRecord>(
            r#"
            UPDATE programs
            SET parent_id = $2,
                name = $3,
                slug = $4,
                summary = $5,
                description = $6,
                cover_url = $7,
                sort_order = $8,
                status = $9,
                updated_at = NOW()
            WHERE id = $1
            RETURNING id, parent_id, name, slug, summary, description, cover_url, sort_order, status, created_at, updated_at
            "#,
        )
        .bind(id)
        .bind(next_parent_id)
        .bind(next_name)
        .bind(next_slug)
        .bind(next_summary)
        .bind(next_description)
        .bind(next_cover_url)
        .bind(next_sort_order)
        .bind(next_status)
        .fetch_one(&mut *tx)
        .await?;

        let before_json = serde_json::to_value(&before).ok();
        let after_json = serde_json::to_value(&updated).ok();
        AuditLogRepo::record(
            &mut tx,
            actor_id,
            "PROGRAM_UPDATED",
            "programs",
            updated.id,
            before_json,
            after_json,
        )
        .await?;

        tx.commit().await?;
        Ok(Some(updated))
    }

    /// Soft-closes a program (`status = 'closed'`) to preserve FK history and records `PROGRAM_DELETED`.
    pub async fn delete(&self, actor_id: Option<Uuid>, id: Uuid) -> Result<bool, DbError> {
        let mut tx = self.pool.begin().await?;
        let Some(before) = sqlx::query_as::<_, ProgramRecord>(
            r#"
            SELECT id, parent_id, name, slug, summary, description, cover_url, sort_order, status, created_at, updated_at
            FROM programs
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

        let after = sqlx::query_as::<_, ProgramRecord>(
            r#"
            UPDATE programs
            SET status = 'closed', updated_at = NOW()
            WHERE id = $1
            RETURNING id, parent_id, name, slug, summary, description, cover_url, sort_order, status, created_at, updated_at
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
            "PROGRAM_DELETED",
            "programs",
            after.id,
            before_json,
            after_json,
        )
        .await?;

        tx.commit().await?;
        Ok(true)
    }
}

/// SQLx repository for `packages`.
#[derive(Debug, Clone)]
pub struct PackageRepo {
    pool: PgPool,
}

impl PackageRepo {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Lists active packages for a given program.
    pub async fn list_active_by_program(
        &self,
        program_id: Uuid,
    ) -> Result<Vec<PackageRecord>, DbError> {
        let rows = sqlx::query_as::<_, PackageRecord>(
            r#"
            SELECT id, program_id, name, contents, price, cost_price, daily_stock, is_active, created_at, updated_at
            FROM packages
            WHERE program_id = $1 AND is_active = TRUE
            ORDER BY created_at ASC
            "#,
        )
        .bind(program_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// Lists packages optionally filtered by `program_id` using cursor pagination.
    pub async fn list(
        &self,
        program_id: Option<Uuid>,
        limit: Option<i64>,
        cursor: Option<&Cursor>,
    ) -> Result<CursorPage<PackageRecord>, DbError> {
        let bounded = clamp_limit(limit);
        let fetch_limit = bounded.saturating_add(1);
        let rows = match (program_id, cursor) {
            (Some(pid), Some(c)) => {
                sqlx::query_as::<_, PackageRecord>(
                    r#"
                    SELECT id, program_id, name, contents, price, cost_price, daily_stock, is_active, created_at, updated_at
                    FROM packages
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
                sqlx::query_as::<_, PackageRecord>(
                    r#"
                    SELECT id, program_id, name, contents, price, cost_price, daily_stock, is_active, created_at, updated_at
                    FROM packages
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
                sqlx::query_as::<_, PackageRecord>(
                    r#"
                    SELECT id, program_id, name, contents, price, cost_price, daily_stock, is_active, created_at, updated_at
                    FROM packages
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
                sqlx::query_as::<_, PackageRecord>(
                    r#"
                    SELECT id, program_id, name, contents, price, cost_price, daily_stock, is_active, created_at, updated_at
                    FROM packages
                    ORDER BY created_at DESC, id DESC
                    LIMIT $1
                    "#,
                )
                .bind(fetch_limit)
                .fetch_all(&self.pool)
                .await?
            }
        };
        CursorPage::from_rows(rows, bounded, |p| Cursor::new(p.created_at, p.id))
    }

    /// Finds a single package by ID.
    pub async fn find_by_id(&self, id: Uuid) -> Result<Option<PackageRecord>, DbError> {
        let row = sqlx::query_as::<_, PackageRecord>(
            r#"
            SELECT id, program_id, name, contents, price, cost_price, daily_stock, is_active, created_at, updated_at
            FROM packages
            WHERE id = $1
            "#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }

    /// Inserts a new package and records `PACKAGE_CREATED` in the same transaction.
    pub async fn create(
        &self,
        actor_id: Option<Uuid>,
        input: &CreatePackageInput,
    ) -> Result<PackageRecord, DbError> {
        let mut tx = self.pool.begin().await?;
        let created = sqlx::query_as::<_, PackageRecord>(
            r#"
            INSERT INTO packages (program_id, name, contents, price, cost_price, daily_stock, is_active)
            VALUES ($1, $2, $3, $4, $5, $6, $7)
            RETURNING id, program_id, name, contents, price, cost_price, daily_stock, is_active, created_at, updated_at
            "#,
        )
        .bind(input.program_id)
        .bind(input.name.trim())
        .bind(input.contents.trim())
        .bind(input.price)
        .bind(input.cost_price)
        .bind(input.daily_stock)
        .bind(input.is_active)
        .fetch_one(&mut *tx)
        .await?;

        let after_json = serde_json::to_value(&created).ok();
        AuditLogRepo::record(
            &mut tx,
            actor_id,
            "PACKAGE_CREATED",
            "packages",
            created.id,
            None,
            after_json,
        )
        .await?;

        tx.commit().await?;
        Ok(created)
    }

    /// Updates a package using `FOR UPDATE` locking and records `PACKAGE_UPDATED`.
    pub async fn update(
        &self,
        actor_id: Option<Uuid>,
        id: Uuid,
        input: &UpdatePackageInput,
    ) -> Result<Option<PackageRecord>, DbError> {
        let mut tx = self.pool.begin().await?;
        let Some(before) = sqlx::query_as::<_, PackageRecord>(
            r#"
            SELECT id, program_id, name, contents, price, cost_price, daily_stock, is_active, created_at, updated_at
            FROM packages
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

        let next_name = input.name.as_deref().map(str::trim).unwrap_or(&before.name);
        let next_contents = input
            .contents
            .as_deref()
            .map(str::trim)
            .unwrap_or(&before.contents);
        let next_price = input.price.unwrap_or(before.price);
        let next_cost_price = input.cost_price.unwrap_or(before.cost_price);
        let next_daily_stock = input.daily_stock.or(before.daily_stock);
        let next_active = input.is_active.unwrap_or(before.is_active);

        let updated = sqlx::query_as::<_, PackageRecord>(
            r#"
            UPDATE packages
            SET name = $2,
                contents = $3,
                price = $4,
                cost_price = $5,
                daily_stock = $6,
                is_active = $7,
                updated_at = NOW()
            WHERE id = $1
            RETURNING id, program_id, name, contents, price, cost_price, daily_stock, is_active, created_at, updated_at
            "#,
        )
        .bind(id)
        .bind(next_name)
        .bind(next_contents)
        .bind(next_price)
        .bind(next_cost_price)
        .bind(next_daily_stock)
        .bind(next_active)
        .fetch_one(&mut *tx)
        .await?;

        let before_json = serde_json::to_value(&before).ok();
        let after_json = serde_json::to_value(&updated).ok();
        AuditLogRepo::record(
            &mut tx,
            actor_id,
            "PACKAGE_UPDATED",
            "packages",
            updated.id,
            before_json,
            after_json,
        )
        .await?;

        tx.commit().await?;
        Ok(Some(updated))
    }

    /// Soft-deactivates a package (`is_active = FALSE`) to preserve FK history and records `PACKAGE_DELETED`.
    pub async fn delete(&self, actor_id: Option<Uuid>, id: Uuid) -> Result<bool, DbError> {
        let mut tx = self.pool.begin().await?;
        let Some(before) = sqlx::query_as::<_, PackageRecord>(
            r#"
            SELECT id, program_id, name, contents, price, cost_price, daily_stock, is_active, created_at, updated_at
            FROM packages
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

        let after = sqlx::query_as::<_, PackageRecord>(
            r#"
            UPDATE packages
            SET is_active = FALSE, updated_at = NOW()
            WHERE id = $1
            RETURNING id, program_id, name, contents, price, cost_price, daily_stock, is_active, created_at, updated_at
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
            "PACKAGE_DELETED",
            "packages",
            after.id,
            before_json,
            after_json,
        )
        .await?;

        tx.commit().await?;
        Ok(true)
    }
}
