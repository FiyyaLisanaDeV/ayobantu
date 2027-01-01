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
}
