use counterparty::placing::findings::Finding;
use counterparty::placing::ids::Seq;
use counterparty::placing::log::{Cursor, EventKind};
use counterparty::placing::orders::Answer;
use counterparty::placing::port::{Broker, BrokerError};
use shopper_domain::batch::{Batch, Write};
use shopper_domain::listing::{FindingPlace, ItemId, Listing};
use shopper_domain::market::shelf::Shelf;
use shopper_domain::search::{CounterpartyId, OrderId, SourceState};
use shopper_domain::task::TaskState;
use shopper_domain::task_search::{Sought, TaskSearch};
use shopper_domain::watch::WatchId;
use time::{Duration, OffsetDateTime};
use tracing::warn;

use crate::findings::Findings;
use crate::repositories::{Batches, CommitError, CursorRepository, PersonRepository, StoreError};
use crate::searches::close_searches::CloseSearches;
use crate::tasks::TaskTables;
use crate::watches::record::{RecordSchedule, RecordScheduleError};

#[derive(Debug, thiserror::Error)]
pub enum FollowTasksError {
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error("what the broker's log tells can't be kept: {0}")]
    Commit(#[from] CommitError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskFollowed {
    Read { events: usize },
    AnotherLog,
}

// takes what the broker's log tells of the tasks' searches and watches, a page at a time. An event is passed only once it is
// kept, so an outage loses none, and what came before it isn't taken again
pub struct FollowTasks<'a> {
    broker: &'a dyn Broker,
    cursor: &'a dyn CursorRepository,
    tables: TaskTables<'a>,
    people: &'a dyn PersonRepository,
    batches: &'a dyn Batches,
}

impl<'a> FollowTasks<'a> {
    const PAGE: usize = 500;
    // what a watching task's looks bring is read together
    const GATHERS: Duration = Duration::minutes(5);

    pub fn new(
        broker: &'a dyn Broker,
        cursor: &'a dyn CursorRepository,
        tables: TaskTables<'a>,
        people: &'a dyn PersonRepository,
        batches: &'a dyn Batches,
    ) -> Self {
        Self {
            broker,
            cursor,
            tables,
            people,
            batches,
        }
    }

    pub async fn run(&self, now: OffsetDateTime) -> Result<TaskFollowed, FollowTasksError> {
        let cursor = match self.cursor.find().await? {
            Some(cursor) => cursor,
            None => self.broker.log_end().await?,
        };
        let page = match self.broker.events(&cursor, Self::PAGE).await {
            Ok(page) => page,
            Err(BrokerError::CursorUnknown { log_id, .. }) => {
                self.cursor.put(&Cursor::new(Seq::new(0), log_id)).await?;
                return Ok(TaskFollowed::AnotherLog);
            }
            Err(error) => return Err(error.into()),
        };
        let (events, page_end) = page.into_parts();
        let mut followed = cursor;
        let mut read = 0;
        for event in &events {
            let kind = match event.kind() {
                Ok(kind) => kind,
                Err(unreadable) => {
                    warn!(
                        seq = event.seq().value(),
                        event = unreadable.name(),
                        reason = unreadable.reason(),
                        "the shopper passed over an event it can't read"
                    );
                    continue;
                }
            };

            let is_read = loop {
                match self.take(event.seq(), kind, now).await {
                    Ok(is_read) => break is_read,
                    Err(FollowTasksError::Commit(error)) if error.is_outdated() => continue,
                    Err(FollowTasksError::Broker(error)) if !error.is_outage() => {
                        warn!(seq = event.seq().value(), %error, "the shopper passed over an event it can't follow");
                        break false;
                    }
                    Err(error) => {
                        self.cursor.put(&followed).await?;
                        return Err(error);
                    }
                }
            };
            if is_read {
                read += 1;
            }
            followed = Cursor::new(event.seq(), page_end.log_id().clone());
        }
        self.cursor.put(&page_end).await?;
        Ok(TaskFollowed::Read { events: read })
    }

