use broker_domain::batch::Batch;
use broker_domain::event::{LogId, Seq};
use time::OffsetDateTime;

use crate::repositories::{
    BlobRepository, CounterpartyRepository, EventRepository, OrderRepository,
    ReservationRepository, ScheduleRepository, SlotFileRepository, SlotRepository,
};
use crate::store::{Snapshot, Store, StoreError, UnitOfWork};

pub struct WriteTurn {
    unit: Box<dyn UnitOfWork>,
}

impl WriteTurn {
    pub async fn begin(store: &dyn Store) -> Result<Self, StoreError> {
        let mut unit = store.write().await?;

        let now = unit.now();
        let due = unit.orders().list_due(now).await?;
        let mut due_orders_ended = Batch::new();
        for order in due {
            let (_, ended) = order.expire(now).into_parts();
            due_orders_ended.merge(ended);
        }
        unit.apply(due_orders_ended).await?;

        Ok(Self { unit })
    }

    pub async fn commit(mut self, batch: Batch) -> Result<Seq, StoreError> {
        self.unit.apply(batch).await?;

        self.unit.commit().await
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

    fn counterparties(&self) -> &dyn CounterpartyRepository {
        self.unit.counterparties()
    }

    fn orders(&self) -> &dyn OrderRepository {
        self.unit.orders()
    }

    fn reservations(&self) -> &dyn ReservationRepository {
        self.unit.reservations()
    }

    fn slots(&self) -> &dyn SlotRepository {
        self.unit.slots()
    }

    fn slot_files(&self) -> &dyn SlotFileRepository {
        self.unit.slot_files()
    }

    fn blobs(&self) -> &dyn BlobRepository {
        self.unit.blobs()
    }

    fn schedules(&self) -> &dyn ScheduleRepository {
        self.unit.schedules()
    }

    fn events(&self) -> &dyn EventRepository {
        self.unit.events()
    }
}
