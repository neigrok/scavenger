use async_trait::async_trait;
use seeker::ids::{LogId, Seq};
use seeker::log::Cursor;
use shopper_actions::repositories::{CursorRepository, StoreError};
use sqlx::SqlitePool;

pub struct CursorStore {
    pool: SqlitePool,
}

impl CursorStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl CursorRepository for CursorStore {
    async fn find(&self) -> Result<Option<Cursor>, StoreError> {
        let row = sqlx::query_as::<_, (i64, String)>("SELECT after, log_id FROM log_cursor")
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| {
                StoreError::new("find how far the log was read", &error.to_string())
            })?;

        Ok(row.map(|(after, log_id)| Cursor::new(Seq::new(after as u64), LogId::new(log_id))))
    }

    async fn put(&self, cursor: &Cursor) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO log_cursor (only, after, log_id) VALUES (1, ?, ?) \
             ON CONFLICT (only) DO UPDATE SET after = excluded.after, log_id = excluded.log_id",
        )
        .bind(cursor.after().value() as i64)
        .bind(cursor.log_id().as_str())
        .execute(&self.pool)
        .await
        .map_err(|error| StoreError::new("keep how far the log was read", &error.to_string()))?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use shopper_domain::people::TelegramId;

    use super::*;
    use crate::Database;

    #[tokio::test]
    async fn the_log_is_read_on_from_where_it_was_left_and_anew_once_it_is_another() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shopper.db");
        let database = Database::open(&path, TelegramId::new(111)).await.unwrap();
        let cursor = database.cursor();
        let far = Cursor::new(Seq::new(500), LogId::new("big-log".to_owned()));
        let anew = Cursor::new(Seq::new(0), LogId::new("small-log".to_owned()));

        let never_read = cursor.find().await.unwrap();
        cursor.put(&far).await.unwrap();
        let reopened = Database::open(&path, TelegramId::new(111)).await.unwrap();
        let left = reopened.cursor().find().await.unwrap();
        cursor.put(&anew).await.unwrap();

        assert_eq!(never_read, None);
        assert_eq!(left, Some(far));
        assert_eq!(cursor.find().await.unwrap(), Some(anew));
    }
}
