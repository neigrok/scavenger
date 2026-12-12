use broker_domain::client::ClientId;
use broker_domain::schedule::{Saved, Schedule, ScheduleError, ScheduleId, ScheduleTerms};

use crate::store::{AsOf, Snapshot, Store, StoreError};
use crate::write_turn::WriteTurn;

pub struct PutSchedule<'a> {
    store: &'a dyn Store,
}

#[derive(Debug, thiserror::Error)]
pub enum PutScheduleError {
    #[error(transparent)]
    Refused(#[from] ScheduleError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl<'a> PutSchedule<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        seeker: &ClientId,
        id: ScheduleId,
        terms: ScheduleTerms,
    ) -> Result<AsOf<Saved>, PutScheduleError> {
        let turn = WriteTurn::begin(self.store).await?;

        let now = turn.now();
        let existing = turn.schedules().find(id).await?;
        let saved = Schedule::save(existing, id, seeker, terms, now)?;

        let (saved, batch) = saved.into_parts();
        let events_seq = turn.commit(batch).await?;

        Ok(AsOf::new(saved, events_seq, now))
    }
}
