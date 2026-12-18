use std::sync::Arc;
use std::time::Duration;

use broker_actions::files::FileStore;
use broker_actions::orders::end_due_orders::EndDueOrders;
use broker_actions::schedules::run_due_schedules::RunDueSchedules;
use broker_actions::slots::delete_discarded_files::DeleteDiscardedFiles;
use broker_actions::store::Store;
use tokio::time::{MissedTickBehavior, interval};
use tokio_util::sync::CancellationToken;

pub struct Tick {
    store: Arc<dyn Store>,
    files: Arc<dyn FileStore>,
    period: Duration,
    shutdown: CancellationToken,
}

impl Tick {
    pub fn new(
        store: Arc<dyn Store>,
        files: Arc<dyn FileStore>,
        period: Duration,
        shutdown: CancellationToken,
    ) -> Self {
        Self {
            store,
            files,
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

            if let Err(error) = RunDueSchedules::new(&*self.store).run().await {
                tracing::error!(%error, "the tick couldn't run due schedules");
            }

            if let Err(error) = DeleteDiscardedFiles::new(&*self.store, &*self.files).run().await {
                tracing::error!(%error, "the tick couldn't delete discarded files");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use async_trait::async_trait;
    use axum::body::Bytes;
    use broker_actions::counterparties::register_counterparty::RegisterCounterparty;
    use broker_actions::files::{ByteSource, ByteSourceError, FileStore};
    use broker_actions::orders::answer_offer::AnswerOffer;
    use broker_actions::orders::publish_order::PublishOrder;
    use broker_actions::slots::reserve_slots::ReserveSlots;
    use broker_actions::slots::upload_file::UploadFile;
    use broker_actions::store::{Clock, Store};
    use broker_api::WireEvents;
    use broker_domain::client::ClientId;
    use broker_domain::counterparty::Profile;
    use broker_domain::event::Seq;
    use broker_domain::order::{Answer, Content, OrderId, OrderTerms, ReservationId, SlotNumber};
    use broker_files::{LocalFiles, VolumeFreeSpace};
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

    struct Chunks(Vec<Bytes>);

    #[async_trait]
    impl ByteSource for Chunks {
        async fn next_chunk(&mut self) -> Result<Option<Bytes>, ByteSourceError> {
            Ok(self.0.pop())
        }
    }

    #[sqlx::test(migrator = "broker_store::MIGRATOR")]
    async fn the_tick_ends_a_due_order_and_then_deletes_the_files_of_its_open_slots(pool: PgPool) {
        let clock = Arc::new(SteppedClock(Mutex::new(datetime!(2026-01-01 9:00 UTC))));
        let database = Database::new(pool, clock.clone(), Arc::new(WireEvents)).await.unwrap();
        let database = Arc::new(database);
        let folder = tempfile::tempdir().unwrap();
        let files = Arc::new(
            LocalFiles::new(folder.path().to_path_buf(), 0, Arc::new(VolumeFreeSpace))
                .await
                .unwrap(),
        );

        let jane = ClientId::new("jane".to_string());
        let profile = Profile::new("Jane's cars".to_string(), None);
        RegisterCounterparty::new(&*database).run(&jane, profile).await.unwrap();

        let owner = ClientId::new("john".to_string());
        let order_id = OrderId::new(Uuid::from_u128(1));
        let content = Content::new("{}".to_string(), "{}".to_string());
        let terms = OrderTerms::new(datetime!(2026-01-01 9:30 UTC), content);
        PublishOrder::new(&*database).run(&owner, order_id, terms, None).await.unwrap();

        let reservation_id = ReservationId::new(Uuid::from_u128(2));
        AnswerOffer::new(&*database).run(&jane, order_id, Answer::Yes, None).await.unwrap();
        ReserveSlots::new(&*database).run(&jane, order_id, reservation_id, 1).await.unwrap();
        let mut photo = Chunks(vec![Bytes::from("a photo")]);
        UploadFile::new(&*database, &*files)
            .run(
                &jane,
                order_id,
                SlotNumber::new(1),
                "photo.jpg",
                "image/jpeg".to_string(),
                &mut photo,
            )
            .await
            .unwrap();
        let kept_while_open = files.keys().await.unwrap().len();

        let shutdown = CancellationToken::new();
        let tick = Tick::new(
            database.clone(),
            files.clone(),
            Duration::from_millis(10),
            shutdown.clone(),
        );
        let ticking = tokio::spawn(tick.run());
        *clock.0.lock().unwrap() = datetime!(2026-01-01 9:30 UTC);
        let deleted = timeout(Duration::from_secs(5), async {
            while !files.keys().await.unwrap().is_empty() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        shutdown.cancel();
        ticking.await.unwrap();

        let snapshot = database.read().await.unwrap();
        let listed = snapshot.events().list_after(Seq::new(4), &[], 10).await.unwrap();
        let events = listed.events();
        let kinds: Vec<&str> = events.iter().map(|event| event.kind().name()).collect();
        let discarded = snapshot.slot_files().list_discarded(10).await.unwrap();
        assert_eq!(kept_while_open, 1);
        assert!(deleted.is_ok());
        assert_eq!(kinds, ["order.ended"]);
        assert_eq!(discarded, []);
    }
}
