use serde::Deserialize;
use serde_json::value::RawValue;
use time::OffsetDateTime;
use time::serde::rfc3339;

use crate::broker::{
    Budget, Finding, Order, OrderId, ReservationId, Seq, Slot, SlotNumber, SlotState,
};

#[derive(Deserialize)]
pub struct FinderIn {
    pub active_offers: Vec<OrderId>,
    pub events_seq: Seq,
}

#[derive(Deserialize)]
pub struct OrderReadIn {
    pub order: OrderIn,
}

#[derive(Deserialize)]
pub struct OrderIn {
    pub id: OrderId,
    #[serde(with = "rfc3339")]
    pub published_at: OffsetDateTime,
    #[serde(with = "rfc3339")]
    pub active_until: OffsetDateTime,
    pub content: Box<RawValue>,
}

#[derive(Deserialize)]
struct ContentIn {
    budget: Option<BudgetIn>,
}

#[derive(Deserialize)]
struct BudgetIn {
    amount: String,
    currency: String,
}

impl From<OrderIn> for Order {
    fn from(order: OrderIn) -> Self {
        let budget = serde_json::from_str::<ContentIn>(order.content.get())
            .ok()
            .and_then(|content| content.budget)
            .map(|budget| Budget::new(&budget.amount, &budget.currency));

        Order::new(
            order.id,
            order.content.get(),
            budget,
            order.published_at,
            order.active_until,
        )
    }
}

#[derive(Deserialize)]
pub struct EventsIn {
    pub events: Vec<EventIn>,
    pub next_after: Seq,
}

#[derive(Deserialize)]
pub struct EventIn {
    #[serde(rename = "type")]
    pub kind: String,
    pub data: Box<RawValue>,
}

#[derive(Deserialize)]
pub struct PublishedIn {
    pub order: OrderIn,
    pub audience: Vec<String>,
}

#[derive(Deserialize)]
pub struct EndedIn {
    pub order_id: OrderId,
}

#[derive(Deserialize)]
pub struct PageIn<T> {
    pub items: Vec<T>,
    pub total: u64,
}

#[derive(Deserialize)]
pub struct SlotIn {
    pub n: SlotNumber,
    pub reservation: ReservationId,
    pub state: SlotStateIn,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SlotStateIn {
    Open,
    Ready,
    Released,
    Expired,
}

impl From<SlotIn> for Slot {
    fn from(slot: SlotIn) -> Self {
        let state = match slot.state {
            SlotStateIn::Open => SlotState::Open,
            SlotStateIn::Ready => SlotState::Ready,
            SlotStateIn::Released => SlotState::Released,
            SlotStateIn::Expired => SlotState::Expired,
        };

        Slot::new(slot.n, slot.reservation, state)
    }
}

#[derive(Deserialize)]
pub struct NumbersIn {
    pub numbers: Vec<SlotNumber>,
}

#[derive(Deserialize)]
pub struct FindingIn {
    pub envelope: EnvelopeIn,
    #[serde(with = "rfc3339")]
    pub closed_at: OffsetDateTime,
}

#[derive(Deserialize)]
pub struct EnvelopeIn {
    #[serde(rename = "ref")]
    pub reference: Option<String>,
}

impl From<FindingIn> for Finding {
    fn from(finding: FindingIn) -> Self {
        Finding::new(finding.envelope.reference, finding.closed_at)
    }
}

#[derive(Deserialize)]
pub struct ErrorIn {
    pub error: String,
    pub message: String,
}
