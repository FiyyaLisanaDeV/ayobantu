//! User and device token persistence queries (`users`, `device_tokens`).

use ayobantu_domain::UserRole;
use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::pool::DbError;

/// Row projection for an authenticated user.
#[derive(Debug, Clone, FromRow)]
pub struct UserRecord {
    pub id: Uuid,
    pub google_sub: Option<String>,
    pub email: String,
    pub name: String,
    pub phone: Option<String>,
    pub role: String,
    pub totp_enabled_at: Option<DateTime<Utc>>,
    pub is_active: bool,
    pub deleted_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl UserRecord {
    /// Parses the persisted `role` text into a typed `UserRole`.
    pub fn parsed_role(&self) -> UserRole {
        match self.role.as_str() {
            "courier" => UserRole::Courier,
            "manager" => UserRole::Manager,
            "admin" => UserRole::Admin,
            _ => UserRole::Customer,
        }
    }
}

/// Repository for user accounts and FCM device tokens.
#[derive(Clone)]
pub struct UserRepo {
    pool: PgPool,
}

impl UserRepo {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn find_by_id(&self, user_id: Uuid) -> Result<Option<UserRecord>, DbError> {
        let row = sqlx::query_as::<_, UserRecord>(
            r#"
            SELECT id, google_sub, email, name, phone, role, totp_enabled_at, is_active, deleted_at, created_at, updated_at
            FROM users
            WHERE id = $1 AND deleted_at IS NULL
            "#,
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }

    /// Finds an existing user by `google_sub` (or creates a new `customer` account on first login).
    pub async fn upsert_from_google(
        &self,
        google_sub: &str,
        email: &str,
        name: &str,
    ) -> Result<UserRecord, DbError> {
        let row = sqlx::query_as::<_, UserRecord>(
            r#"
            INSERT INTO users (google_sub, email, name, role, is_active)
            VALUES ($1, $2, $3, 'customer', TRUE)
            ON CONFLICT (google_sub) DO UPDATE
            SET email = EXCLUDED.email,
                name = EXCLUDED.name,
                updated_at = NOW()
            RETURNING id, google_sub, email, name, phone, role, totp_enabled_at, is_active, deleted_at, created_at, updated_at
            "#,
        )
        .bind(google_sub)
        .bind(email)
        .bind(name)
        .fetch_one(&self.pool)
        .await?;
        Ok(row)
    }

    /// Registers or refreshes an FCM device token for push notifications.
    pub async fn upsert_device_token(
        &self,
        user_id: Uuid,
        token: &str,
        platform: &str,
    ) -> Result<(), DbError> {
        let normalized_platform = if platform == "web" { "web" } else { "android" };
        sqlx::query(
            r#"
            INSERT INTO device_tokens (user_id, token, platform)
            VALUES ($1, $2, $3)
            ON CONFLICT (token) DO UPDATE
            SET user_id = EXCLUDED.user_id,
                platform = EXCLUDED.platform,
                updated_at = NOW()
            "#,
        )
        .bind(user_id)
        .bind(token)
        .bind(normalized_platform)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Returns the hospital IDs assigned to a user in `user_hospitals`.
    pub async fn list_hospital_ids(&self, user_id: Uuid) -> Result<Vec<Uuid>, DbError> {
        let rows = sqlx::query_scalar::<_, Uuid>(
            r#"
            SELECT hospital_id
            FROM user_hospitals
            WHERE user_id = $1
            ORDER BY hospital_id ASC
            "#,
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// Deletes all FCM device tokens associated with a user (used on logout).
    pub async fn delete_device_tokens_for_user(&self, user_id: Uuid) -> Result<(), DbError> {
        sqlx::query(
            r#"
            DELETE FROM device_tokens
            WHERE user_id = $1
            "#,
        )
        .bind(user_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Soft-deletes a user account and anonymizes PII in compliance with UU PDP & Play Store policy.
    /// Financial history (`orders`, `payments`, `refunds`) retains the opaque `user_id` FK anonymously.
    pub async fn soft_delete_and_anonymize(&self, user_id: Uuid) -> Result<bool, DbError> {
        let anonymized_email = format!("deleted-{user_id}@anonymized.invalid");
        let mut tx = self.pool.begin().await?;

        let result = sqlx::query(
            r#"
            UPDATE users
            SET google_sub = NULL,
                email = $2,
                name = 'Akun Dihapus',
                phone = NULL,
                totp_secret_encrypted = NULL,
                totp_enabled_at = NULL,
                is_active = FALSE,
                deleted_at = NOW(),
                updated_at = NOW()
            WHERE id = $1 AND deleted_at IS NULL
            "#,
        )
        .bind(user_id)
        .bind(&anonymized_email)
        .execute(&mut *tx)
        .await?;

        if result.rows_affected() == 0 {
            tx.rollback().await?;
            return Ok(false);
        }

        sqlx::query(
            r#"
            DELETE FROM device_tokens
            WHERE user_id = $1
            "#,
        )
        .bind(user_id)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            r#"
            DELETE FROM user_hospitals
            WHERE user_id = $1
            "#,
        )
        .bind(user_id)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(true)
    }
}
