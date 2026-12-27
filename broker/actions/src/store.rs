use async_trait::async_trait;
use broker_domain::batch::Batch;
use broker_domain::event::{Event, LogId, Seq};
use time::OffsetDateTime;

use crate::repositories::{
    BlobRepository, CounterpartyRepository, EventRepository, OrderRepository,
    ReservationRepository, ScheduleRepository, SlotFileRepository, SlotRepository,
};

#[async_trait]
pub trait Store: Send + Sync {
    async fn read(&self) -> Result<Box<dyn Snapshot>, StoreError>;

    async fn write(&self) -> Result<Box<dyn UnitOfWork>, StoreError>;

    async fn wait_for_events_after(&self, seq: Seq);
}

pub trait Snapshot: Send + Sync {
    fn now(&self) -> OffsetDateTime;

    fn events_seq(&self) -> Seq;

    fn log_id(&self) -> LogId;

    fn counterparties(&self) -> &dyn CounterpartyRepository;

    fn orders(&self) -> &dyn OrderRepository;

    fn reservations(&self) -> &dyn ReservationRepository;

    fn slots(&self) -> &dyn SlotRepository;

    fn slot_files(&self) -> &dyn SlotFileRepository;

    fn blobs(&self) -> &dyn BlobRepository;

    fn schedules(&self) -> &dyn ScheduleRepository;

    fn events(&self) -> &dyn EventRepository;
}

#[async_trait]
pub trait UnitOfWork: Snapshot {
    async fn apply(&mut self, batch: Batch) -> Result<(), StoreError>;

    async fn commit(self: Box<Self>) -> Result<Seq, StoreError>;
}

pub trait Clock: Send + Sync {
    fn now(&self) -> OffsetDateTime;
}

pub trait EventEncoder: Send + Sync {
    fn encode(&self, event: &Event, at: OffsetDateTime) -> String;
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the database failed: {0}")]
    Database(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("the database holds {value:?}, which isn't a {kind}")]
    Unreadable { kind: &'static str, value: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AsOf<T> {
    value: T,
    events_seq: Seq,
    at: OffsetDateTime,
}

impl<T> AsOf<T> {
    pub fn new(value: T, events_seq: Seq, at: OffsetDateTime) -> Self {
        Self {
            value,
            events_seq,
            at,
        }
    }

    pub fn value(&self) -> &T {
        &self.value
    }

    pub fn events_seq(&self) -> Seq {
        self.events_seq
    }

    pub fn at(&self) -> OffsetDateTime {
        self.at
    }

    pub fn into_value(self) -> T {
        self.value
    }
}
