use broker_domain::schedule::Schedule;

use crate::repositories::{Listed, Page, ScheduleFilter};
use crate::store::{AsOf, Store, StoreError};

pub struct ListSchedules<'a> {
    store: &'a dyn Store,
}

impl<'a> ListSchedules<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        filter: &ScheduleFilter,
        page: Page,
    ) -> Result<AsOf<Listed<Schedule>>, StoreError> {
        let snapshot = self.store.read().await?;

        let schedules = snapshot.schedules().list(filter, page).await?;

        Ok(AsOf::new(schedules, snapshot.events_seq(), snapshot.now()))
    }
}
