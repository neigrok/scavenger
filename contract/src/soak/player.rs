use std::thread;
use std::time::Duration;

use serde_json::{Value, json};
use uuid::Uuid;

use crate::broker::{Broker, Client, Payload};
use crate::cast::{SOAK_CRON, SOAK_FINDER, SOAK_SEEKER};
use crate::checks::{number, text};
use crate::errors::ContractError;

pub struct SoakPlayer<'a> {
    seeker: Client<'a>,
    finder: Client<'a>,
    schedule: Uuid,
}

impl<'a> SoakPlayer<'a> {
    pub fn new(broker: &'a Broker, schedule: Uuid) -> Result<Self, ContractError> {
        Ok(Self {
            seeker: broker.client(SOAK_SEEKER)?,
            finder: broker.client(SOAK_FINDER)?,
            schedule,
        })
    }

    pub fn run(&self) -> ! {
        loop {
            if let Err(error) = self.follow() {
                println!("{error}; starting over in 10 s");
                thread::sleep(Duration::from_secs(10));
            }
        }
    }

    fn follow(&self) -> Result<(), ContractError> {
        let step = "the soak schedule is put";
        let terms = json!({
            "template": {"want": "Soak photo"},
            "cron": SOAK_CRON,
            "active_for": "PT15M",
        });
        let path = format!("/schedules/{}", self.schedule);
        let put =
            self.seeker.put(step, &path, Payload::Json(terms))?.checked_one_of(&[200, 201])?;
        let state = text(step, &put, "/schedule/state")?;
        if state != "running" {
            return Err(ContractError::broken(
                step,
                "the soak schedule running".to_string(),
                format!(
                    "schedule {} is {state}: resume a paused one, and start a new soak with \
                     another --schedule once one has ended",
                    self.schedule
                ),
            ));
        }

        let step = "the soak finder registers";
        let profile = json!({"title": "Soak finder", "description": "Fills every order of the soak schedule"});
        let registered =
            self.finder.put(step, "/finders/me", Payload::Json(profile))?.checked(200)?;
        let mut after = number(step, &registered, "/events_seq")?;
        let offered = registered["active_offers"].as_array().cloned().unwrap_or_default();
        println!(
            "registered at seq {after}, offered {} active orders",
            offered.len()
        );

        for order_id in offered.iter().filter_map(Value::as_str) {
            let step = "an order offered on registering is read";
            let read = self.finder.get(step, &format!("/orders/{order_id}"))?.checked(200)?;
            self.fill(&read["order"])?;
        }

        loop {
            let step = "the soak finder follows the log";
            let path = format!("/events?after={after}&types=order.published");
            let page = self.finder.get(step, &path)?.checked(200)?;
            let events = page["events"].as_array().cloned().unwrap_or_default();
            for event in &events {
                self.fill(&event["data"]["order"])?;
            }
            after = number(step, &page, "/next_after")?;
        }
    }

    fn fill(&self, order: &Value) -> Result<(), ContractError> {
        if order["series"] != json!(self.schedule.to_string()) {
            return Ok(());
        }

        let step = format!("the soak finder fills order {}", order["id"]);
        let order_id = text(&step, order, "/id")?;
        let published_at = text(&step, order, "/published_at")?;

        let yes = json!({"answer": "yes"});
        self.finder
            .put(
                &step,
                &format!("/orders/{order_id}/answer"),
                Payload::Json(yes),
            )?
            .checked(200)?;

        let reservation = Uuid::new_v5(&self.schedule, order_id.as_bytes());
        let reservation = json!({"id": reservation.to_string(), "count": 1});
        let slots = format!("/orders/{order_id}/slots");
        let reserved = self.finder.post(&step, &slots, Payload::Json(reservation))?;
        let reserved = reserved.checked_one_of(&[200, 201])?;
        let n = number(&step, &reserved, "/numbers/0")?;

        let slot = format!("{slots}/{n}");
        let read = self.finder.get(&step, &slot)?.checked(200)?;
        if read["slot"]["state"] == "ready" {
            return Ok(());
        }

        let photo = Payload::File {
            media_type: "image/jpeg",
            bytes: b"\xff\xd8 a soak photo",
        };
        self.finder.put(&step, &format!("{slot}/files/photo.jpg"), photo)?.checked(200)?;
        let envelope = json!({
            "observed_at": published_at,
            "title": "Soak photo",
            "roles": {"photo.jpg": "photo"},
        });
        self.finder.post(&step, &format!("{slot}/ready"), Payload::Json(envelope))?.checked(200)?;
        println!("filled order {order_id}, published {published_at}, slot {n}");

        Ok(())
    }
}
