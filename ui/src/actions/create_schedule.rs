use counterparty::placing::ids::ScheduleId;
use counterparty::placing::port::{Broker, BrokerError};
use counterparty::placing::schedules::ScheduleTerms;

use crate::new_ids::NewIds;

pub enum Creating {
    Created(ScheduleId),
    IdTaken {
        refusal: BrokerError,
        next_id: ScheduleId,
    },
    Failed(BrokerError),
}

pub struct CreateSchedule<'a> {
    broker: &'a dyn Broker,
    new_ids: &'a dyn NewIds,
}

impl<'a> CreateSchedule<'a> {
    pub fn new(broker: &'a dyn Broker, new_ids: &'a dyn NewIds) -> Self {
        Self { broker, new_ids }
    }

    pub async fn run(&self, id: ScheduleId, terms: &ScheduleTerms) -> Creating {
        match self.broker.save_schedule(id, terms).await {
            Ok(saved) => Creating::Created(saved.value().id()),
            Err(refusal) if refusal.is_refused_as("not_owner") => Creating::IdTaken {
                refusal,
                next_id: self.new_ids.schedule_id(),
            },
            Err(error) => Creating::Failed(error),
        }
    }
}
