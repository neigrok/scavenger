use broker_domain::batch::{Batch, Write};

use crate::files::{FileStore, FileStoreError};
use crate::store::{Snapshot, Store, StoreError};
use crate::write_turn::WriteTurn;

pub struct DeleteLetGoBlobs<'a> {
    store: &'a dyn Store,
    files: &'a dyn FileStore,
}

#[derive(Debug, thiserror::Error)]
pub enum DeleteLetGoBlobsError {
    #[error(transparent)]
    Files(#[from] FileStoreError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl<'a> DeleteLetGoBlobs<'a> {
    pub fn new(store: &'a dyn Store, files: &'a dyn FileStore) -> Self {
        Self { store, files }
    }

    // its row goes first, in a write turn, so no upload can be given a blob whose bytes are about to go
    pub async fn run(&self) -> Result<(), DeleteLetGoBlobsError> {
        let is_any = {
            let snapshot = self.store.read().await?;
            !snapshot.blobs().list_let_go(1).await?.is_empty()
        };
        if !is_any {
            return Ok(());
        }

        let turn = WriteTurn::begin(self.store).await?;
        let let_go = turn.blobs().list_let_go(1000).await?;

        let mut deleted = Batch::new();
        for id in &let_go {
            deleted.write(Write::DeletedBlob(*id));
        }
        turn.commit(deleted).await?;

        for id in let_go {
            self.files.delete(id).await?;
        }

        Ok(())
    }
}
