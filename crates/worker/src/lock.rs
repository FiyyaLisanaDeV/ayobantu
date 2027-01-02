//! PostgreSQL session-level advisory lock helper for multi-instance safe workers (`T2.4`).

use sqlx::pool::PoolConnection;
use sqlx::{PgPool, Postgres};

/// Distinct advisory lock ID for the payment expiry job.
pub const LOCK_ID_EXPIRY: i64 = 0x4159_4F42_0002_0401;

/// Distinct advisory lock ID for the QRIS gateway reconciliation job.
pub const LOCK_ID_RECONCILE: i64 = 0x4159_4F42_0002_0402;

/// Distinct advisory lock ID for the Merchant Relay heartbeat watchdog job.
pub const LOCK_ID_WATCHDOG: i64 = 0x4159_4F42_0002_0403;

/// Holds a dedicated PostgreSQL connection owning a session-level advisory lock.
pub struct AdvisoryLockGuard {
    conn: Option<PoolConnection<Postgres>>,
    lock_id: i64,
}

impl AdvisoryLockGuard {
    /// Attempts to acquire a non-blocking session advisory lock via `pg_try_advisory_lock`.
    /// Returns `Ok(Some(guard))` when acquired, or `Ok(None)` when another instance holds it.
    pub async fn try_acquire(pool: &PgPool, lock_id: i64) -> Result<Option<Self>, sqlx::Error> {
        let mut conn = pool.acquire().await?;
        let acquired: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
            .bind(lock_id)
            .fetch_one(&mut *conn)
            .await?;

        if acquired {
            Ok(Some(Self {
                conn: Some(conn),
                lock_id,
            }))
        } else {
            Ok(None)
        }
    }

    /// Explicitly unlocks the advisory lock before returning the connection to the pool.
    /// If the task drops or crashes before calling `release`, the connection is detached
    /// and closed so PostgreSQL releases the session lock automatically.
    pub async fn release(mut self) {
        if let Some(mut conn) = self.conn.take()
            && let Err(err) = sqlx::query("SELECT pg_advisory_unlock($1)")
                .bind(self.lock_id)
                .execute(&mut *conn)
                .await
        {
            tracing::warn!(
                lock_id = self.lock_id,
                error = %err,
                "failed to explicitly release postgres advisory lock; closing connection"
            );
            let _ = conn.detach();
        }
    }
}

impl Drop for AdvisoryLockGuard {
    fn drop(&mut self) {
        if let Some(conn) = self.conn.take() {
            // Detach instead of returning to PgPool so the session lock is released on close.
            let _ = conn.detach();
        }
    }
}
