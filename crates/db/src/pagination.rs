//! Reusable opaque cursor pagination helper for PostgreSQL listings.
//!
//! Avoids large `OFFSET` scans by paginating deterministically on `(created_at, id)`.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::pool::DbError;

/// Default number of records returned when callers omit `limit`.
pub const DEFAULT_PAGE_LIMIT: i64 = 20;

/// Maximum number of records allowed in a single page request.
pub const MAX_PAGE_LIMIT: i64 = 100;

/// Opaque cursor encoded as URL-safe base64 JSON containing `(created_at, id)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cursor {
    pub created_at: DateTime<Utc>,
    pub id: Uuid,
}

impl Cursor {
    /// Creates a new cursor from a record timestamp and identifier.
    pub fn new(created_at: DateTime<Utc>, id: Uuid) -> Self {
        Self { created_at, id }
    }

    /// Encodes the cursor into an opaque URL-safe base64 string without padding.
    pub fn encode(&self) -> Result<String, DbError> {
        let raw = serde_json::to_vec(self)
            .map_err(|e| DbError::InvalidInput(format!("failed to encode cursor: {e}")))?;
        Ok(URL_SAFE_NO_PAD.encode(raw))
    }

    /// Decodes an opaque cursor string back into `(created_at, id)`.
    pub fn decode(token: &str) -> Result<Self, DbError> {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            return Err(DbError::InvalidInput("cursor tidak boleh kosong".into()));
        }
        let bytes = URL_SAFE_NO_PAD
            .decode(trimmed)
            .map_err(|_| DbError::InvalidInput("format cursor tidak valid".into()))?;
        serde_json::from_slice(&bytes)
            .map_err(|_| DbError::InvalidInput("isi cursor tidak valid".into()))
    }
}

/// Clamps an optional caller-provided `limit` into `[1, MAX_PAGE_LIMIT]`.
pub fn clamp_limit(limit: Option<i64>) -> i64 {
    limit.unwrap_or(DEFAULT_PAGE_LIMIT).clamp(1, MAX_PAGE_LIMIT)
}

/// Paginated collection returned by cursor-based repository queries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CursorPage<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

impl<T> CursorPage<T> {
    /// Builds a `CursorPage` from rows fetched using `LIMIT (limit + 1)`.
    pub fn from_rows(
        mut rows: Vec<T>,
        limit: i64,
        cursor_fn: impl Fn(&T) -> Cursor,
    ) -> Result<Self, DbError> {
        let max_items = usize::try_from(limit.max(1)).unwrap_or(DEFAULT_PAGE_LIMIT as usize);
        let has_more = rows.len() > max_items;
        if has_more {
            rows.truncate(max_items);
        }
        let next_cursor = if has_more {
            rows.last().map(cursor_fn).map(|c| c.encode()).transpose()?
        } else {
            None
        };
        Ok(Self {
            items: rows,
            next_cursor,
            has_more,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_roundtrip_and_invalid_inputs() {
        let now = Utc::now();
        let id = Uuid::new_v4();
        let cursor = Cursor::new(now, id);

        let encoded = cursor.encode().unwrap_or_default();
        assert!(!encoded.is_empty());
        assert!(!encoded.contains('='));

        let decoded = Cursor::decode(&encoded);
        assert!(decoded.is_ok());
        if let Ok(d) = decoded {
            assert_eq!(d.id, id);
            assert_eq!(d.created_at, now);
        }

        assert!(matches!(Cursor::decode(""), Err(DbError::InvalidInput(_))));
        assert!(matches!(
            Cursor::decode("not-base64!!!"),
            Err(DbError::InvalidInput(_))
        ));
    }

    #[test]
    fn clamp_limit_enforces_bounds() {
        assert_eq!(clamp_limit(None), DEFAULT_PAGE_LIMIT);
        assert_eq!(clamp_limit(Some(0)), 1);
        assert_eq!(clamp_limit(Some(-5)), 1);
        assert_eq!(clamp_limit(Some(25)), 25);
        assert_eq!(clamp_limit(Some(500)), MAX_PAGE_LIMIT);
    }

    #[test]
    fn cursor_page_from_rows_sets_has_more_and_next_cursor() {
        let base = Utc::now();
        let rows: Vec<(i32, DateTime<Utc>, Uuid)> = (0..3)
            .map(|i| {
                (
                    i,
                    base + chrono::Duration::seconds(i64::from(i)),
                    Uuid::new_v4(),
                )
            })
            .collect();

        let page = CursorPage::from_rows(rows, 2, |(_, ts, id)| Cursor::new(*ts, *id));
        assert!(page.is_ok());
        if let Ok(p) = page {
            assert_eq!(p.items.len(), 2);
            assert!(p.has_more);
            assert!(p.next_cursor.is_some());
            if let Some(tok) = &p.next_cursor {
                let dec = Cursor::decode(tok);
                assert_eq!(dec.ok().map(|c| c.id), Some(p.items[1].2));
            }
        }
    }
}
