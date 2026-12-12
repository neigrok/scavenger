use std::sync::Arc;

use broker_actions::store::StoreError;
use broker_domain::event::{LogId, Seq};
use sqlx::types::Uuid;
use tokio::sync::watch;

use crate::pg_transaction::PgTransaction;

pub struct PgEventLog {
    transaction: PgTransaction,
}

impl PgEventLog {
    pub fn new(transaction: PgTransaction) -> Self {
        Self { transaction }
    }

    pub async fn read(&self) -> Result<(LogId, Seq), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let (id, last_seq): (Uuid, i64) = sqlx::query_as("SELECT id, last_seq FROM event_log")
            .fetch_one(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?;

        Ok((LogId::new(id), Seq::new(last_seq as u64)))
    }

    pub async fn lock(&self) -> Result<(LogId, Seq), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        sqlx::query("SET LOCAL lock_timeout = '10s'")
            .execute(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?;
        let (id, last_seq): (Uuid, i64) =
            sqlx::query_as("SELECT id, last_seq FROM event_log FOR UPDATE")
                .fetch_one(&mut **transaction)
                .await
                .map_err(|error| StoreError::Database(error.into()))?;

        Ok((LogId::new(id), Seq::new(last_seq as u64)))
    }

    pub async fn advance(&self, last_seq: Seq) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        sqlx::query("UPDATE event_log SET last_seq = $1")
            .bind(last_seq.value() as i64)
            .execute(&mut **transaction)
            .await
            .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }
}

#[derive(Clone)]
pub struct LogEnd(Arc<watch::Sender<Seq>>);

impl LogEnd {
    pub fn new(last_seq: Seq) -> Self {
        let (end, _) = watch::channel(last_seq);

        Self(Arc::new(end))
    }

    pub fn raise(&self, last_seq: Seq) {
        self.0.send_if_modified(|end| {
            if *end >= last_seq {
                return false;
            }

            *end = last_seq;
            true
        });
    }

    pub async fn wait_past(&self, seq: Seq) {
        let mut end = self.0.subscribe();

        end.wait_for(|end| *end > seq).await.ok();
    }
}
