use std::sync::Arc;

use async_trait::async_trait;
use broker_actions::repositories::{
    BlobRepository, CounterpartyRepository, EventRepository, OrderRepository,
    ReservationRepository, ScheduleRepository, SlotFileRepository, SlotRepository,
};
use broker_actions::store::{Clock, EventEncoder, Snapshot, StoreError, UnitOfWork};
use broker_domain::batch::{Batch, Write};
use broker_domain::event::{Event, LogId, Seq};
use time::OffsetDateTime;
use tokio::sync::OwnedSemaphorePermit;

use crate::blob_repository::PgBlobRepository;
use crate::counterparty_repository::PgCounterpartyRepository;
use crate::event_log::{LogEnd, PgEventLog};
use crate::event_repository::PgEventRepository;
use crate::offer_repository::PgOfferRepository;
use crate::order_repository::PgOrderRepository;
use crate::pg_transaction::PgTransaction;
use crate::reservation_repository::PgReservationRepository;
use crate::schedule_repository::PgScheduleRepository;
use crate::slot_file_repository::PgSlotFileRepository;
use crate::slot_repository::PgSlotRepository;

pub struct PgUnit {
    transaction: PgTransaction,
    now: OffsetDateTime,
    log_id: LogId,
    events_seq: Seq,
    event_log: PgEventLog,
    repositories: PgRepositories,
    encoder: Arc<dyn EventEncoder>,
    log_end: LogEnd,
    permit: Option<OwnedSemaphorePermit>,
}

struct PgRepositories {
    events: PgEventRepository,
    counterparties: PgCounterpartyRepository,
    orders: PgOrderRepository,
    offers: PgOfferRepository,
    reservations: PgReservationRepository,
    slots: PgSlotRepository,
    slot_files: PgSlotFileRepository,
    blobs: PgBlobRepository,
    schedules: PgScheduleRepository,
}

impl PgRepositories {
    fn new(transaction: &PgTransaction) -> Self {
        let slots = || {
            PgSlotRepository::new(
                transaction.clone(),
                PgSlotFileRepository::new(transaction.clone()),
            )
        };
        let offers = || PgOfferRepository::new(transaction.clone(), slots());

        Self {
            events: PgEventRepository::new(transaction.clone()),
            counterparties: PgCounterpartyRepository::new(transaction.clone()),
            orders: PgOrderRepository::new(transaction.clone(), offers()),
            offers: offers(),
            reservations: PgReservationRepository::new(transaction.clone()),
            slots: slots(),
            slot_files: PgSlotFileRepository::new(transaction.clone()),
            blobs: PgBlobRepository::new(transaction.clone()),
            schedules: PgScheduleRepository::new(transaction.clone()),
        }
    }
}

impl PgUnit {
    pub async fn read(
        transaction: PgTransaction,
        clock: &dyn Clock,
        encoder: Arc<dyn EventEncoder>,
        log_end: LogEnd,
    ) -> Result<Self, StoreError> {
        let event_log = PgEventLog::new(transaction.clone());
        let (log_id, events_seq) = event_log.read().await?;
        log_end.raise(events_seq);

        Ok(Self {
            event_log,
            repositories: PgRepositories::new(&transaction),
            transaction,
            now: clock.now(),
            log_id,
            events_seq,
            encoder,
            log_end,
            permit: None,
        })
    }

    pub async fn write(
        transaction: PgTransaction,
        permit: OwnedSemaphorePermit,
        clock: &dyn Clock,
        encoder: Arc<dyn EventEncoder>,
        log_end: LogEnd,
    ) -> Result<Self, StoreError> {
        let event_log = PgEventLog::new(transaction.clone());
        let (log_id, events_seq) = event_log.lock().await?;
        log_end.raise(events_seq);

        Ok(Self {
            event_log,
            repositories: PgRepositories::new(&transaction),
            transaction,
            now: clock.now(),
            log_id,
            events_seq,
            encoder,
            log_end,
            permit: Some(permit),
        })
    }
}

