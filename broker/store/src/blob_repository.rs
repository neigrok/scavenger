use std::collections::HashSet;

use async_trait::async_trait;
use broker_actions::repositories::BlobRepository;
use broker_actions::store::StoreError;
use broker_domain::blob::{Blob, BlobId, Sha256};
use sqlx::types::Uuid;

use crate::pg_transaction::PgTransaction;

pub struct PgBlobRepository {
    transaction: PgTransaction,
}

#[derive(sqlx::FromRow)]
struct BlobRow {
    id: Uuid,
    sha256: String,
    size: i64,
}

impl TryFrom<BlobRow> for Blob {
    type Error = StoreError;

    fn try_from(row: BlobRow) -> Result<Self, StoreError> {
        let Ok(size) = u64::try_from(row.size) else {
            return Err(StoreError::Unreadable {
                kind: "blob's size",
                value: row.size.to_string(),
            });
        };

        Ok(Blob::new(
            BlobId::new(row.id),
            Sha256::new(row.sha256),
            size,
        ))
    }
}

impl PgBlobRepository {
    pub fn new(transaction: PgTransaction) -> Self {
        Self { transaction }
    }

    pub async fn insert(&self, blob: &Blob) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        sqlx::query("INSERT INTO blobs (id, sha256, size) VALUES ($1, $2, $3)")
            .bind(blob.id().value())
            .bind(blob.sha256().as_str())
            .bind(blob.size() as i64)
            .execute(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }

    pub async fn delete(&self, id: BlobId) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        sqlx::query("DELETE FROM blobs WHERE id = $1")
            .bind(id.value())
            .execute(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }
}

#[async_trait]
impl BlobRepository for PgBlobRepository {
    async fn find(&self, sha256: &Sha256) -> Result<Option<Blob>, StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let row: Option<BlobRow> =
            sqlx::query_as("SELECT id, sha256, size FROM blobs WHERE sha256 = $1")
                .bind(sha256.as_str())
                .fetch_optional(&mut **transaction)
                .await
                .map_err(|error| StoreError::Database(error.into()))?;

        row.map(Blob::try_from).transpose()
    }

    async fn list_let_go(&self, limit: u64) -> Result<Vec<BlobId>, StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let ids: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM blobs WHERE let_go_at IS NOT NULL ORDER BY let_go_at LIMIT $1",
        )
        .bind(limit as i64)
        .fetch_all(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        Ok(ids.into_iter().map(BlobId::new).collect())
    }

    async fn ids(&self) -> Result<HashSet<BlobId>, StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM blobs")
            .fetch_all(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?;

        Ok(ids.into_iter().map(BlobId::new).collect())
    }
}