    async fn take(
        &self,
        seq: Seq,
        kind: &EventKind,
        now: OffsetDateTime,
    ) -> Result<bool, FollowTasksError> {
        match kind {
            EventKind::OfferAnswered {
                order,
                counterparty,
                answer,
                reason,
            } => {
                let order = OrderId::new(order.uuid());
                let Some(search) = self.tables.searches.find(order).await? else {
                    return Ok(false);
                };
                if !search.is_open() {
                    return Ok(true);
                }
                let counterparty = CounterpartyId::new(counterparty.as_str());
                let heard = match answer {
                    Answer::Yes => search.taken_by(&counterparty, reason.clone()),
                    Answer::No => {
                        let reason = reason.clone().unwrap_or_default();
                        search.heard_from(&counterparty, SourceState::NotForThis { reason })
                    }
                };
                self.keep(heard).await?;
                Ok(true)
            }
            EventKind::OfferLooked {
                order,
                counterparty,
                missed,
            } => {
                let order = OrderId::new(order.uuid());
                let Some(search) = self.tables.searches.find(order).await? else {
                    return Ok(false);
                };
                if !search.is_open() {
                    return Ok(true);
                }
                let counterparty = CounterpartyId::new(counterparty.as_str());
                let state = match missed {
                    None => SourceState::Done,
                    Some(reason) => SourceState::Failing {
                        reason: reason.clone(),
                    },
                };
                self.keep(search.heard_from(&counterparty, state)).await?;
                Ok(true)
            }
            EventKind::FindingPosted(posted) => {
                let finding = posted.finding(seq);
                let order = OrderId::new(finding.order_id().uuid());
                let Some(search) = self.tables.searches.find(order).await? else {
                    return Ok(false);
                };

                match search.sought() {
                    Sought::Report { .. } => {
                        let report = Findings::new(self.broker).report(&finding).await?;
                        if let Some(report) = report {
                            self.keep(search.reported(&report)).await?;
                        }
                    }
                    Sought::Listings { .. } => {
                        if Findings::is_roll(&finding) {
                            self.take_roll(&search, &finding).await?;
                        } else if !Findings::is_report(&finding) {
                            self.take_offer(search, &finding, now).await?;
                        }
                    }
                }
                Ok(true)
            }
            EventKind::OrderEnded { order, .. } => {
                let order = OrderId::new(order.uuid());
                if self.tables.searches.find(order).await?.is_none() {
                    return Ok(false);
                }

                CloseSearches::new(self.tables, self.people, self.batches)
                    .close(order, now)
                    .await?;
                Ok(true)
            }
            EventKind::CounterpartyUnregistered(counterparty) => {
                let id = CounterpartyId::new(counterparty.id().as_str());
                let open = self.tables.searches.open().await?;
                for search in open {
                    let has = search.sources().iter().any(|s| {
                        s.counterparty() == &id
                            && !matches!(
                                s.state(),
                                SourceState::Done | SourceState::NotForThis { .. }
                            )
                    });
                    if has {
                        let gone = SourceState::NotForThis {
                            reason: "no longer registered".to_owned(),
                        };
                        self.keep(search.heard_from(&id, gone)).await?;
                    }
                }
                Ok(false)
            }
            EventKind::ScheduleChanged { schedule, .. } => {
                let id = WatchId::new(schedule.uuid());
                if self.tables.schedules.find(id).await?.is_none() {
                    return Ok(false);
                }
                let record = RecordSchedule::new(
                    self.broker,
                    self.tables.schedules,
                    self.tables.searches,
                    self.tables.tasks,
                    self.batches,
                );
                match record.from_broker(id, now).await {
                    Ok(_) => Ok(true),
                    Err(RecordScheduleError::Store(error)) => Err(error.into()),
                    Err(RecordScheduleError::Broker(error)) => Err(error.into()),
                }
            }
            EventKind::CounterpartyRegistered(_)
            | EventKind::OrderPublished { .. }
            | EventKind::SlotsReserved { .. }
            | EventKind::SlotReleased { .. } => Ok(false),
        }
    }

