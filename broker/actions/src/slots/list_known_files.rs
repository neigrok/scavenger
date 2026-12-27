use broker_domain::blob::Fingerprint;
use broker_domain::client::ClientId;
use broker_domain::slot::SlotFile;

use crate::store::{AsOf, Store, StoreError};

// which files a counterparty needn't send: it posted them before, and a finding's files are never deleted
pub struct ListKnownFiles<'a> {
    store: &'a dyn Store,
}

impl<'a> ListKnownFiles<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        counterparty: &ClientId,
        fingerprints: &[Fingerprint],
    ) -> Result<AsOf<Vec<SlotFile>>, StoreError> {
        let snapshot = self.store.read().await?;
        let known = snapshot.slot_files().list_known(counterparty, fingerprints).await?;

        Ok(AsOf::new(known, snapshot.events_seq(), snapshot.now()))
    }
}
