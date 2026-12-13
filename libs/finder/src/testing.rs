use std::collections::{BTreeMap, VecDeque};

use async_trait::async_trait;
use time::OffsetDateTime;
use tokio::sync::Mutex;

use crate::broker::{
    Broker, BrokerError, Envelope, Feed, File, Finding, Order, OrderId, Registered, ReservationId,
    Seq, Slot, SlotNumber, Verdict,
};

// a broker in memory, keeping every call a finder makes; a repeat answers as the broker would
#[derive(Default)]
pub struct FakeBroker {
    pub orders: Mutex<BTreeMap<OrderId, Order>>,
    pub offers: Mutex<Vec<OrderId>>,
    pub feeds: Mutex<VecDeque<Result<Feed, BrokerError>>>,
    pub feeds_after: Mutex<Vec<Seq>>,
    pub answers: Mutex<Vec<(OrderId, Verdict, String)>>,
    pub slots: Mutex<Vec<(OrderId, Slot)>>,
    pub slot_reads: Mutex<u32>,
    pub uploads: Mutex<Vec<(OrderId, SlotNumber, File)>>,
    pub readies: Mutex<Vec<(OrderId, SlotNumber, Envelope)>>,
    pub releases: Mutex<Vec<(OrderId, SlotNumber)>>,
    pub findings: Mutex<Vec<Finding>>,
    pub refusal: Mutex<Option<BrokerError>>,
}

impl FakeBroker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn refusing(error: BrokerError) -> Self {
        Self {
            refusal: Mutex::new(Some(error)),
            ..Self::default()
        }
    }

    async fn refused(&self) -> Result<(), BrokerError> {
        match self.refusal.lock().await.clone() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

#[async_trait]
impl Broker for FakeBroker {
    async fn register(&self) -> Result<Registered, BrokerError> {
        Ok(Registered::new(
            Seq::new(7),
            self.offers.lock().await.clone(),
        ))
    }

    async fn order(&self, order: OrderId) -> Result<Option<Order>, BrokerError> {
        Ok(self.orders.lock().await.get(&order).cloned())
    }

    async fn feed(&self, after: Seq) -> Result<Feed, BrokerError> {
        self.feeds_after.lock().await.push(after);

        let next = self.feeds.lock().await.pop_front();

        match next {
            Some(feed) => feed,
            None => std::future::pending().await,
        }
    }

    async fn answer(
        &self,
        order: OrderId,
        verdict: Verdict,
        reason: &str,
    ) -> Result<(), BrokerError> {
        let mut answers = self.answers.lock().await;
        let given = answers.iter().find(|(answered, ..)| *answered == order);

        if let Some((_, given_verdict, given_reason)) = given
            && (*given_verdict != verdict || given_reason != reason)
        {
            return Err(BrokerError::AnswerFinal { order });
        }

        answers.push((order, verdict, reason.to_owned()));

        Ok(())
    }

    async fn slots(&self, order: OrderId) -> Result<Vec<Slot>, BrokerError> {
        *self.slot_reads.lock().await += 1;

        let slots = self.slots.lock().await;

        Ok(slots.iter().filter(|(held, _)| *held == order).map(|(_, slot)| *slot).collect())
    }

    async fn reserve(
        &self,
        order: OrderId,
        reservation: ReservationId,
    ) -> Result<SlotNumber, BrokerError> {
        self.refused().await?;

        let mut slots = self.slots.lock().await;
        let repeat =
            slots.iter().find(|(held, slot)| *held == order && slot.reservation() == reservation);

        if let Some((_, slot)) = repeat {
            return Ok(slot.number());
        }

        let taken = slots.iter().filter(|(held, _)| *held == order).count();
        let number = SlotNumber::new(u32::try_from(taken).unwrap_or(u32::MAX) + 1);

        slots.push((order, Slot::new(number, reservation)));

        Ok(number)
    }

    async fn upload(
        &self,
        order: OrderId,
        slot: SlotNumber,
        file: &File,
    ) -> Result<(), BrokerError> {
        self.refused().await?;
        self.uploads.lock().await.push((order, slot, file.clone()));

        Ok(())
    }

    async fn ready(
        &self,
        order: OrderId,
        slot: SlotNumber,
        envelope: &Envelope,
    ) -> Result<(), BrokerError> {
        self.refused().await?;
        self.readies.lock().await.push((order, slot, envelope.clone()));

        Ok(())
    }

    async fn release(&self, order: OrderId, slot: SlotNumber) -> Result<(), BrokerError> {
        self.releases.lock().await.push((order, slot));

        Ok(())
    }

    async fn findings_since(&self, since: OffsetDateTime) -> Result<Vec<Finding>, BrokerError> {
        let findings = self.findings.lock().await;

        Ok(findings.iter().filter(|finding| finding.closed_at() >= since).cloned().collect())
    }
}
