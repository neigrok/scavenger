use serde_json::json;
use uuid::Uuid;

use crate::broker::{Broker, Payload};
use crate::cast::{FIRST_OWNER, FIRST_TAKER, SECOND_OWNER};
use crate::checks::ensure_equal;
use crate::errors::ContractError;
use crate::event_log::Logged;
use crate::ledger::Ledger;

pub fn play(broker: &Broker, ledger: &mut Ledger, order: &str) -> Result<(), ContractError> {
    let owner = broker.counterparty(FIRST_OWNER)?;
    let other_owner = broker.counterparty(SECOND_OWNER)?;
    let counterparty = broker.counterparty(FIRST_TAKER)?;
    let cancel = format!("/orders/{order}/cancel");

    let step = "another owner can't cancel the order";
    other_owner.post(step, &cancel, Payload::Empty)?.refused(403, "not_owner")?;

    let step = "its owner cancels it";
    let cancelled = owner.post(step, &cancel, Payload::Empty)?.checked(200)?;
    ensure_equal(
        step,
        Some("cancelled"),
        cancelled["order"]["state"].as_str(),
    )?;
    ledger.expect(Logged::OrderEnded {
        order: order.to_string(),
        state: "cancelled".to_string(),
    });

    let step = "no slot is reserved on the cancelled order";
    let reservation = json!({"id": Uuid::new_v4().to_string(), "count": 1});
    let slots = format!("/orders/{order}/slots");
    let refusal = counterparty
        .post(step, &slots, Payload::Json(reservation))?
        .refused(409, "order_not_active")?;
    ensure_equal(step, Some("cancelled"), refusal["state"].as_str())?;

    Ok(())
}
