use broker_domain::order::{OrderId, SlotNumber};
use broker_domain::slot::{FileReadError, SlotFile};

use crate::files::{ByteSource, FileStore, FileStoreError};
use crate::store::{Store, StoreError};

pub struct ReadFile<'a> {
    store: &'a dyn Store,
    files: &'a dyn FileStore,
}

pub struct OpenedFile {
    file: SlotFile,
    bytes: Box<dyn ByteSource>,
}

#[derive(Debug, thiserror::Error)]
pub enum ReadFileError {
    #[error("order {} has no slot {}", .order_id.value(), .n.value())]
    UnknownSlot { order_id: OrderId, n: SlotNumber },
    #[error(transparent)]
    Unserved(#[from] FileReadError),
    #[error(transparent)]
    Files(#[from] FileStoreError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl OpenedFile {
    pub fn file(&self) -> &SlotFile {
        &self.file
    }

    pub fn into_bytes(self) -> Box<dyn ByteSource> {
        self.bytes
    }
}

impl<'a> ReadFile<'a> {
    pub fn new(store: &'a dyn Store, files: &'a dyn FileStore) -> Self {
        Self { store, files }
    }

    pub async fn run(
        &self,
        order_id: OrderId,
        n: SlotNumber,
        name: &str,
    ) -> Result<OpenedFile, ReadFileError> {
        let snapshot = self.store.read().await?;
        let order = snapshot.orders().find(order_id).await?;
        let slot = snapshot.slots().find(order_id, n).await?;
        let (Some(order), Some(slot)) = (order, slot) else {
            return Err(ReadFileError::UnknownSlot { order_id, n });
        };
        let file = slot.served_file(&order, name, snapshot.now())?.clone();
        drop(snapshot);

        let bytes = self.files.open(file.blob().id()).await?;

        Ok(OpenedFile { file, bytes })
    }
}
