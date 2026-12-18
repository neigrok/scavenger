use serde_json::json;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::broker::{Broker, Payload};
use crate::cast::{FIRST_TAKER, SECOND_TAKER};
use crate::checks::ensure_equal;
use crate::errors::ContractError;
use crate::event_log::Logged;
use crate::ledger::Ledger;

// the counterparty that said yes to the order places one of its own in its service; returns that one
pub fn play(broker: &Broker, ledger: &mut Ledger, order: &str) -> Result<String, ContractError> {
    let taker = broker.counterparty(FIRST_TAKER)?;
    let refuser = broker.counterparty(SECOND_TAKER)?;
    let serving = Uuid::new_v4().to_string();
    let placed = |id: &str, active_for: Duration| -> Result<Payload, ContractError> {
        let active_until = OffsetDateTime::now_utc() + active_for;

        Ok(Payload::Json(json!({
            "id": id,
            "active_until": active_until.format(&Rfc3339)?,
            "content": {"want": "Bicycle bells"},
            "serves": order,
        })))
    };

    let step = "the counterparty that said yes places an order serving it";
    let published =
        taker.post(step, "/orders", placed(&serving, Duration::minutes(30))?)?.checked(201)?;
    ensure_equal(step, Some(order), published["order"]["serves"].as_str())?;
    ledger.expect(Logged::OrderPublished {
        order: serving.clone(),
    });

    let step = "the counterparty that said no can't place one serving it";
    let another = Uuid::new_v4().to_string();
    let refusal = refuser
        .post(step, "/orders", placed(&another, Duration::minutes(30))?)?
        .refused(409, "needs_yes")?;
    ensure_equal(step, Some("no"), refusal["answer"].as_str())?;

    let step = "an order serving it can't outlive it";
    taker.post(step, "/orders", placed(&another, Duration::hours(2))?)?.refused(422, "invalid")?;

    let step = "the orders serving it are listed by it";
    let listed = taker.get(step, &format!("/orders?serves={order}"))?.checked(200)?;
    let ids: Vec<&str> = listed["items"]
        .as_array()
        .map(|items| items.iter().filter_map(|item| item["id"].as_str()).collect())
        .unwrap_or_default();
    ensure_equal(step, vec![serving.as_str()], ids)?;

    Ok(serving)
}

// once the order has ended, nothing serves it any more, and the counterparty ends what it placed for it
pub fn play_after_its_end(
    broker: &Broker,
    ledger: &mut Ledger,
    order: &str,
    serving: &str,
) -> Result<(), ContractError> {
    let taker = broker.counterparty(FIRST_TAKER)?;

    let step = "no order serves the cancelled order";
    let late = json!({
        "id": Uuid::new_v4().to_string(),
        "active_until": (OffsetDateTime::now_utc() + Duration::minutes(30)).format(&Rfc3339)?,
        "content": {"want": "Bicycle bells"},
        "serves": order,
    });
    let refusal =
        taker.post(step, "/orders", Payload::Json(late))?.refused(409, "order_not_active")?;
    ensure_equal(step, Some("cancelled"), refusal["state"].as_str())?;

    let step = "the counterparty cancels what it placed for the cancelled order";
    let cancelled =
        taker.post(step, &format!("/orders/{serving}/cancel"), Payload::Empty)?.checked(200)?;
    ensure_equal(
        step,
        Some("cancelled"),
        cancelled["order"]["state"].as_str(),
    )?;
    ledger.expect(Logged::OrderEnded {
        order: serving.to_string(),
        state: "cancelled".to_string(),
    });

    Ok(())
}
