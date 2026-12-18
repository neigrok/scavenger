use serde_json::json;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::broker::{Broker, Payload};
use crate::cast::{FIRST_OWNER, FIRST_TAKER, LATE_TAKER, SECOND_TAKER};
use crate::checks::ensure_equal;
use crate::errors::ContractError;
use crate::event_log::Logged;
use crate::ledger::Ledger;

pub fn play(broker: &Broker, ledger: &mut Ledger, run_id: Uuid) -> Result<String, ContractError> {
    let owner = broker.counterparty(FIRST_OWNER)?;
    let first = broker.counterparty(FIRST_TAKER)?;
    let second = broker.counterparty(SECOND_TAKER)?;
    let order = Uuid::new_v4().to_string();
    let answer = format!("/orders/{order}/answer");

    let step = "an owner publishes an order";
    let active_until = OffsetDateTime::now_utc() + Duration::hours(1);
    let published = owner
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

    let step =
        "the order is offered to every registered counterparty, and not to the unregistered one";
    let read = owner.get(step, &format!("/orders/{order}"))?.checked(200)?;
    let offers = read["offers"].as_array().cloned().unwrap_or_default();
    let offered_to_cast: Vec<&str> = [FIRST_TAKER, SECOND_TAKER, LATE_TAKER]
        .into_iter()
        .filter(|counterparty| offers.iter().any(|offer| offer["counterparty"] == *counterparty))
        .collect();
    ensure_equal(step, vec![FIRST_TAKER, SECOND_TAKER], offered_to_cast)?;

    let step = "a counterparty answers yes";
    let offer = first.put(step, &answer, Payload::Json(json!({"answer": "yes"})))?.checked(200)?;
    ensure_equal(step, Some("yes"), offer["offer"]["answer"].as_str())?;
    ledger.expect(Logged::OfferAnswered {
        order: order.clone(),
        counterparty: FIRST_TAKER.to_string(),
        answer: "yes".to_string(),
    });

    let step = "another counterparty answers no, with a reason";
    let no = json!({"answer": "no", "reason": "I only look for cars"});
    let offer = second.put(step, &answer, Payload::Json(no))?.checked(200)?;
    ensure_equal(
        step,
        Some("I only look for cars"),
        offer["offer"]["reason"].as_str(),
    )?;
    ledger.expect(Logged::OfferAnswered {
        order: order.clone(),
        counterparty: SECOND_TAKER.to_string(),
        answer: "no".to_string(),
    });

    let step = "the counterparty that said yes can't change its mind";
    let change = json!({"answer": "no", "reason": "Changed my mind"});
    let refusal = first.put(step, &answer, Payload::Json(change))?.refused(409, "answer_final")?;
    ensure_equal(step, Some("yes"), refusal["answer"].as_str())?;

    let step = "the counterparty that said no can't change its mind";
    let change = json!({"answer": "yes"});
    let refusal = second.put(step, &answer, Payload::Json(change))?.refused(409, "answer_final")?;
    ensure_equal(step, Some("no"), refusal["answer"].as_str())?;

    // the live bots may answer the order too, so the summary is checked against every offer, and the cast's own
    let step = "the owner reads both answers, and the summary counts every offer's";
    let read = owner.get(step, &format!("/orders/{order}"))?.checked(200)?;
    let offers = read["offers"].as_array().cloned().unwrap_or_default();
    let cast_answers: Vec<(&str, &str)> = offers
        .iter()
        .filter_map(|offer| Some((offer["counterparty"].as_str()?, offer["answer"].as_str()?)))
        .filter(|(counterparty, _)| [FIRST_TAKER, SECOND_TAKER].contains(counterparty))
        .collect();
    ensure_equal(
        step,
        vec![(FIRST_TAKER, "yes"), (SECOND_TAKER, "no")],
        cast_answers,
    )?;
    let counted =
        |answer: &str| offers.iter().filter(|offer| offer["answer"] == answer).count() as u64;
    let answers = &read["summary"]["answers"];
    ensure_equal(
        step,
        (Some(counted("yes")), Some(counted("no"))),
        (answers["yes"].as_u64(), answers["no"].as_u64()),
    )?;

    Ok(order)
}
