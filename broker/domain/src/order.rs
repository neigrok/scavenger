use std::ops::RangeInclusive;

use time::OffsetDateTime;
use uuid::Uuid;

use crate::batch::{Batch, Outcome, Write};
use crate::client::ClientId;
use crate::event::Event;
use crate::finder::{Finder, FinderState};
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

// a finder has looked through all its place has, or keeps missing some of it and says what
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
    finder: ClientId,
    offered_at: OffsetDateTime,
    answered: Option<Answered>,
    looked: Option<Looked>,
    findings: u32,
    slots_open: u32,
}

impl Offer {
    pub fn new(
        order_id: OrderId,
        finder: ClientId,
        offered_at: OffsetDateTime,
        answered: Option<Answered>,
    ) -> Self {
        Self {
            order_id,
            finder,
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

    pub fn finder(&self) -> &ClientId {
        &self.finder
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    id: OrderId,
    seeker: ClientId,
    series: Option<ScheduleId>,
    published_at: OffsetDateTime,
    terms: OrderTerms,
    end: Option<OrderEnd>,
    next_slot: SlotNumber,
    offers: Vec<Offer>,
}

impl Order {
    pub fn new(
        id: OrderId,
        seeker: ClientId,
        published_at: OffsetDateTime,
        terms: OrderTerms,
        end: Option<OrderEnd>,
        next_slot: SlotNumber,
        offers: Vec<Offer>,
    ) -> Self {
        Self {
            id,
            seeker,
            series: None,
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

    pub fn id(&self) -> OrderId {
        self.id
    }

    pub fn seeker(&self) -> &ClientId {
        &self.seeker
    }

    pub fn series(&self) -> Option<ScheduleId> {
        self.series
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

    pub fn offer(&self, finder: &ClientId) -> Option<&Offer> {
        self.offers.iter().find(|offer| &offer.finder == finder)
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
        seeker: ClientId,
        series: Option<ScheduleId>,
        terms: OrderTerms,
        finders: &[Finder],
        now: OffsetDateTime,
    ) -> Result<Outcome<Publication>, PublishError> {
        if let Some(order) = existing {
            if order.seeker != seeker {
                return Err(PublishError::PublishedByAnother {
                    id,
                    seeker: order.seeker,
                });
            }

            if !order.terms.same_as(&terms) {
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

        let offers = finders
            .iter()
            .filter(|finder| finder.state() == FinderState::Registered)
            .map(|finder| Offer::new(id, finder.id().clone(), now, None))
            .collect();
        let order = Order::new(id, seeker, now, terms, None, SlotNumber::new(1), offers)
            .with_series(series);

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
        finder: &ClientId,
        answer: Answer,
        reason: Option<Reason>,
        now: OffsetDateTime,
    ) -> Result<Outcome<Order>, AnswerError> {
        let Some(offer) = self.offer(finder) else {
            return Err(AnswerError::NotInAudience {
                id: self.id,
                finder: finder.clone(),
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
        finder: &ClientId,
        missed: Option<Reason>,
        now: OffsetDateTime,
    ) -> Result<Outcome<Order>, LookedError> {
        let Some(offer) = self.offer(finder) else {
            return Err(LookedError::NotInAudience {
                id: self.id,
                finder: finder.clone(),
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
        if &self.seeker != by {
            return Err(CancelError::NotOwner {
                id: self.id,
                seeker: self.seeker,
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

    pub fn offer_to(self, finder: &ClientId, now: OffsetDateTime) -> Outcome<Order> {
        if self.state(now) != OrderState::Active || self.offer(finder).is_some() {
            return Outcome::new(self, Batch::new());
        }

        let offer = Offer::new(self.id, finder.clone(), now, None);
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
                if offer.finder == changed.finder {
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
    finder: ClientId,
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
        finder: ClientId,
        first: SlotNumber,
        count: u32,
        reserved_at: OffsetDateTime,
    ) -> Self {
        Self {
            id,
            order_id,
            finder,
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

    pub fn finder(&self) -> &ClientId {
        &self.finder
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
        finder: &ClientId,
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

            if &existing.finder != finder {
                return Err(ReserveError::ByAnother {
                    id,
                    finder: existing.finder,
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

        let Some(offer) = order.offer(finder) else {
            return Err(ReserveError::NotInAudience {
                id: order_id,
                finder: finder.clone(),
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

        let reservation =
            Reservation::new(id, order_id, finder.clone(), order.next_slot, count, now);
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
    #[error("order {} was published by {}", .id.value(), .seeker.as_str())]
    PublishedByAnother { id: OrderId, seeker: ClientId },
    #[error("order {} was published with another body", .0.value())]
    PublishedWithAnotherBody(OrderId),
    #[error("active_until {active_until} has passed: it is {now} now")]
    ActiveUntilPassed {
        active_until: OffsetDateTime,
        now: OffsetDateTime,
    },
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum AnswerError {
    #[error("order {} isn't offered to {}", .id.value(), .finder.as_str())]
    NotInAudience { id: OrderId, finder: ClientId },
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
    #[error("order {} isn't offered to {}", .id.value(), .finder.as_str())]
    NotInAudience { id: OrderId, finder: ClientId },
    #[error("order {} is {}, and nobody looks for it any more", .id.value(), .state.name())]
    OrderNotActive { id: OrderId, state: OrderState },
    #[error("order {} has no yes from this finder, and only a yes looks", .id.value())]
    NeedsYes { id: OrderId, answer: Option<Answer> },
    #[error("missed must be 1 to 2000 bytes long, not {0}")]
    MissedLength(usize),
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CancelError {
    #[error("order {} belongs to {}", .id.value(), .seeker.as_str())]
    NotOwner { id: OrderId, seeker: ClientId },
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
    #[error("reservation {} was made by {}", .id.value(), .finder.as_str())]
    ByAnother { id: ReservationId, finder: ClientId },
    #[error("reservation {} holds {count} slots", .id.value())]
    AnotherCount { id: ReservationId, count: u32 },
    #[error("no order {}", .0.value())]
    UnknownOrder(OrderId),
    #[error("order {} isn't offered to {}", .id.value(), .finder.as_str())]
    NotInAudience { id: OrderId, finder: ClientId },
    #[error("order {} is {} and takes no reservations", .id.value(), .state.name())]
    OrderNotActive { id: OrderId, state: OrderState },
    #[error("order {} has no yes from this finder, and only a yes reserves slots", .id.value())]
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
        OrderEnd, OrderId, OrderState, OrderTerms, Publication, PublishError, Reason, Reservation,
        ReservationId, ReserveError, Reserved, SlotNumber, Summary,
    };
    use crate::batch::{Batch, Write};
    use crate::client::ClientId;
    use crate::event::Event;
    use crate::finder::{Finder, FinderState, Profile};

    fn client(id: &str) -> ClientId {
        ClientId::new(id.to_string())
    }

    fn finder(id: &str, state: FinderState) -> Finder {
        let profile = Profile::new(format!("Finder {id}"), None);

        Finder::new(client(id), profile, datetime!(2026-01-01 8:00 UTC), state)
    }

    fn terms(text: &str, canonical: &str) -> OrderTerms {
        let content = Content::new(text.to_string(), canonical.to_string());

        OrderTerms::new(datetime!(2026-01-01 10:00 UTC), content)
    }

    fn camry_order() -> Order {
        let order_id = OrderId::new(Uuid::from_u128(1));
        let nine = datetime!(2026-01-01 9:00 UTC);
        let offers = ["jane-finder", "joe-finder"]
            .map(|finder| Offer::new(order_id, client(finder), nine, None))
            .to_vec();

        Order::new(
            order_id,
            client("john-seeker"),
            nine,
            terms(r#"{"want": "Camry"}"#, r#"{"want":"Camry"}"#),
            None,
            SlotNumber::new(1),
            offers,
        )
    }

    #[test]
    fn publishing_offers_the_order_to_registered_finders_and_answers_a_repeat_with_it() {
        let id = OrderId::new(Uuid::from_u128(1));
        let nine = datetime!(2026-01-01 9:00 UTC);
        let finders = [
            finder("jane-finder", FinderState::Registered),
            finder("gone-finder", FinderState::Unregistered),
            finder("joe-finder", FinderState::Registered),
        ];
        let sent = terms(r#"{"want": "Camry"}"#, r#"{"want":"Camry"}"#);
        let resent = terms(r#"{ "want" : "Camry" }"#, r#"{"want":"Camry"}"#);
        let changed = terms(r#"{"want": "Civic"}"#, r#"{"want":"Civic"}"#);
        let late = OrderTerms::new(nine, Content::new("{}".to_string(), "{}".to_string()));
        let unseen = OrderId::new(Uuid::from_u128(2));

        let (published, published_batch) =
            Order::publish(None, id, client("john-seeker"), None, sent, &finders, nine)
                .unwrap()
                .into_parts();
        let Publication::New(order) = published else {
            panic!("a first publish is new");
        };
        let repeat = Order::publish(
            Some(order.clone()),
            id,
            client("john-seeker"),
            None,
            resent,
            &finders,
            datetime!(2026-01-01 11:00 UTC),
        );
        let another_body = Order::publish(
            Some(order.clone()),
            id,
            client("john-seeker"),
            None,
            changed.clone(),
            &finders,
            nine,
        );
        let another_seeker = Order::publish(
            Some(order.clone()),
            id,
            client("mary-seeker"),
            None,
            changed,
            &finders,
            nine,
        );
        let past = Order::publish(None, id, client("john-seeker"), None, late, &finders, nine);
        let (unoffered, _) = Order::publish(
            None,
            unseen,
            client("john-seeker"),
            None,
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
            another_seeker.err(),
            Some(PublishError::PublishedByAnother {
                id,
                seeker: client("john-seeker")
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
        let jane = client("jane-finder");
        let order_id = OrderId::new(Uuid::from_u128(1));
        let answer = |order: Order, finder: &str, answer, reason: Option<&str>, now| {
            let reason = reason.map(|reason| Reason::new(reason.to_string()));
            order.answer(&client(finder), answer, reason, now).map(|outcome| outcome.into_parts())
        };

        let (yes, yes_batch) = answer(
            camry_order(),
            "jane-finder",
            Answer::Yes,
            None,
            quarter_past,
        )
        .unwrap();

        let repeat_after_close = answer(yes.clone(), "jane-finder", Answer::Yes, None, eleven);
        let change_after_close =
            answer(yes.clone(), "jane-finder", Answer::No, Some("Sold"), eleven);

        let change = answer(
            yes.clone(),
            "jane-finder",
            Answer::No,
            Some("Sold"),
            quarter_past,
        );
        let other_reason = answer(
            yes.clone(),
            "jane-finder",
            Answer::Yes,
            Some("Have a few"),
            quarter_past,
        );
        let bare_no = answer(yes.clone(), "joe-finder", Answer::No, None, quarter_past);
        let long_no = answer(
            yes.clone(),
            "joe-finder",
            Answer::No,
            Some(&"a".repeat(2001)),
            quarter_past,
        );
        let stranger = answer(yes.clone(), "zoe-finder", Answer::Yes, None, quarter_past);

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
                    finder: client("zoe-finder")
                }),
            ]
        );
    }

    #[test]
    fn a_finder_that_said_yes_tells_how_its_look_went_until_it_is_through_or_the_order_closes() {
        let quarter_past = datetime!(2026-01-01 9:15 UTC);
        let half_past = datetime!(2026-01-01 9:30 UTC);
        let eleven = datetime!(2026-01-01 11:00 UTC);
        let order_id = OrderId::new(Uuid::from_u128(1));
        let jane = client("jane-finder");
        let looked = |order: &Order, finder: &str, missed: Option<&str>, now| {
            let missed = missed.map(|missed| Reason::new(missed.to_string()));
            let outcome = order.clone().mark_looked(&client(finder), missed, now);

            outcome.map(|outcome| outcome.into_parts())
        };

        let (yes, _) =
            camry_order().answer(&jane, Answer::Yes, None, quarter_past).unwrap().into_parts();
        let (missing, missed_batch) =
            looked(&yes, "jane-finder", Some("Turned away"), quarter_past).unwrap();
        let (looked_through, batch) = looked(&missing, "jane-finder", None, half_past).unwrap();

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
                looked(
                    &missing,
                    "jane-finder",
                    Some("Turned away again"),
                    half_past
                ),
                looked(
                    &looked_through,
                    "jane-finder",
                    Some("Turned away"),
                    half_past
                ),
                looked(&looked_through, "jane-finder", None, eleven),
            ],
            [&missing, &looked_through, &looked_through]
                .map(|unchanged| Ok((unchanged.clone(), Batch::new())))
        );
        assert_eq!(
            [
                looked(&yes, "zoe-finder", None, half_past),
                looked(&yes, "jane-finder", None, eleven),
                looked(&missing, "jane-finder", None, eleven),
                looked(&yes, "joe-finder", None, half_past),
                looked(&yes, "jane-finder", Some(""), half_past),
            ]
            .map(Result::err),
            [
                Some(LookedError::NotInAudience {
                    id: order_id,
                    finder: client("zoe-finder")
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
    fn only_its_seeker_cancels_an_order_and_only_while_it_is_active() {
        let quarter_past = datetime!(2026-01-01 9:15 UTC);
        let eleven = datetime!(2026-01-01 11:00 UTC);
        let order_id = OrderId::new(Uuid::from_u128(1));
        let john = client("john-seeker");

        let (cancelled, cancelled_batch) =
            camry_order().cancel(&john, quarter_past).unwrap().into_parts();
        let cancelled_again = cancelled.clone().cancel(&john, eleven);
        let by_another = camry_order().cancel(&client("mary-seeker"), quarter_past);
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
                    seeker: john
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
            Step::Answer("jane-finder", Answer::Yes, None),
            Step::Answer("jane-finder", Answer::No, Some("Sold")),
            Step::Answer("joe-finder", Answer::No, None),
            Step::Answer("zoe-finder", Answer::Yes, None),
            Step::Offer("zoe-finder"),
            Step::Looked("jane-finder", None),
            Step::Looked("jane-finder", Some("Turned away")),
            Step::Cancel("john-seeker"),
            Step::Cancel("mary-seeker"),
            Step::Expire,
            Step::Clock(datetime!(2026-01-01 9:30 UTC)),
            Step::Clock(datetime!(2026-01-01 11:00 UTC)),
        ];
        let take = |order: Order, now: OffsetDateTime, step: Step| {
            let before = order.clone();
            let outcome = match step {
                Step::Answer(finder, answer, reason) => {
                    let reason = reason.map(|reason| Reason::new(reason.to_string()));
                    order.answer(&client(finder), answer, reason, now).ok()
                }
                Step::Offer(finder) => Some(order.offer_to(&client(finder), now)),
                Step::Looked(finder, missed) => {
                    let missed = missed.map(|missed| Reason::new(missed.to_string()));
                    order.mark_looked(&client(finder), missed, now).ok()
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
                let kept = after.offer(offer.finder()).and_then(Offer::answered);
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
    fn a_reservation_is_judged_by_its_id_first_then_by_the_order_and_the_finders_yes() {
        let quarter_past = datetime!(2026-01-01 9:15 UTC);
        let eleven = datetime!(2026-01-01 11:00 UTC);
        let order_id = OrderId::new(Uuid::from_u128(1));
        let elsewhere = OrderId::new(Uuid::from_u128(2));
        let first_id = ReservationId::new(Uuid::from_u128(10));
        let second_id = ReservationId::new(Uuid::from_u128(11));
        let jane = client("jane-finder");
        let reserve =
            |existing: Option<Reservation>, order: Option<Order>, finder: &str, count, now| {
                Reservation::reserve(
                    existing,
                    order,
                    second_id,
                    order_id,
                    &client(finder),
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
        let (second, _) = reserve(
            None,
            Some(after_first.clone()),
            "jane-finder",
            1,
            quarter_past,
        )
        .unwrap();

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

        let repeat = |order_id, finder: &str, count| {
            Reservation::reserve(
                Some(first.clone()),
                None,
                first_id,
                order_id,
                &client(finder),
                count,
                eleven,
            )
            .map(|outcome| outcome.into_parts())
        };
        assert_eq!(
            repeat(order_id, "jane-finder", 2),
            Ok((Reserved::Repeat(first.clone()), Batch::new()))
        );
        assert_eq!(
            [
                repeat(elsewhere, "jane-finder", 2),
                repeat(order_id, "joe-finder", 2),
                repeat(order_id, "jane-finder", 3),
            ]
            .map(Result::err),
            [
                Some(ReserveError::OnAnotherOrder {
                    id: first_id,
                    order_id
                }),
                Some(ReserveError::ByAnother {
                    id: first_id,
                    finder: jane.clone()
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
                &client("joe-finder"),
                Answer::No,
                Some(Reason::new("Sold".to_string())),
                quarter_past,
            )
            .unwrap()
            .into_parts();
        assert_eq!(
            [
                reserve(None, None, "jane-finder", 1, quarter_past),
                reserve(
                    None,
                    Some(after_first.clone()),
                    "zoe-finder",
                    1,
                    quarter_past
                ),
                reserve(None, Some(after_first.clone()), "jane-finder", 1, eleven),
                reserve(
                    None,
                    Some(after_first.clone()),
                    "joe-finder",
                    1,
                    quarter_past
                ),
                reserve(None, Some(joe_said_no), "joe-finder", 1, quarter_past),
                reserve(
                    None,
                    Some(after_first.clone()),
                    "jane-finder",
                    0,
                    quarter_past
                ),
                reserve(None, Some(after_first), "jane-finder", 1001, quarter_past),
            ]
            .map(Result::err),
            [
                Some(ReserveError::UnknownOrder(order_id)),
                Some(ReserveError::NotInAudience {
                    id: order_id,
                    finder: client("zoe-finder")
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
