use broker_domain::client::ClientId;
use broker_domain::order::{OrderId, SlotNumber};
use broker_domain::slot::{FileId, FileKey, SlotError, SlotFile};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::files::{ByteSource, ByteSourceError, FileStore, FileStoreError};
use crate::store::{AsOf, Snapshot, Store, StoreError};
use crate::write_turn::WriteTurn;

pub struct UploadFile<'a> {
    store: &'a dyn Store,
    files: &'a dyn FileStore,
}

#[derive(Debug, thiserror::Error)]
pub enum UploadFileError {
    #[error("order {} has no slot {}", .order_id.value(), .n.value())]
    UnknownSlot { order_id: OrderId, n: SlotNumber },
    #[error(transparent)]
    Refused(#[from] SlotError),
    #[error(transparent)]
    Body(#[from] ByteSourceError),
    #[error(transparent)]
    Files(#[from] FileStoreError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl<'a> UploadFile<'a> {
    pub fn new(store: &'a dyn Store, files: &'a dyn FileStore) -> Self {
        Self { store, files }
    }

    pub async fn run(
        &self,
        counterparty: &ClientId,
        order_id: OrderId,
        n: SlotNumber,
        name: &str,
        media_type: String,
        body: &mut dyn ByteSource,
    ) -> Result<AsOf<SlotFile>, UploadFileError> {
        let snapshot = self.store.read().await?;
        let order = snapshot.orders().find(order_id).await?;
        let slot = snapshot.slots().find(order_id, n).await?;
        let (Some(order), Some(slot)) = (order, slot) else {
            return Err(UploadFileError::UnknownSlot { order_id, n });
        };
        let name = slot.check_upload(&order, counterparty, name, snapshot.now())?;
        drop(snapshot);

        let key = FileKey::new(order_id, n, FileId::new(Uuid::new_v4()));
        let mut file = self.files.create(key).await?;
        let mut sha256 = Sha256::new();
        let mut size = 0;
        while let Some(chunk) = body.next_chunk().await? {
            sha256.update(&chunk);
            size += chunk.len() as u64;
            file.write(&chunk).await?;
        }
        file.finish().await?;

        let turn = WriteTurn::begin(self.store).await?;
        let now = turn.now();
        let order = turn.orders().find(order_id).await?;
        let slot = turn.slots().find(order_id, n).await?;
        let (Some(order), Some(slot)) = (order, slot) else {
            unreachable!("orders and slots are never deleted");
        };

        let sha256: String = sha256.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
        let uploaded = SlotFile::new(key, name, media_type, size, sha256, now, None);
        let added = match slot.add_file(&order, counterparty, uploaded.clone(), now) {
            Ok(added) => added,
            Err(refused) => {
                drop(turn);
                self.files.delete(key).await?;
                return Err(refused.into());
            }
        };

        let (_, batch) = added.into_parts();
        let events_seq = turn.commit(batch).await?;

        Ok(AsOf::new(uploaded, events_seq, now))
    }
}
