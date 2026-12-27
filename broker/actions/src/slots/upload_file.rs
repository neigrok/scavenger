use broker_domain::batch::{Batch, Write};
use broker_domain::blob::{Blob, BlobId, Sha256};
use broker_domain::client::ClientId;
use broker_domain::order::{OrderId, SlotNumber};
use broker_domain::slot::{FileId, FileKey, SlotError, SlotFile};
use sha2::{Digest, Sha256 as Hasher};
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

        let sent = BlobId::new(Uuid::new_v4());
        let mut file = self.files.create(sent).await?;
        let mut sha256 = Hasher::new();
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

        // bytes the broker has already are kept as they are, and the ones just sent go
        let sha256: String = sha256.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
        let sha256 = Sha256::new(sha256);
        let kept = turn.blobs().find(&sha256).await?;
        let mut batch = Batch::new();
        let blob = match kept {
            Some(blob) => blob,
            None => {
                let blob = Blob::new(sent, sha256, size);
                batch.write(Write::NewBlob(blob.clone()));

                blob
            }
        };

        let key = FileKey::new(order_id, n, FileId::new(Uuid::new_v4()));
        let uploaded = SlotFile::new(key, name, media_type, blob.clone(), now, None, None);
        let added = match slot.add_file(&order, counterparty, uploaded.clone(), now) {
            Ok(added) => added,
            Err(refused) => {
                drop(turn);
                self.files.delete(sent).await?;
                return Err(refused.into());
            }
        };

        let (_, adding) = added.into_parts();
        batch.merge(adding);
        let events_seq = turn.commit(batch).await?;
        if blob.id() != sent {
            self.files.delete(sent).await?;
        }

        Ok(AsOf::new(uploaded, events_seq, now))
    }
}
