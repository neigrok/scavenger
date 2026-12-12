use std::collections::HashMap;

use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::broker::Client;
use crate::checks::{instant, text};
use crate::errors::ContractError;

pub struct SoakOrder {
    id: String,
    published_at: OffsetDateTime,
    active_until: OffsetDateTime,
    state: String,
    ended_at: Option<OffsetDateTime>,
    end_logged_at: Option<OffsetDateTime>,
    slot_states: Vec<String>,
}

impl SoakOrder {
    pub fn new(
        id: String,
        published_at: OffsetDateTime,
        active_until: OffsetDateTime,
        state: String,
        ended_at: Option<OffsetDateTime>,
        end_logged_at: Option<OffsetDateTime>,
        slot_states: Vec<String>,
    ) -> Self {
        Self {
            id,
            published_at,
            active_until,
            state,
            ended_at,
            end_logged_at,
            slot_states,
        }
    }

    pub fn read_series(
        reader: &Client,
        schedule: Uuid,
        events: &[Value],
    ) -> Result<Vec<SoakOrder>, ContractError> {
        let step = "read the soak's orders";

        let mut end_logged = HashMap::new();
        for event in events.iter().filter(|event| event["type"] == "order.ended") {
            let order_id = text(step, event, "/data/order_id")?;
            end_logged.insert(order_id, instant(step, event, "/at")?);
        }

        let mut listed = Vec::new();
        loop {
            let path = format!(
                "/orders?series={schedule}&offset={}&limit=500",
                listed.len()
            );
            let page = reader.get(step, &path)?.checked(200)?;
            let items = page["items"].as_array().cloned().unwrap_or_default();
            let last_page = items.len() < 500;
            listed.extend(items);
            if last_page {
                break;
            }
        }

        let mut orders = Vec::new();
        for order in &listed {
            let id = text(step, order, "/id")?;
            let ended_at = order["ended_at"]
                .as_str()
                .map(|_| instant(step, order, "/ended_at"))
                .transpose()?;

            let slots = reader.get(step, &format!("/orders/{id}/slots?limit=500"))?.checked(200)?;
            let slot_states = slots["items"]
                .as_array()
                .map(|slots| {
                    slots
                        .iter()
                        .filter_map(|slot| slot["state"].as_str())
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();

            orders.push(SoakOrder::new(
                id.clone(),
                instant(step, order, "/published_at")?,
                instant(step, order, "/active_until")?,
                text(step, order, "/state")?,
                ended_at,
                end_logged.get(&id).copied(),
                slot_states,
            ));
        }

        Ok(orders)
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn published_at(&self) -> OffsetDateTime {
        self.published_at
    }

    pub fn active_until(&self) -> OffsetDateTime {
        self.active_until
    }

    pub fn state(&self) -> &str {
        &self.state
    }

    pub fn ended_at(&self) -> Option<OffsetDateTime> {
        self.ended_at
    }

    pub fn end_logged_at(&self) -> Option<OffsetDateTime> {
        self.end_logged_at
    }

    pub fn slot_states(&self) -> &[String] {
        &self.slot_states
    }
}
