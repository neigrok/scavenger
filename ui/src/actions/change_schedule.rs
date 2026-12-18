use counterparty::placing::ids::ScheduleId;
use counterparty::placing::port::{Broker, BrokerError};
use counterparty::placing::schedules::{ScheduleTerms, Unmovable};

pub enum Changing {
    Changed(ScheduleId),
    Unmovable(Unmovable),
    Failed(BrokerError),
}

pub struct ChangeSchedule<'a> {
    broker: &'a dyn Broker,
}

impl<'a> ChangeSchedule<'a> {
    pub fn new(broker: &'a dyn Broker) -> Self {
        Self { broker }
    }

    pub async fn run(&self, id: ScheduleId, terms: &ScheduleTerms) -> Changing {
        let client = self.broker.connection().client();

        let current = match self.broker.schedule(id).await {
            Ok(current) => current,
            Err(error) => return Changing::Failed(error),
        };
        if let Err(unmovable) = current.value().movable_by(client) {
            return Changing::Unmovable(unmovable);
        }

        match self.broker.save_schedule(id, terms).await {
            Ok(saved) => Changing::Changed(saved.value().id()),
            Err(error) => Changing::Failed(error),
        }
    }
}
