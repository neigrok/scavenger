use broker_domain::batch::{Batch, Write};

use crate::files::{FileStore, FileStoreError};
use crate::store::{Store, StoreError};
use crate::write_turn::WriteTurn;

pub struct DeleteDiscardedFiles<'a> {
    store: &'a dyn Store,
    files: &'a dyn FileStore,
}

#[derive(Debug, thiserror::Error)]
pub enum DeleteDiscardedFilesError {
    #[error(transparent)]
    Files(#[from] FileStoreError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl<'a> DeleteDiscardedFiles<'a> {
    pub fn new(store: &'a dyn Store, files: &'a dyn FileStore) -> Self {
        Self { store, files }
    }

    pub async fn run(&self) -> Result<(), DeleteDiscardedFilesError> {
        let discarded = {
            let snapshot = self.store.read().await?;
            snapshot.slot_files().list_discarded(1000).await?
        };
        if discarded.is_empty() {
            return Ok(());
        }

        let mut deleted = Batch::new();
        for key in discarded {
            self.files.delete(key).await?;
            deleted.write(Write::DeletedFile(key));
        }

        let turn = WriteTurn::begin(self.store).await?;
        turn.commit(deleted).await?;

        Ok(())
    }
}
