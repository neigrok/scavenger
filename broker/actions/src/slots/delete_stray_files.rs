use broker_domain::slot::FileKey;

use crate::files::{FileStore, FileStoreError};
use crate::store::{Store, StoreError};

pub struct DeleteStrayFiles<'a> {
    store: &'a dyn Store,
    files: &'a dyn FileStore,
}

#[derive(Debug, thiserror::Error)]
pub enum DeleteStrayFilesError {
    #[error(transparent)]
    Files(#[from] FileStoreError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl<'a> DeleteStrayFiles<'a> {
    pub fn new(store: &'a dyn Store, files: &'a dyn FileStore) -> Self {
        Self { store, files }
    }

    pub async fn run(&self) -> Result<Vec<FileKey>, DeleteStrayFilesError> {
        let recorded = {
            let snapshot = self.store.read().await?;
            snapshot.slot_files().keys().await?
        };

        let stored = self.files.keys().await?;
        let stray: Vec<FileKey> =
            stored.into_iter().filter(|key| !recorded.contains(key)).collect();
        for key in &stray {
            self.files.delete(*key).await?;
        }

        Ok(stray)
    }
}
