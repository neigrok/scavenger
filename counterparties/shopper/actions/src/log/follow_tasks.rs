use counterparty::placing::ids::Seq;
use counterparty::placing::log::{Cursor, EventKind};
use counterparty::placing::orders::Answer;
use counterparty::placing::port::{Broker, BrokerError};
use shopper_domain::batch::{Batch, Write};
use shopper_domain::candidate::{FindingPlace, ItemId};
use shopper_domain::listing::Listing;
use shopper_domain::market::Market;
use shopper_domain::search::{CounterpartyId, OrderId, SourceState};
use shopper_domain::task::TaskState;
use shopper_domain::task_search::{Sought, TaskSearch};
use shopper_domain::watch::WatchId;
use time::OffsetDateTime;
use tracing::warn;

use crate::findings::Findings;
use crate::repositories::{
    Batches, CommitError, CursorRepository, ListingRepository, StoreError, TaskRepository,
    TaskSearchRepository, WatchScheduleRepository,
};
use crate::watches::record::{RecordSchedule, RecordScheduleError};

#[derive(Debug, thiserror::Error)]
pub enum FollowTasksError {
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskFollowed {
    Read { events: usize },
    AnotherLog,
}

pub struct FollowTasks<'a> {
    broker: &'a dyn Broker,
    cursor: &'a dyn CursorRepository,
    searches: &'a dyn TaskSearchRepository,
    listings: &'a dyn ListingRepository,
    tasks: &'a dyn TaskRepository,
    watches: &'a dyn WatchScheduleRepository,
    batches: &'a dyn Batches,
}

impl<'a> FollowTasks<'a> {
    const PAGE: usize = 500;

    pub fn new(
        broker: &'a dyn Broker,
        cursor: &'a dyn CursorRepository,
        searches: &'a dyn TaskSearchRepository,
        listings: &'a dyn ListingRepository,
        tasks: &'a dyn TaskRepository,
        watches: &'a dyn WatchScheduleRepository,
        batches: &'a dyn Batches,
    ) -> Self {
        Self {
            broker,
            cursor,
            searches,
            listings,
            tasks,
            watches,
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
        let (events, cursor) = page.into_parts();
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
            if self.take(event.seq(), kind, now).await? {
                read += 1;
            }
        }
        self.cursor.put(&cursor).await?;
        Ok(TaskFollowed::Read { events: read })
    }

