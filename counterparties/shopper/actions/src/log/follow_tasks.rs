use counterparty::placing::ids::Seq;
use counterparty::placing::log::{Cursor, EventKind};
use counterparty::placing::orders::Answer;
use counterparty::placing::port::{Broker, BrokerError};
use shopper_domain::batch::{Batch, Write};
use shopper_domain::listing::{FindingPlace, ItemId, Listing};
use shopper_domain::market::Market;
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

// takes what the broker's log tells of the tasks' searches and watches, a page at a time. The page is passed only once
// each of its events is kept, so an outage loses none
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

            let is_read = loop {
                match self.take(event.seq(), kind, now).await {
                    Ok(is_read) => break is_read,
                    Err(FollowTasksError::Commit(error)) if error.is_outdated() => continue,
                    Err(FollowTasksError::Broker(error)) if !error.is_outage() => {
                        warn!(seq = event.seq().value(), %error, "the shopper passed over an event it can't follow");
                        break false;
                    }
                    Err(error) => return Err(error),
                }
            };
            if is_read {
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
                let state = match answer {
                    Answer::Yes => SourceState::Looking,
                    Answer::No => SourceState::NotForThis {
                        reason: reason.clone().unwrap_or_default(),
                    },
                };
                self.keep(search.heard_from(&counterparty, state)).await?;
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
                if !search.is_open() {
                    return Ok(true);
                }
                let now_from_finding = finding.envelope().observed_at();
                match search.sought() {
                    Sought::Report { .. } => {
                        let report = Findings::new(self.broker).report(&finding).await?;
                        if let Some(report) = report {
                            self.keep(search.reported(&report)).await?;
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
                            self.batches.commit(&batch).await?;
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
                        let number = self.tables.listings.next_number(search.task()).await?;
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
                            .tables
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
                        let wakes_at = now + Self::GATHERS;
                        if is_new
                            && search.is_scheduled()
                            && let Some(task) = self.tables.tasks.find(search.task()).await?
                            && task.state() == TaskState::Watching
                            && task.watch_wakes_at().is_none_or(|at| at > wakes_at)
                        {
                            batch.write(Write::ChangedTask(task.waking_at(wakes_at)));
                        }
                        self.batches.commit(&batch).await?;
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

    fn brought(&self, search: TaskSearch, counterparty: &CounterpartyId) -> Option<TaskSearch> {
        let next = search.clone().brought_by(counterparty);
        (next.version() != search.version()).then_some(next)
    }

    async fn keep(&self, search: TaskSearch) -> Result<(), CommitError> {
        let mut batch = Batch::new();
        batch.write(Write::ChangedSearch(search));

        self.batches.commit(&batch).await
    }
}
