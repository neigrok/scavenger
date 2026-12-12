use broker_domain::client::ClientId;
use broker_domain::schedule::{Schedule, ScheduleError, ScheduleId};

use crate::store::{AsOf, Snapshot, Store, StoreError};
use crate::write_turn::WriteTurn;

pub struct ResumeSchedule<'a> {
    store: &'a dyn Store,
}

#[derive(Debug, thiserror::Error)]
pub enum ResumeScheduleError {
    #[error("no schedule {}", .0.value())]
    NotFound(ScheduleId),
    #[error(transparent)]
    Refused(#[from] ScheduleError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl<'a> ResumeSchedule<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        seeker: &ClientId,
        id: ScheduleId,
    ) -> Result<AsOf<Schedule>, ResumeScheduleError> {
        let turn = WriteTurn::begin(self.store).await?;

        let now = turn.now();
        let Some(schedule) = turn.schedules().find(id).await? else {
            return Err(ResumeScheduleError::NotFound(id));
        };
        let resumed = schedule.resume(seeker, now)?;

        let (schedule, batch) = resumed.into_parts();
        let events_seq = turn.commit(batch).await?;

        Ok(AsOf::new(schedule, events_seq, now))
    }
}
