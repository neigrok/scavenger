use std::str::FromStr;
use std::time::Duration;

use sqlx::migrate::{MigrateError, Migrator};
use sqlx::postgres::{PgConnectOptions, PgConnection, PgPoolOptions};
use sqlx::{Connection, PgPool};

pub static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

pub struct Database {
    pool: PgPool,
}

#[derive(Debug, thiserror::Error)]
pub enum DatabaseError {
    #[error("the database url can't be read: {0}")]
    Url(sqlx::Error),
    #[error("can't connect to the database at {address}: {source}")]
    Connect {
        address: String,
        source: sqlx::Error,
    },
    #[error("can't migrate the database at {address}: {source}")]
    Migrate {
        address: String,
        source: MigrateError,
    },
}

impl Database {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn connect(url: &str) -> Result<Self, DatabaseError> {
        let options = PgConnectOptions::from_str(url).map_err(DatabaseError::Url)?;
        let address = format!(
            "{}:{}/{}",
            options.get_host(),
            options.get_port(),
            options.get_database().unwrap_or("(default)")
        );

        let mut connection = PgConnection::connect_with(&options).await.map_err(|source| {
            DatabaseError::Connect {
                address: address.clone(),
                source,
            }
        })?;
        MIGRATOR.run(&mut connection).await.map_err(|source| DatabaseError::Migrate {
            address: address.clone(),
            source,
        })?;
        connection.close().await.map_err(|source| DatabaseError::Connect {
            address: address.clone(),
            source,
        })?;

        let pool = PgPoolOptions::new()
            .max_connections(10)
            .acquire_timeout(Duration::from_secs(5))
            .connect_with(options)
            .await
            .map_err(|source| DatabaseError::Connect { address, source })?;

        Ok(Self::new(pool))
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }
}

#[cfg(test)]
mod tests {
    use sqlx::PgPool;

    use super::MIGRATOR;

    #[sqlx::test(migrations = false)]
    async fn a_second_migration_run_changes_nothing(pool: PgPool) {
        MIGRATOR.run(&pool).await.unwrap();
        let first_log_id: (sqlx::types::Uuid,) =
            sqlx::query_as("SELECT id FROM event_log").fetch_one(&pool).await.unwrap();

        MIGRATOR.run(&pool).await.unwrap();
        let second_log_id: (sqlx::types::Uuid,) =
            sqlx::query_as("SELECT id FROM event_log").fetch_one(&pool).await.unwrap();

        assert_eq!(first_log_id, second_log_id);
    }
}
