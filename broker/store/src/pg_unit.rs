use std::sync::Arc;

use async_trait::async_trait;
use broker_actions::repositories::{
    EventRepository, FinderRepository, OrderRepository, ReservationRepository,
};
use broker_actions::store::{Clock, EventEncoder, Snapshot, StoreError, UnitOfWork};
use broker_domain::batch::{Batch, Write};
use broker_domain::event::{LogId, Seq};
use time::OffsetDateTime;
use tokio::sync::OwnedSemaphorePermit;

use crate::event_log::{LogEnd, PgEventLog};
use crate::event_repository::PgEventRepository;
use crate::finder_repository::PgFinderRepository;
use crate::offer_repository::PgOfferRepository;
use crate::order_repository::PgOrderRepository;
use crate::pg_transaction::PgTransaction;
use crate::reservation_repository::PgReservationRepository;
use crate::slot_repository::PgSlotRepository;

pub struct PgUnit {
    transaction: PgTransaction,
    now: OffsetDateTime,
    log_id: LogId,
    events_seq: Seq,
    event_log: PgEventLog,
    events: PgEventRepository,
    finders: PgFinderRepository,
    orders: PgOrderRepository,
    offers: PgOfferRepository,
    reservations: PgReservationRepository,
    slots: PgSlotRepository,
    encoder: Arc<dyn EventEncoder>,
    log_end: LogEnd,
    permit: Option<OwnedSemaphorePermit>,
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
            events: PgEventRepository::new(transaction.clone()),
            finders: PgFinderRepository::new(transaction.clone()),
            orders: PgOrderRepository::new(
                transaction.clone(),
                PgOfferRepository::new(
                    transaction.clone(),
                    PgSlotRepository::new(transaction.clone()),
                ),
            ),
            offers: PgOfferRepository::new(
                transaction.clone(),
                PgSlotRepository::new(transaction.clone()),
            ),
            reservations: PgReservationRepository::new(transaction.clone()),
            slots: PgSlotRepository::new(transaction.clone()),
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
            events: PgEventRepository::new(transaction.clone()),
            finders: PgFinderRepository::new(transaction.clone()),
            orders: PgOrderRepository::new(
                transaction.clone(),
                PgOfferRepository::new(
                    transaction.clone(),
                    PgSlotRepository::new(transaction.clone()),
                ),
            ),
            offers: PgOfferRepository::new(
                transaction.clone(),
                PgSlotRepository::new(transaction.clone()),
            ),
            reservations: PgReservationRepository::new(transaction.clone()),
            slots: PgSlotRepository::new(transaction.clone()),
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

    fn finders(&self) -> &dyn FinderRepository {
        &self.finders
    }

    fn orders(&self) -> &dyn OrderRepository {
        &self.orders
    }

    fn reservations(&self) -> &dyn ReservationRepository {
        &self.reservations
    }

    fn events(&self) -> &dyn EventRepository {
        &self.events
    }
}

#[async_trait]
impl UnitOfWork for PgUnit {
    async fn apply(&mut self, batch: Batch) -> Result<(), StoreError> {
        for write in batch.writes() {
            match write {
                Write::NewFinder(finder) => self.finders.insert(finder).await?,
                Write::ChangedFinder(finder) => self.finders.update(finder).await?,
                Write::NewOrder(order) => self.orders.insert(order).await?,
                Write::ChangedOrder(order) => self.orders.update(order).await?,
                Write::NewOffer(offer) => self.offers.insert(offer).await?,
                Write::ChangedOffer(offer) => self.offers.update(offer).await?,
                Write::NewReservation(reservation) => {
                    self.reservations.insert(reservation).await?;
                    self.slots.insert_reserved(reservation).await?;
                }
                Write::OpenSlotsExpired { order_id, at } => {
                    self.slots.expire_open(*order_id, *at).await?;
                }
            }
        }

        let mut last_seq = self.events_seq;
        for event in batch.events() {
            last_seq = Seq::new(last_seq.value() + 1);
            let data = self.encoder.encode(event, self.now);
            self.events.append(last_seq, event.kind(), self.now, &data).await?;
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
