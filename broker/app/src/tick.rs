use std::sync::Arc;
use std::time::Duration;

use broker_actions::orders::end_due_orders::EndDueOrders;
use broker_actions::store::Store;
use tokio::time::{MissedTickBehavior, interval};
use tokio_util::sync::CancellationToken;

pub struct Tick {
    store: Arc<dyn Store>,
    period: Duration,
    shutdown: CancellationToken,
}

impl Tick {
    pub fn new(store: Arc<dyn Store>, period: Duration, shutdown: CancellationToken) -> Self {
        Self {
            store,
            period,
            shutdown,
        }
    }

    pub async fn run(self) {
        let mut ticks = interval(self.period);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                _ = ticks.tick() => {}
                () = self.shutdown.cancelled() => return,
            }

            if let Err(error) = EndDueOrders::new(&*self.store).run().await {
                tracing::error!(%error, "the tick couldn't end due orders");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use broker_actions::orders::publish_order::PublishOrder;
    use broker_actions::store::{Clock, Store};
    use broker_api::WireEvents;
    use broker_domain::client::ClientId;
    use broker_domain::event::Seq;
    use broker_domain::order::{Content, OrderId, OrderTerms};
    use broker_store::Database;
    use sqlx::PgPool;
    use sqlx::types::Uuid;
    use time::OffsetDateTime;
    use time::macros::datetime;
    use tokio::time::timeout;
    use tokio_util::sync::CancellationToken;

    use super::Tick;

    struct SteppedClock(Mutex<OffsetDateTime>);

    impl Clock for SteppedClock {
        fn now(&self) -> OffsetDateTime {
            *self.0.lock().unwrap()
        }
    }

    #[sqlx::test(migrator = "broker_store::MIGRATOR")]
    async fn the_tick_ends_a_due_order_with_no_request_to_carry_it(pool: PgPool) {
        let clock = Arc::new(SteppedClock(Mutex::new(datetime!(2026-01-01 9:00 UTC))));
        let database = Database::new(pool, clock.clone(), Arc::new(WireEvents)).await.unwrap();
        let database = Arc::new(database);

        let seeker = ClientId::new("john-seeker".to_string());
        let order_id = OrderId::new(Uuid::from_u128(1));
        let content = Content::new("{}".to_string(), "{}".to_string());
        let terms = OrderTerms::new(datetime!(2026-01-01 9:30 UTC), content);
        PublishOrder::new(&*database).run(&seeker, order_id, terms).await.unwrap();

        let shutdown = CancellationToken::new();
        let tick = Tick::new(
            database.clone(),
            Duration::from_millis(10),
            shutdown.clone(),
        );
        let ticking = tokio::spawn(tick.run());
        *clock.0.lock().unwrap() = datetime!(2026-01-01 9:30 UTC);
        timeout(
            Duration::from_secs(5),
            database.wait_for_events_after(Seq::new(1)),
        )
        .await
        .ok();
        shutdown.cancel();
        ticking.await.unwrap();

        let snapshot = database.read().await.unwrap();
        let events = snapshot.events().list_after(Seq::new(1), &[], 10).await.unwrap();
        let kinds: Vec<&str> = events.iter().map(|event| event.kind().name()).collect();
        assert_eq!(kinds, ["order.ended"]);
    }
}