impl Snapshot for PgUnit {
    fn now(&self) -> OffsetDateTime {
        self.now
    }

    fn events_seq(&self) -> Seq {
        self.events_seq
    }

    fn log_id(&self) -> LogId {
        self.log_id
    }

    fn counterparties(&self) -> &dyn CounterpartyRepository {
        &self.repositories.counterparties
    }

    fn orders(&self) -> &dyn OrderRepository {
        &self.repositories.orders
    }

    fn reservations(&self) -> &dyn ReservationRepository {
        &self.repositories.reservations
    }

    fn slots(&self) -> &dyn SlotRepository {
        &self.repositories.slots
    }

    fn slot_files(&self) -> &dyn SlotFileRepository {
        &self.repositories.slot_files
    }

    fn blobs(&self) -> &dyn BlobRepository {
        &self.repositories.blobs
    }

    fn schedules(&self) -> &dyn ScheduleRepository {
        &self.repositories.schedules
    }

    fn events(&self) -> &dyn EventRepository {
        &self.repositories.events
    }
}

#[async_trait]
impl UnitOfWork for PgUnit {
    async fn apply(&mut self, batch: Batch) -> Result<(), StoreError> {
        let repositories = &self.repositories;
        for write in batch.writes() {
            match write {
                Write::NewCounterparty(counterparty) => {
                    repositories.counterparties.insert(counterparty).await?
                }
                Write::ChangedCounterparty(counterparty) => {
                    repositories.counterparties.update(counterparty).await?
                }
                Write::NewOrder(order) => repositories.orders.insert(order).await?,
                Write::ChangedOrder(order) => repositories.orders.update(order).await?,
                Write::NewOffer(offer) => repositories.offers.insert(offer).await?,
                Write::ChangedOffer(offer) => repositories.offers.update(offer).await?,
                Write::NewReservation(reservation) => {
                    repositories.reservations.insert(reservation).await?;
                    repositories.slots.insert_reserved(reservation).await?;
                }
                Write::OpenSlotsExpired { order_id, at } => {
                    repositories.slots.expire_open(*order_id, *at).await?;
                }
                Write::ChangedSlot(slot) => repositories.slots.update(slot).await?,
                Write::NewBlob(blob) => repositories.blobs.insert(blob).await?,
                Write::NewSlotFile(file) => repositories.slot_files.insert(file).await?,
                Write::DiscardedFile { key, at } => {
                    repositories.slot_files.discard(*key, *at).await?
                }
                Write::DeletedBlob(id) => repositories.blobs.delete(*id).await?,
                Write::NewSchedule(schedule) => repositories.schedules.insert(schedule).await?,
                Write::ChangedSchedule(schedule) => repositories.schedules.update(schedule).await?,
            }
        }

        let mut last_seq = self.events_seq;
        for event in batch.events() {
            last_seq = last_seq.next();
            if let Event::FindingPosted { slot, .. } = event
                && slot.posted_seq() != Some(last_seq)
            {
                unreachable!(
                    "a finding records the seq of its finding.posted, {last_seq:?}, not {:?}",
                    slot.posted_seq()
                );
            }

            let data = self.encoder.encode(event, self.now);
            self.repositories.events.append(last_seq, event.kind(), self.now, &data).await?;
        }
        if last_seq != self.events_seq {
            self.event_log.advance(last_seq).await?;
            self.events_seq = last_seq;
        }

        Ok(())
    }

    async fn commit(self: Box<Self>) -> Result<Seq, StoreError> {
        let PgUnit {
            transaction,
            events_seq,
            log_end,
            permit,
            ..
        } = *self;
        let committed = tokio::spawn(async move {
            transaction.commit().await?;
            log_end.raise(events_seq);
            drop(permit);

            Ok(events_seq)
        });

        committed.await.map_err(|error| StoreError::Database(error.into()))?
    }
}
