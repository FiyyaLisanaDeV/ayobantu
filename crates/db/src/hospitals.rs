//! Golden Pattern SQLx repositories for `hospitals` and `wards` (`docs/02-database-erd.md` §3.5–3.6).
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

/// Row representation of `hospitals`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, FromRow)]
pub struct HospitalRecord {
    pub id: Uuid,
    pub name: String,
    pub city: String,
    pub address: String,
    pub daily_quota: i32,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Row representation of `wards`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, FromRow)]
pub struct WardRecord {
    pub id: Uuid,
    pub hospital_id: Uuid,
    pub name: String,
    pub capacity: i32,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Input payload for creating a hospital.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateHospitalInput {
    pub name: String,
    pub city: String,
    pub address: String,
    pub daily_quota: i32,
    pub is_active: bool,
}

/// Input payload for updating a hospital.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UpdateHospitalInput {
    pub name: Option<String>,
    pub city: Option<String>,
    pub address: Option<String>,
    pub daily_quota: Option<i32>,
    pub is_active: Option<bool>,
}

/// Input payload for creating a ward.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateWardInput {
    pub hospital_id: Uuid,
    pub name: String,
    pub capacity: i32,
    pub is_active: bool,
}

/// Input payload for updating a ward.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UpdateWardInput {
    pub name: Option<String>,
    pub capacity: Option<i32>,
    pub is_active: Option<bool>,
}

/// SQLx repository for `hospitals`.
#[derive(Debug, Clone)]
pub struct HospitalRepo {
    pool: PgPool,
}

