use broker_domain::client::ClientId;
use broker_domain::order::OrderId;
use broker_domain::schedule::{RunError, Schedule, ScheduleId};

use crate::store::{AsOf, Snapshot, Store, StoreError};
use crate::write_turn::WriteTurn;

pub struct RunSchedule<'a> {
    store: &'a dyn Store,
}

#[derive(Debug, thiserror::Error)]
pub enum RunScheduleError {
    #[error("no schedule {}", .0.value())]
    NotFound(ScheduleId),
    #[error(transparent)]
    Refused(#[from] RunError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl<'a> RunSchedule<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        owner: &ClientId,
        id: ScheduleId,
        order_id: OrderId,
    ) -> Result<AsOf<Schedule>, RunScheduleError> {
        let turn = WriteTurn::begin(self.store).await?;

        let now = turn.now();
        let Some(schedule) = turn.schedules().find(id).await? else {
            return Err(RunScheduleError::NotFound(id));
        };
        let run_order = turn.orders().find(order_id).await?;
        let current_order = match schedule.current_order() {
            Some(current_id) => turn.orders().find(current_id).await?,
            None => None,
        };
        let counterparties = turn.counterparties().all().await?;
        let ran = schedule.run_now(
            owner,
            order_id,
            run_order,
            current_order,
            &counterparties,
            now,
        )?;

        let (schedule, batch) = ran.into_parts();
        let events_seq = turn.commit(batch).await?;

        Ok(AsOf::new(schedule, events_seq, now))
    }
}
