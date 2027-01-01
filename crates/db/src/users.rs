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

    /// Reads the encrypted TOTP secret for an active, non-deleted user.
    pub async fn get_totp_secret(&self, user_id: Uuid) -> Result<Option<String>, DbError> {
        let secret = sqlx::query_scalar::<_, Option<String>>(
            r#"
            SELECT totp_secret_encrypted
            FROM users
            WHERE id = $1 AND deleted_at IS NULL
            "#,
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await?
        .flatten();
        Ok(secret)
    }

    /// Persists an AES-256-GCM encrypted TOTP secret and appends a `TOTP_SETUP_INITIATED` audit log
    /// atomically in a single PostgreSQL transaction. Never logs the secret value itself.
    pub async fn save_totp_secret(
        &self,
        user_id: Uuid,
        encrypted_secret: &str,
    ) -> Result<(), DbError> {
        let mut tx = self.pool.begin().await?;

        let res = sqlx::query(
            r#"
            UPDATE users
            SET totp_secret_encrypted = $2,
                updated_at = NOW()
            WHERE id = $1 AND deleted_at IS NULL
            "#,
        )
        .bind(user_id)
        .bind(encrypted_secret)
        .execute(&mut *tx)
        .await?;

        if res.rows_affected() == 0 {
            tx.rollback().await?;
            return Err(DbError::InvalidInput("user not found".to_string()));
        }

        crate::AuditLogRepo::record(
            &mut tx,
            Some(user_id),
            "TOTP_SETUP_INITIATED",
            "users",
            user_id,
            None,
            Some(serde_json::json!({ "totp_secret_configured": true })),
        )
        .await?;

        tx.commit().await?;
        Ok(())
    }

    /// Marks 2FA TOTP as enabled for the user and records `TOTP_ENABLED` in `audit_logs`
    /// inside the same PostgreSQL transaction.
    pub async fn enable_totp(&self, user_id: Uuid) -> Result<DateTime<Utc>, DbError> {
        let mut tx = self.pool.begin().await?;

        let enabled_at = sqlx::query_scalar::<_, DateTime<Utc>>(
            r#"
            UPDATE users
            SET totp_enabled_at = COALESCE(totp_enabled_at, NOW()),
                updated_at = NOW()
            WHERE id = $1 AND deleted_at IS NULL AND totp_secret_encrypted IS NOT NULL
            RETURNING totp_enabled_at
            "#,
        )
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| {
            DbError::InvalidInput("user not found or TOTP secret not configured".to_string())
        })?;

        crate::AuditLogRepo::record(
            &mut tx,
            Some(user_id),
            "TOTP_ENABLED",
            "users",
            user_id,
            Some(serde_json::json!({ "totp_enabled": false })),
            Some(serde_json::json!({ "totp_enabled": true, "totp_enabled_at": enabled_at })),
        )
        .await?;

        tx.commit().await?;
        Ok(enabled_at)
    }

    /// Appends a `TOTP_VERIFIED` audit log entry for an already-enabled user verifying a new session.
    pub async fn record_totp_verified(&self, user_id: Uuid) -> Result<(), DbError> {
        let mut tx = self.pool.begin().await?;
        crate::AuditLogRepo::record(
            &mut tx,
            Some(user_id),
            "TOTP_VERIFIED",
            "users",
            user_id,
            None,
            Some(serde_json::json!({ "totp_verified": true })),
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }
}
