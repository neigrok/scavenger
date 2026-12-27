use std::collections::HashMap;

use async_trait::async_trait;
use broker_actions::repositories::SlotFileRepository;
use broker_actions::store::StoreError;
use broker_domain::blob::{Blob, BlobId, Fingerprint, Sha256};
use broker_domain::client::ClientId;
use broker_domain::order::{OrderId, SlotNumber};
use broker_domain::slot::{FileId, FileKey, FileName, FileRole, SlotFile};
use sqlx::AssertSqlSafe;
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
    blob_id: Uuid,
    size: i64,
    sha256: String,
    uploaded_at: OffsetDateTime,
    role: Option<String>,
    fingerprint: Option<String>,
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
            Blob::new(BlobId::new(row.blob_id), Sha256::new(row.sha256), size),
            row.uploaded_at,
            row.role.map(FileRole::new),
            row.fingerprint.map(Sha256::new).map(Fingerprint::new),
        ))
    }
}

const FILES: &str = "SELECT file_id, order_id, n, name, media_type, blob_id, size, sha256, uploaded_at, role, \
     fingerprint FROM slot_files JOIN blobs ON blobs.id = slot_files.blob_id";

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
        let rows: Vec<SlotFileRow> = sqlx::query_as(AssertSqlSafe(format!(
            "{FILES} WHERE (order_id, n) IN (SELECT * FROM UNNEST($1::uuid[], $2::bigint[])) \
             ORDER BY name COLLATE \"C\""
        )))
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
             (file_id, order_id, n, name, folded_name, media_type, blob_id, uploaded_at, role, fingerprint) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(key.file_id().value())
        .bind(key.order_id().value())
        .bind(key.n().value() as i64)
        .bind(file.name().as_str())
        .bind(file.name().folded())
        .bind(file.media_type())
        .bind(file.blob().id().value())
        .bind(file.uploaded_at())
        .bind(file.role().map(FileRole::as_str))
        .bind(file.fingerprint().map(Fingerprint::as_str))
        .execute(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        // a blob let go of a moment ago is held again
        sqlx::query("UPDATE blobs SET let_go_at = NULL WHERE id = $1 AND let_go_at IS NOT NULL")
            .bind(file.blob().id().value())
            .execute(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }

    pub async fn update_contents(&self, files: &[SlotFile]) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let ids: Vec<Uuid> = files.iter().map(|file| file.key().file_id().value()).collect();
        let roles: Vec<Option<&str>> =
            files.iter().map(|file| file.role().map(FileRole::as_str)).collect();
        let fingerprints: Vec<Option<&str>> =
            files.iter().map(|file| file.fingerprint().map(Fingerprint::as_str)).collect();
        sqlx::query(
            "UPDATE slot_files SET role = given.role, fingerprint = given.fingerprint \
             FROM UNNEST($1::uuid[], $2::text[], $3::text[]) AS given (file_id, role, fingerprint) \
             WHERE slot_files.file_id = given.file_id",
        )
        .bind(ids)
        .bind(roles)
        .bind(fingerprints)
        .execute(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }

    pub async fn discard(&self, key: FileKey, at: OffsetDateTime) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        sqlx::query(
            "WITH discarded AS (DELETE FROM slot_files WHERE file_id = $1 RETURNING file_id, blob_id) \
             UPDATE blobs SET let_go_at = $2 WHERE id IN (SELECT blob_id FROM discarded) \
             AND NOT EXISTS (SELECT 1 FROM slot_files AS held WHERE held.blob_id = blobs.id \
             AND held.file_id NOT IN (SELECT file_id FROM discarded))",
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
            "WITH discarded AS (DELETE FROM slot_files WHERE order_id = $1 AND n = ANY($2) \
             RETURNING file_id, blob_id) \
             UPDATE blobs SET let_go_at = $3 WHERE id IN (SELECT blob_id FROM discarded) \
             AND NOT EXISTS (SELECT 1 FROM slot_files AS held WHERE held.blob_id = blobs.id \
             AND held.file_id NOT IN (SELECT file_id FROM discarded))",
        )
        .bind(order_id.value())
        .bind(numbers)
        .bind(at)
        .execute(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }
}

#[async_trait]
impl SlotFileRepository for PgSlotFileRepository {
    async fn list_known(
        &self,
        counterparty: &ClientId,
        fingerprints: &[Fingerprint],
    ) -> Result<Vec<SlotFile>, StoreError> {
        if fingerprints.is_empty() {
            return Ok(Vec::new());
        }

        let mut transaction = self.transaction.lock().await?;

        // one file is enough for each, and a photo delivered at every look has hundreds
        let fingerprints: Vec<&str> = fingerprints.iter().map(Fingerprint::as_str).collect();
        let rows: Vec<SlotFileRow> = sqlx::query_as(AssertSqlSafe(format!(
            "SELECT known.* FROM UNNEST($1::text[]) AS asked (fingerprint) CROSS JOIN LATERAL \
             ({FILES} WHERE slot_files.fingerprint = asked.fingerprint AND EXISTS \
             (SELECT 1 FROM slots WHERE slots.order_id = slot_files.order_id AND slots.n = slot_files.n \
             AND slots.holder = $2 AND slots.posted_seq IS NOT NULL) LIMIT 1) AS known"
        )))
        .bind(fingerprints)
        .bind(counterparty.as_str())
        .fetch_all(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        rows.into_iter().map(SlotFile::try_from).collect()
    }
}
