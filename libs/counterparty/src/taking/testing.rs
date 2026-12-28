use std::collections::{BTreeMap, VecDeque};

use async_trait::async_trait;
use counterparty_domain::answer::Answer;
use counterparty_domain::fingerprint::Fingerprint;
use time::OffsetDateTime;
use time::macros::datetime;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::taking::answers::{Answers, AnswersError};
use crate::taking::broker::{
    Broker, BrokerError, Envelope, Feed, File, Finding, Order, OrderId, Registered, Repeated,
    ReservationId, Seq, Serving, Slot, SlotNumber, SlotState, Verdict, Wanted,
};
use crate::taking::judge::{Judge, JudgeError};
use crate::taking::photos::{Photo, PhotoSource, PhotoUnread};

// a place's photos: each reads as its own address, but one named gone
#[derive(Default)]
pub struct Album {
    pub asked: Mutex<Vec<String>>,
}

impl Album {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl PhotoSource for Album {
    async fn photo(&self, url: &str) -> Result<Photo, PhotoUnread> {
        self.asked.lock().await.push(url.to_owned());

        if url.contains("gone.") {
            return Err(PhotoUnread::new(&format!("{url} answered with 404")));
        }

        let media_type = match url.ends_with(".webp") {
            true => "image/webp",
            false => "image/jpeg",
        };

        Ok(Photo::new(media_type, url.as_bytes().to_vec()))
    }
}

// a broker in memory, keeping every call a counterparty makes; a repeat answers as the broker would
#[derive(Default)]
pub struct FakeBroker {
    pub orders: Mutex<BTreeMap<OrderId, Order>>,
    pub offers: Mutex<Vec<OrderId>>,
    pub feeds: Mutex<VecDeque<Result<Feed, BrokerError>>>,
    pub feeds_after: Mutex<Vec<Seq>>,
    pub answers: Mutex<Vec<(OrderId, Verdict, String)>>,
    pub looked: Mutex<Vec<(OrderId, Option<String>)>>,
    pub slots: Mutex<Vec<(OrderId, Slot)>>,
    pub uploads: Mutex<Vec<(OrderId, SlotNumber, File)>>,
    pub readies: Mutex<Vec<(OrderId, SlotNumber, Envelope)>>,
    pub findings: Mutex<Vec<Finding>>,
    // the active orders the counterparty placed in service of others; a cancelled one leaves them
    pub serving: Mutex<Vec<Serving>>,
    pub cancelled: Mutex<Vec<OrderId>>,
    pub refusal: Mutex<Option<BrokerError>>,
    // the next slot made ready is, but the counterparty doesn't hear of it
    pub loses_ready: Mutex<bool>,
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
    fn counterparty(&self) -> &str {
        "john-doe"
    }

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

    async fn looked(&self, order: OrderId, missed: Option<&str>) -> Result<(), BrokerError> {
        self.looked.lock().await.push((order, missed.map(str::to_owned)));

        Ok(())
    }

    async fn slots(&self, order: OrderId) -> Result<Vec<Slot>, BrokerError> {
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

        slots.push((order, Slot::new(number, reservation, SlotState::Open)));

        Ok(number)
    }

    async fn upload(
        &self,
        order: OrderId,
        slot: SlotNumber,
        file: &File,
    ) -> Result<(), BrokerError> {
        self.refused().await?;

        let slots = self.slots.lock().await;
        let closed = slots.iter().any(|(held, kept)| {
            *held == order && kept.number() == slot && kept.state().is_closed()
        });

        if closed {
            return Err(BrokerError::SlotClosed { order, slot });
        }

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

        for (held, kept) in self.slots.lock().await.iter_mut() {
            if *held == order && kept.number() == slot {
                *kept = Slot::new(slot, kept.reservation(), SlotState::Ready);
            }
        }

        if std::mem::take(&mut *self.loses_ready.lock().await) {
            return Err(BrokerError::Unreachable {
                reason: "the answer was lost".to_owned(),
            });
        }

        Ok(())
    }

