use std::collections::HashSet;

use async_trait::async_trait;
use broker_domain::blob::{Blob, BlobId, Fingerprint, Sha256};
use broker_domain::client::ClientId;
use broker_domain::counterparty::{Counterparty, CounterpartyState};
use broker_domain::event::{EventKind, Seq};
use broker_domain::order::{Order, OrderId, OrderState, Reservation, ReservationId, SlotNumber};
use broker_domain::schedule::{Schedule, ScheduleId, ScheduleState};
use broker_domain::slot::{Slot, SlotFile, SlotState};
use time::OffsetDateTime;

use crate::store::StoreError;

#[async_trait]
pub trait CounterpartyRepository: Send + Sync {
    async fn find(&self, id: &ClientId) -> Result<Option<Counterparty>, StoreError>;

    async fn list(
        &self,
        state: Option<CounterpartyState>,
        page: Page,
    ) -> Result<Listed<Counterparty>, StoreError>;

    async fn all(&self) -> Result<Vec<Counterparty>, StoreError>;
}

#[async_trait]
pub trait OrderRepository: Send + Sync {
    async fn find(&self, id: OrderId) -> Result<Option<Order>, StoreError>;

    async fn list(
        &self,
        filter: &OrderFilter,
        now: OffsetDateTime,
        page: Page,
    ) -> Result<Listed<Order>, StoreError>;

    async fn list_active(&self, now: OffsetDateTime) -> Result<Vec<Order>, StoreError>;

    async fn list_due(&self, now: OffsetDateTime) -> Result<Vec<Order>, StoreError>;

    // the orders serving these, and the ones serving those, down the chain, in the order they were placed
    async fn list_below(&self, served: &[OrderId]) -> Result<Vec<Order>, StoreError>;

    // the order at the top of the chain this one serves: the order itself, when it serves none
    async fn find_starter(&self, id: OrderId) -> Result<Option<Order>, StoreError>;
}

#[async_trait]
pub trait ReservationRepository: Send + Sync {
    async fn find(&self, id: ReservationId) -> Result<Option<Reservation>, StoreError>;
}

#[async_trait]
pub trait SlotRepository: Send + Sync {
    async fn find(&self, order_id: OrderId, n: SlotNumber) -> Result<Option<Slot>, StoreError>;

    async fn list(
        &self,
        order_id: OrderId,
        filter: &SlotFilter,
        page: Page,
    ) -> Result<Listed<Slot>, StoreError>;

    async fn list_findings(
        &self,
        filter: &FindingFilter,
        page: Page,
    ) -> Result<Listed<Slot>, StoreError>;

    // the counterparty's newest finding with the fingerprint
    async fn find_known(
        &self,
        counterparty: &ClientId,
        fingerprint: &Fingerprint,
    ) -> Result<Option<Slot>, StoreError>;
}

#[async_trait]
pub trait SlotFileRepository: Send + Sync {
    // a file for each of the fingerprints some finding of the counterparty has
    async fn list_known(
        &self,
        counterparty: &ClientId,
        fingerprints: &[Fingerprint],
    ) -> Result<Vec<SlotFile>, StoreError>;
}

#[async_trait]
pub trait BlobRepository: Send + Sync {
    async fn find(&self, sha256: &Sha256) -> Result<Option<Blob>, StoreError>;

    // the blobs no file holds any more
    async fn list_let_go(&self, limit: u64) -> Result<Vec<BlobId>, StoreError>;

    async fn ids(&self) -> Result<HashSet<BlobId>, StoreError>;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OrderFilter {
    pub state: Option<OrderState>,
    pub owner: Option<ClientId>,
    pub series: Option<ScheduleId>,
    pub serves: Serves,
}

// what the orders a filter lists serve: anything, nothing (the ones that start a thread), or one order
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Serves {
    #[default]
    Anything,
    Nothing,
    Order(OrderId),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SlotFilter {
    pub stored_states: Option<Vec<SlotState>>,
    pub holder: Option<ClientId>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FindingFilter {
    pub order_id: Option<OrderId>,
    pub series: Option<ScheduleId>,
    pub counterparty: Option<ClientId>,
    pub reference: Option<String>,
}

#[async_trait]
pub trait ScheduleRepository: Send + Sync {
    async fn find(&self, id: ScheduleId) -> Result<Option<Schedule>, StoreError>;

    async fn list(
        &self,
        filter: &ScheduleFilter,
        page: Page,
    ) -> Result<Listed<Schedule>, StoreError>;

    async fn list_due(&self, now: OffsetDateTime) -> Result<Vec<Schedule>, StoreError>;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScheduleFilter {
    pub state: Option<ScheduleState>,
    pub owner: Option<ClientId>,
}

pub const EVENT_PAGE_BYTES: u64 = 4 * 1024 * 1024;

#[async_trait]
pub trait EventRepository: Send + Sync {
    async fn list_after(
        &self,
        after: Seq,
        kinds: &[EventKind],
        limit: u64,
    ) -> Result<ListedEvents, StoreError>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedEvents {
    events: Vec<StoredEvent>,
    cut: bool,
}

impl ListedEvents {
    pub fn new(events: Vec<StoredEvent>, cut: bool) -> Self {
        Self { events, cut }
    }

    pub fn events(&self) -> &[StoredEvent] {
        &self.events
    }

    pub fn into_events(self) -> Vec<StoredEvent> {
        self.events
    }

    pub fn is_cut(&self) -> bool {
        self.cut
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    offset: u64,
    limit: u64,
}

impl Page {
    pub fn new(offset: u64, limit: u64) -> Self {
        Self { offset, limit }
    }

    pub fn offset(self) -> u64 {
        self.offset
    }

    pub fn limit(self) -> u64 {
        self.limit
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed<T> {
    items: Vec<T>,
    total: u64,
}

impl<T> Listed<T> {
    pub fn new(items: Vec<T>, total: u64) -> Self {
        Self { items, total }
    }

    pub fn items(&self) -> &[T] {
        &self.items
    }

    pub fn into_items(self) -> Vec<T> {
        self.items
    }

    pub fn total(&self) -> u64 {
        self.total
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredEvent {
    seq: Seq,
    kind: EventKind,
    at: OffsetDateTime,
    data: String,
}

impl StoredEvent {
    pub fn new(seq: Seq, kind: EventKind, at: OffsetDateTime, data: String) -> Self {
        Self {
            seq,
            kind,
            at,
            data,
        }
    }

    pub fn seq(&self) -> Seq {
        self.seq
    }

    pub fn kind(&self) -> EventKind {
        self.kind
    }

    pub fn at(&self) -> OffsetDateTime {
        self.at
    }

    pub fn data(&self) -> &str {
        &self.data
    }
}
