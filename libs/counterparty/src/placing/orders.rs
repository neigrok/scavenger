use serde_json::value::RawValue;
use time::OffsetDateTime;

use crate::placing::ids::{ClientId, OrderId, ScheduleId, Seq};

#[derive(Clone, Debug)]
pub struct Order {
    id: OrderId,
    owner: ClientId,
    series: Option<ScheduleId>,
    serves: Option<OrderId>,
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

#[derive(Clone, Debug)]
pub struct Content(Box<RawValue>);

impl Order {
    pub fn new(
        id: OrderId,
        owner: ClientId,
        series: Option<ScheduleId>,
        published_at: OffsetDateTime,
        active_until: OffsetDateTime,
        content: Content,
        end: Option<OrderEnd>,
    ) -> Self {
        Self {
            id,
            owner,
            series,
            serves: None,
            published_at,
            active_until,
            content,
            end,
        }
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

    pub fn serves(&self) -> Option<OrderId> {
        self.serves
    }

    pub fn end(&self) -> Option<OrderEnd> {
        self.end
    }

    pub fn is_published_from(&self, order: &NewOrder, owner: &ClientId) -> bool {
        self.id == order.id()
            && &self.owner == owner
            && self.serves == order.serves()
            && self.content.same_as(order.content())
    }

    pub fn is_cancellable_by(&self, client: &ClientId) -> bool {
        self.state() == OrderState::Active && &self.owner == client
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

#[derive(Debug, thiserror::Error)]
pub enum InvalidContent {
    #[error("isn't JSON: {0}")]
    NotJson(serde_json::Error),
    #[error("is a JSON {0}, not an object")]
    NotObject(&'static str),
}

impl Content {
    pub fn new(json: Box<RawValue>) -> Self {
        Self(json)
    }

    pub fn typed(text: String) -> Result<Self, InvalidContent> {
        let json = RawValue::from_string(text).map_err(InvalidContent::NotJson)?;

        match json.get().chars().next() {
            Some('{') => Ok(Self(json)),
            Some('[') => Err(InvalidContent::NotObject("array")),
            Some('"') => Err(InvalidContent::NotObject("string")),
            Some('t' | 'f') => Err(InvalidContent::NotObject("boolean")),
            Some('n') => Err(InvalidContent::NotObject("null")),
            Some('-' | '0'..='9') => Err(InvalidContent::NotObject("number")),
            Some(other) => unreachable!("JSON starts no value with {other:?}"),
            None => unreachable!("JSON has no empty value"),
        }
    }

    pub fn same_as(&self, other: &Content) -> bool {
        let this = serde_json::from_str::<serde_json::Value>(self.text());
        let that = serde_json::from_str::<serde_json::Value>(other.text());

        match (this, that) {
            (Ok(this), Ok(that)) => this == that,
            (Err(error), _) | (_, Err(error)) => unreachable!("content is JSON: {error}"),
        }
    }

    pub fn json(&self) -> &RawValue {
        &self.0
    }

    pub fn text(&self) -> &str {
        self.0.get()
    }

    pub fn glimpse(&self, chars: usize) -> String {
        let mut glimpse: String = self.text().chars().take(chars).collect();
        if self.text().chars().nth(chars).is_some() {
            glimpse.push('…');
        }

        glimpse
    }
}

pub struct NewOrder {
    id: OrderId,
    active_until: OffsetDateTime,
    content: Content,
    serves: Option<OrderId>,
}

impl NewOrder {
    pub fn new(id: OrderId, active_until: OffsetDateTime, content: Content) -> Self {
        Self {
            id,
            active_until,
            content,
            serves: None,
        }
    }

    pub fn serving(self, served: OrderId) -> Self {
        Self {
            serves: Some(served),
            ..self
        }
    }

    pub fn id(&self) -> OrderId {
        self.id
    }

    pub fn active_until(&self) -> OffsetDateTime {
        self.active_until
    }

    pub fn content(&self) -> &Content {
        &self.content
    }

    pub fn serves(&self) -> Option<OrderId> {
        self.serves
    }
}

#[derive(Clone, Debug)]
pub struct Offer {
    counterparty: ClientId,
    offered_at: OffsetDateTime,
    answered: Option<Answered>,
    looked: Option<Looked>,
    findings: u64,
    slots_open: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    answer: Answer,
    reason: Option<String>,
    at: OffsetDateTime,
}

// a counterparty has looked through all its place has for an order, or keeps missing some of it and says what
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Looked {
    missed: Option<String>,
    at: OffsetDateTime,
}

impl Looked {
    pub fn new(missed: Option<String>, at: OffsetDateTime) -> Self {
        Self { missed, at }
    }

    pub fn missed(&self) -> Option<&str> {
        self.missed.as_deref()
    }

    pub fn at(&self) -> OffsetDateTime {
        self.at
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
}

impl Offer {
    pub fn new(
        counterparty: ClientId,
        offered_at: OffsetDateTime,
        answered: Option<Answered>,
        findings: u64,
        slots_open: u64,
    ) -> Self {
        Self {
            counterparty,
            offered_at,
            answered,
            looked: None,
            findings,
            slots_open,
        }
    }

    pub fn with_looked(self, looked: Option<Looked>) -> Self {
        Self { looked, ..self }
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

    // the counterparty is through with the order: it said no, or looked for it once at least
    pub fn is_through(&self) -> bool {
        let answer = self.answered.as_ref().map(Answered::answer);

        answer == Some(Answer::No) || self.looked.is_some()
    }

    pub fn findings(&self) -> u64 {
        self.findings
    }

    pub fn slots_open(&self) -> u64 {
        self.slots_open
    }
}

impl Answered {
    pub fn new(answer: Answer, reason: Option<String>, at: OffsetDateTime) -> Self {
        Self { answer, reason, at }
    }

    pub fn answer(&self) -> Answer {
        self.answer
    }

    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    pub fn at(&self) -> OffsetDateTime {
        self.at
    }
}

impl Answer {
    pub fn name(self) -> &'static str {
        match self {
            Answer::Yes => "yes",
            Answer::No => "no",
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

// an order with its summary, and the threads of the orders serving it, in the order they were placed
#[derive(Clone, Debug)]
pub struct Thread {
    order: Order,
    summary: Summary,
    serving: Vec<Thread>,
}

impl Thread {
    pub fn new(order: Order, summary: Summary, serving: Vec<Thread>) -> Self {
        Self {
            order,
            summary,
            serving,
        }
    }

    pub fn order(&self) -> &Order {
        &self.order
    }

    pub fn summary(&self) -> Summary {
        self.summary
    }

    pub fn serving(&self) -> &[Thread] {
        &self.serving
    }

    // every order below this one, down the chain
    pub fn below(&self) -> usize {
        self.serving.iter().map(|serving| 1 + serving.below()).sum()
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

    // all that will come of it is in: every counterparty it was offered to is through with it, or it ended
    pub fn is_in(&self) -> bool {
        self.order.state() != OrderState::Active || self.offers.iter().all(Offer::is_through)
    }

    pub fn events_seq(&self) -> Seq {
        self.events_seq
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OrderFilter {
    state: Option<OrderState>,
    owner: Option<ClientId>,
    series: Option<ScheduleId>,
    serves: Option<OrderId>,
}

impl OrderFilter {
    pub fn new(
        state: Option<OrderState>,
        owner: Option<ClientId>,
        series: Option<ScheduleId>,
    ) -> Self {
        Self {
            state,
            owner,
            series,
            serves: None,
        }
    }

    pub fn by_owner(owner: ClientId) -> Self {
        Self {
            owner: Some(owner),
            ..Self::default()
        }
    }

    pub fn by_series(series: ScheduleId) -> Self {
        Self {
            series: Some(series),
            ..Self::default()
        }
    }

    pub fn serving(owner: ClientId, served: OrderId) -> Self {
        Self {
            owner: Some(owner),
            serves: Some(served),
            ..Self::default()
        }
    }

    pub fn state(&self) -> Option<OrderState> {
        self.state
    }

    pub fn is_empty(&self) -> bool {
        self.pairs().is_empty()
    }

    // whether the broker lists this order under the filter
    pub fn lists(&self, order: &Order) -> bool {
        let is_in_state = self.state.is_none_or(|state| state == order.state());
        let is_owned = self.owner.as_ref().is_none_or(|owner| owner == order.owner());
        let is_in_series = self.series.is_none_or(|series| Some(series) == order.series());
        let is_serving = self.serves.is_none_or(|served| Some(served) == order.serves());

        is_in_state && is_owned && is_in_series && is_serving
    }

    pub fn pairs(&self) -> Vec<(&'static str, String)> {
        [
            ("state", self.state.map(|state| state.name().to_string())),
            (
                "owner",
                self.owner.as_ref().map(|owner| owner.as_str().to_string()),
            ),
            (
                "series",
                self.series.map(|series| series.uuid().to_string()),
            ),
            (
                "serves",
                self.serves.map(|served| served.uuid().to_string()),
            ),
        ]
        .into_iter()
        .filter_map(|(name, value)| value.map(|value| (name, value)))
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_content_is_a_json_object_kept_as_typed() {
        let typed = [
            "{\"want\": \"Red bicycle\",  \"max\":1.50e3}",
            "[\"Red bicycle\"]",
            "\"Red bicycle\"",
            "{\"want\": ",
            "  {\"want\": \"Blue kettle\"}\n",
            "-1.5",
        ]
        .map(|text| match Content::typed(text.to_string()) {
            Ok(content) => format!("kept {}", content.text()),
            Err(error) => format!("Content {error}"),
        });

        assert_eq!(
            typed,
            [
                "kept {\"want\": \"Red bicycle\",  \"max\":1.50e3}",
                "Content is a JSON array, not an object",
                "Content is a JSON string, not an object",
                "Content isn't JSON: EOF while parsing a value at line 1 column 9",
                "kept {\"want\": \"Blue kettle\"}",
                "Content is a JSON number, not an object",
            ]
        );
    }

    #[test]
    fn content_is_the_same_as_another_that_means_the_same() {
        let content = |text: &str| Content::typed(text.to_string()).unwrap();
        let red_bicycle = content(r#"{"want": "Red bicycle", "max": 1500}"#);

        let compared = [
            red_bicycle.same_as(&content(r#"{"max":1500,"want":"Red bicycle"}"#)),
            red_bicycle.same_as(&content(r#"{"want": "Blue kettle", "max": 1500}"#)),
        ];

        assert_eq!(compared, [true, false]);
    }
}
