use std::ops::RangeInclusive;

use time::OffsetDateTime;
use uuid::Uuid;

use crate::batch::{Batch, Outcome, Write};
use crate::client::ClientId;
use crate::counterparty::{Counterparty, CounterpartyState};
use crate::event::Event;
use crate::schedule::ScheduleId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OrderId(Uuid);

impl OrderId {
    pub fn new(id: Uuid) -> Self {
        Self(id)
    }

    pub fn value(self) -> Uuid {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SlotNumber(u64);

impl SlotNumber {
    pub fn new(n: u64) -> Self {
        Self(n)
    }

    pub fn value(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ReservationId(Uuid);

impl ReservationId {
    pub fn new(id: Uuid) -> Self {
        Self(id)
    }

    pub fn value(self) -> Uuid {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Content {
    text: String,
    canonical: String,
}

impl Content {
    pub fn new(text: String, canonical: String) -> Self {
        Self { text, canonical }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn canonical(&self) -> &str {
        &self.canonical
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderTerms {
    active_until: OffsetDateTime,
    content: Content,
}

impl OrderTerms {
    pub fn new(active_until: OffsetDateTime, content: Content) -> Self {
        Self {
            active_until,
            content,
        }
    }

    pub fn active_until(&self) -> OffsetDateTime {
        self.active_until
    }

    pub fn content(&self) -> &Content {
        &self.content
    }

    pub fn same_as(&self, other: &OrderTerms) -> bool {
        self.active_until == other.active_until && self.content.canonical == other.content.canonical
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderState {
    Active,
    Expired,
    Cancelled,
}

impl OrderState {
    pub fn all() -> [OrderState; 3] {
        [
            OrderState::Active,
            OrderState::Expired,
            OrderState::Cancelled,
        ]
    }

    pub fn from_name(name: &str) -> Option<OrderState> {
        Self::all().into_iter().find(|state| state.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            OrderState::Active => "active",
            OrderState::Expired => "expired",
            OrderState::Cancelled => "cancelled",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderEnd {
    Expired { at: OffsetDateTime },
    Cancelled { at: OffsetDateTime },
}

impl OrderEnd {
    pub fn new(state: OrderState, at: OffsetDateTime) -> Option<OrderEnd> {
        match state {
            OrderState::Active => None,
            OrderState::Expired => Some(OrderEnd::Expired { at }),
            OrderState::Cancelled => Some(OrderEnd::Cancelled { at }),
        }
    }

    pub fn state(self) -> OrderState {
        match self {
            OrderEnd::Expired { .. } => OrderState::Expired,
            OrderEnd::Cancelled { .. } => OrderState::Cancelled,
        }
    }

    pub fn at(self) -> OffsetDateTime {
        match self {
            OrderEnd::Expired { at } | OrderEnd::Cancelled { at } => at,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
}

impl Answer {
    pub fn all() -> [Answer; 2] {
        [Answer::Yes, Answer::No]
    }

    pub fn from_name(name: &str) -> Option<Answer> {
        Self::all().into_iter().find(|answer| answer.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Answer::Yes => "yes",
            Answer::No => "no",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reason(String);

impl Reason {
    // in bytes
    const LENGTH: RangeInclusive<usize> = 1..=2000;

    pub fn new(text: String) -> Self {
        Self(text)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    answer: Answer,
    reason: Option<Reason>,
    at: OffsetDateTime,
}

impl Answered {
    pub fn new(answer: Answer, reason: Option<Reason>, at: OffsetDateTime) -> Self {
        Self { answer, reason, at }
    }

    pub fn answer(&self) -> Answer {
        self.answer
    }

    pub fn reason(&self) -> Option<&Reason> {
        self.reason.as_ref()
    }

    pub fn at(&self) -> OffsetDateTime {
        self.at
    }
}

// a counterparty that said yes has looked through all it can, or keeps missing some of it and says what
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Looked {
    missed: Option<Reason>,
    at: OffsetDateTime,
}

impl Looked {
    pub fn new(missed: Option<Reason>, at: OffsetDateTime) -> Self {
        Self { missed, at }
    }

    pub fn missed(&self) -> Option<&Reason> {
        self.missed.as_ref()
    }

    pub fn at(&self) -> OffsetDateTime {
        self.at
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    order_id: OrderId,
    counterparty: ClientId,
    offered_at: OffsetDateTime,
    answered: Option<Answered>,
    looked: Option<Looked>,
    findings: u32,
    slots_open: u32,
}

impl Offer {
    pub fn new(
        order_id: OrderId,
        counterparty: ClientId,
        offered_at: OffsetDateTime,
        answered: Option<Answered>,
    ) -> Self {
        Self {
            order_id,
            counterparty,
            offered_at,
            answered,
            looked: None,
            findings: 0,
            slots_open: 0,
        }
    }

    pub fn with_looked(self, looked: Option<Looked>) -> Self {
        Self { looked, ..self }
    }

    pub fn with_slot_counts(self, findings: u32, slots_open: u32) -> Self {
        Self {
            findings,
            slots_open,
            ..self
        }
    }

    pub fn order_id(&self) -> OrderId {
        self.order_id
    }

    pub fn counterparty(&self) -> &ClientId {
        &self.counterparty
    }

    pub fn offered_at(&self) -> OffsetDateTime {
        self.offered_at
    }

    pub fn answered(&self) -> Option<&Answered> {
        self.answered.as_ref()
    }

    pub fn looked(&self) -> Option<&Looked> {
        self.looked.as_ref()
    }

    pub fn findings(&self) -> u32 {
        self.findings
    }

    pub fn slots_open(&self, order_state: OrderState) -> u32 {
        match order_state {
            OrderState::Active => self.slots_open,
            OrderState::Expired | OrderState::Cancelled => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    yes: usize,
    no: usize,
    unanswered: usize,
    findings: u32,
    slots_open: u32,
}

impl Summary {
    pub fn new(offers: &[Offer], order_state: OrderState) -> Self {
        let mut summary = Summary {
            yes: 0,
            no: 0,
            unanswered: 0,
            findings: 0,
            slots_open: 0,
        };
        for offer in offers {
            match offer.answered.as_ref().map(Answered::answer) {
                Some(Answer::Yes) => summary.yes += 1,
                Some(Answer::No) => summary.no += 1,
                None => summary.unanswered += 1,
            }
            summary.findings += offer.findings;
            summary.slots_open += offer.slots_open(order_state);
        }

        summary
    }

    pub fn yes(&self) -> usize {
        self.yes
    }

    pub fn no(&self) -> usize {
        self.no
    }

    pub fn unanswered(&self) -> usize {
        self.unanswered
    }

    pub fn findings(&self) -> u32 {
        self.findings
    }

    pub fn slots_open(&self) -> u32 {
        self.slots_open
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Publication {
    New(Order),
    Repeat(Order),
}

// how a new order comes to be: placed on its own, as a run of its owner's schedule, or in service of an order its
// owner took and works on
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Placement {
    OnItsOwn,
    Run(ScheduleId),
    Serving(Order),
}

impl Placement {
    pub fn series(&self) -> Option<ScheduleId> {
        match self {
            Placement::Run(schedule) => Some(*schedule),
            Placement::OnItsOwn | Placement::Serving(_) => None,
        }
    }

    pub fn serves(&self) -> Option<OrderId> {
        match self {
            Placement::Serving(served) => Some(served.id),
            Placement::OnItsOwn | Placement::Run(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    id: OrderId,
    owner: ClientId,
    series: Option<ScheduleId>,
    serves: Option<OrderId>,
    published_at: OffsetDateTime,
    terms: OrderTerms,
    end: Option<OrderEnd>,
    next_slot: SlotNumber,
    offers: Vec<Offer>,
}

impl Order {
    pub fn new(
        id: OrderId,
        owner: ClientId,
        published_at: OffsetDateTime,
        terms: OrderTerms,
        end: Option<OrderEnd>,
        next_slot: SlotNumber,
        offers: Vec<Offer>,
    ) -> Self {
        Self {
            id,
            owner,
            series: None,
            serves: None,
            published_at,
            terms,
            end,
            next_slot,
            offers,
        }
    }

    pub fn with_series(self, series: Option<ScheduleId>) -> Self {
        Self { series, ..self }
    }

    pub fn with_serves(self, serves: Option<OrderId>) -> Self {
        Self { serves, ..self }
    }

    pub fn id(&self) -> OrderId {
        self.id
    }

    pub fn owner(&self) -> &ClientId {
        &self.owner
    }

    pub fn series(&self) -> Option<ScheduleId> {
        self.series
    }

    pub fn serves(&self) -> Option<OrderId> {
        self.serves
    }

    pub fn published_at(&self) -> OffsetDateTime {
        self.published_at
    }

    pub fn terms(&self) -> &OrderTerms {
        &self.terms
    }

    pub fn end(&self) -> Option<OrderEnd> {
        self.end
    }

    pub fn next_slot(&self) -> SlotNumber {
        self.next_slot
    }

    pub fn offers(&self) -> &[Offer] {
        &self.offers
    }

    pub fn offer(&self, counterparty: &ClientId) -> Option<&Offer> {
        self.offers.iter().find(|offer| &offer.counterparty == counterparty)
    }

    pub fn summary(&self, now: OffsetDateTime) -> Summary {
        Summary::new(&self.offers, self.state(now))
    }

    pub fn state(&self, now: OffsetDateTime) -> OrderState {
        match self.end {
            Some(end) => end.state(),
            None if now < self.terms.active_until => OrderState::Active,
            None => OrderState::Expired,
        }
    }

    pub fn ended_at(&self, now: OffsetDateTime) -> Option<OffsetDateTime> {
        match self.end {
            Some(end) => Some(end.at()),
            None if now < self.terms.active_until => None,
            None => Some(self.terms.active_until),
        }
    }

    pub fn publish(
        existing: Option<Order>,
        id: OrderId,
        owner: ClientId,
        placement: Placement,
        terms: OrderTerms,
        counterparties: &[Counterparty],
        now: OffsetDateTime,
    ) -> Result<Outcome<Publication>, PublishError> {
        if let Some(order) = existing {
            if order.owner != owner {
                return Err(PublishError::PublishedByAnother {
                    id,
                    owner: order.owner,
                });
            }

            if !order.terms.same_as(&terms) || order.serves != placement.serves() {
                return Err(PublishError::PublishedWithAnotherBody(id));
            }

            return Ok(Outcome::new(Publication::Repeat(order), Batch::new()));
        }

        if terms.active_until <= now {
            return Err(PublishError::ActiveUntilPassed {
                active_until: terms.active_until,
                now,
            });
        }

        // an order serves one its owner said yes to, while that one is active, and ends with it at the latest
        if let Placement::Serving(served) = &placement {
            let state = served.state(now);
            if state != OrderState::Active {
                return Err(PublishError::ServedNotActive {
                    served: served.id,
                    state,
                });
            }

            let answer = served.offer(&owner).and_then(Offer::answered).map(Answered::answer);
            if answer != Some(Answer::Yes) {
                return Err(PublishError::ServedWithoutYes {
                    served: served.id,
                    owner,
                    answer,
                });
            }

            if terms.active_until > served.terms.active_until {
                return Err(PublishError::OutlivesServed {
                    served: served.id,
                    active_until: terms.active_until,
                    served_until: served.terms.active_until,
                });
            }
        }

        // an order is offered to every registered counterparty but its owner
        let offers = counterparties
            .iter()
            .filter(|counterparty| counterparty.state() == CounterpartyState::Registered)
            .filter(|counterparty| counterparty.id() != &owner)
            .map(|counterparty| Offer::new(id, counterparty.id().clone(), now, None))
            .collect();
        let order = Order::new(id, owner, now, terms, None, SlotNumber::new(1), offers)
            .with_series(placement.series())
            .with_serves(placement.serves());

        let mut batch = Batch::new();
        batch.write(Write::NewOrder(order.clone()));
        for offer in &order.offers {
            batch.write(Write::NewOffer(offer.clone()));
        }
        batch.record(Event::OrderPublished(order.clone()));

        Ok(Outcome::new(Publication::New(order), batch))
    }

    pub fn answer(
        self,
        counterparty: &ClientId,
        answer: Answer,
        reason: Option<Reason>,
        now: OffsetDateTime,
    ) -> Result<Outcome<Order>, AnswerError> {
        let Some(offer) = self.offer(counterparty) else {
            return Err(AnswerError::NotInAudience {
                id: self.id,
                counterparty: counterparty.clone(),
            });
        };

        let given = offer.answered.as_ref();
        if given.is_some_and(|given| given.answer == answer && given.reason == reason) {
            return Ok(Outcome::new(self, Batch::new()));
        }

        let state = self.state(now);
        if state != OrderState::Active {
            return Err(AnswerError::OrderNotActive { id: self.id, state });
        }

        if let Some(given) = given {
            return Err(AnswerError::AnswerFinal {
                id: self.id,
                given: given.clone(),
            });
        }

        if answer == Answer::No && reason.is_none() {
            return Err(AnswerError::ReasonRequired);
        }

        let reason_length = reason.as_ref().map_or(1, |reason| reason.0.len());
        if !Reason::LENGTH.contains(&reason_length) {
            return Err(AnswerError::ReasonLength(reason_length));
        }

        let answered = Offer {
            answered: Some(Answered::new(answer, reason, now)),
            ..offer.clone()
        };

        let mut batch = Batch::new();
        batch.write(Write::ChangedOffer(answered.clone()));
        batch.record(Event::OfferAnswered(answered.clone()));

        Ok(Outcome::new(self.with_offer(answered), batch))
    }

    // a look that missed something may still come to be a whole one, and a whole one stays it
    pub fn mark_looked(
        self,
        counterparty: &ClientId,
        missed: Option<Reason>,
        now: OffsetDateTime,
    ) -> Result<Outcome<Order>, LookedError> {
        let Some(offer) = self.offer(counterparty) else {
            return Err(LookedError::NotInAudience {
                id: self.id,
                counterparty: counterparty.clone(),
            });
        };

        let changes_nothing = match (&offer.looked, &missed) {
            (None, _) => false,
            (Some(said), None) => said.missed.is_none(),
            (Some(_), Some(_)) => true,
        };
        if changes_nothing {
            return Ok(Outcome::new(self, Batch::new()));
        }

        let state = self.state(now);
        if state != OrderState::Active {
            return Err(LookedError::OrderNotActive { id: self.id, state });
        }

        let answer = offer.answered.as_ref().map(Answered::answer);
        if answer != Some(Answer::Yes) {
            return Err(LookedError::NeedsYes {
                id: self.id,
                answer,
            });
        }

        let missed_length = missed.as_ref().map_or(1, |missed| missed.0.len());
        if !Reason::LENGTH.contains(&missed_length) {
            return Err(LookedError::MissedLength(missed_length));
        }

        let looked = offer.clone().with_looked(Some(Looked::new(missed, now)));

        let mut batch = Batch::new();
        batch.write(Write::ChangedOffer(looked.clone()));
        batch.record(Event::OfferLooked(looked.clone()));

        Ok(Outcome::new(self.with_offer(looked), batch))
    }

    pub fn cancel(self, by: &ClientId, now: OffsetDateTime) -> Result<Outcome<Order>, CancelError> {
        if &self.owner != by {
            return Err(CancelError::NotOwner {
                id: self.id,
                owner: self.owner,
            });
        }

        match self.state(now) {
            OrderState::Cancelled => Ok(Outcome::new(self, Batch::new())),
            OrderState::Expired => Err(CancelError::OrderNotActive {
                id: self.id,
                state: OrderState::Expired,
            }),
            OrderState::Active => Ok(self.close(OrderEnd::Cancelled { at: now })),
        }
    }

    pub fn offer_to(self, counterparty: &ClientId, now: OffsetDateTime) -> Outcome<Order> {
        if self.state(now) != OrderState::Active
            || self.offer(counterparty).is_some()
            || &self.owner == counterparty
        {
            return Outcome::new(self, Batch::new());
        }

        let offer = Offer::new(self.id, counterparty.clone(), now, None);
        let mut offers = self.offers;
        offers.push(offer.clone());

        let mut batch = Batch::new();
        batch.write(Write::NewOffer(offer));

        Outcome::new(Order { offers, ..self }, batch)
    }

    pub fn expire(self, now: OffsetDateTime) -> Outcome<Order> {
        if self.end.is_some() || now < self.terms.active_until {
            return Outcome::new(self, Batch::new());
        }

        let at = self.terms.active_until;
        self.close(OrderEnd::Expired { at })
    }

    fn with_offer(self, changed: Offer) -> Order {
        let offers = self
            .offers
            .into_iter()
            .map(|offer| {
                if offer.counterparty == changed.counterparty {
                    return changed.clone();
                }

                offer
            })
            .collect();

        Order { offers, ..self }
    }

    fn close(self, end: OrderEnd) -> Outcome<Order> {
        let offers = self
            .offers
            .into_iter()
            .map(|offer| Offer {
                slots_open: 0,
                ..offer
            })
            .collect();
        let ended = Order {
            end: Some(end),
            offers,
            ..self
        };

        let mut batch = Batch::new();
        batch.write(Write::ChangedOrder(ended.clone()));
        batch.write(Write::OpenSlotsExpired {
            order_id: ended.id,
            at: end.at(),
        });
        batch.record(Event::OrderEnded(ended.clone()));

        Outcome::new(ended, batch)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reservation {
    id: ReservationId,
    order_id: OrderId,
    counterparty: ClientId,
    first: SlotNumber,
    count: u32,
    reserved_at: OffsetDateTime,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reserved {
    New(Reservation),
    Repeat(Reservation),
}

impl Reservation {
    pub fn new(
        id: ReservationId,
        order_id: OrderId,
        counterparty: ClientId,
        first: SlotNumber,
        count: u32,
        reserved_at: OffsetDateTime,
    ) -> Self {
        Self {
            id,
            order_id,
            counterparty,
            first,
            count,
            reserved_at,
        }
    }

    pub fn id(&self) -> ReservationId {
        self.id
    }

    pub fn order_id(&self) -> OrderId {
        self.order_id
    }

    pub fn counterparty(&self) -> &ClientId {
        &self.counterparty
    }

    pub fn first(&self) -> SlotNumber {
        self.first
    }

    pub fn count(&self) -> u32 {
        self.count
    }

    pub fn reserved_at(&self) -> OffsetDateTime {
        self.reserved_at
    }

    pub fn numbers(&self) -> Vec<SlotNumber> {
        let first = self.first.value();

        (first..first + u64::from(self.count)).map(SlotNumber::new).collect()
    }

    pub fn reserve(
        existing: Option<Reservation>,
        order: Option<Order>,
        id: ReservationId,
        order_id: OrderId,
        counterparty: &ClientId,
        count: u32,
        now: OffsetDateTime,
    ) -> Result<Outcome<Reserved>, ReserveError> {
        if let Some(existing) = existing {
            if existing.order_id != order_id {
                return Err(ReserveError::OnAnotherOrder {
                    id,
                    order_id: existing.order_id,
                });
            }

            if &existing.counterparty != counterparty {
                return Err(ReserveError::ByAnother {
                    id,
                    counterparty: existing.counterparty,
                });
            }

            if existing.count != count {
                return Err(ReserveError::AnotherCount {
                    id,
                    count: existing.count,
                });
            }

            return Ok(Outcome::new(Reserved::Repeat(existing), Batch::new()));
        }

        let Some(order) = order else {
            return Err(ReserveError::UnknownOrder(order_id));
        };

        let Some(offer) = order.offer(counterparty) else {
            return Err(ReserveError::NotInAudience {
                id: order_id,
                counterparty: counterparty.clone(),
            });
        };

        let state = order.state(now);
        if state != OrderState::Active {
            return Err(ReserveError::OrderNotActive {
                id: order_id,
                state,
            });
        }

        let answer = offer.answered.as_ref().map(Answered::answer);
        if answer != Some(Answer::Yes) {
            return Err(ReserveError::NeedsYes {
                id: order_id,
                answer,
            });
        }

        if !(1..=1000).contains(&count) {
            return Err(ReserveError::Count(count));
        }

        let reservation = Reservation::new(
            id,
            order_id,
            counterparty.clone(),
            order.next_slot,
            count,
            now,
        );
        let next_slot = SlotNumber::new(order.next_slot.value() + u64::from(count));
        let reserved = Offer {
            slots_open: offer.slots_open + count,
            ..offer.clone()
        };
        let order = Order {
            next_slot,
            ..order.with_offer(reserved)
        };

        let mut batch = Batch::new();
        batch.write(Write::ChangedOrder(order));
        batch.write(Write::NewReservation(reservation.clone()));
        batch.record(Event::SlotsReserved(reservation.clone()));

        Ok(Outcome::new(Reserved::New(reservation), batch))
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum PublishError {
    #[error("order {} was published by {}", .id.value(), .owner.as_str())]
    PublishedByAnother { id: OrderId, owner: ClientId },
    #[error("order {} was published with another body", .0.value())]
    PublishedWithAnotherBody(OrderId),
    #[error("active_until {active_until} has passed: it is {now} now")]
    ActiveUntilPassed {
        active_until: OffsetDateTime,
        now: OffsetDateTime,
    },
    #[error("order {} is {}, and nothing serves it any more", .served.value(), .state.name())]
    ServedNotActive { served: OrderId, state: OrderState },
    #[error(
        "order {} has no yes from {}, and an order serves only one its owner said yes to",
        .served.value(),
        .owner.as_str()
    )]
    ServedWithoutYes {
        served: OrderId,
        owner: ClientId,
        answer: Option<Answer>,
    },
    #[error(
        "active_until {active_until} is after {served_until}, when order {} it serves ends",
        .served.value()
    )]
    OutlivesServed {
        served: OrderId,
        active_until: OffsetDateTime,
        served_until: OffsetDateTime,
    },
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum AnswerError {
    #[error("order {} isn't offered to {}", .id.value(), .counterparty.as_str())]
    NotInAudience { id: OrderId, counterparty: ClientId },
    #[error("order {} is {} and takes no answers", .id.value(), .state.name())]
    OrderNotActive { id: OrderId, state: OrderState },
    #[error(
        "order {} was answered {}, and neither an answer nor its reason ever changes",
        .id.value(),
        .given.answer().name()
    )]
    AnswerFinal { id: OrderId, given: Answered },
    #[error("a no needs a reason")]
    ReasonRequired,
    #[error("reason must be 1 to 2000 bytes long, not {0}")]
    ReasonLength(usize),
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum LookedError {
    #[error("order {} isn't offered to {}", .id.value(), .counterparty.as_str())]
    NotInAudience { id: OrderId, counterparty: ClientId },
    #[error("order {} is {}, and nobody looks for it any more", .id.value(), .state.name())]
    OrderNotActive { id: OrderId, state: OrderState },
    #[error("order {} has no yes from this counterparty, and only a yes looks", .id.value())]
    NeedsYes { id: OrderId, answer: Option<Answer> },
    #[error("missed must be 1 to 2000 bytes long, not {0}")]
    MissedLength(usize),
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CancelError {
    #[error("order {} belongs to {}", .id.value(), .owner.as_str())]
    NotOwner { id: OrderId, owner: ClientId },
    #[error("order {} is {} and can't be cancelled", .id.value(), .state.name())]
    OrderNotActive { id: OrderId, state: OrderState },
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReserveError {
    #[error("reservation {} is on order {}", .id.value(), .order_id.value())]
    OnAnotherOrder {
        id: ReservationId,
        order_id: OrderId,
    },
    #[error("reservation {} was made by {}", .id.value(), .counterparty.as_str())]
    ByAnother {
        id: ReservationId,
        counterparty: ClientId,
    },
    #[error("reservation {} holds {count} slots", .id.value())]
    AnotherCount { id: ReservationId, count: u32 },
    #[error("no order {}", .0.value())]
    UnknownOrder(OrderId),
    #[error("order {} isn't offered to {}", .id.value(), .counterparty.as_str())]
    NotInAudience { id: OrderId, counterparty: ClientId },
    #[error("order {} is {} and takes no reservations", .id.value(), .state.name())]
    OrderNotActive { id: OrderId, state: OrderState },
    #[error("order {} has no yes from this counterparty, and only a yes reserves slots", .id.value())]
    NeedsYes { id: OrderId, answer: Option<Answer> },
    #[error("count must be 1 to 1000, not {0}")]
    Count(u32),
}

#[cfg(test)]
mod tests {
    use time::OffsetDateTime;
    use time::macros::datetime;
    use uuid::Uuid;

    use super::{
        Answer, AnswerError, Answered, CancelError, Content, Looked, LookedError, Offer, Order,
        OrderEnd, OrderId, OrderState, OrderTerms, Placement, Publication, PublishError, Reason,
        Reservation, ReservationId, ReserveError, Reserved, SlotNumber, Summary,
    };
    use crate::batch::{Batch, Write};
    use crate::client::ClientId;
    use crate::counterparty::{Counterparty, CounterpartyState, Profile};
    use crate::event::Event;

    fn client(id: &str) -> ClientId {
        ClientId::new(id.to_string())
    }

    fn counterparty(id: &str, state: CounterpartyState) -> Counterparty {
        let profile = Profile::new(format!("Counterparty {id}"), None);

        Counterparty::new(client(id), profile, datetime!(2026-01-01 8:00 UTC), state)
    }

    fn terms(text: &str, canonical: &str) -> OrderTerms {
        let content = Content::new(text.to_string(), canonical.to_string());

        OrderTerms::new(datetime!(2026-01-01 10:00 UTC), content)
    }

    fn camry_order() -> Order {
        let order_id = OrderId::new(Uuid::from_u128(1));
        let nine = datetime!(2026-01-01 9:00 UTC);
        let offers = ["jane", "joe"]
            .map(|counterparty| Offer::new(order_id, client(counterparty), nine, None))
            .to_vec();

        Order::new(
            order_id,
            client("john"),
            nine,
            terms(r#"{"want": "Camry"}"#, r#"{"want":"Camry"}"#),
            None,
            SlotNumber::new(1),
            offers,
        )
    }

    #[test]
    fn an_order_serves_one_its_owner_said_yes_to_while_that_one_is_active_and_never_outlives_it() {
        let nine_ten = datetime!(2026-01-01 9:10 UTC);
        let nine_twenty = datetime!(2026-01-01 9:20 UTC);
        let research = OrderId::new(Uuid::from_u128(2));
        let counterparties = [
            counterparty("john", CounterpartyState::Registered),
            counterparty("jane", CounterpartyState::Registered),
            counterparty("joe", CounterpartyState::Registered),
        ];
        let until = |active_until| {
            let content = Content::new(
                r#"{"want":"Tyres"}"#.to_string(),
                r#"{"want":"Tyres"}"#.to_string(),
            );

            OrderTerms::new(active_until, content)
        };

        let (served, _) = camry_order()
            .answer(&client("jane"), Answer::Yes, None, nine_ten)
            .unwrap()
            .into_parts();
        let serving = |owner: &str, terms, served: &Order| {
            Order::publish(
                None,
                research,
                client(owner),
                Placement::Serving(served.clone()),
                terms,
                &counterparties,
                nine_twenty,
            )
        };

        let (published, _) =
            serving("jane", until(datetime!(2026-01-01 9:50 UTC)), &served).unwrap().into_parts();
        let Publication::New(order) = published else {
            panic!("a first publish is new");
        };
        let alone_again = Order::publish(
            Some(order.clone()),
            research,
            client("jane"),
            Placement::OnItsOwn,
            until(datetime!(2026-01-01 9:50 UTC)),
            &counterparties,
            nine_twenty,
        );
        let (cancelled, _) = served.clone().cancel(&client("john"), nine_ten).unwrap().into_parts();

        assert_eq!(order.serves(), Some(served.id()));
        assert_eq!(
            order.offers().iter().map(|offer| offer.counterparty().as_str()).collect::<Vec<_>>(),
            ["john", "joe"]
        );
        assert_eq!(
            alone_again.err(),
            Some(PublishError::PublishedWithAnotherBody(research))
        );
        assert_eq!(
            serving("joe", until(datetime!(2026-01-01 9:50 UTC)), &served).err(),
            Some(PublishError::ServedWithoutYes {
                served: served.id(),
                owner: client("joe"),
                answer: None,
            })
        );
        assert_eq!(
            serving("john", until(datetime!(2026-01-01 9:50 UTC)), &served).err(),
            Some(PublishError::ServedWithoutYes {
                served: served.id(),
                owner: client("john"),
                answer: None,
            })
        );
        assert_eq!(
            serving("jane", until(datetime!(2026-01-01 10:30 UTC)), &served).err(),
            Some(PublishError::OutlivesServed {
                served: served.id(),
                active_until: datetime!(2026-01-01 10:30 UTC),
                served_until: datetime!(2026-01-01 10:00 UTC),
            })
        );
        assert_eq!(
            serving("jane", until(datetime!(2026-01-01 9:50 UTC)), &cancelled).err(),
            Some(PublishError::ServedNotActive {
                served: served.id(),
                state: OrderState::Cancelled,
            })
        );
    }

    #[test]
    fn publishing_offers_the_order_to_registered_counterparties_but_its_owner_and_answers_a_repeat_with_it()
     {
        let id = OrderId::new(Uuid::from_u128(1));
        let nine = datetime!(2026-01-01 9:00 UTC);
        let counterparties = [
            counterparty("jane", CounterpartyState::Registered),
            counterparty("gone", CounterpartyState::Unregistered),
            counterparty("john", CounterpartyState::Registered),
            counterparty("joe", CounterpartyState::Registered),
        ];
        let sent = terms(r#"{"want": "Camry"}"#, r#"{"want":"Camry"}"#);
        let resent = terms(r#"{ "want" : "Camry" }"#, r#"{"want":"Camry"}"#);
        let changed = terms(r#"{"want": "Civic"}"#, r#"{"want":"Civic"}"#);
        let late = OrderTerms::new(nine, Content::new("{}".to_string(), "{}".to_string()));
        let unseen = OrderId::new(Uuid::from_u128(2));

        let (published, published_batch) = Order::publish(
            None,
            id,
            client("john"),
            Placement::OnItsOwn,
            sent,
            &counterparties,
            nine,
        )
        .unwrap()
        .into_parts();
        let Publication::New(order) = published else {
            panic!("a first publish is new");
        };
        let repeat = Order::publish(
            Some(order.clone()),
            id,
            client("john"),
            Placement::OnItsOwn,
            resent,
            &counterparties,
            datetime!(2026-01-01 11:00 UTC),
        );
        let another_body = Order::publish(
            Some(order.clone()),
            id,
            client("john"),
            Placement::OnItsOwn,
            changed.clone(),
            &counterparties,
            nine,
        );
        let another_owner = Order::publish(
            Some(order.clone()),
            id,
            client("mary"),
            Placement::OnItsOwn,
            changed,
            &counterparties,
            nine,
        );
        let past = Order::publish(
            None,
            id,
            client("john"),
            Placement::OnItsOwn,
            late,
            &counterparties,
            nine,
        );
        let (unoffered, _) = Order::publish(
            None,
            unseen,
            client("john"),
            Placement::OnItsOwn,
            terms(r#"{"want": "Camry"}"#, r#"{"want":"Camry"}"#),
            &[],
            nine,
        )
        .unwrap()
        .into_parts();

        assert_eq!(order, camry_order());
        assert_eq!(
            (
                published_batch.writes().to_vec(),
                published_batch.events().to_vec()
            ),
            (
                vec![
                    Write::NewOrder(order.clone()),
                    Write::NewOffer(order.offers()[0].clone()),
                    Write::NewOffer(order.offers()[1].clone()),
                ],
                vec![Event::OrderPublished(order.clone())]
            )
        );
        assert_eq!(
            repeat.map(|outcome| outcome.into_parts()),
            Ok((Publication::Repeat(order), Batch::new()))
        );
        assert_eq!(
            another_body.err(),
            Some(PublishError::PublishedWithAnotherBody(id))
        );
        assert_eq!(
            another_owner.err(),
            Some(PublishError::PublishedByAnother {
                id,
                owner: client("john")
            })
        );
        assert_eq!(
            past.err(),
            Some(PublishError::ActiveUntilPassed {
                active_until: nine,
                now: nine
            })
        );
        let Publication::New(unoffered) = unoffered else {
            panic!("a first publish is new");
        };
        assert_eq!(
            (
                unoffered.offers().len(),
                unoffered.summary(nine),
                unoffered.state(nine)
            ),
            (0, Summary::new(&[], OrderState::Active), OrderState::Active)
        );
    }

    #[test]
    fn an_answer_is_judged_repeat_first_then_closed_then_final_then_by_its_reason() {
        let quarter_past = datetime!(2026-01-01 9:15 UTC);
        let eleven = datetime!(2026-01-01 11:00 UTC);
        let jane = client("jane");
        let order_id = OrderId::new(Uuid::from_u128(1));
        let answer = |order: Order, counterparty: &str, answer, reason: Option<&str>, now| {
            let reason = reason.map(|reason| Reason::new(reason.to_string()));
            order
                .answer(&client(counterparty), answer, reason, now)
                .map(|outcome| outcome.into_parts())
        };

        let (yes, yes_batch) =
            answer(camry_order(), "jane", Answer::Yes, None, quarter_past).unwrap();

        let repeat_after_close = answer(yes.clone(), "jane", Answer::Yes, None, eleven);
        let change_after_close = answer(yes.clone(), "jane", Answer::No, Some("Sold"), eleven);

        let change = answer(yes.clone(), "jane", Answer::No, Some("Sold"), quarter_past);
        let other_reason = answer(
            yes.clone(),
            "jane",
            Answer::Yes,
            Some("Have a few"),
            quarter_past,
        );
        let bare_no = answer(yes.clone(), "joe", Answer::No, None, quarter_past);
        let long_no = answer(
            yes.clone(),
            "joe",
            Answer::No,
            Some(&"a".repeat(2001)),
            quarter_past,
        );
        let stranger = answer(yes.clone(), "zoe", Answer::Yes, None, quarter_past);

        let answered = yes.offer(&jane).unwrap().clone();
        assert_eq!(
            answered.answered().map(|given| (given.answer(), given.at())),
            Some((Answer::Yes, quarter_past))
        );
        assert_eq!(
            (yes_batch.writes().to_vec(), yes_batch.events().to_vec()),
            (
                vec![Write::ChangedOffer(answered.clone())],
                vec![Event::OfferAnswered(answered)]
            )
        );
        assert_eq!(repeat_after_close, Ok((yes.clone(), Batch::new())));
        assert_eq!(
            [
                change_after_close,
                change,
                other_reason,
                bare_no,
                long_no,
                stranger
            ]
            .map(Result::err),
            [
                Some(AnswerError::OrderNotActive {
                    id: order_id,
                    state: OrderState::Expired
                }),
                Some(AnswerError::AnswerFinal {
                    id: order_id,
                    given: Answered::new(Answer::Yes, None, quarter_past)
                }),
                Some(AnswerError::AnswerFinal {
                    id: order_id,
                    given: Answered::new(Answer::Yes, None, quarter_past)
                }),
                Some(AnswerError::ReasonRequired),
                Some(AnswerError::ReasonLength(2001)),
                Some(AnswerError::NotInAudience {
                    id: order_id,
                    counterparty: client("zoe")
                }),
            ]
        );
    }

    #[test]
    fn a_counterparty_that_said_yes_tells_how_its_look_went_until_it_is_through_or_the_order_closes()
     {
        let quarter_past = datetime!(2026-01-01 9:15 UTC);
        let half_past = datetime!(2026-01-01 9:30 UTC);
        let eleven = datetime!(2026-01-01 11:00 UTC);
        let order_id = OrderId::new(Uuid::from_u128(1));
        let jane = client("jane");
        let looked = |order: &Order, counterparty: &str, missed: Option<&str>, now| {
            let missed = missed.map(|missed| Reason::new(missed.to_string()));
            let outcome = order.clone().mark_looked(&client(counterparty), missed, now);

            outcome.map(|outcome| outcome.into_parts())
        };

        let (yes, _) =
            camry_order().answer(&jane, Answer::Yes, None, quarter_past).unwrap().into_parts();
        let (missing, missed_batch) =
            looked(&yes, "jane", Some("Turned away"), quarter_past).unwrap();
        let (looked_through, batch) = looked(&missing, "jane", None, half_past).unwrap();

        let missed_offer = missing.offer(&jane).unwrap().clone();
        let offer = looked_through.offer(&jane).unwrap().clone();
        let turned_away = Looked::new(Some(Reason::new("Turned away".to_string())), quarter_past);
        assert_eq!(
            [missed_offer.looked(), offer.looked()],
            [Some(&turned_away), Some(&Looked::new(None, half_past))]
        );
        assert_eq!(
            [missed_batch, batch].map(|batch| (batch.writes().to_vec(), batch.events().to_vec())),
            [missed_offer, offer].map(|offer| (
                vec![Write::ChangedOffer(offer.clone())],
                vec![Event::OfferLooked(offer)]
            ))
        );
        assert_eq!(
            [
                looked(&missing, "jane", Some("Turned away again"), half_past),
                looked(&looked_through, "jane", Some("Turned away"), half_past),
                looked(&looked_through, "jane", None, eleven),
            ],
            [&missing, &looked_through, &looked_through]
                .map(|unchanged| Ok((unchanged.clone(), Batch::new())))
        );
        assert_eq!(
            [
                looked(&yes, "zoe", None, half_past),
                looked(&yes, "jane", None, eleven),
                looked(&missing, "jane", None, eleven),
                looked(&yes, "joe", None, half_past),
                looked(&yes, "jane", Some(""), half_past),
            ]
            .map(Result::err),
            [
                Some(LookedError::NotInAudience {
                    id: order_id,
                    counterparty: client("zoe")
                }),
                Some(LookedError::OrderNotActive {
                    id: order_id,
                    state: OrderState::Expired
                }),
                Some(LookedError::OrderNotActive {
                    id: order_id,
                    state: OrderState::Expired
                }),
                Some(LookedError::NeedsYes {
                    id: order_id,
                    answer: None
                }),
                Some(LookedError::MissedLength(0)),
            ]
        );
    }

    #[test]
    fn only_its_owner_cancels_an_order_and_only_while_it_is_active() {
        let quarter_past = datetime!(2026-01-01 9:15 UTC);
        let eleven = datetime!(2026-01-01 11:00 UTC);
        let order_id = OrderId::new(Uuid::from_u128(1));
        let john = client("john");

        let (cancelled, cancelled_batch) =
            camry_order().cancel(&john, quarter_past).unwrap().into_parts();
        let cancelled_again = cancelled.clone().cancel(&john, eleven);
        let by_another = camry_order().cancel(&client("mary"), quarter_past);
        let after_expiry = camry_order().cancel(&john, eleven);

        assert_eq!(
            cancelled.end(),
            Some(OrderEnd::Cancelled { at: quarter_past })
        );
        assert_eq!(cancelled.ended_at(eleven), Some(quarter_past));
        assert_eq!(
            (
                cancelled_batch.writes().to_vec(),
                cancelled_batch.events().to_vec()
            ),
            (
                vec![
                    Write::ChangedOrder(cancelled.clone()),
                    Write::OpenSlotsExpired {
                        order_id,
                        at: quarter_past
                    }
                ],
                vec![Event::OrderEnded(cancelled.clone())]
            )
        );
        assert_eq!(
            cancelled_again.map(|outcome| outcome.into_parts()),
            Ok((cancelled, Batch::new()))
        );
        assert_eq!(
            [by_another.err(), after_expiry.err()],
            [
                Some(CancelError::NotOwner {
                    id: order_id,
                    owner: john
                }),
                Some(CancelError::OrderNotActive {
                    id: order_id,
                    state: OrderState::Expired
                }),
            ]
        );
    }

    #[derive(Clone, Copy, Debug)]
    enum Step {
        Answer(&'static str, Answer, Option<&'static str>),
        Offer(&'static str),
        Looked(&'static str, Option<&'static str>),
        Cancel(&'static str),
        Expire,
        Clock(OffsetDateTime),
    }

    #[test]
    fn every_run_of_answers_cancels_clock_steps_and_expiries_keeps_the_order_rules() {
        let steps = [
            Step::Answer("jane", Answer::Yes, None),
            Step::Answer("jane", Answer::No, Some("Sold")),
            Step::Answer("joe", Answer::No, None),
            Step::Answer("zoe", Answer::Yes, None),
            Step::Offer("zoe"),
            Step::Looked("jane", None),
            Step::Looked("jane", Some("Turned away")),
            Step::Cancel("john"),
            Step::Cancel("mary"),
            Step::Expire,
            Step::Clock(datetime!(2026-01-01 9:30 UTC)),
            Step::Clock(datetime!(2026-01-01 11:00 UTC)),
        ];
        let take = |order: Order, now: OffsetDateTime, step: Step| {
            let before = order.clone();
            let outcome = match step {
                Step::Answer(counterparty, answer, reason) => {
                    let reason = reason.map(|reason| Reason::new(reason.to_string()));
                    order.answer(&client(counterparty), answer, reason, now).ok()
                }
                Step::Offer(counterparty) => Some(order.offer_to(&client(counterparty), now)),
                Step::Looked(counterparty, missed) => {
                    let missed = missed.map(|missed| Reason::new(missed.to_string()));
                    order.mark_looked(&client(counterparty), missed, now).ok()
                }
                Step::Cancel(by) => order.cancel(&client(by), now).ok(),
                Step::Expire => Some(order.expire(now)),
                Step::Clock(later_or_earlier) => return (order, later_or_earlier),
            };
            let (after, batch) = match outcome {
                Some(outcome) => outcome.into_parts(),
                None => (before.clone(), Batch::new()),
            };

            for offer in before.offers().iter().filter(|offer| offer.answered().is_some()) {
                let kept = after.offer(offer.counterparty()).and_then(Offer::answered);
                assert_eq!(kept, offer.answered(), "{step:?} changed a given answer");
            }

            for offer in after.offers().iter().filter(|offer| offer.looked().is_some()) {
                let answer = offer.answered().map(Answered::answer);
                assert_eq!(answer, Some(Answer::Yes), "{step:?} looked without a yes");
            }

            if before.end().is_some() {
                assert_eq!(
                    after.end(),
                    before.end(),
                    "{step:?} changed how the order ended"
                );
            }

            let closed = before.state(now) != OrderState::Active;
            let writes_its_end = matches!(step, Step::Expire) && before.end().is_none();
            if closed && !writes_its_end {
                assert_eq!(batch, Batch::new(), "{step:?} changed a closed order");
            }

            if after.end().is_some() {
                let clock_stepped_back = datetime!(2026-01-01 8:00 UTC);
                assert_ne!(after.state(clock_stepped_back), OrderState::Active);
            }

            assert!(
                batch.events().len() <= 1,
                "{step:?} wrote {} events",
                batch.events().len()
            );
            (after, now)
        };

        let mut runs = vec![(camry_order(), datetime!(2026-01-01 9:00 UTC))];
        for _ in 0..4 {
            runs = runs
                .into_iter()
                .flat_map(|(order, now)| steps.map(|step| take(order.clone(), now, step)))
                .collect();
        }

        let eleven = datetime!(2026-01-01 11:00 UTC);
        let unended = runs
            .into_iter()
            .filter(|(order, _)| order.clone().expire(eleven).value().end().is_none())
            .count();
        assert_eq!(unended, 0);
    }

    #[test]
    fn a_reservation_is_judged_by_its_id_first_then_by_the_order_and_the_counterparties_yes() {
        let quarter_past = datetime!(2026-01-01 9:15 UTC);
        let eleven = datetime!(2026-01-01 11:00 UTC);
        let order_id = OrderId::new(Uuid::from_u128(1));
        let elsewhere = OrderId::new(Uuid::from_u128(2));
        let first_id = ReservationId::new(Uuid::from_u128(10));
        let second_id = ReservationId::new(Uuid::from_u128(11));
        let jane = client("jane");
        let reserve = |existing: Option<Reservation>,
                       order: Option<Order>,
                       counterparty: &str,
                       count,
                       now| {
            Reservation::reserve(
                existing,
                order,
                second_id,
                order_id,
                &client(counterparty),
                count,
                now,
            )
            .map(|outcome| outcome.into_parts())
        };

        let (jane_said_yes, _) =
            camry_order().answer(&jane, Answer::Yes, None, quarter_past).unwrap().into_parts();
        let (first, first_batch) = Reservation::reserve(
            None,
            Some(jane_said_yes),
            first_id,
            order_id,
            &jane,
            2,
            quarter_past,
        )
        .unwrap()
        .into_parts();
        let Write::ChangedOrder(after_first) = first_batch.writes()[0].clone() else {
            panic!("a reservation changes its order first");
        };
        let (second, _) =
            reserve(None, Some(after_first.clone()), "jane", 1, quarter_past).unwrap();

        let Reserved::New(first) = first else {
            panic!("a first reservation is new");
        };
        assert_eq!(first.numbers(), [SlotNumber::new(1), SlotNumber::new(2)]);
        assert_eq!(
            first_batch.writes()[1..].to_vec(),
            [Write::NewReservation(first.clone())]
        );
        assert_eq!(first_batch.events(), [Event::SlotsReserved(first.clone())]);
        assert_eq!(
            (
                after_first.next_slot(),
                after_first.summary(quarter_past).slots_open()
            ),
            (SlotNumber::new(3), 2)
        );
        let Reserved::New(second) = second else {
            panic!("another reservation is new");
        };
        assert_eq!(second.numbers(), [SlotNumber::new(3)]);

        let repeat = |order_id, counterparty: &str, count| {
            Reservation::reserve(
                Some(first.clone()),
                None,
                first_id,
                order_id,
                &client(counterparty),
                count,
                eleven,
            )
            .map(|outcome| outcome.into_parts())
        };
        assert_eq!(
            repeat(order_id, "jane", 2),
            Ok((Reserved::Repeat(first.clone()), Batch::new()))
        );
        assert_eq!(
            [
                repeat(elsewhere, "jane", 2),
                repeat(order_id, "joe", 2),
                repeat(order_id, "jane", 3),
            ]
            .map(Result::err),
            [
                Some(ReserveError::OnAnotherOrder {
                    id: first_id,
                    order_id
                }),
                Some(ReserveError::ByAnother {
                    id: first_id,
                    counterparty: jane.clone()
                }),
                Some(ReserveError::AnotherCount {
                    id: first_id,
                    count: 2
                }),
            ]
        );

        let (joe_said_no, _) = after_first
            .clone()
            .answer(
                &client("joe"),
                Answer::No,
                Some(Reason::new("Sold".to_string())),
                quarter_past,
            )
            .unwrap()
            .into_parts();
        assert_eq!(
            [
                reserve(None, None, "jane", 1, quarter_past),
                reserve(None, Some(after_first.clone()), "zoe", 1, quarter_past),
                reserve(None, Some(after_first.clone()), "jane", 1, eleven),
                reserve(None, Some(after_first.clone()), "joe", 1, quarter_past),
                reserve(None, Some(joe_said_no), "joe", 1, quarter_past),
                reserve(None, Some(after_first.clone()), "jane", 0, quarter_past),
                reserve(None, Some(after_first), "jane", 1001, quarter_past),
            ]
            .map(Result::err),
            [
                Some(ReserveError::UnknownOrder(order_id)),
                Some(ReserveError::NotInAudience {
                    id: order_id,
                    counterparty: client("zoe")
                }),
                Some(ReserveError::OrderNotActive {
                    id: order_id,
                    state: OrderState::Expired
                }),
                Some(ReserveError::NeedsYes {
                    id: order_id,
                    answer: None
                }),
                Some(ReserveError::NeedsYes {
                    id: order_id,
                    answer: Some(Answer::No)
                }),
                Some(ReserveError::Count(0)),
                Some(ReserveError::Count(1001)),
            ]
        );
    }
}
