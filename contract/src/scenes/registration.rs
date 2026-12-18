use serde_json::json;
use uuid::Uuid;

use crate::broker::{Broker, Payload};
use crate::cast::{FIRST_TAKER, LATE_TAKER, SECOND_TAKER};
use crate::checks::ensure_equal;
use crate::errors::ContractError;
use crate::event_log::Logged;
use crate::ledger::Ledger;

pub fn play(broker: &Broker, ledger: &mut Ledger, run_id: Uuid) -> Result<(), ContractError> {
    for (counterparty_id, title) in [
        (FIRST_TAKER, "Contract counterparty 1"),
        (SECOND_TAKER, "Contract counterparty 2"),
    ] {
        let counterparty = broker.counterparty(counterparty_id)?;
        let step = format!("{counterparty_id} registers");
        let registration = json!({
            "title": title,
            "description": format!("Plays a counterparty in contract run {run_id}"),
        });

        let registered = counterparty
            .put(&step, "/counterparties/me", Payload::Json(registration))?
            .checked(200)?;

        ensure_equal(
            &step,
            Some("registered"),
            registered["counterparty"]["state"].as_str(),
        )?;
        ledger.expect(Logged::CounterpartyRegistered {
            counterparty: counterparty_id.to_string(),
        });
    }

    let late = broker.counterparty(LATE_TAKER)?;
    let step = format!("{LATE_TAKER} unregisters, to register late");

    let counterparty_read = late.get(&step, &format!("/counterparties/{LATE_TAKER}"))?;
    let was_registered = match counterparty_read.status() {
        404 => false,
        _ => counterparty_read.checked(200)?["counterparty"]["state"] == "registered",
    };
    late.delete(&step, "/counterparties/me")?.checked(204)?;

    if was_registered {
        ledger.expect(Logged::CounterpartyUnregistered {
            counterparty: LATE_TAKER.to_string(),
        });
    }

    Ok(())
}