    // an offer is kept as it is told now, whether its search is over or not: one found before may have changed its price
    async fn take_offer(
        &self,
        search: TaskSearch,
        finding: &Finding,
        now: OffsetDateTime,
    ) -> Result<(), FollowTasksError> {
        let envelope = finding.envelope();
        let counterparty = CounterpartyId::new(finding.holder().as_str());
        let place = FindingPlace::new(search.order(), finding.n());
        let item = ItemId::recognized(
            &counterparty,
            envelope.reference(),
            envelope.web_url(),
            envelope.title(),
            place,
        );
        let offer = Findings::new(self.broker).offer(finding).await?;

        let known = self.tables.listings.find_item(search.task(), item).await?;
        let listing = match known.clone() {
            Some(known) => {
                known.delivered_again(place, envelope.title(), envelope.web_url(), offer)
            }
            None => Listing::new(
                search.task(),
                self.tables.listings.next_number(search.task()).await?,
                item,
                counterparty.clone(),
                place,
                envelope.title(),
                envelope.web_url(),
            )
            .with_offer(offer),
        };
        let is_news = known.as_ref() != Some(&listing);

        let mut batch = Batch::new();
        if is_news {
            batch.write(Write::Listing(listing));
        }
        let brought = search.clone().brought_by(&counterparty);
        if search.is_open() && brought.version() != search.version() {
            batch.write(Write::ChangedSearch(brought));
        }
        let wakes_at = now + Self::GATHERS;
        if is_news
            && search.is_scheduled()
            && let Some(task) = self.tables.tasks.find(search.task()).await?
            && task.state() == TaskState::Watching
            && task.watch_wakes_at().is_none_or(|at| at > wakes_at)
        {
            batch.write(Write::ChangedTask(task.waking_at(wakes_at)));
        }

        Ok(self.batches.commit(&batch).await?)
    }

    // only a search that runs again and again has a shelf to compare a roll with
    async fn take_roll(
        &self,
        search: &TaskSearch,
        finding: &Finding,
    ) -> Result<(), FollowTasksError> {
        let Some(watch) = search.schedule() else {
            return Ok(());
        };
        let Some(roll) = Findings::new(self.broker).roll(finding).await? else {
            return Ok(());
        };

        let counterparty = CounterpartyId::new(finding.holder().as_str());
        let shelf = match self.tables.shelves.find(watch, &counterparty).await? {
            Some(shelf) => shelf.with_roll(&roll),
            None => Shelf::new(watch, search.task(), counterparty, &roll),
        };

        let mut batch = Batch::new();
        batch.write(Write::Shelf(shelf));
        Ok(self.batches.commit(&batch).await?)
    }

    async fn keep(&self, search: TaskSearch) -> Result<(), CommitError> {
        let mut batch = Batch::new();
        batch.write(Write::ChangedSearch(search));

        self.batches.commit(&batch).await
    }
}

#[cfg(test)]
mod tests {
    use counterparty::placing::ids::{ClientId, OrderId as BrokerOrder};
    use counterparty::placing::port::Connection;
    use counterparty::placing::testing::{FakeBroker, FakeFinding};
    use shopper_domain::buying::value::{Value, Variable};
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::people::{Person, TelegramId};
    use shopper_domain::task::{Task, TaskId};
    use shopper_domain::watch::{WatchCadence, WatchId};
    use time::Duration;
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::testing::FakeErrands;

