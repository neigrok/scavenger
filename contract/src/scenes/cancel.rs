use serde_json::json;
use uuid::Uuid;

use crate::broker::{Broker, Payload};
use crate::cast::{FIRST_FINDER, FIRST_SEEKER, SECOND_SEEKER};
use crate::checks::ensure_equal;
use crate::errors::ContractError;
use crate::event_log::Logged;
use crate::ledger::Ledger;

pub fn play(broker: &Broker, ledger: &mut Ledger, order: &str) -> Result<(), ContractError> {
    let seeker = broker.seeker(FIRST_SEEKER)?;
    let other_seeker = broker.seeker(SECOND_SEEKER)?;
    let finder = broker.finder(FIRST_FINDER)?;
    let cancel = format!("/orders/{order}/cancel");

    let step = "another seeker can't cancel the order";
    other_seeker.post(step, &cancel, Payload::Empty)?.refused(403, "not_owner")?;

    let step = "its seeker cancels it";
    let cancelled = seeker.post(step, &cancel, Payload::Empty)?.checked(200)?;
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
    let refusal =
        finder.post(step, &slots, Payload::Json(reservation))?.refused(409, "order_not_active")?;
    ensure_equal(step, Some("cancelled"), refusal["state"].as_str())?;

    Ok(())
}
