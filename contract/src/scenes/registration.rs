use serde_json::json;
use uuid::Uuid;

use crate::broker::{Broker, Payload};
use crate::cast::{FIRST_FINDER, LATE_FINDER, SECOND_FINDER};
use crate::checks::ensure_equal;
use crate::errors::ContractError;
use crate::event_log::Logged;
use crate::ledger::Ledger;

pub fn play(broker: &Broker, ledger: &mut Ledger, run_id: Uuid) -> Result<(), ContractError> {
    for (finder_id, title) in [
        (FIRST_FINDER, "Contract finder 1"),
        (SECOND_FINDER, "Contract finder 2"),
    ] {
        let finder = broker.finder(finder_id)?;
        let step = format!("{finder_id} registers");
        let registration = json!({
            "title": title,
            "description": format!("Plays a finder in contract run {run_id}"),
        });

        let registered =
            finder.put(&step, "/finders/me", Payload::Json(registration))?.checked(200)?;

        ensure_equal(
            &step,
            Some("registered"),
            registered["finder"]["state"].as_str(),
        )?;
        ledger.expect(Logged::FinderRegistered {
            finder: finder_id.to_string(),
        });
    }

    let late = broker.finder(LATE_FINDER)?;
    let step = format!("{LATE_FINDER} unregisters, to register late");

    let finder_read = late.get(&step, &format!("/finders/{LATE_FINDER}"))?;
    let was_registered = match finder_read.status() {
        404 => false,
        _ => finder_read.checked(200)?["finder"]["state"] == "registered",
    };
    late.delete(&step, "/finders/me")?.checked(204)?;

    if was_registered {
        ledger.expect(Logged::FinderUnregistered {
            finder: LATE_FINDER.to_string(),
        });
    }

    Ok(())
}
