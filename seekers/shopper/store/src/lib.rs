pub mod messages;

use std::path::Path;

use shopper_actions::repositories::StoreError;
use shopper_domain::people::TelegramId;
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};

use crate::messages::MessageStore;

// the shopper's own SQLite file, kept for the chats of one bot
pub struct Database {
    pool: SqlitePool,
}

impl Database {
    pub async fn open(path: &Path, bot: TelegramId) -> Result<Self, StoreError> {
        let doing = format!("open {}", path.display());
        let failed = |error: &dyn std::error::Error| StoreError::new(&doing, &error.to_string());

        if let Some(folder) = path.parent()
            && !folder.as_os_str().is_empty()
        {
            std::fs::create_dir_all(folder).map_err(|error| failed(&error))?;
        }

        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal);

        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await
            .map_err(|error| failed(&error))?;

        sqlx::migrate!("./migrations").run(&pool).await.map_err(|error| failed(&error))?;

        let kept_for: Option<i64> = sqlx::query_scalar("SELECT id FROM bot")
            .fetch_optional(&pool)
            .await
            .map_err(|error| failed(&error))?;

        match kept_for {
            None => {
                sqlx::query("INSERT INTO bot (id) VALUES (?)")
                    .bind(bot.value())
                    .execute(&pool)
                    .await
                    .map_err(|error| failed(&error))?;
            }
            Some(kept_for) if kept_for == bot.value() => {}
            Some(kept_for) => {
                return Err(StoreError::new(
                    &doing,
                    &format!(
                        "it keeps the chats of bot {kept_for}, and bot {bot} numbers its messages anew: give \
                         each bot a store of its own"
                    ),
                ));
            }
        }

        Ok(Self { pool })
    }

    pub fn messages(&self) -> MessageStore {
        MessageStore::new(self.pool.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_store_kept_for_one_bot_opens_for_it_alone() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shopper.db");

        Database::open(&path, TelegramId::new(111)).await.unwrap();
        let reopened = Database::open(&path, TelegramId::new(111)).await;
        let refused = Database::open(&path, TelegramId::new(222)).await;

        assert!(reopened.is_ok());
        assert_eq!(
            refused.err().map(|error| error.to_string()),
            Some(format!(
                "the store can't open {}: it keeps the chats of bot 111, and bot 222 numbers its messages anew: \
                 give each bot a store of its own",
                path.display()
            ))
        );
    }
}
