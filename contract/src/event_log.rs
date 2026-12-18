use serde_json::Value;

use crate::broker::Client;
use crate::checks::{number, text};
use crate::errors::ContractError;

#[derive(Debug, PartialEq)]
pub enum Logged {
    CounterpartyRegistered {
        counterparty: String,
    },
    CounterpartyUnregistered {
        counterparty: String,
    },
    OrderPublished {
        order: String,
    },
    OfferAnswered {
        order: String,
        counterparty: String,
        answer: String,
    },
    SlotsReserved {
        order: String,
        counterparty: String,
        numbers: Vec<u64>,
    },
    FindingPosted {
        order: String,
        n: u64,
    },
    SlotReleased {
        order: String,
        n: u64,
    },
    OrderEnded {
        order: String,
        state: String,
    },
    ScheduleChanged {
        schedule: String,
        state: String,
    },
}

impl Logged {
    pub fn read(event: &Value) -> Result<Logged, ContractError> {
        let step = format!("the event at seq {}", event["seq"]);
        let field = |pointer: &str| text(&step, event, pointer);

        match event["type"].as_str() {
            Some("counterparty.registered") => Ok(Logged::CounterpartyRegistered {
                counterparty: field("/data/id")?,
            }),
            Some("counterparty.unregistered") => Ok(Logged::CounterpartyUnregistered {
                counterparty: field("/data/id")?,
            }),
            Some("order.published") => Ok(Logged::OrderPublished {
                order: field("/data/order/id")?,
            }),
            Some("offer.answered") => Ok(Logged::OfferAnswered {
                order: field("/data/order_id")?,
                counterparty: field("/data/counterparty")?,
                answer: field("/data/answer")?,
            }),
            Some("slots.reserved") => Ok(Logged::SlotsReserved {
                order: field("/data/order_id")?,
                counterparty: field("/data/counterparty")?,
                numbers: serde_json::from_value(event["data"]["numbers"].clone()).map_err(
                    |error| {
                        ContractError::broken(
                            &step,
                            "a list of slot numbers".to_string(),
                            format!("{error}"),
                        )
                    },
                )?,
            }),
            Some("finding.posted") => Ok(Logged::FindingPosted {
                order: field("/data/order_id")?,
                n: number(&step, event, "/data/n")?,
            }),
            Some("slot.released") => Ok(Logged::SlotReleased {
                order: field("/data/order_id")?,
                n: number(&step, event, "/data/n")?,
            }),
            Some("order.ended") => Ok(Logged::OrderEnded {
                order: field("/data/order_id")?,
                state: field("/data/state")?,
            }),
            Some("schedule.changed") => Ok(Logged::ScheduleChanged {
                schedule: field("/data/id")?,
                state: field("/data/state")?,
            }),
            other => Err(ContractError::broken(
                &step,
                "one of the event types in §7".to_string(),
                format!("{other:?}"),
            )),
        }
    }
}

pub fn ensure_no_gap(events: &[Value]) -> Result<(), ContractError> {
    for (position, event) in events.iter().enumerate() {
        let wanted_seq = position as u64 + 1;
        if event["seq"].as_u64() != Some(wanted_seq) {
            return Err(ContractError::broken(
                "the event log",
                format!("seq {wanted_seq} next, with no gap"),
                event.to_string(),
            ));
        }
    }

    Ok(())
}

pub fn read_from_zero(reader: &Client) -> Result<Vec<Value>, ContractError> {
    let step = "read the event log from zero";
    let counterparties = reader.get(step, "/counterparties?limit=1")?.checked(200)?;
    let end = number(step, &counterparties, "/events_seq")?;

    let mut events = Vec::new();
    let mut after = 0;
    while after < end {
        let page = reader.get(step, &format!("/events?after={after}&limit=1000"))?.checked(200)?;
        after = number(step, &page, "/next_after")?;
        let Some(read) = page["events"].as_array() else {
            return Err(ContractError::broken(
                step,
                "a list of events".to_string(),
                page.to_string(),
            ));
        };
        events.extend(read.iter().cloned());
    }

    Ok(events)
}
