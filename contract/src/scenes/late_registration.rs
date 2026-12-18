use serde_json::json;
use uuid::Uuid;

use crate::broker::{Broker, Payload};
use crate::cast::LATE_TAKER;
use crate::checks::ensure_equal;
use crate::errors::ContractError;
use crate::event_log::Logged;
use crate::ledger::Ledger;

pub fn play(
    broker: &Broker,
    ledger: &mut Ledger,
    order: &str,
    run_id: Uuid,
) -> Result<u64, ContractError> {
    let late = broker.counterparty(LATE_TAKER)?;

    let step = "a counterparty registers after the order was published, and is offered it";
    let registration = json!({
        "title": "Contract counterparty 3",
        "description": format!("Registers late in contract run {run_id}"),
    });
    let registered =
        late.put(step, "/counterparties/me", Payload::Json(registration))?.checked(200)?;
    let active_offers = registered["active_offers"].as_array();
    let offered = active_offers.is_some_and(|orders| orders.iter().any(|id| id == order));
    ensure_equal(step, true, offered)?;
    ledger.expect(Logged::CounterpartyRegistered {
        counterparty: LATE_TAKER.to_string(),
    });

    let step = "it answers yes to that offer";
    let yes = json!({"answer": "yes"});
    late.put(step, &format!("/orders/{order}/answer"), Payload::Json(yes))?.checked(200)?;
    ledger.expect(Logged::OfferAnswered {
        order: order.to_string(),
        counterparty: LATE_TAKER.to_string(),
        answer: "yes".to_string(),
    });

    let step = "it reserves the slot after the first counterparty's two";
    let reservation = json!({"id": Uuid::new_v4().to_string(), "count": 1});
    let slots = format!("/orders/{order}/slots");
    let reserved = late.post(step, &slots, Payload::Json(reservation))?.checked(201)?;
    ensure_equal(step, json!([3]), reserved["numbers"].clone())?;
    ledger.expect(Logged::SlotsReserved {
        order: order.to_string(),
        counterparty: LATE_TAKER.to_string(),
        numbers: vec![3],
    });

    Ok(3)
}
