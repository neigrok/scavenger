use broker_actions::store::AsOf;
use broker_domain::client::ClientId;
use broker_domain::event::Seq;
use broker_domain::order::{
    Answer, Answered, Looked, Offer, Order, OrderId, OrderState, OrderTerms, Reason, Summary,
};
use broker_domain::thread::Thread;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::api_error::{ApiError, ErrorCode};
use crate::content::{content_out, read_content};
use crate::wire::{ClientIdIn, IdIn, TextIn, parsed_time, wire_time};

pub fn parsed_order_id(text: &str) -> Option<OrderId> {
    Uuid::parse_str(text).ok().map(OrderId::new)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrderIn {
    id: String,
    active_until: String,
    content: Box<RawValue>,
    #[serde(default)]
    serves: Option<String>,
    #[serde(default, rename = "owner")]
    _owner: Option<IgnoredAny>,
    #[serde(default, rename = "published_at")]
    _published_at: Option<IgnoredAny>,
    #[serde(default, rename = "series")]
    _series: Option<IgnoredAny>,
    #[serde(default, rename = "state")]
    _state: Option<IgnoredAny>,
    #[serde(default, rename = "ended_at")]
    _ended_at: Option<IgnoredAny>,
}

impl OrderIn {
    pub fn id(&self) -> Result<OrderId, ApiError> {
        let Some(id) = parsed_order_id(&self.id) else {
            return Err(ApiError::new(
                ErrorCode::Invalid,
                format!("id must be a UUID, not {:?}", self.id),
            ));
        };

        Ok(id)
    }

    pub fn terms(&self) -> Result<OrderTerms, ApiError> {
        let Some(active_until) = parsed_time(&self.active_until) else {
            return Err(ApiError::new(
                ErrorCode::Invalid,
                format!(
                    "active_until must be an RFC 3339 time, like 2026-12-11T18:00:00Z, not {:?}",
                    self.active_until
                ),
            ));
        };
        let content = read_content("content", &self.content)?;

        Ok(OrderTerms::new(active_until, content))
    }

    pub fn serves(&self) -> Result<Option<OrderId>, ApiError> {
        let Some(serves) = &self.serves else {
            return Ok(None);
        };

        let Some(served) = parsed_order_id(serves) else {
            return Err(ApiError::new(
                ErrorCode::Invalid,
                format!("serves must be an order's UUID, not {serves:?}"),
            ));
        };

        Ok(Some(served))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OrderStateIn {
    Active,
    Expired,
    Cancelled,
}

impl From<OrderStateIn> for OrderState {
    fn from(state: OrderStateIn) -> Self {
        match state {
            OrderStateIn::Active => OrderState::Active,
            OrderStateIn::Expired => OrderState::Expired,
            OrderStateIn::Cancelled => OrderState::Cancelled,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrdersQueryIn {
    pub state: Option<OrderStateIn>,
    pub owner: Option<ClientIdIn>,
    pub series: Option<IdIn>,
    pub serves: Option<IdIn>,
    pub offset: Option<u64>,
    pub limit: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThreadsQueryIn {
    pub state: Option<OrderStateIn>,
    pub offset: Option<u64>,
    pub limit: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum YesNoIn {
    Yes,
    No,
}

impl From<YesNoIn> for Answer {
    fn from(answer: YesNoIn) -> Self {
        match answer {
            YesNoIn::Yes => Answer::Yes,
            YesNoIn::No => Answer::No,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerIn {
    pub answer: YesNoIn,
    #[serde(default)]
    pub reason: Option<TextIn>,
    #[serde(default, rename = "counterparty")]
    _counterparty: Option<IgnoredAny>,
    #[serde(default, rename = "answered_at")]
    _answered_at: Option<IgnoredAny>,
}

impl AnswerIn {
    pub fn reason(&self) -> Option<Reason> {
        self.reason.clone().map(|reason| Reason::new(reason.into_string()))
    }
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LookedIn {
    #[serde(default)]
    pub missed: Option<TextIn>,
}

#[derive(Serialize)]
pub struct OrderOut {
    id: String,
    owner: String,
    published_at: String,
    active_until: String,
    content: Box<RawValue>,
    series: Option<String>,
    serves: Option<String>,
    state: &'static str,
    ended_at: Option<String>,
}

impl OrderOut {
    pub fn new(order: &Order, at: OffsetDateTime) -> Self {
        Self {
            id: order.id().value().to_string(),
            owner: order.owner().as_str().to_string(),
            published_at: wire_time(order.published_at()),
            active_until: wire_time(order.terms().active_until()),
            content: content_out(order.terms().content()),
            series: order.series().map(|series| series.value().to_string()),
            serves: order.serves().map(|served| served.value().to_string()),
            state: order.state(at).name(),
            ended_at: order.ended_at(at).map(wire_time),
        }
    }
}

#[derive(Serialize)]
pub struct OfferOut {
    order_id: String,
    counterparty: String,
    answer: &'static str,
    reason: Option<String>,
    offered_at: String,
    answered_at: Option<String>,
    looked_at: Option<String>,
    missed: Option<String>,
    findings: u32,
    slots_open: u32,
}

impl OfferOut {
    pub fn new(offer: &Offer, order_state: OrderState) -> Self {
        let answered = offer.answered();
        let looked = offer.looked();

        Self {
            order_id: offer.order_id().value().to_string(),
            counterparty: offer.counterparty().as_str().to_string(),
            answer: answered.map_or("none", |answered| answered.answer().name()),
            reason: answered.and_then(Answered::reason).map(|reason| reason.as_str().to_string()),
            offered_at: wire_time(offer.offered_at()),
            answered_at: answered.map(|answered| wire_time(answered.at())),
            looked_at: looked.map(|looked| wire_time(looked.at())),
            missed: looked.and_then(Looked::missed).map(|missed| missed.as_str().to_string()),
            findings: offer.findings(),
            slots_open: offer.slots_open(order_state),
        }
    }
}

#[derive(Serialize)]
pub struct SummaryOut {
    answers: AnswersOut,
    findings: u32,
    slots_open: u32,
}

#[derive(Serialize)]
pub struct AnswersOut {
    yes: usize,
    no: usize,
    none: usize,
}

impl From<Summary> for SummaryOut {
    fn from(summary: Summary) -> Self {
        Self {
            answers: AnswersOut {
                yes: summary.yes(),
                no: summary.no(),
                none: summary.unanswered(),
            },
            findings: summary.findings(),
            slots_open: summary.slots_open(),
        }
    }
}

#[derive(Serialize)]
pub struct OrderAsOfOut {
    order: OrderOut,
    offers: Vec<OfferOut>,
    summary: SummaryOut,
    events_seq: u64,
}

impl OrderAsOfOut {
    pub fn new(order: &Order, events_seq: Seq, at: OffsetDateTime) -> Self {
        Self {
            order: OrderOut::new(order, at),
            offers: order
                .offers()
                .iter()
                .map(|offer| OfferOut::new(offer, order.state(at)))
                .collect(),
            summary: SummaryOut::from(order.summary(at)),
            events_seq: events_seq.value(),
        }
    }
}

impl From<AsOf<Order>> for OrderAsOfOut {
    fn from(order: AsOf<Order>) -> Self {
        OrderAsOfOut::new(order.value(), order.events_seq(), order.at())
    }
}

// an order with its summary, and the threads of the orders serving it, in the order they were placed
#[derive(Serialize)]
pub struct ThreadOut {
    order: OrderOut,
    summary: SummaryOut,
    serving: Vec<ThreadOut>,
}

impl ThreadOut {
    pub fn new(thread: &Thread, at: OffsetDateTime) -> Self {
        Self {
            order: OrderOut::new(thread.order(), at),
            summary: SummaryOut::from(thread.order().summary(at)),
            serving: thread.serving().iter().map(|serving| ThreadOut::new(serving, at)).collect(),
        }
    }
}

#[derive(Serialize)]
pub struct ThreadAsOfOut {
    thread: ThreadOut,
    events_seq: u64,
}

impl From<AsOf<Thread>> for ThreadAsOfOut {
    fn from(thread: AsOf<Thread>) -> Self {
        Self {
            thread: ThreadOut::new(thread.value(), thread.at()),
            events_seq: thread.events_seq().value(),
        }
    }
}

#[derive(Serialize)]
pub struct OfferAsOfOut {
    offer: OfferOut,
    events_seq: u64,
}

impl OfferAsOfOut {
    pub fn new(order: &AsOf<Order>, counterparty: &ClientId) -> Self {
        let Some(offer) = order.value().offer(counterparty) else {
            unreachable!(
                "an order {} wrote to holds its offer",
                counterparty.as_str()
            );
        };

        Self {
            offer: OfferOut::new(offer, order.value().state(order.at())),
            events_seq: order.events_seq().value(),
        }
    }
}
