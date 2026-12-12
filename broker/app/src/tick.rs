use std::sync::Arc;
use std::time::Duration;

use broker_actions::orders::end_due_orders::EndDueOrders;
use broker_actions::store::Store;
use tokio::time::{MissedTickBehavior, interval};
use tokio_util::sync::CancellationToken;

pub struct Tick {
    store: Arc<dyn Store>,
    shutdown: CancellationToken,
}

impl Tick {
    pub fn new(store: Arc<dyn Store>, shutdown: CancellationToken) -> Self {
        Self { store, shutdown }
    }

    pub async fn run(self) {
        let mut every_second = interval(Duration::from_secs(1));
        every_second.set_missed_tick_behavior(MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                _ = every_second.tick() => {}
                () = self.shutdown.cancelled() => return,
            }

            if let Err(error) = EndDueOrders::new(&*self.store).run().await {
                tracing::error!(%error, "the tick couldn't end due orders");
            }
        }
    }
}
