use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;
use time::OffsetDateTime;
use time::serde::rfc3339;
use uuid::Uuid;

use crate::taking::broker::{
    Budget, Finding, Order, OrderId, ReservationId, Seq, Slot, SlotNumber, SlotState, Wanted,
};

#[derive(Deserialize)]
pub struct CounterpartyIn {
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
    pub series: Option<Uuid>,
    pub content: Box<RawValue>,
}

// what every counterparty reads of an order's content (docs/order-content.md). The broker checks none of it, so each
// field may hold anything, and one that doesn't read leaves the other as it is
#[derive(Default, Deserialize)]
struct ContentIn {
    answer: Option<Value>,
    budget: Option<Value>,
}

#[derive(Deserialize)]
struct BudgetIn {
    amount: String,
    currency: String,
}

impl From<OrderIn> for Order {
    fn from(order: OrderIn) -> Self {
        let content = serde_json::from_str::<ContentIn>(order.content.get()).unwrap_or_default();

        let budget = content
            .budget
            .and_then(|budget| serde_json::from_value::<BudgetIn>(budget).ok())
            .map(|budget| Budget::new(&budget.amount, &budget.currency));
        let wanted = match content.answer.as_ref().map(Value::as_str) {
            None | Some(Some("items")) => Wanted::Items,
            Some(Some("market")) => Wanted::Market,
            Some(Some("report")) => Wanted::Report,
            Some(Some("research")) => Wanted::Research,
            Some(Some(_) | None) => Wanted::Unknown,
        };

        let read = Order::new(
            order.id,
            order.content.get(),
            budget,
            order.published_at,
            order.active_until,
        )
        .with_wanted(wanted);

        match order.series {
            Some(_) => read.recurring(),
            None => read,
        }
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
    pub order: PublishedOrderIn,
    pub audience: Vec<String>,
}

#[derive(Deserialize)]
pub struct PublishedOrderIn {
    pub id: OrderId,
}

#[derive(Deserialize)]
pub struct ServingIn {
    pub id: OrderId,
    pub serves: Option<OrderId>,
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

#[derive(Deserialize)]
pub struct KnownFilesIn {
    pub known: Vec<KnownFileIn>,
}

#[derive(Deserialize)]
pub struct KnownFileIn {
    pub fingerprint: String,
    pub media_type: String,
}

#[derive(Deserialize)]
pub struct RepeatedIn {
    pub slot: NumberedIn,
}

#[derive(Deserialize)]
pub struct NumberedIn {
    pub n: SlotNumber,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_order_says_what_to_answer_it_with_and_wants_items_when_it_says_nothing() {
        let wanted = [
            json!({ "want": "a sofa" }),
            json!({ "want": "a sofa", "answer": "items" }),
            json!({ "want": "a sofa", "answer": "market", "budget": "500 AED" }),
            json!({ "want": "a sofa", "answer": "report" }),
            json!({ "want": "a sofa", "answer": "poem" }),
            json!({ "want": "a sofa", "answer": 5 }),
        ]
        .map(|content| {
            let order = json!({
                "id": "00000000-0000-0000-0000-000000000001",
                "published_at": "2026-12-16T10:00:00Z",
                "active_until": "2026-12-17T10:00:00Z",
                "content": content,
            });
            let read = serde_json::from_str::<OrderIn>(&order.to_string()).unwrap();

            Order::from(read).wanted()
        });

        assert_eq!(
            wanted,
            [
                Wanted::Items,
                Wanted::Items,
                Wanted::Market,
                Wanted::Report,
                Wanted::Unknown,
                Wanted::Unknown,
            ]
        );
    }

    #[test]
    fn an_order_of_a_series_is_a_recurring_one() {
        let recurring =
            [json!("00000000-0000-0000-0000-000000000002"), json!(null)].map(|series| {
                let order = json!({
                    "id": "00000000-0000-0000-0000-000000000001",
                    "published_at": "2026-12-16T10:00:00Z",
                    "active_until": "2026-12-17T10:00:00Z",
                    "series": series,
                    "content": { "want": "a sofa" },
                });
                let read = serde_json::from_str::<OrderIn>(&order.to_string()).unwrap();

                Order::from(read).is_recurring()
            });

        assert_eq!(recurring, [true, false]);
    }
}
