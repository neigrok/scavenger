use std::time::Duration;

use serde_json::json;
use uuid::Uuid;

use crate::broker::{Broker, Payload};
use crate::cast::FIRST_SEEKER;
use crate::checks::{ensure_equal, instant, wait_for};
use crate::errors::ContractError;
use crate::event_log::Logged;
use crate::ledger::Ledger;

pub fn play(broker: &Broker, ledger: &mut Ledger, run_id: Uuid) -> Result<(), ContractError> {
    let seeker = broker.seeker(FIRST_SEEKER)?;
    let schedule = Uuid::new_v4();
    let path = format!("/schedules/{schedule}");

    let step = "a seeker schedules an order every minute, each active for five";
    let terms = json!({
        "template": {"want": "Big red bicycle, every minute", "contract_run": run_id.to_string()},
        "cron": "* * * * *",
        "active_for": "PT5M",
    });
    let created = seeker.put(step, &path, Payload::Json(terms))?.checked(201)?;
    ensure_equal(step, Some("running"), created["schedule"]["state"].as_str())?;
    let first_fire = instant(step, &created, "/schedule/next_fire_at")?.unix_timestamp();
    ledger.expect(Logged::ScheduleChanged {
        schedule: schedule.to_string(),
        state: "running".to_string(),
    });

    let step = "it runs at the next three fire times, each run cancelling the order before";
    let runs: Vec<String> = (0..3)
        .map(|run| first_fire + 60 * run)
        .map(|fire_time| Uuid::new_v5(&schedule, fire_time.to_string().as_bytes()).to_string())
        .collect();
    let orders = wait_for(step, Duration::from_secs(240), "three runs", || {
        let listed = seeker.get(step, &format!("/orders?series={schedule}"))?.checked(200)?;
        let orders = listed["items"].as_array().cloned().unwrap_or_default();
        Ok((orders.len() >= 3).then_some(orders))
    })?;

    let ids: Vec<Option<&str>> = orders.iter().map(|order| order["id"].as_str()).collect();
    let run_ids: Vec<Option<&str>> = runs.iter().map(|run| Some(run.as_str())).collect();
    ensure_equal(step, run_ids, ids)?;
    let states: Vec<Option<&str>> = orders.iter().map(|order| order["state"].as_str()).collect();
    ensure_equal(
        step,
        vec![Some("cancelled"), Some("cancelled"), Some("active")],
        states,
    )?;
    let cancelled_by_next_run: Vec<bool> =
        orders.windows(2).map(|pair| pair[0]["ended_at"] == pair[1]["published_at"]).collect();
    ensure_equal(step, vec![true, true], cancelled_by_next_run)?;
    let active_for = orders
        .iter()
        .map(|order| {
            Ok(instant(step, order, "/active_until")? - instant(step, order, "/published_at")?)
        })
        .collect::<Result<Vec<_>, ContractError>>()?;
    ensure_equal(step, vec![time::Duration::minutes(5); 3], active_for)?;

    for (position, run) in runs.iter().enumerate() {
        if position > 0 {
            ledger.expect(Logged::OrderEnded {
                order: runs[position - 1].clone(),
                state: "cancelled".to_string(),
            });
        }
        ledger.expect(Logged::OrderPublished { order: run.clone() });
        ledger.expect(Logged::ScheduleChanged {
            schedule: schedule.to_string(),
            state: "running".to_string(),
        });
    }

    let step =
        "its seeker runs it at once under an order id of its own, and asking again changes nothing";
    let asked = Uuid::new_v4().to_string();
    let run = format!("{path}/run");
    let ran = seeker.post(step, &run, Payload::Json(json!({"order": asked})))?.checked(200)?;
    let repeated = seeker.post(step, &run, Payload::Json(json!({"order": asked})))?.checked(200)?;
    ensure_equal(
        step,
        Some(asked.as_str()),
        ran["schedule"]["current_order"].as_str(),
    )?;
    ensure_equal(step, ran["schedule"].clone(), repeated["schedule"].clone())?;
    let next_fire = instant(step, &ran, "/schedule/next_fire_at")?.unix_timestamp();
    ensure_equal(step, first_fire + 180, next_fire)?;
    let replaced = seeker.get(step, &format!("/orders/{}", runs[2]))?.checked(200)?;
    ensure_equal(step, Some("cancelled"), replaced["order"]["state"].as_str())?;
    ledger.expect(Logged::OrderEnded {
        order: runs[2].clone(),
        state: "cancelled".to_string(),
    });
    ledger.expect(Logged::OrderPublished {
        order: asked.clone(),
    });
    ledger.expect(Logged::ScheduleChanged {
        schedule: schedule.to_string(),
        state: "running".to_string(),
    });

    let step = "its seeker ends the schedule, then cancels its last order";
    seeker.delete(step, &path)?.checked(204)?;
    ledger.expect(Logged::ScheduleChanged {
        schedule: schedule.to_string(),
        state: "ended".to_string(),
    });
    seeker.post(step, &format!("/orders/{asked}/cancel"), Payload::Empty)?.checked(200)?;
    ledger.expect(Logged::OrderEnded {
        order: asked,
        state: "cancelled".to_string(),
    });

    Ok(())
}
