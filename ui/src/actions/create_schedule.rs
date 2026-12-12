use crate::broker::ids::{ClientId, ScheduleId};
use crate::broker::port::{Broker, BrokerError};
use crate::broker::schedules::ScheduleTerms;
use crate::new_ids::NewIds;

pub enum Creating {
    Created(ScheduleId),
    IdTaken {
        owner: ClientId,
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
        let client = self.broker.connection().client();

        match self.broker.schedule(id).await {
            Ok(existing) => {
                let existing = existing.value();
                if existing.seeker() == client && existing.terms().same_as(terms) {
                    return Creating::Created(id);
                }
                return Creating::IdTaken {
                    owner: existing.seeker().clone(),
                    next_id: self.new_ids.schedule_id(),
                };
            }
            Err(error) if error.is_refused_as("not_found") => {}
            Err(error) => return Creating::Failed(error),
        }

        match self.broker.save_schedule(id, terms).await {
            Ok(saved) => Creating::Created(saved.value().id()),
            Err(error) => Creating::Failed(error),
        }
    }
}
