use time::OffsetDateTime;

use crate::broker::ids::{ClientId, OrderId, ScheduleId, Seq};

#[derive(Clone, Debug)]
pub struct Order {
    id: OrderId,
    seeker: ClientId,
    series: Option<ScheduleId>,
    published_at: OffsetDateTime,
    active_until: OffsetDateTime,
    content: Content,
    end: Option<OrderEnd>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderEnd {
    Expired { at: OffsetDateTime },
    Cancelled { at: OffsetDateTime },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderState {
    Active,
    Expired,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Content(String);

impl Order {
    pub fn new(
        id: OrderId,
        seeker: ClientId,
        series: Option<ScheduleId>,
        published_at: OffsetDateTime,
        active_until: OffsetDateTime,
        content: Content,
        end: Option<OrderEnd>,
    ) -> Self {
        Self {
            id,
            seeker,
            series,
            published_at,
            active_until,
            content,
            end,
        }
    }

    pub fn id(&self) -> OrderId {
        self.id
    }

    pub fn seeker(&self) -> &ClientId {
        &self.seeker
    }

    pub fn published_at(&self) -> OffsetDateTime {
        self.published_at
    }

    pub fn active_until(&self) -> OffsetDateTime {
        self.active_until
    }

    pub fn content(&self) -> &Content {
        &self.content
    }

    pub fn series(&self) -> Option<ScheduleId> {
        self.series
    }

    pub fn end(&self) -> Option<OrderEnd> {
        self.end
    }

    pub fn state(&self) -> OrderState {
        match self.end {
            None => OrderState::Active,
            Some(OrderEnd::Expired { .. }) => OrderState::Expired,
            Some(OrderEnd::Cancelled { .. }) => OrderState::Cancelled,
        }
    }
}

impl OrderEnd {
    pub fn new(state: OrderState, at: OffsetDateTime) -> Option<OrderEnd> {
        match state {
            OrderState::Active => None,
            OrderState::Expired => Some(OrderEnd::Expired { at }),
            OrderState::Cancelled => Some(OrderEnd::Cancelled { at }),
        }
    }

    pub fn at(self) -> OffsetDateTime {
        match self {
            OrderEnd::Expired { at } | OrderEnd::Cancelled { at } => at,
        }
    }
}

impl OrderState {
    pub fn all() -> [OrderState; 3] {
        [
            OrderState::Active,
            OrderState::Expired,
            OrderState::Cancelled,
        ]
    }

    pub fn parsed(name: &str) -> Option<OrderState> {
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

impl Content {
    pub fn new(text: String) -> Self {
        Self(text)
    }

    pub fn text(&self) -> &str {
        &self.0
    }

    pub fn glimpse(&self, chars: usize) -> String {
        let mut glimpse: String = self.0.chars().take(chars).collect();
        if self.0.chars().nth(chars).is_some() {
            glimpse.push('…');
        }

        glimpse
    }
}

#[derive(Clone, Debug)]
pub struct Offer {
    finder: ClientId,
    answer: Answer,
    reason: Option<String>,
    offered_at: OffsetDateTime,
    answered_at: Option<OffsetDateTime>,
    findings: u64,
    slots_open: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
    None,
}

impl Offer {
    pub fn new(
        finder: ClientId,
        answer: Answer,
        reason: Option<String>,
        offered_at: OffsetDateTime,
        answered_at: Option<OffsetDateTime>,
        findings: u64,
        slots_open: u64,
    ) -> Self {
        Self {
            finder,
            answer,
            reason,
            offered_at,
            answered_at,
            findings,
            slots_open,
        }
    }

    pub fn finder(&self) -> &ClientId {
        &self.finder
    }

    pub fn answer(&self) -> Answer {
        self.answer
    }

    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    pub fn offered_at(&self) -> OffsetDateTime {
        self.offered_at
    }

    pub fn answered_at(&self) -> Option<OffsetDateTime> {
        self.answered_at
    }

    pub fn findings(&self) -> u64 {
        self.findings
    }

    pub fn slots_open(&self) -> u64 {
        self.slots_open
    }
}

impl Answer {
    pub fn name(self) -> &'static str {
        match self {
            Answer::Yes => "yes",
            Answer::No => "no",
            Answer::None => "none",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    yes: u64,
    no: u64,
    unanswered: u64,
    findings: u64,
    slots_open: u64,
}

impl Summary {
    pub fn new(yes: u64, no: u64, unanswered: u64, findings: u64, slots_open: u64) -> Self {
        Self {
            yes,
            no,
            unanswered,
            findings,
            slots_open,
        }
    }

    pub fn yes(self) -> u64 {
        self.yes
    }

    pub fn no(self) -> u64 {
        self.no
    }

    pub fn unanswered(self) -> u64 {
        self.unanswered
    }

    pub fn findings(self) -> u64 {
        self.findings
    }

    pub fn slots_open(self) -> u64 {
        self.slots_open
    }
}

pub struct OrderRead {
    order: Order,
    offers: Vec<Offer>,
    summary: Summary,
    events_seq: Seq,
}

impl OrderRead {
    pub fn new(order: Order, offers: Vec<Offer>, summary: Summary, events_seq: Seq) -> Self {
        Self {
            order,
            offers,
            summary,
            events_seq,
        }
    }

    pub fn order(&self) -> &Order {
        &self.order
    }

    pub fn offers(&self) -> &[Offer] {
        &self.offers
    }

    pub fn summary(&self) -> Summary {
        self.summary
    }

    pub fn events_seq(&self) -> Seq {
        self.events_seq
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OrderFilter {
    state: Option<OrderState>,
    seeker: Option<ClientId>,
    series: Option<ScheduleId>,
}

impl OrderFilter {
    pub fn new(
        state: Option<OrderState>,
        seeker: Option<ClientId>,
        series: Option<ScheduleId>,
    ) -> Self {
        Self {
            state,
            seeker,
            series,
        }
    }

    pub fn by_seeker(seeker: ClientId) -> Self {
        Self {
            seeker: Some(seeker),
            ..Self::default()
        }
    }

    pub fn by_series(series: ScheduleId) -> Self {
        Self {
            series: Some(series),
            ..Self::default()
        }
    }

    pub fn state(&self) -> Option<OrderState> {
        self.state
    }

    pub fn is_empty(&self) -> bool {
        self.pairs().is_empty()
    }

    pub fn pairs(&self) -> Vec<(&'static str, String)> {
        [
            ("state", self.state.map(|state| state.name().to_string())),
            (
                "seeker",
                self.seeker.as_ref().map(|seeker| seeker.as_str().to_string()),
            ),
            (
                "series",
                self.series.map(|series| series.uuid().to_string()),
            ),
        ]
        .into_iter()
        .filter_map(|(name, value)| value.map(|value| (name, value)))
        .collect()
    }
}
