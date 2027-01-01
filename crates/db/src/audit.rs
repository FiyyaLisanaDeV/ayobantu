//! Append-only transactional writer for `audit_logs` (`docs/02-database-erd.md` §3.17).
//!
//! By design this repository exposes NO update or delete operations.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::pool::DbError;

/// SQL statement for append-only `audit_logs` insertion.
pub const INSERT_AUDIT_LOG_SQL: &str = r#"
INSERT INTO audit_logs (actor_id, action, entity, entity_id, before, after)
VALUES ($1, $2, $3, $4, $5, $6)
RETURNING id, actor_id, action, entity, entity_id, before, after, created_at
"#;

/// Row representation of an immutable `audit_logs` entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct AuditLogRecord {
    pub id: Uuid,
    pub actor_id: Option<Uuid>,
    pub action: String,
    pub entity: String,
    pub entity_id: Uuid,
    pub before: Option<Value>,
    pub after: Option<Value>,
    pub created_at: DateTime<Utc>,
}

/// Strictly append-only repository for `audit_logs`.
pub struct AuditLogRepo;

impl AuditLogRepo {
    /// Validates `action` and `entity` inputs before executing a database insert.
    pub fn validate_fields<'a>(
        action: &'a str,
        entity: &'a str,
    ) -> Result<(&'a str, &'a str), DbError> {
        let action = action.trim();
        let entity = entity.trim();
        if action.is_empty() {
            return Err(DbError::InvalidInput(
                "audit_logs.action must not be empty".to_string(),
            ));
        }
        if entity.is_empty() {
            return Err(DbError::InvalidInput(
                "audit_logs.entity must not be empty".to_string(),
            ));
        }
        Ok((action, entity))
    }

    /// Appends an immutable audit entry inside the caller's PostgreSQL transaction.
    ///
    /// Pass `actor_id = None` for system/worker/webhook actions.
    pub async fn record(
        tx: &mut Transaction<'_, Postgres>,
        actor_id: Option<Uuid>,
        action: &str,
        entity: &str,
        entity_id: Uuid,
        before: Option<Value>,
        after: Option<Value>,
    ) -> Result<AuditLogRecord, DbError> {
        let (action, entity) = Self::validate_fields(action, entity)?;

        let row = sqlx::query_as::<_, AuditLogRecord>(INSERT_AUDIT_LOG_SQL)
            .bind(actor_id)
            .bind(action)
            .bind(entity)
            .bind(entity_id)
            .bind(before)
            .bind(after)
            .fetch_one(&mut **tx)
            .await?;

        Ok(row)
    }

    /// Read-only listing of recent audit entries for a specific entity (newest first).
    pub async fn list_for_entity(
        pool: &PgPool,
        entity: &str,
        entity_id: Uuid,
        limit: i64,
    ) -> Result<Vec<AuditLogRecord>, DbError> {
        let bounded_limit = limit.clamp(1, 100);
        let rows = sqlx::query_as::<_, AuditLogRecord>(
            r#"
            SELECT id, actor_id, action, entity, entity_id, before, after, created_at
            FROM audit_logs
            WHERE entity = $1 AND entity_id = $2
            ORDER BY created_at DESC, id DESC
            LIMIT $3
            "#,
        )
        .bind(entity.trim())
        .bind(entity_id)
        .bind(bounded_limit)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn audit_log_insert_sql_is_append_only_and_matches_schema() {
        let upper = INSERT_AUDIT_LOG_SQL.to_uppercase();
        assert!(upper.contains("INSERT INTO AUDIT_LOGS"));
        assert!(!upper.contains("UPDATE "));
        assert!(!upper.contains("DELETE "));
        for col in [
            "actor_id",
            "action",
            "entity",
            "entity_id",
            "before",
            "after",
            "created_at",
        ] {
            assert!(
                INSERT_AUDIT_LOG_SQL.contains(col),
                "missing expected audit_logs column in SQL: {col}"
            );
        }
    }

    #[test]
    fn audit_log_validate_fields_rejects_blank_action_or_entity() {
        assert!(matches!(
            AuditLogRepo::validate_fields("   ", "users"),
            Err(DbError::InvalidInput(_))
        ));
        assert!(matches!(
            AuditLogRepo::validate_fields("TOTP_ENABLED", " "),
            Err(DbError::InvalidInput(_))
        ));
        let valid = AuditLogRepo::validate_fields(" TOTP_ENABLED ", " users ");
        assert_eq!(valid.ok(), Some(("TOTP_ENABLED", "users")));
    }

    #[tokio::test]
    async fn audit_log_record_is_transactional_when_postgres_configured() {
        let Ok(database_url) = std::env::var("DATABASE_URL") else {
            return;
        };
        let Ok(pool) = PgPool::connect(&database_url).await else {
            return;
        };
        if crate::run_migrations(&pool).await.is_err() {
            return;
        }

        let entity_id = Uuid::new_v4();

        // Rolled-back transaction must NOT persist audit rows
        if let Ok(mut tx) = pool.begin().await {
            let rec = AuditLogRepo::record(
                &mut tx,
                None,
                "TOTP_TEST_ROLLBACK",
                "users",
                entity_id,
                None,
                Some(json!({"rolled_back": true})),
            )
            .await;
            assert!(rec.is_ok());
            assert!(tx.rollback().await.is_ok());
        }
        let after_rollback = AuditLogRepo::list_for_entity(&pool, "users", entity_id, 10).await;
        assert_eq!(after_rollback.ok().map(|v| v.len()), Some(0));

        // Committed transaction MUST persist audit row
        if let Ok(mut tx) = pool.begin().await {
            let rec = AuditLogRepo::record(
                &mut tx,
                None,
                "TOTP_ENABLED",
                "users",
                entity_id,
                Some(json!({"totp_enabled": false})),
                Some(json!({"totp_enabled": true})),
            )
            .await;
            assert!(rec.is_ok());
            assert!(tx.commit().await.is_ok());
        }
        let after_commit = AuditLogRepo::list_for_entity(&pool, "users", entity_id, 10).await;
        let rows = after_commit.unwrap_or_default();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].action, "TOTP_ENABLED");
        assert_eq!(rows[0].entity, "users");
        assert_eq!(rows[0].entity_id, entity_id);
    }
}
