use counterparty::placing::ids::OrderId;
use counterparty::placing::orders::{Answer, Offer, OrderRead, OrderState as BrokerState};
use time::OffsetDateTime;

use crate::domain::numbers::OrderNumber;

// an order this scout placed, as the broker had it when last asked
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    number: OrderNumber,
    id: OrderId,
    content: String,
    placed_at: OffsetDateTime,
    active_until: OffsetDateTime,
    state: OrderState,
    sources: Vec<Source>,
    findings_read: u64,
    findings_posted: u64,
    checked_at: Option<OffsetDateTime>,
    version: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderState {
    // sent, and the broker's answer never came
    Unconfirmed,
    Active,
    Expired,
    Cancelled,
    // the broker has no such order: it never got it, or lost its database
    NotHeld,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    name: String,
    look: Look,
}

// how far a source is with an order
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Look {
    Asked,
    NotForThis { reason: Option<String> },
    Looking,
    Looked { at: OffsetDateTime },
    Missed { what: String, at: OffsetDateTime },
}

impl Order {
    pub fn new(
        number: OrderNumber,
        id: OrderId,
        content: String,
        placed_at: OffsetDateTime,
        active_until: OffsetDateTime,
    ) -> Self {
        Self {
            number,
            id,
            content,
            placed_at,
            active_until,
            state: OrderState::Unconfirmed,
            sources: Vec::new(),
            findings_read: 0,
            findings_posted: 0,
            checked_at: None,
            version: 0,
        }
    }

    pub fn number(&self) -> OrderNumber {
        self.number
    }

    pub fn id(&self) -> OrderId {
        self.id
    }

    pub fn content(&self) -> &str {
        &self.content
    }

    pub fn placed_at(&self) -> OffsetDateTime {
        self.placed_at
    }

    pub fn active_until(&self) -> OffsetDateTime {
        self.active_until
    }

    pub fn state(&self) -> OrderState {
        self.state
    }

    pub fn sources(&self) -> &[Source] {
        &self.sources
    }

    pub fn findings_read(&self) -> u64 {
        self.findings_read
    }

    pub fn findings_posted(&self) -> u64 {
        self.findings_posted
    }

    pub fn checked_at(&self) -> Option<OffsetDateTime> {
        self.checked_at
    }

    pub fn version(&self) -> i64 {
        self.version
    }

    // what the store holds beside what an order is placed with
    pub fn stored(
        self,
        state: OrderState,
        sources: Vec<Source>,
        findings_read: u64,
        findings_posted: u64,
        checked_at: Option<OffsetDateTime>,
        version: i64,
    ) -> Self {
        Self {
            state,
            sources,
            findings_read,
            findings_posted,
            checked_at,
            version,
            ..self
        }
    }

    pub fn checked(self, read: &OrderRead, now: OffsetDateTime) -> Self {
        let state = match read.order().state() {
            BrokerState::Active => OrderState::Active,
            BrokerState::Expired => OrderState::Expired,
            BrokerState::Cancelled => OrderState::Cancelled,
        };

        Self {
            state,
            sources: read.offers().iter().map(Source::new).collect(),
            checked_at: Some(now),
            ..self
        }
    }

    pub fn having_read(self, findings: u64, posted: u64) -> Self {
        Self {
            findings_read: self.findings_read + findings,
            findings_posted: posted,
            ..self
        }
    }

    pub fn not_held(self, now: OffsetDateTime) -> Self {
        Self {
            state: OrderState::NotHeld,
            checked_at: Some(now),
            ..self
        }
    }

    pub fn is_open(&self) -> bool {
        match self.state {
            OrderState::Unconfirmed | OrderState::Active => true,
            OrderState::Expired | OrderState::Cancelled | OrderState::NotHeld => false,
        }
    }

    pub fn is_held(&self) -> bool {
        self.state != OrderState::NotHeld
    }

    // nothing more can come of it, and all that came is here: the broker needn't be asked again
    pub fn is_settled(&self) -> bool {
        !self.is_held() || (!self.is_open() && self.findings_read >= self.findings_posted)
    }

    // every source has been through all it has, said no or said what it misses, and all they found is here
    pub fn is_in(&self) -> bool {
        let is_through = match self.state {
            OrderState::Unconfirmed => false,
            OrderState::Active => self.sources.iter().all(|source| source.look.is_through()),
            OrderState::Expired | OrderState::Cancelled => true,
            OrderState::NotHeld => return true,
        };

        is_through && self.findings_read >= self.findings_posted
    }
}

impl OrderState {
    pub fn all() -> [OrderState; 5] {
        [
            OrderState::Unconfirmed,
            OrderState::Active,
            OrderState::Expired,
            OrderState::Cancelled,
            OrderState::NotHeld,
        ]
    }

    pub fn parsed(name: &str) -> Option<OrderState> {
        Self::all().into_iter().find(|state| state.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            OrderState::Unconfirmed => "unconfirmed",
            OrderState::Active => "active",
            OrderState::Expired => "expired",
            OrderState::Cancelled => "cancelled",
            OrderState::NotHeld => "not_held",
        }
    }
}

impl Source {
    pub fn new(offer: &Offer) -> Self {
        Self {
            name: offer.counterparty().as_str().to_owned(),
            look: Look::new(offer),
        }
    }

    pub fn stored(name: String, look: Look) -> Self {
        Self { name, look }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn look(&self) -> &Look {
        &self.look
    }
}

impl Look {
    pub fn new(offer: &Offer) -> Self {
        let Some(answered) = offer.answered() else {
            return Look::Asked;
        };
        if answered.answer() == Answer::No {
            return Look::NotForThis {
                reason: answered.reason().map(str::to_owned),
            };
        }

        match offer.looked() {
            None => Look::Looking,
            Some(looked) => match looked.missed() {
                None => Look::Looked { at: looked.at() },
                Some(what) => Look::Missed {
                    what: what.to_owned(),
                    at: looked.at(),
                },
            },
        }
    }

    pub fn is_through(&self) -> bool {
        match self {
            Look::Asked | Look::Looking => false,
            Look::NotForThis { .. } | Look::Looked { .. } | Look::Missed { .. } => true,
        }
    }
}