    async fn known(
        &self,
        files: &[Fingerprint],
    ) -> Result<BTreeMap<Fingerprint, String>, BrokerError> {
        self.refused().await?;

        let readies = self.readies.lock().await;
        let uploads = self.uploads.lock().await;
        let mut known = BTreeMap::new();

        for (order, slot, envelope) in readies.iter() {
            for (name, fingerprint) in envelope.fingerprints() {
                let uploaded = uploads
                    .iter()
                    .find(|(to, at, file)| to == order && at == slot && file.name() == name);

                if let Some((_, _, file)) = uploaded
                    && files.contains(fingerprint)
                {
                    known.insert(fingerprint.clone(), file.media_type().to_owned());
                }
            }
        }

        Ok(known)
    }

    async fn repeat(
        &self,
        order: OrderId,
        reservation: ReservationId,
        fingerprint: &Fingerprint,
        observed_at: OffsetDateTime,
    ) -> Result<Repeated, BrokerError> {
        self.refused().await?;

        let earlier = {
            let readies = self.readies.lock().await;
            let same = |envelope: &Envelope| envelope.fingerprint() == Some(fingerprint);

            readies.iter().rev().map(|(_, _, envelope)| envelope).find(|given| same(given)).cloned()
        };
        let Some(earlier) = earlier else {
            return Ok(Repeated::Unknown);
        };

        let slot = self.reserve(order, reservation).await?;
        let is_closed = self.slots.lock().await.iter().any(|(held, kept)| {
            *held == order && kept.number() == slot && kept.state().is_closed()
        });
        if is_closed {
            return Ok(Repeated::Closed);
        }

        self.ready(order, slot, &earlier.with_observed_at(observed_at)).await?;

        Ok(Repeated::Posted(slot))
    }

    async fn findings_since(&self, since: OffsetDateTime) -> Result<Vec<Finding>, BrokerError> {
        let findings = self.findings.lock().await;

        Ok(findings.iter().filter(|finding| finding.closed_at() >= since).cloned().collect())
    }

    async fn serving(&self) -> Result<Vec<Serving>, BrokerError> {
        Ok(self.serving.lock().await.clone())
    }

    async fn cancel(&self, order: OrderId) -> Result<(), BrokerError> {
        self.refused().await?;

        self.serving.lock().await.retain(|serving| serving.order() != order);
        self.cancelled.lock().await.push(order);

        Ok(())
    }
}

pub fn order(id: u128, content: &str) -> Order {
    Order::new(
        OrderId::new(Uuid::from_u128(id)),
        content,
        None,
        datetime!(2026-12-11 12:00 UTC),
        datetime!(2026-12-18 12:00 UTC),
    )
}

// answers every order yes, looking for what it says, unless it is told to fail
#[derive(Default)]
pub struct FakeJudge {
    pub judged: Mutex<Vec<OrderId>>,
    pub failing: Mutex<bool>,
}

impl FakeJudge {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl Judge<String> for FakeJudge {
    fn brings(&self) -> &'static [Wanted] {
        &[Wanted::Items]
    }

    async fn judge(&self, order: &Order) -> Result<Answer<String>, JudgeError> {
        if *self.failing.lock().await {
            return Err(JudgeError::new("the model is unavailable: overloaded"));
        }

        self.judged.lock().await.push(order.id());

        Ok(Answer::Yes {
            query: order.content().to_owned(),
            reason: format!("Looking for {}.", order.content()),
        })
    }
}

pub struct FakeAnswers<Q> {
    pub kept: Mutex<BTreeMap<OrderId, Answer<Q>>>,
}

impl<Q> Default for FakeAnswers<Q> {
    fn default() -> Self {
        Self {
            kept: Mutex::new(BTreeMap::new()),
        }
    }
}

impl<Q> FakeAnswers<Q> {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl<Q: Clone + Send + Sync> Answers<Q> for FakeAnswers<Q> {
    async fn kept(&self, order: OrderId) -> Result<Option<Answer<Q>>, AnswersError> {
        Ok(self.kept.lock().await.get(&order).cloned())
    }

    async fn keep(&self, order: OrderId, answer: &Answer<Q>) -> Result<(), AnswersError> {
        self.kept.lock().await.entry(order).or_insert_with(|| answer.clone());

        Ok(())
    }
}