    #[tokio::test]
    async fn an_offer_found_again_is_kept_as_it_is_told_now_past_a_broken_broker_and_wakes_its_watch()
     {
        let store = FakeErrands::new();
        let john = Person::new("John Doe", TelegramId::new(100));
        let asked = MessageId::new(TelegramId::new(1), john.telegram(), MessageNumber::new(1));
        let now = datetime!(2026-01-01 10:00 UTC);

        let id = TaskId::new(Uuid::from_u128(5));
        let watching = Task::new(id, john.telegram(), "A sofa", "Grey", asked)
            .reported(false, 0)
            .unwrap()
            .watched(WatchCadence::Daily, now + Duration::days(30), 0)
            .unwrap();
        let watch = WatchId::new(Uuid::from_u128(7));
        let order = Uuid::from_u128(6);
        let search = TaskSearch::scheduled(OrderId::new(order), id, "Grey sofa", "{}", watch, now);
        let mut batch = Batch::new();
        batch.write(Write::NewTask(watching));
        batch.write(Write::NewSearch(search));
        store.commit(&batch).await.unwrap();

        let connection = Connection::new(
            "http://broker.test/".parse().unwrap(),
            ClientId::new("shopper".to_owned()),
        );
        let broker = FakeBroker::new(connection, Vec::new());
        store.put(&broker.log_end().await.unwrap()).await.unwrap();
        let sofa = |n: u64, sheet: &str| {
            FakeFinding::new("big-shop", BrokerOrder::new(order), n, "Grey sofa")
                .with_reference("sofa")
                .with_file("offer.json", "offer", sheet)
        };
        let dear =
            r#"{"price":{"amount":"1000","currency":"AED"},"attributes":{"width_cm":200.5}}"#;
        let cheaper =
            r#"{"price":{"amount":"800","currency":"AED"},"attributes":{"washable":true}}"#;

        let follow = FollowTasks::new(&broker, &store, store.tables(), &store, &store);
        broker.post(&sofa(1, dear)).await;
        follow.run(now).await.unwrap();
        broker.post(&sofa(2, dear)).await;
        broker.post(&sofa(3, cheaper)).await;
        broker.break_down_at("file").await;
        let broken = follow.run(now).await.unwrap_err().to_string();
        let followed = follow.run(now + Duration::hours(1)).await.unwrap();

        assert_eq!(broken, "internal: the broker broke down at file");
        assert_eq!(followed, TaskFollowed::Read { events: 2 });

        let listings = store.tables().listings.by_task(id).await.unwrap();
        let kept = listings.iter().map(|listing| {
            let price = listing.offer().price().map(ToString::to_string);
            (listing.number().value(), listing.place().slot(), price)
        });
        assert_eq!(
            kept.collect::<Vec<_>>(),
            [(1, 3, Some("800 AED".to_owned()))]
        );
        assert_eq!(
            listings[0].offer().attributes().iter().collect::<Vec<_>>(),
            [(&Variable::new("washable"), &Value::Flag(true))]
        );
        assert_eq!(
            store.tasks().await[0].watch_wakes_at(),
            Some(now + Duration::minutes(5))
        );
    }

    #[tokio::test]
    async fn a_roll_of_a_watched_search_fills_its_shelf_and_is_no_listing_to_read() {
        let store = FakeErrands::new();
        let john = TelegramId::new(100);
        let asked = MessageId::new(TelegramId::new(1), john, MessageNumber::new(1));
        let now = datetime!(2026-01-01 10:00 UTC);

        let id = TaskId::new(Uuid::from_u128(5));
        let watching = Task::new(id, john, "A sofa", "Grey", asked)
            .reported(false, 0)
            .unwrap()
            .watched(WatchCadence::Daily, now + Duration::days(30), 0)
            .unwrap();
        let watch = WatchId::new(Uuid::from_u128(7));
        let order = Uuid::from_u128(6);
        let search = TaskSearch::scheduled(OrderId::new(order), id, "Grey sofa", "{}", watch, now);
        let mut batch = Batch::new();
        batch.write(Write::NewTask(watching));
        batch.write(Write::NewSearch(search));
        store.commit(&batch).await.unwrap();

        let connection = Connection::new(
            "http://broker.test/".parse().unwrap(),
            ClientId::new("shopper".to_owned()),
        );
        let broker = FakeBroker::new(connection, Vec::new());
        store.put(&broker.log_end().await.unwrap()).await.unwrap();

        let order = BrokerOrder::new(order);
        let roll = FakeFinding::new("big-shop", order, 1, "Roll: 2 listings").with_file(
            "roll.json",
            "roll",
            r#"{"whole":true,"refs":["lamp","sofa"]}"#,
        );
        let sofa = FakeFinding::new("big-shop", order, 2, "Grey sofa").with_reference("sofa");
        broker.post(&roll).await;
        broker.post(&sofa).await;
        FollowTasks::new(&broker, &store, store.tables(), &store, &store).run(now).await.unwrap();

        let listings = store.tables().listings.by_task(id).await.unwrap();
        let shelves = store.shelves().await;
        let listed = shelves[0].ads().iter().map(|ad| ad.item()).collect::<Vec<_>>();
        assert_eq!(
            listings.iter().map(|listing| listing.title()).collect::<Vec<_>>(),
            ["Grey sofa"]
        );
        assert_eq!((shelves.len(), shelves[0].watch()), (1, watch));
        assert_eq!((listed.len(), shelves[0].is_whole()), (2, true));
        assert!(listed.contains(&listings[0].item()));
    }
}
