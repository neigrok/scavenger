use broker_domain::batch::Batch;
use broker_domain::event::{LogId, Seq};
use time::OffsetDateTime;

use crate::repositories::{EventRepository, FinderRepository, OrderRepository};
use crate::store::{Snapshot, Store, StoreError, UnitOfWork};

pub struct WriteTurn {
    unit: Box<dyn UnitOfWork>,
    due_orders_ended: Batch,
}

impl WriteTurn {
    pub async fn begin(store: &dyn Store) -> Result<Self, StoreError> {
        let unit = store.write().await?;

        let due = unit.orders().list_due(unit.now()).await?;
        let mut due_orders_ended = Batch::new();
        for order in due {
            let (_, ended) = order.expire(unit.now()).into_parts();
            due_orders_ended.merge(ended);
        }

        Ok(Self {
            unit,
            due_orders_ended,
        })
    }

    pub async fn commit(self, batch: Batch) -> Result<Seq, StoreError> {
        let mut everything = self.due_orders_ended;
        everything.merge(batch);

        self.unit.commit(everything).await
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

    fn orders(&self) -> &dyn OrderRepository {
        self.unit.orders()
    }

    fn events(&self) -> &dyn EventRepository {
        self.unit.events()
    }
}
