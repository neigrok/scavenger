use std::sync::Arc;

use async_trait::async_trait;
use broker_actions::files::{ByteSource, FileStore, FileStoreError, NewFile};
use broker_actions::store::{Snapshot, Store, StoreError, UnitOfWork};
use broker_domain::event::Seq;
use broker_domain::slot::FileKey;
use tokio_util::sync::CancellationToken;

use crate::identity::Clients;
use crate::router::ApiState;

pub struct NoStore;

#[async_trait]
impl Store for NoStore {
    async fn read(&self) -> Result<Box<dyn Snapshot>, StoreError> {
        unreachable!("probe routes read nothing")
    }

    async fn write(&self) -> Result<Box<dyn UnitOfWork>, StoreError> {
        unreachable!("probe routes write nothing")
    }

    async fn wait_for_events_after(&self, _seq: Seq) {
        unreachable!("probe routes wait for nothing")
    }
}

pub struct NoFiles;

#[async_trait]
impl FileStore for NoFiles {
    async fn create(&self, _key: FileKey) -> Result<Box<dyn NewFile>, FileStoreError> {
        unreachable!("probe routes keep no files")
    }

    async fn open(&self, _key: FileKey) -> Result<Box<dyn ByteSource>, FileStoreError> {
        unreachable!("probe routes keep no files")
    }

    async fn delete(&self, _key: FileKey) -> Result<(), FileStoreError> {
        unreachable!("probe routes keep no files")
    }

    async fn keys(&self) -> Result<Vec<FileKey>, FileStoreError> {
        unreachable!("probe routes keep no files")
    }
}

pub fn probe_state(clients: Clients) -> ApiState {
    ApiState::new(
        "9.9.9",
        clients,
        Arc::new(NoStore),
        Arc::new(NoFiles),
        CancellationToken::new(),
    )
}
