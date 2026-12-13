use serde_json::json;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::broker::{Broker, Payload};
use crate::cast::{FIRST_FINDER, FIRST_SEEKER, LATE_FINDER, SECOND_FINDER};
use crate::checks::ensure_equal;
use crate::errors::ContractError;
use crate::event_log::Logged;
use crate::ledger::Ledger;

pub fn play(broker: &Broker, ledger: &mut Ledger, run_id: Uuid) -> Result<String, ContractError> {
    let seeker = broker.seeker(FIRST_SEEKER)?;
    let first = broker.finder(FIRST_FINDER)?;
    let second = broker.finder(SECOND_FINDER)?;
    let order = Uuid::new_v4().to_string();
    let answer = format!("/orders/{order}/answer");

    let step = "a seeker publishes an order";
    let active_until = OffsetDateTime::now_utc() + Duration::hours(1);
    let published = seeker
        .post(
            step,
            "/orders",
            Payload::Json(json!({
                "id": order,
                "active_until": active_until.format(&Rfc3339)?,
                "content": {"want": "Big red bicycle", "contract_run": run_id.to_string()},
            })),
        )?
        .checked(201)?;
    ensure_equal(step, Some("active"), published["order"]["state"].as_str())?;
    ledger.expect(Logged::OrderPublished {
        order: order.clone(),
    });

    let step = "the order is offered to every registered finder, and not to the unregistered one";
    let read = seeker.get(step, &format!("/orders/{order}"))?.checked(200)?;
    let offers = read["offers"].as_array().cloned().unwrap_or_default();
    let offered_to_cast: Vec<&str> = [FIRST_FINDER, SECOND_FINDER, LATE_FINDER]
        .into_iter()
        .filter(|finder| offers.iter().any(|offer| offer["finder"] == *finder))
        .collect();
    ensure_equal(step, vec![FIRST_FINDER, SECOND_FINDER], offered_to_cast)?;

    let step = "a finder answers yes";
    let offer = first.put(step, &answer, Payload::Json(json!({"answer": "yes"})))?.checked(200)?;
    ensure_equal(step, Some("yes"), offer["offer"]["answer"].as_str())?;
    ledger.expect(Logged::OfferAnswered {
        order: order.clone(),
        finder: FIRST_FINDER.to_string(),
        answer: "yes".to_string(),
    });

    let step = "another finder answers no, with a reason";
    let no = json!({"answer": "no", "reason": "I only look for cars"});
    let offer = second.put(step, &answer, Payload::Json(no))?.checked(200)?;
    ensure_equal(
        step,
        Some("I only look for cars"),
        offer["offer"]["reason"].as_str(),
    )?;
    ledger.expect(Logged::OfferAnswered {
        order: order.clone(),
        finder: SECOND_FINDER.to_string(),
        answer: "no".to_string(),
    });

    let step = "the finder that said yes can't change its mind";
    let change = json!({"answer": "no", "reason": "Changed my mind"});
    let refusal = first.put(step, &answer, Payload::Json(change))?.refused(409, "answer_final")?;
    ensure_equal(step, Some("yes"), refusal["answer"].as_str())?;

    let step = "the finder that said no can't change its mind";
    let change = json!({"answer": "yes"});
    let refusal = second.put(step, &answer, Payload::Json(change))?.refused(409, "answer_final")?;
    ensure_equal(step, Some("no"), refusal["answer"].as_str())?;

    let step = "the seeker reads both answers in the order's summary";
    let read = seeker.get(step, &format!("/orders/{order}"))?.checked(200)?;
    let answers = &read["summary"]["answers"];
    ensure_equal(
        step,
        (Some(1), Some(1)),
        (answers["yes"].as_u64(), answers["no"].as_u64()),
    )?;

    Ok(order)
}