    async fn take(
        &self,
        seq: Seq,
        kind: &EventKind,
        now: OffsetDateTime,
    ) -> Result<bool, StoreError> {
        match kind {
            EventKind::OfferAnswered {
                order,
                counterparty,
                answer,
                reason,
            } => {
                let order = OrderId::new(order.uuid());
                let Some(search) = self.searches.find(order).await? else {
                    return Ok(false);
                };
                if !search.is_open() {
                    return Ok(true);
                }
                let counterparty = CounterpartyId::new(counterparty.as_str());
                let state = match answer {
                    Answer::Yes => SourceState::Looking,
                    Answer::No => SourceState::NotForThis {
                        reason: reason.clone().unwrap_or_default(),
                    },
                };
                self.update_search(search, |search| {
                    search.heard_from(&counterparty, state.clone())
                })
                .await?;
                Ok(true)
            }
            EventKind::OfferLooked {
                order,
                counterparty,
                missed,
            } => {
                let order = OrderId::new(order.uuid());
                let Some(search) = self.searches.find(order).await? else {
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
                self.update_search(search, |search| {
                    search.heard_from(&counterparty, state.clone())
                })
                .await?;
                Ok(true)
            }
            EventKind::FindingPosted(posted) => {
                let finding = posted.finding(seq);
                let order = OrderId::new(finding.order_id().uuid());
                let Some(search) = self.searches.find(order).await? else {
                    return Ok(false);
                };
                if !search.is_open() {
                    return Ok(true);
                }
                let now_from_finding = finding.envelope().observed_at();
                match search.sought() {
                    Sought::Report { .. } => {
                        let report =
                            Findings::new(self.broker).report(&finding).await.map_err(|error| {
                                StoreError::new("read a report", &error.to_string())
                            })?;
                        if let Some(report) = report {
                            self.update_search(search, |search| search.reported(&report)).await?;
                        }
                    }
                    Sought::Market { segment } => {
                        if Findings::is_market(&finding) {
                            let counterparty = CounterpartyId::new(finding.holder().as_str());
                            let place = FindingPlace::new(order, finding.n());
                            let market = Market::new(
                                segment.id(),
                                counterparty.clone(),
                                finding.envelope().title(),
                                place,
                                now_from_finding,
                            );
                            let mut batch = Batch::new();
                            batch.write(Write::Market(market));
                            if let Some(updated) = self.brought(search.clone(), &counterparty) {
                                batch.write(Write::ChangedSearch(updated));
                            }
                            self.batches.commit(&batch).await.map_err(|error| {
                                StoreError::new("keep a told market", &error.to_string())
                            })?;
                        }
                    }
                    Sought::Listings { .. } => {
                        if Findings::is_market(&finding) || Findings::is_report(&finding) {
                            return Ok(true);
                        }
                        let counterparty = CounterpartyId::new(finding.holder().as_str());
                        let place = FindingPlace::new(order, finding.n());
                        let item = ItemId::recognized(
                            &counterparty,
                            finding.envelope().reference(),
                            finding.envelope().web_url(),
                            finding.envelope().title(),
                            place,
                        );
                        let number = self.listings.next_number(search.task()).await?;
                        let listing = Listing::new(
                            search.task(),
                            number,
                            item,
                            counterparty.clone(),
                            place,
                            finding.envelope().title(),
                            finding.envelope().web_url(),
                        );
                        let is_new = self
                            .listings
                            .by_task(search.task())
                            .await?
                            .iter()
                            .all(|kept| kept.item() != item);
                        let mut batch = Batch::new();
                        batch.write(Write::Listing(listing));
                        if let Some(updated) = self.brought(search.clone(), &counterparty) {
                            batch.write(Write::ChangedSearch(updated));
                        }
                        if is_new
                            && search.is_watch()
                            && let Some(task) = self.tasks.find(search.task()).await?
                            && task.state() == TaskState::Watching
                            && task
                                .watch_wakes_at()
                                .is_none_or(|at| at > now + time::Duration::minutes(5))
                        {
                            let waking =
                                task.with_watch_wake(Some(now + time::Duration::minutes(5)));
                            batch.write(Write::ChangedTask(waking));
                        }
                        self.batches.commit(&batch).await.map_err(|error| {
                            StoreError::new("keep a listing", &error.to_string())
                        })?;
                    }
                }
                Ok(true)
            }
            EventKind::OrderEnded { order, .. } => {
                let order = OrderId::new(order.uuid());
                let Some(search) = self.searches.find(order).await? else {
                    return Ok(false);
                };
                if search.is_open() {
                    self.update_search(search, |search| search.closed(now)).await?;
                }
                Ok(true)
            }
            EventKind::CounterpartyUnregistered(counterparty) => {
                let id = CounterpartyId::new(counterparty.id().as_str());
                let open = self.searches.open().await?;
                for search in open {
                    let has = search.sources().iter().any(|s| {
                        s.counterparty() == &id
                            && !matches!(
                                s.state(),
                                SourceState::Done | SourceState::NotForThis { .. }
                            )
                    });
                    if has {
                        self.update_search(search, |search| {
                            search.heard_from(
                                &id,
                                SourceState::NotForThis {
                                    reason: "no longer registered".to_owned(),
                                },
                            )
                        })
                        .await?;
                    }
                }
                Ok(false)
            }
            EventKind::ScheduleChanged { schedule, .. } => {
                let id = WatchId::new(schedule.uuid());
                if self.watches.find(id).await?.is_none() {
                    return Ok(false);
                }
                let record = RecordSchedule::new(
                    self.broker,
                    self.watches,
                    self.searches,
                    self.tasks,
                    self.batches,
                );
                match record.from_broker(id, now).await {
                    Ok(_) => Ok(true),
                    Err(RecordScheduleError::Store(error)) => Err(error),
                    Err(RecordScheduleError::Broker(error)) => {
                        Err(StoreError::new("record a watch run", &error.to_string()))
                    }
                }
            }
            EventKind::CounterpartyRegistered(_)
            | EventKind::OrderPublished { .. }
            | EventKind::SlotsReserved { .. }
            | EventKind::SlotReleased { .. } => Ok(false),
        }
    }

    fn brought(&self, search: TaskSearch, counterparty: &CounterpartyId) -> Option<TaskSearch> {
        let next = search.clone().brought_by(counterparty);
        (next.version() != search.version()).then_some(next)
    }

    async fn update_search(
        &self,
        mut search: TaskSearch,
        change: impl Fn(TaskSearch) -> TaskSearch,
    ) -> Result<(), StoreError> {
        for _ in 0..3 {
            let updated = change(search.clone());
            let mut batch = Batch::new();
            batch.write(Write::ChangedSearch(updated.clone()));
            match self.batches.commit(&batch).await {
                Ok(()) => return Ok(()),
                Err(CommitError::OutdatedSearch(_)) => {
                    let Some(fresh) = self.searches.find(search.order()).await? else {
                        return Ok(());
                    };
                    search = fresh;
                }
                Err(error) => {
                    return Err(StoreError::new(
                        "keep a search's source",
                        &error.to_string(),
                    ));
                }
            }
        }
        Ok(())
    }
}
