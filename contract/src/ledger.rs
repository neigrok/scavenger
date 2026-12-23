use std::collections::HashSet;

use serde_json::Value;

use crate::cast::{FIRST_TAKER, LATE_TAKER, SECOND_TAKER};
use crate::errors::ContractError;
use crate::event_log::{Logged, ensure_no_gap};

pub struct Ledger {
    started_after: u64,
    orders: HashSet<String>,
    schedules: HashSet<String>,
    expected: Vec<Logged>,
}

pub struct CheckedLog {
    last_seq: u64,
    ours: usize,
}

impl Ledger {
    pub fn new(started_after: u64) -> Self {
        Self {
            started_after,
            orders: HashSet::new(),
            schedules: HashSet::new(),
            expected: Vec::new(),
        }
    }

    pub fn expect(&mut self, logged: Logged) {
        match &logged {
            Logged::OrderPublished { order } => {
                self.orders.insert(order.clone());
            }
            Logged::ScheduleChanged { schedule, .. } => {
                self.schedules.insert(schedule.clone());
            }
            Logged::CounterpartyRegistered { .. }
            | Logged::CounterpartyUnregistered { .. }
            | Logged::OfferAnswered { .. }
            | Logged::SlotsReserved { .. }
            | Logged::FindingPosted { .. }
            | Logged::SlotReleased { .. }
            | Logged::OrderEnded { .. } => {}
        }

        self.expected.push(logged);
    }

    pub fn check(&self, events: &[Value]) -> Result<CheckedLog, ContractError> {
        let step = "the event log";
        ensure_no_gap(events)?;

        let mut ours = Vec::new();
        for event in events.iter().skip(self.started_after as usize) {
            let logged = Logged::read(event)?;
            let caused_by_the_run = match &logged {
                Logged::CounterpartyRegistered { counterparty }
                | Logged::CounterpartyUnregistered { counterparty } => {
                    [FIRST_TAKER, SECOND_TAKER, LATE_TAKER].contains(&counterparty.as_str())
                }
                Logged::OrderPublished { order }
                | Logged::OfferAnswered { order, .. }
                | Logged::SlotsReserved { order, .. }
                | Logged::FindingPosted { order, .. }
                | Logged::SlotReleased { order, .. }
                | Logged::OrderEnded { order, .. } => self.orders.contains(order),
                Logged::ScheduleChanged { schedule, .. } => self.schedules.contains(schedule),
            };
            if caused_by_the_run {
                ours.push(logged);
            }
        }

        let first_difference = (0..ours.len().max(self.expected.len()))
            .find(|&position| ours.get(position) != self.expected.get(position));
        if let Some(position) = first_difference {
            return Err(ContractError::broken(
                step,
                format!(
                    "as the run's event #{}: {:?}",
                    position + 1,
                    self.expected.get(position)
                ),
                format!("{:?}", ours.get(position)),
            ));
        }

        Ok(CheckedLog {
            last_seq: events.len() as u64,
            ours: ours.len(),
        })
    }
}

impl CheckedLog {
    pub fn last_seq(&self) -> u64 {
        self.last_seq
    }

    pub fn ours(&self) -> usize {
        self.ours
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_runs_events_are_picked_out_of_the_log_and_must_come_in_the_order_it_caused_them() {
        let events = [
            json!({"seq": 1, "type": "counterparty.registered", "data": {"id": "contract-3"}}),
            json!({"seq": 2, "type": "order.published", "data": {"order": {"id": "big-order"}}}),
            json!({"seq": 3, "type": "order.published", "data": {"order": {"id": "other-order"}}}),
            json!({"seq": 4, "type": "offer.answered", "data": {"order_id": "big-order", "counterparty": "contract-3", "answer": "yes"}}),
            json!({"seq": 5, "type": "order.ended", "data": {"order_id": "big-order", "state": "cancelled"}}),
        ];
        let mut ledger = Ledger::new(1);
        ledger.expect(Logged::OrderPublished {
            order: "big-order".to_string(),
        });
        ledger.expect(Logged::OfferAnswered {
            order: "big-order".to_string(),
            counterparty: "contract-3".to_string(),
            answer: "yes".to_string(),
        });

        let checked = ledger.check(&events);

        let error = checked.err().map(|error| error.to_string());
        assert_eq!(
            error.as_deref(),
            Some(
                "the event log: wanted as the run's event #3: None, \
                 got Some(OrderEnded { order: \"big-order\", state: \"cancelled\" })"
            )
        );

        ledger.expect(Logged::OrderEnded {
            order: "big-order".to_string(),
            state: "cancelled".to_string(),
        });

        let checked = ledger.check(&events).unwrap();

        assert_eq!((checked.last_seq(), checked.ours()), (5, 3));
    }

    #[test]
    fn a_gap_in_seq_breaks_the_log() {
        let events = [
            json!({"seq": 1, "type": "counterparty.registered", "data": {"id": "joe"}}),
            json!({"seq": 3, "type": "counterparty.registered", "data": {"id": "jane"}}),
        ];

        let checked = Ledger::new(0).check(&events);

        let error = checked.err().map(|error| error.to_string());
        assert_eq!(
            error.as_deref(),
            Some(
                "the event log: wanted seq 2 next, with no gap, \
                 got {\"seq\":3,\"type\":\"counterparty.registered\",\"data\":{\"id\":\"jane\"}}"
            )
        );
    }
}