impl HospitalRepo {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Lists active hospitals ordered by `(created_at DESC, id DESC)` using cursor pagination.
    pub async fn list_active(
        &self,
        limit: Option<i64>,
        cursor: Option<&Cursor>,
    ) -> Result<CursorPage<HospitalRecord>, DbError> {
        let bounded = clamp_limit(limit);
        let fetch_limit = bounded.saturating_add(1);
        let rows = match cursor {
            Some(c) => {
                sqlx::query_as::<_, HospitalRecord>(
                    r#"
                    SELECT id, name, city, address, daily_quota, is_active, created_at, updated_at
                    FROM hospitals
                    WHERE is_active = TRUE
                      AND (created_at, id) < ($1, $2)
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
                sqlx::query_as::<_, HospitalRecord>(
                    r#"
                    SELECT id, name, city, address, daily_quota, is_active, created_at, updated_at
                    FROM hospitals
                    WHERE is_active = TRUE
                    ORDER BY created_at DESC, id DESC
                    LIMIT $1
                    "#,
                )
                .bind(fetch_limit)
                .fetch_all(&self.pool)
                .await?
            }
        };
        CursorPage::from_rows(rows, bounded, |h| Cursor::new(h.created_at, h.id))
    }

    /// Lists all hospitals (including inactive) for admin views using cursor pagination.
    pub async fn list_all(
        &self,
        limit: Option<i64>,
        cursor: Option<&Cursor>,
    ) -> Result<CursorPage<HospitalRecord>, DbError> {
        let bounded = clamp_limit(limit);
        let fetch_limit = bounded.saturating_add(1);
        let rows = match cursor {
            Some(c) => {
                sqlx::query_as::<_, HospitalRecord>(
                    r#"
                    SELECT id, name, city, address, daily_quota, is_active, created_at, updated_at
                    FROM hospitals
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
                sqlx::query_as::<_, HospitalRecord>(
                    r#"
                    SELECT id, name, city, address, daily_quota, is_active, created_at, updated_at
                    FROM hospitals
                    ORDER BY created_at DESC, id DESC
                    LIMIT $1
                    "#,
                )
                .bind(fetch_limit)
                .fetch_all(&self.pool)
                .await?
            }
        };
        CursorPage::from_rows(rows, bounded, |h| Cursor::new(h.created_at, h.id))
    }

    /// Finds a single hospital by ID.
    pub async fn find_by_id(&self, id: Uuid) -> Result<Option<HospitalRecord>, DbError> {
        let row = sqlx::query_as::<_, HospitalRecord>(
            r#"
            SELECT id, name, city, address, daily_quota, is_active, created_at, updated_at
            FROM hospitals
            WHERE id = $1
            "#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }

    /// Inserts a new hospital and records `HOSPITAL_CREATED` in the same transaction.
    pub async fn create(
        &self,
        actor_id: Option<Uuid>,
        input: &CreateHospitalInput,
    ) -> Result<HospitalRecord, DbError> {
        let mut tx = self.pool.begin().await?;
        let created = sqlx::query_as::<_, HospitalRecord>(
            r#"
            INSERT INTO hospitals (name, city, address, daily_quota, is_active)
            VALUES ($1, $2, $3, $4, $5)
            RETURNING id, name, city, address, daily_quota, is_active, created_at, updated_at
            "#,
        )
        .bind(input.name.trim())
        .bind(input.city.trim())
        .bind(input.address.trim())
        .bind(input.daily_quota)
        .bind(input.is_active)
        .fetch_one(&mut *tx)
        .await?;

        let after_json = serde_json::to_value(&created).ok();
        AuditLogRepo::record(
            &mut tx,
            actor_id,
            "HOSPITAL_CREATED",
            "hospitals",
            created.id,
            None,
            after_json,
        )
        .await?;

        tx.commit().await?;
        Ok(created)
    }

    /// Updates a hospital using `FOR UPDATE` locking and records `HOSPITAL_UPDATED`.
    pub async fn update(
        &self,
        actor_id: Option<Uuid>,
        id: Uuid,
        input: &UpdateHospitalInput,
    ) -> Result<Option<HospitalRecord>, DbError> {
        let mut tx = self.pool.begin().await?;
        let Some(before) = sqlx::query_as::<_, HospitalRecord>(
            r#"
            SELECT id, name, city, address, daily_quota, is_active, created_at, updated_at
            FROM hospitals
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
        let next_city = input.city.as_deref().map(str::trim).unwrap_or(&before.city);
        let next_address = input
            .address
            .as_deref()
            .map(str::trim)
            .unwrap_or(&before.address);
        let next_quota = input.daily_quota.unwrap_or(before.daily_quota);
        let next_active = input.is_active.unwrap_or(before.is_active);

        let updated = sqlx::query_as::<_, HospitalRecord>(
            r#"
            UPDATE hospitals
            SET name = $2,
                city = $3,
                address = $4,
                daily_quota = $5,
                is_active = $6,
                updated_at = NOW()
            WHERE id = $1
            RETURNING id, name, city, address, daily_quota, is_active, created_at, updated_at
            "#,
        )
        .bind(id)
        .bind(next_name)
        .bind(next_city)
        .bind(next_address)
        .bind(next_quota)
        .bind(next_active)
        .fetch_one(&mut *tx)
        .await?;

        let before_json = serde_json::to_value(&before).ok();
        let after_json = serde_json::to_value(&updated).ok();
        AuditLogRepo::record(
            &mut tx,
            actor_id,
            "HOSPITAL_UPDATED",
            "hospitals",
            updated.id,
            before_json,
            after_json,
        )
        .await?;

        tx.commit().await?;
        Ok(Some(updated))
    }

    /// Soft-deactivates a hospital (`is_active = FALSE`) to preserve FK history and records `HOSPITAL_DELETED`.
    pub async fn delete(&self, actor_id: Option<Uuid>, id: Uuid) -> Result<bool, DbError> {
        let mut tx = self.pool.begin().await?;
        let Some(before) = sqlx::query_as::<_, HospitalRecord>(
            r#"
            SELECT id, name, city, address, daily_quota, is_active, created_at, updated_at
            FROM hospitals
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

        let after = sqlx::query_as::<_, HospitalRecord>(
            r#"
            UPDATE hospitals
            SET is_active = FALSE, updated_at = NOW()
            WHERE id = $1
            RETURNING id, name, city, address, daily_quota, is_active, created_at, updated_at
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
            "HOSPITAL_DELETED",
            "hospitals",
            after.id,
            before_json,
            after_json,
        )
        .await?;

        tx.commit().await?;
        Ok(true)
    }
}

/// SQLx repository for `wards`.
#[derive(Debug, Clone)]
pub struct WardRepo {
    pool: PgPool,
}

impl WardRepo {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Lists wards optionally filtered by `hospital_id` using cursor pagination.
    pub async fn list(
        &self,
        hospital_id: Option<Uuid>,
        limit: Option<i64>,
        cursor: Option<&Cursor>,
    ) -> Result<CursorPage<WardRecord>, DbError> {
        let bounded = clamp_limit(limit);
        let fetch_limit = bounded.saturating_add(1);
        let rows = match (hospital_id, cursor) {
            (Some(hid), Some(c)) => {
                sqlx::query_as::<_, WardRecord>(
                    r#"
                    SELECT id, hospital_id, name, capacity, is_active, created_at, updated_at
                    FROM wards
                    WHERE hospital_id = $1
                      AND (created_at, id) < ($2, $3)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $4
                    "#,
                )
                .bind(hid)
                .bind(c.created_at)
                .bind(c.id)
                .bind(fetch_limit)
                .fetch_all(&self.pool)
                .await?
            }
            (Some(hid), None) => {
                sqlx::query_as::<_, WardRecord>(
                    r#"
                    SELECT id, hospital_id, name, capacity, is_active, created_at, updated_at
                    FROM wards
                    WHERE hospital_id = $1
                    ORDER BY created_at DESC, id DESC
                    LIMIT $2
                    "#,
                )
                .bind(hid)
                .bind(fetch_limit)
                .fetch_all(&self.pool)
                .await?
            }
            (None, Some(c)) => {
                sqlx::query_as::<_, WardRecord>(
                    r#"
                    SELECT id, hospital_id, name, capacity, is_active, created_at, updated_at
                    FROM wards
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
                sqlx::query_as::<_, WardRecord>(
                    r#"
                    SELECT id, hospital_id, name, capacity, is_active, created_at, updated_at
                    FROM wards
                    ORDER BY created_at DESC, id DESC
                    LIMIT $1
                    "#,
                )
                .bind(fetch_limit)
                .fetch_all(&self.pool)
                .await?
            }
        };
        CursorPage::from_rows(rows, bounded, |w| Cursor::new(w.created_at, w.id))
    }

    /// Finds a single ward by ID.
    pub async fn find_by_id(&self, id: Uuid) -> Result<Option<WardRecord>, DbError> {
        let row = sqlx::query_as::<_, WardRecord>(
            r#"
            SELECT id, hospital_id, name, capacity, is_active, created_at, updated_at
            FROM wards
            WHERE id = $1
            "#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }

    /// Inserts a new ward and records `WARD_CREATED` in the same transaction.
    pub async fn create(
        &self,
        actor_id: Option<Uuid>,
        input: &CreateWardInput,
    ) -> Result<WardRecord, DbError> {
        let mut tx = self.pool.begin().await?;
        let created = sqlx::query_as::<_, WardRecord>(
            r#"
            INSERT INTO wards (hospital_id, name, capacity, is_active)
            VALUES ($1, $2, $3, $4)
            RETURNING id, hospital_id, name, capacity, is_active, created_at, updated_at
            "#,
        )
        .bind(input.hospital_id)
        .bind(input.name.trim())
        .bind(input.capacity)
        .bind(input.is_active)
        .fetch_one(&mut *tx)
        .await?;

        let after_json = serde_json::to_value(&created).ok();
        AuditLogRepo::record(
            &mut tx,
            actor_id,
            "WARD_CREATED",
            "wards",
            created.id,
            None,
            after_json,
        )
        .await?;

        tx.commit().await?;
        Ok(created)
    }

    /// Updates a ward using `FOR UPDATE` locking and records `WARD_UPDATED`.
    pub async fn update(
        &self,
        actor_id: Option<Uuid>,
        id: Uuid,
        input: &UpdateWardInput,
    ) -> Result<Option<WardRecord>, DbError> {
        let mut tx = self.pool.begin().await?;
        let Some(before) = sqlx::query_as::<_, WardRecord>(
            r#"
            SELECT id, hospital_id, name, capacity, is_active, created_at, updated_at
            FROM wards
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
        let next_capacity = input.capacity.unwrap_or(before.capacity);
        let next_active = input.is_active.unwrap_or(before.is_active);

        let updated = sqlx::query_as::<_, WardRecord>(
            r#"
            UPDATE wards
            SET name = $2,
                capacity = $3,
                is_active = $4,
                updated_at = NOW()
            WHERE id = $1
            RETURNING id, hospital_id, name, capacity, is_active, created_at, updated_at
            "#,
        )
        .bind(id)
        .bind(next_name)
        .bind(next_capacity)
        .bind(next_active)
        .fetch_one(&mut *tx)
        .await?;

        let before_json = serde_json::to_value(&before).ok();
        let after_json = serde_json::to_value(&updated).ok();
        AuditLogRepo::record(
            &mut tx,
            actor_id,
            "WARD_UPDATED",
            "wards",
            updated.id,
            before_json,
            after_json,
        )
        .await?;

        tx.commit().await?;
        Ok(Some(updated))
    }

    /// Soft-deactivates a ward (`is_active = FALSE`) to preserve FK history and records `WARD_DELETED`.
    pub async fn delete(&self, actor_id: Option<Uuid>, id: Uuid) -> Result<bool, DbError> {
        let mut tx = self.pool.begin().await?;
        let Some(before) = sqlx::query_as::<_, WardRecord>(
            r#"
            SELECT id, hospital_id, name, capacity, is_active, created_at, updated_at
            FROM wards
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

        let after = sqlx::query_as::<_, WardRecord>(
            r#"
            UPDATE wards
            SET is_active = FALSE, updated_at = NOW()
            WHERE id = $1
            RETURNING id, hospital_id, name, capacity, is_active, created_at, updated_at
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
            "WARD_DELETED",
            "wards",
            after.id,
            before_json,
            after_json,
        )
        .await?;

        tx.commit().await?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn hospitals_and_wards_crud_audit_when_postgres_configured() {
        let Ok(database_url) = std::env::var("DATABASE_URL") else {
            return;
        };
        let Ok(pool) = PgPool::connect(&database_url).await else {
            return;
        };
        if crate::run_migrations(&pool).await.is_err() {
            return;
        }

        let hospital_repo = HospitalRepo::new(pool.clone());
        let ward_repo = WardRepo::new(pool.clone());

        let created_h = hospital_repo
            .create(
                None,
                &CreateHospitalInput {
                    name: "RS Uji Integrasi".into(),
                    city: "Kendari".into(),
                    address: "Jl. Pengujian No. 1".into(),
                    daily_quota: 40,
                    is_active: true,
                },
            )
            .await;
        assert!(created_h.is_ok());
        let Ok(h) = created_h else {
            return;
        };

        let updated_h = hospital_repo
            .update(
                None,
                h.id,
                &UpdateHospitalInput {
                    daily_quota: Some(60),
                    ..Default::default()
                },
            )
            .await;
        assert_eq!(updated_h.ok().flatten().map(|r| r.daily_quota), Some(60));

        let created_w = ward_repo
            .create(
                None,
                &CreateWardInput {
                    hospital_id: h.id,
                    name: "Bangsal Melati".into(),
                    capacity: 24,
                    is_active: true,
                },
            )
            .await;
        assert!(created_w.is_ok());
        let Ok(w) = created_w else {
            return;
        };

        assert_eq!(ward_repo.delete(None, w.id).await.ok(), Some(true));
        assert_eq!(hospital_repo.delete(None, h.id).await.ok(), Some(true));

        let h_audits = AuditLogRepo::list_for_entity(&pool, "hospitals", h.id, 10)
            .await
            .unwrap_or_default();
        assert_eq!(h_audits.len(), 3);

        let w_audits = AuditLogRepo::list_for_entity(&pool, "wards", w.id, 10)
            .await
            .unwrap_or_default();
        assert_eq!(w_audits.len(), 2);
    }
}
