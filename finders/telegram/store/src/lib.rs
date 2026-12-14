pub mod ads;
pub mod answers;
pub mod chats;
mod json;
pub mod posts;
pub mod remembered_answers;

use std::path::Path;

use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use telegram_actions::repositories::StoreError;

use crate::ads::AdStore;
use crate::answers::AnswerStore;
use crate::chats::ChatStore;
use crate::posts::PostStore;
use crate::remembered_answers::RememberedAnswers;

// the finder's own SQLite file: the mirror of its chats, their readings, and its answers
pub struct Database {
    pool: SqlitePool,
}

impl Database {
    pub async fn open(path: &Path) -> Result<Self, StoreError> {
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

        Ok(Self { pool })
    }

    pub fn chats(&self) -> ChatStore {
        ChatStore::new(self.pool.clone())
    }

    pub fn posts(&self) -> PostStore {
        PostStore::new(self.pool.clone())
    }

    pub fn ads(&self) -> AdStore {
        AdStore::new(self.pool.clone())
    }

    pub fn answers(&self) -> AnswerStore {
        AnswerStore::new(self.pool.clone())
    }

    pub fn remembered_answers(&self, model: &str) -> RememberedAnswers {
        RememberedAnswers::new(self.pool.clone(), model)
    }
}
