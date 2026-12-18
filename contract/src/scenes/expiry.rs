use std::time::Duration;

use serde_json::json;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::broker::{Broker, Payload};
use crate::cast::{FIRST_TAKER, SECOND_OWNER};
use crate::checks::{ensure_equal, wait_for};
use crate::errors::ContractError;
use crate::event_log::Logged;
use crate::ledger::Ledger;

pub fn play(broker: &Broker, ledger: &mut Ledger, run_id: Uuid) -> Result<(), ContractError> {
    let owner = broker.counterparty(SECOND_OWNER)?;
    let counterparty = broker.counterparty(FIRST_TAKER)?;
    let order = Uuid::new_v4().to_string();
    let slot = format!("/orders/{order}/slots/1");
    let photo = format!("{slot}/files/photo.jpg");

    let step = "an owner publishes an order for twenty seconds of the broker's clock";
    let active_until = broker.clock(step)? + time::Duration::seconds(20);
    let order_body = json!({
        "id": order,
        "active_until": active_until.format(&Rfc3339)?,
        "content": {"want": "Small blue kettle", "contract_run": run_id.to_string()},
    });
    let published = owner.post(step, "/orders", Payload::Json(order_body))?.checked(201)?;
    let ends_at = published["order"]["active_until"].clone();
    ledger.expect(Logged::OrderPublished {
        order: order.clone(),
    });

    let step = "a counterparty says yes, reserves a slot and uploads a photo it never marks ready";
    let yes = json!({"answer": "yes"});
    counterparty.put(step, &format!("/orders/{order}/answer"), Payload::Json(yes))?.checked(200)?;
    ledger.expect(Logged::OfferAnswered {
        order: order.clone(),
        counterparty: FIRST_TAKER.to_string(),
        answer: "yes".to_string(),
    });
    let reservation = json!({"id": Uuid::new_v4().to_string(), "count": 1});
    let slots = format!("/orders/{order}/slots");
    counterparty.post(step, &slots, Payload::Json(reservation))?.checked(201)?;
    ledger.expect(Logged::SlotsReserved {
        order: order.clone(),
        counterparty: FIRST_TAKER.to_string(),
        numbers: vec![1],
    });
    let file = Payload::File {
        media_type: "image/jpeg",
        bytes: b"\xff\xd8 the small blue kettle",
    };
    counterparty.put(step, &photo, file)?.checked(200)?;

    let step = "the order expires, and its open slot with it, losing its photo";
    let expired = wait_for(
        step,
        Duration::from_secs(60),
        "the slot to read expired with no files",
        || {
            let read = owner.get(step, &slot)?.checked(200)?;
            let gone = read["slot"]["state"] == "expired" && read["slot"]["files"] == json!([]);
            Ok(gone.then_some(read))
        },
    )?;
    ensure_equal(step, &ends_at, &expired["slot"]["closed_at"])?;
    ledger.expect(Logged::OrderEnded {
        order: order.clone(),
        state: "expired".to_string(),
    });

    let order_read = owner.get(step, &format!("/orders/{order}"))?.checked(200)?;
    ensure_equal(
        step,
        (&json!("expired"), &ends_at),
        (
            &order_read["order"]["state"],
            &order_read["order"]["ended_at"],
        ),
    )?;
    owner.get(step, &photo)?.refused(404, "not_found")?;

    let step = "nothing more is uploaded into the expired slot";
    let file = Payload::File {
        media_type: "image/jpeg",
        bytes: b"\xff\xd8 the small blue kettle, too late",
    };
    let refusal = counterparty.put(step, &photo, file)?.refused(409, "slot_expired")?;
    ensure_equal(step, Some("expired"), refusal["state"].as_str())?;

    Ok(())
}
