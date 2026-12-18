use crate::store::{Snapshot, Store, StoreError};
use crate::write_turn::WriteTurn;

pub struct RunDueSchedules<'a> {
    store: &'a dyn Store,
}

impl<'a> RunDueSchedules<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(&self) -> Result<(), StoreError> {
        let due = {
            let snapshot = self.store.read().await?;
            snapshot.schedules().list_due(snapshot.now()).await?
        };

        for schedule in due {
            let turn = WriteTurn::begin(self.store).await?;

            let now = turn.now();
            let Some(schedule) = turn.schedules().find(schedule.id()).await? else {
                continue;
            };
            let Some(run) = schedule.due_run(now) else {
                continue;
            };
            let run_order = turn.orders().find(run.order_id()).await?;
            let current_order = match schedule.current_order() {
                Some(order_id) => turn.orders().find(order_id).await?,
                None => None,
            };
            let counterparties = turn.counterparties().all().await?;
            let ran = schedule.run(run, run_order, current_order, &counterparties, now);

            let (_, batch) = ran.into_parts();
            turn.commit(batch).await?;
        }

        Ok(())
    }
}
