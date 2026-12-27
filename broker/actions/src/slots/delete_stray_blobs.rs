use broker_domain::blob::BlobId;

use crate::files::{FileStore, FileStoreError};
use crate::store::{Store, StoreError};

pub struct DeleteStrayBlobs<'a> {
    store: &'a dyn Store,
    files: &'a dyn FileStore,
}

#[derive(Debug, thiserror::Error)]
pub enum DeleteStrayBlobsError {
    #[error(transparent)]
    Files(#[from] FileStoreError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl<'a> DeleteStrayBlobs<'a> {
    pub fn new(store: &'a dyn Store, files: &'a dyn FileStore) -> Self {
        Self { store, files }
    }

    pub async fn run(&self) -> Result<Vec<BlobId>, DeleteStrayBlobsError> {
        let recorded = {
            let snapshot = self.store.read().await?;
            snapshot.blobs().ids().await?
        };

        let stored = self.files.ids().await?;
        let stray: Vec<BlobId> = stored.into_iter().filter(|id| !recorded.contains(id)).collect();
        for id in &stray {
            self.files.delete(*id).await?;
        }

        Ok(stray)
    }
}
