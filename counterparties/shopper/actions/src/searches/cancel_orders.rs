use counterparty::placing::ids::OrderId as BrokerOrderId;
use counterparty::placing::port::Broker;
use shopper_domain::batch::{Batch, Write};
use shopper_domain::task::TaskState;
use time::OffsetDateTime;

use crate::repositories::{Batches, CommitError, StoreError, TaskRepository, TaskSearchRepository};

// cancels the open orders of stopped, reported or failed tasks, tried again until the broker confirms
pub struct CancelOrders<'a> {
    searches: &'a dyn TaskSearchRepository,
    tasks: &'a dyn TaskRepository,
    batches: &'a dyn Batches,
    broker: &'a dyn Broker,
}

impl<'a> CancelOrders<'a> {
    pub fn new(
        searches: &'a dyn TaskSearchRepository,
        tasks: &'a dyn TaskRepository,
        batches: &'a dyn Batches,
        broker: &'a dyn Broker,
    ) -> Self {
        Self {
            searches,
            tasks,
            batches,
            broker,
        }
    }

    pub async fn run(&self, now: OffsetDateTime) -> Result<usize, StoreError> {
        let open = self.searches.open().await?;
        let mut canceled = 0;
        for search in open {
            let Some(task) = self.tasks.find(search.task()).await? else {
                continue;
            };
            let task_ended = matches!(
                task.state(),
                TaskState::Stopped | TaskState::Reported | TaskState::Failed
            );
            let replaced_legacy_watch =
                search.is_watch() && !search.is_scheduled() && task.watch_cadence().is_some();
            if !task_ended && !replaced_legacy_watch {
                continue;
            }
            let confirmed =
                match self.broker.cancel(BrokerOrderId::new(search.order().uuid())).await {
                    Ok(_) => true,
                    Err(error)
                        if error.is_refused_as("order_not_active")
                            || error.is_refused_as("not_found") =>
                    {
                        true
                    }
                    Err(_) => false,
                };
            if !confirmed {
                continue;
            }
            let closed = search.closed(now);
            let mut batch = Batch::new();
            batch.write(Write::ChangedSearch(closed));
            match self.batches.commit(&batch).await {
                Ok(()) => canceled += 1,
                Err(CommitError::OutdatedSearch(_)) => {}
                Err(error) => {
                    return Err(StoreError::new(
                        "close a canceled order",
                        &error.to_string(),
                    ));
                }
            }
        }
        Ok(canceled)
    }
}
