use broker_domain::schedule::{Schedule, ScheduleId};

use crate::store::{AsOf, Store, StoreError};

pub struct GetSchedule<'a> {
    store: &'a dyn Store,
}

impl<'a> GetSchedule<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(&self, id: ScheduleId) -> Result<Option<AsOf<Schedule>>, StoreError> {
        let snapshot = self.store.read().await?;

        let schedule = snapshot.schedules().find(id).await?;

        Ok(schedule.map(|schedule| AsOf::new(schedule, snapshot.events_seq(), snapshot.now())))
    }
}
