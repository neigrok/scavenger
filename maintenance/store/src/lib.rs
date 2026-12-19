pub mod batches;
pub mod commands;
pub mod questions;
pub mod said;

use std::path::Path;

use maintenance_actions::repositories::StoreError;
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};

use crate::batches::BatchStore;
use crate::commands::CommandStore;
use crate::questions::QuestionStore;
use crate::said::SaidStore;

// the maintenance service's own SQLite file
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

    pub fn questions(&self) -> QuestionStore {
        QuestionStore::new(self.pool.clone())
    }

    pub fn said(&self) -> SaidStore {
        SaidStore::new(self.pool.clone())
    }

    pub fn commands(&self) -> CommandStore {
        CommandStore::new(self.pool.clone())
    }

    pub fn batches(&self) -> BatchStore {
        BatchStore::new(self.pool.clone())
    }
}
