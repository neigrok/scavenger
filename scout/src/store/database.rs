use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::Duration;

use log::LevelFilter;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{ConnectOptions, SqlitePool};

use crate::store::batches::BatchStore;
use crate::store::items::ItemStore;
use crate::store::orders::OrderStore;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("{} can't be opened: {reason}", .path.display())]
    Unopened { path: PathBuf, reason: String },
    #[error("scout's own database fails: {0}")]
    Database(#[from] sqlx::Error),
    #[error("scout's own database holds what it can't read: {0}")]
    Unreadable(String),
}

// everything scout remembers, in one file
pub struct Database {
    pool: SqlitePool,
}

impl Database {
    pub async fn open(path: &Path) -> Result<Self, StoreError> {
        let unopened = |reason: String| StoreError::Unopened {
            path: path.to_path_buf(),
            reason,
        };
        // the first commands in a folder may all find no database: one makes it while the others wait. SQLite's own
        // waiting doesn't cover that. The lock is let go when this returns, or when its process ends
        let lock_path = path.with_extension("lock");
        let locked = tokio::task::spawn_blocking(move || {
            let lock = File::create(lock_path)?;
            lock.lock()?;

            Ok::<_, std::io::Error>(lock)
        });
        let _opening = locked
            .await
            .map_err(|error| unopened(error.to_string()))?
            .map_err(|error| unopened(error.to_string()))?;

        // from then on the later of two commands waits for the earlier to write
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .busy_timeout(Duration::from_secs(10))
            .log_statements(LevelFilter::Off);

        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .map_err(|error| unopened(error.to_string()))?;
        sqlx::migrate!().run(&pool).await.map_err(|error| unopened(error.to_string()))?;

        Ok(Self { pool })
    }

    pub fn orders(&self) -> OrderStore {
        OrderStore::new(self.pool.clone())
    }

    pub fn items(&self) -> ItemStore {
        ItemStore::new(self.pool.clone())
    }

    pub fn batches(&self) -> BatchStore {
        BatchStore::new(self.pool.clone())
    }
}

#[cfg(test)]
mod tests {
    use futures_util::future::join_all;

    use super::*;

    #[tokio::test]
    async fn the_first_commands_in_a_folder_may_all_come_at_once() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("scout.db");

        let opened = join_all((0..16).map(|_| Database::open(&path))).await;

        let failed = opened.into_iter().filter_map(Result::err).map(|error| error.to_string());
        assert_eq!(failed.collect::<Vec<_>>(), Vec::<String>::new());
    }
}
