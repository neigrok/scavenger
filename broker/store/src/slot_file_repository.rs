use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use broker_actions::repositories::SlotFileRepository;
use broker_actions::store::StoreError;
use broker_domain::order::{OrderId, SlotNumber};
use broker_domain::slot::{FileId, FileKey, FileName, FileRole, SlotFile};
use sqlx::types::Uuid;
use time::OffsetDateTime;

use crate::pg_transaction::PgTransaction;

pub struct PgSlotFileRepository {
    transaction: PgTransaction,
}

#[derive(sqlx::FromRow)]
struct SlotFileRow {
    file_id: Uuid,
    order_id: Uuid,
    n: i64,
    name: String,
    media_type: String,
    size: i64,
    sha256: String,
    uploaded_at: OffsetDateTime,
    role: Option<String>,
}

#[derive(sqlx::FromRow)]
struct FileKeyRow {
    file_id: Uuid,
    order_id: Uuid,
    n: i64,
}

impl TryFrom<SlotFileRow> for SlotFile {
    type Error = StoreError;

    fn try_from(row: SlotFileRow) -> Result<Self, StoreError> {
        let n = u64::try_from(row.n);
        let size = u64::try_from(row.size);
        let (Ok(n), Ok(size)) = (n, size) else {
            return Err(StoreError::Unreadable {
                kind: "slot file's number and size",
                value: format!("{} and {}", row.n, row.size),
            });
        };

        let key = FileKey::new(
            OrderId::new(row.order_id),
            SlotNumber::new(n),
            FileId::new(row.file_id),
        );
        Ok(SlotFile::new(
            key,
            FileName::new(row.name),
            row.media_type,
            size,
            row.sha256,
            row.uploaded_at,
            row.role.map(FileRole::new),
        ))
    }
}

impl TryFrom<FileKeyRow> for FileKey {
    type Error = StoreError;

    fn try_from(row: FileKeyRow) -> Result<Self, StoreError> {
        let Ok(n) = u64::try_from(row.n) else {
            return Err(StoreError::Unreadable {
                kind: "slot number",
                value: row.n.to_string(),
            });
        };

        Ok(FileKey::new(
            OrderId::new(row.order_id),
            SlotNumber::new(n),
            FileId::new(row.file_id),
        ))
    }
}

impl PgSlotFileRepository {
    pub fn new(transaction: PgTransaction) -> Self {
        Self { transaction }
    }

    pub async fn list_kept_by_slots(
        &self,
        slots: &[(OrderId, SlotNumber)],
    ) -> Result<HashMap<(OrderId, SlotNumber), Vec<SlotFile>>, StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let order_ids: Vec<Uuid> = slots.iter().map(|(order_id, _)| order_id.value()).collect();
        let numbers: Vec<i64> = slots.iter().map(|(_, n)| n.value() as i64).collect();
        let rows: Vec<SlotFileRow> = sqlx::query_as(
            "SELECT file_id, order_id, n, name, media_type, size, sha256, uploaded_at, role \
             FROM slot_files WHERE discarded_at IS NULL \
             AND (order_id, n) IN (SELECT * FROM UNNEST($1::uuid[], $2::bigint[])) \
             ORDER BY name COLLATE \"C\"",
        )
        .bind(order_ids)
        .bind(numbers)
        .fetch_all(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        let mut files: HashMap<(OrderId, SlotNumber), Vec<SlotFile>> = HashMap::new();
        for row in rows {
            let file = SlotFile::try_from(row)?;
            let slot = (file.key().order_id(), file.key().n());
            files.entry(slot).or_default().push(file);
        }

        Ok(files)
    }

    pub async fn insert(&self, file: &SlotFile) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let key = file.key();
        sqlx::query(
            "INSERT INTO slot_files \
             (file_id, order_id, n, name, folded_name, media_type, size, sha256, uploaded_at, role) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(key.file_id().value())
        .bind(key.order_id().value())
        .bind(key.n().value() as i64)
        .bind(file.name().as_str())
        .bind(file.name().folded())
        .bind(file.media_type())
        .bind(file.size() as i64)
        .bind(file.sha256())
        .bind(file.uploaded_at())
        .bind(file.role().map(FileRole::as_str))
        .execute(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }

    pub async fn update_roles(&self, files: &[SlotFile]) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let ids: Vec<Uuid> = files.iter().map(|file| file.key().file_id().value()).collect();
        let roles: Vec<Option<&str>> =
            files.iter().map(|file| file.role().map(FileRole::as_str)).collect();
        sqlx::query(
            "UPDATE slot_files SET role = given.role \
             FROM UNNEST($1::uuid[], $2::text[]) AS given (file_id, role) \
             WHERE slot_files.file_id = given.file_id",
        )
        .bind(ids)
        .bind(roles)
        .execute(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }

    pub async fn discard(&self, key: FileKey, at: OffsetDateTime) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        sqlx::query(
            "UPDATE slot_files SET discarded_at = $2 WHERE file_id = $1 AND discarded_at IS NULL",
        )
        .bind(key.file_id().value())
        .bind(at)
        .execute(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }

    pub async fn discard_in_slots(
        &self,
        order_id: OrderId,
        numbers: &[SlotNumber],
        at: OffsetDateTime,
    ) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let numbers: Vec<i64> = numbers.iter().map(|n| n.value() as i64).collect();
        sqlx::query(
            "UPDATE slot_files SET discarded_at = $3 \
             WHERE order_id = $1 AND n = ANY($2) AND discarded_at IS NULL",
        )
        .bind(order_id.value())
        .bind(numbers)
        .bind(at)
        .execute(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }

    pub async fn delete_discarded(&self, key: FileKey) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        sqlx::query("DELETE FROM slot_files WHERE file_id = $1 AND discarded_at IS NOT NULL")
            .bind(key.file_id().value())
            .execute(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }
}

#[async_trait]
impl SlotFileRepository for PgSlotFileRepository {
    async fn list_discarded(&self, limit: u64) -> Result<Vec<FileKey>, StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let rows: Vec<FileKeyRow> = sqlx::query_as(
            "SELECT file_id, order_id, n FROM slot_files WHERE discarded_at IS NOT NULL \
             ORDER BY discarded_at LIMIT $1",
        )
        .bind(limit as i64)
        .fetch_all(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        rows.into_iter().map(FileKey::try_from).collect()
    }

    async fn keys(&self) -> Result<HashSet<FileKey>, StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let rows: Vec<FileKeyRow> = sqlx::query_as("SELECT file_id, order_id, n FROM slot_files")
            .fetch_all(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?;

        rows.into_iter().map(FileKey::try_from).collect()
    }
}
