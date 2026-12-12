use broker_domain::batch::Batch;
use broker_domain::event::{LogId, Seq};
use time::OffsetDateTime;

use crate::repositories::{EventRepository, FinderRepository};
use crate::store::{Snapshot, Store, StoreError, UnitOfWork};

pub struct WriteTurn {
    unit: Box<dyn UnitOfWork>,
}

impl WriteTurn {
    pub async fn begin(store: &dyn Store) -> Result<Self, StoreError> {
        let unit = store.write().await?;

        Ok(Self { unit })
    }

    pub async fn commit(self, batch: Batch) -> Result<Seq, StoreError> {
        self.unit.commit(batch).await
    }
}

impl Snapshot for WriteTurn {
    fn now(&self) -> OffsetDateTime {
        self.unit.now()
    }

    fn events_seq(&self) -> Seq {
        self.unit.events_seq()
    }

    fn log_id(&self) -> LogId {
        self.unit.log_id()
    }

    fn finders(&self) -> &dyn FinderRepository {
        self.unit.finders()
    }

    fn events(&self) -> &dyn EventRepository {
        self.unit.events()
    }
}
