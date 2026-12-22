use async_trait::async_trait;
use bytes::Bytes;
use futures_util::{StreamExt, stream};
use reqwest::StatusCode;
use reqwest::header::HeaderValue;
use time::macros::datetime;
use time::{Duration, OffsetDateTime};
use tokio::sync::Mutex;

use crate::placing::counterparties::{Counterparty, CounterpartyState};
use crate::placing::findings::{
    Envelope, FileDownload, Finding, FindingFilter, FindingPosted, StoredFile,
};
use crate::placing::ids::{ClientId, FileName, LogId, OrderId, ScheduleId, Seq};
use crate::placing::log::{Cursor, EventKind, EventPage, LoggedEvent};
use crate::placing::orders::{
    Answer, Answered, NewOrder, Offer, Order, OrderEnd, OrderFilter, OrderRead, OrderState,
    Summary, Thread,
};
use crate::placing::port::{AsOf, Broker, BrokerError, Connection, Listed, Window};
use crate::placing::schedules::{
    Schedule, ScheduleFilter, SchedulePhase, ScheduleState, ScheduleTerms,
};
use crate::placing::slots::{Slot, SlotEnd};

const NOW: OffsetDateTime = datetime!(2026-01-01 10:00 UTC);

// a finding as a counterparty posts it, each of its files a short text that is its sha256 too
#[derive(Clone)]
pub struct FakeFinding {
    counterparty: String,
    order: OrderId,
    n: u64,
    series: Option<ScheduleId>,
    title: String,
    reference: Option<String>,
    files: Vec<(StoredFile, String)>,
}

impl FakeFinding {
    pub fn new(counterparty: &str, order: OrderId, n: u64, title: &str) -> Self {
        Self {
            counterparty: counterparty.to_owned(),
            order,
            n,
            series: None,
            title: title.to_owned(),
            reference: None,
            files: Vec::new(),
        }
    }

    pub fn with_series(self, series: ScheduleId) -> Self {
        Self {
            series: Some(series),
            ..self
        }
    }

    pub fn with_reference(self, reference: &str) -> Self {
        Self {
            reference: Some(reference.to_owned()),
            ..self
        }
    }

    pub fn with_file(mut self, name: &str, role: &str, text: &str) -> Self {
        let Ok(name) = FileName::new(name.to_owned()) else {
            unreachable!("{name} can't name a file");
        };
        let media_type = match role {
            "photo" => "image/jpeg",
            _ => "text/plain",
        };
        let file = StoredFile::new(
            name,
            media_type.to_owned(),
            text.len() as u64,
            text.to_owned(),
            Some(role.to_owned()),
        );
        self.files.push((file, text.to_owned()));

        self
    }

    pub fn posted(&self) -> FindingPosted {
        let files = self.files.iter().map(|(file, _)| file.clone()).collect();
        let url = self.reference.as_ref().map(|named| format!("https://shop.test/{named}"));
        let envelope = Envelope::new(NOW, self.title.clone(), url, self.reference.clone());

        FindingPosted::new(
            self.order,
            self.n,
            ClientId::new(self.counterparty.clone()),
            self.series,
            envelope,
            files,
        )
    }
}

struct FakeSchedule {
    id: ScheduleId,
    terms: ScheduleTerms,
    state: ScheduleState,
    current_order: Option<OrderId>,
}

// a broker in memory: each order is offered to its counterparties by the same answers, and its log holds what was published,
// cancelled, posted and said, in turn; it keeps every order an owner publishes or cancels, and runs a schedule only when asked
pub struct FakeBroker {
    connection: Connection,
    counterparties: Vec<(Counterparty, Option<Answered>)>,
    orders: Mutex<Vec<Order>>,
    schedules: Mutex<Vec<FakeSchedule>>,
    log_id: Mutex<LogId>,
    log: Mutex<Vec<EventKind>>,
    findings: Mutex<Vec<FakeFinding>>,
    failures: Mutex<Vec<(String, BrokerError)>>,
    asked: Mutex<Vec<String>>,
}

impl FakeBroker {
    pub fn new(
        connection: Connection,
        counterparties: Vec<(Counterparty, Option<Answered>)>,
    ) -> Self {
        Self {
            connection,
            counterparties,
            orders: Mutex::new(Vec::new()),
            schedules: Mutex::new(Vec::new()),
            log_id: Mutex::new(LogId::new("big-log".to_owned())),
            log: Mutex::new(Vec::new()),
            findings: Mutex::new(Vec::new()),
            failures: Mutex::new(Vec::new()),
            asked: Mutex::new(Vec::new()),
        }
    }

    // the next call by this name takes effect, and its answer never reaches the owner
    pub async fn lose_answer_to(&self, call: &str) {
        let lost = BrokerError::Unreachable {
            broker: self.connection.broker().clone(),
            reason: format!("the answer to {call} was lost"),
        };

        self.failures.lock().await.push((call.to_owned(), lost));
    }

    // the next call by this name is one the broker itself fails at
    pub async fn break_down_at(&self, call: &str) {
        let message = format!("the broker broke down at {call}");
        let broken = refused(StatusCode::INTERNAL_SERVER_ERROR, "internal", message);

        self.failures.lock().await.push((call.to_owned(), broken));
    }

    pub async fn post(&self, finding: &FakeFinding) {
        self.findings.lock().await.push(finding.clone());
        self.happen(EventKind::FindingPosted(finding.posted())).await;
    }

    pub async fn happen(&self, kind: EventKind) {
        self.log.lock().await.push(kind);
    }

    // the broker is given a new database, whose log is another and which holds nothing from before
    pub async fn lose_database(&self) {
        *self.log_id.lock().await = LogId::new("small-log".to_owned());
        self.log.lock().await.clear();
        self.orders.lock().await.clear();
        self.schedules.lock().await.clear();
        self.findings.lock().await.clear();
    }

    pub async fn asked(&self) -> Vec<String> {
        self.asked.lock().await.clone()
    }

    fn schedule_view(&self, stored: &FakeSchedule) -> Schedule {
        let phase = match stored.state {
            ScheduleState::Running => SchedulePhase::Running {
                next_fire_at: NOW + Duration::hours(6),
            },
            ScheduleState::Paused => SchedulePhase::Paused,
            ScheduleState::Ended => SchedulePhase::Ended,
        };
        Schedule::new(
            stored.id,
            self.connection.client().clone(),
            stored.terms.clone(),
            phase,
            stored.current_order,
            None,
        )
    }

    async fn answer<T>(&self, call: &str, answer: T) -> Result<T, BrokerError> {
        let mut failures = self.failures.lock().await;
        let Some(at) = failures.iter().position(|(failing, _)| failing == call) else {
            return Ok(answer);
        };
        let (_, failure) = failures.remove(at);

        Err(failure)
    }
}

fn refused(status: StatusCode, code: &str, message: String) -> BrokerError {
    BrokerError::Refused {
        status,
        code: code.to_owned(),
        message,
    }
}

#[async_trait]
impl Broker for FakeBroker {
    fn connection(&self) -> &Connection {
        &self.connection
    }

    async fn log_end(&self) -> Result<Cursor, BrokerError> {
        let last = self.log.lock().await.len() as u64;

        Ok(Cursor::new(
            Seq::new(last),
            self.log_id.lock().await.clone(),
        ))
    }

    // the n-th event happened n minutes in; a read with nothing after its cursor is held a while
    async fn events(&self, cursor: &Cursor, limit: usize) -> Result<EventPage, BrokerError> {
        let end = self.log_end().await?;
        if cursor.log_id() != end.log_id() || cursor.after() > end.after() {
            return Err(BrokerError::CursorUnknown {
                last_seq: end.after(),
                log_id: end.log_id().clone(),
            });
        }
        if cursor.after() == end.after() {
            tokio::time::sleep(std::time::Duration::from_secs(25)).await;
        }

        let log = self.log.lock().await;
        let events = (1..)
            .zip(log.iter())
            .filter(|(seq, _)| *seq > cursor.after().value())
            .take(limit)
            .map(|(seq, kind)| {
                let at = NOW + Duration::minutes(seq as i64);

                LoggedEvent::new(Seq::new(seq), at, kind.clone())
            })
            .collect::<Vec<_>>();
        let next_after = events.last().map_or(cursor.after(), LoggedEvent::seq);

        Ok(EventPage::new(
            events,
            Cursor::new(next_after, end.log_id().clone()),
        ))
    }

    async fn counterparties(
        &self,
        state: Option<CounterpartyState>,
        window: Window,
    ) -> Result<Listed<Counterparty>, BrokerError> {
        let asked_for = self
            .counterparties
            .iter()
            .map(|(counterparty, _)| counterparty)
            .filter(|counterparty| state.is_none_or(|state| counterparty.state() == state))
            .cloned()
            .collect::<Vec<_>>();
        let total = asked_for.len() as u64;
        let page = asked_for
            .into_iter()
            .skip(window.offset() as usize)
            .take(window.limit() as usize)
            .collect();

        Ok(Listed::new(page, total, Seq::new(500)))
    }

    async fn findings(
        &self,
        filter: &FindingFilter,
        window: Window,
    ) -> Result<Listed<Finding>, BrokerError> {
        let findings = self.findings.lock().await;
        let posted = findings.iter().map(FakeFinding::posted);
        let admitted = posted.filter(|posted| filter.admits(posted)).collect::<Vec<_>>();
        let page = admitted.iter().skip(window.offset() as usize).take(window.limit() as usize);
        let page = page.map(|posted| posted.finding(Seq::new(0)));

        Ok(Listed::new(
            page.collect(),
            admitted.len() as u64,
            Seq::new(0),
        ))
    }

    async fn orders(
        &self,
        filter: &OrderFilter,
        window: Window,
    ) -> Result<Listed<Order>, BrokerError> {
        let orders = self.orders.lock().await;
        let listed = orders.iter().filter(|order| filter.lists(order));
        let page = listed.clone().skip(window.offset() as usize).take(window.limit() as usize);

        Ok(Listed::new(
            page.cloned().collect(),
            listed.count() as u64,
            Seq::new(0),
        ))
    }

    async fn order(&self, order: OrderId) -> Result<OrderRead, BrokerError> {
        let orders = self.orders.lock().await;
        let Some(stored) = orders.iter().find(|stored| stored.id() == order) else {
            let message = format!("order {}", order.uuid());
            return Err(refused(StatusCode::NOT_FOUND, "not_found", message));
        };

        let offers = self
            .counterparties
            .iter()
            .map(|(counterparty, answered)| {
                Offer::new(counterparty.id().clone(), NOW, answered.clone(), 0, 0)
            })
            .collect::<Vec<_>>();
        let answered = |answer: Option<Answer>| {
            let given = offers.iter().map(|offer| offer.answered().map(Answered::answer));
            given.filter(|given| *given == answer).count() as u64
        };
        let summary = Summary::new(
            answered(Some(Answer::Yes)),
            answered(Some(Answer::No)),
            answered(None),
            0,
            0,
        );

        Ok(OrderRead::new(
            stored.clone(),
            offers,
            summary,
            Seq::new(500),
        ))
    }

    async fn threads(
        &self,
        _: Option<OrderState>,
        _: Window,
    ) -> Result<Listed<Thread>, BrokerError> {
        unreachable!("a counterparty reads the orders it placed, not threads")
    }

    async fn thread(&self, _: OrderId) -> Result<AsOf<Thread>, BrokerError> {
        unreachable!("a counterparty reads the orders it placed, not threads")
    }

    async fn slots(&self, _: OrderId, _: Window) -> Result<Listed<Slot>, BrokerError> {
        unreachable!("this broker's slots are read one by one")
    }

    async fn slot(&self, order: OrderId, n: u64) -> Result<AsOf<Slot>, BrokerError> {
        let findings = self.findings.lock().await;
        let Some(stored) = findings.iter().find(|stored| stored.order == order && stored.n == n)
        else {
            let message = format!("slot {n} of order {}", order.uuid());
            return Err(refused(StatusCode::NOT_FOUND, "not_found", message));
        };

        let finding = stored.posted().finding(Seq::new(1));
        let ready = SlotEnd::Ready {
            at: NOW,
            envelope: finding.envelope().clone(),
            posted_seq: finding.posted_seq(),
        };
        let slot = Slot::new(
            order,
            n,
            finding.holder().clone(),
            finding.files().to_vec(),
            NOW,
            Some(ready),
        );

        Ok(AsOf::new(slot, Seq::new(500)))
    }

    async fn schedules(
        &self,
        filter: &ScheduleFilter,
        window: Window,
    ) -> Result<Listed<Schedule>, BrokerError> {
        let pairs = filter.pairs();
        let state = pairs
            .iter()
            .find(|(name, _)| *name == "state")
            .and_then(|(_, value)| ScheduleState::parsed(value));
        let owner = pairs
            .iter()
            .find(|(name, _)| *name == "owner")
            .map(|(_, value)| ClientId::new(value.clone()));
        let schedules = self.schedules.lock().await;
        let listed = schedules
            .iter()
            .filter(|stored| state.is_none_or(|state| stored.state == state))
            .filter(|_| owner.as_ref().is_none_or(|owner| owner == self.connection.client()))
            .map(|stored| self.schedule_view(stored))
            .collect::<Vec<_>>();
        let page = listed
            .iter()
            .skip(window.offset() as usize)
            .take(window.limit() as usize)
            .cloned()
            .collect::<Vec<_>>();
        Ok(Listed::new(page, listed.len() as u64, Seq::new(500)))
    }

    async fn schedule(&self, schedule: ScheduleId) -> Result<AsOf<Schedule>, BrokerError> {
        let schedules = self.schedules.lock().await;
        let Some(stored) = schedules.iter().find(|stored| stored.id == schedule) else {
            let message = format!("schedule {}", schedule.uuid());
            return Err(refused(StatusCode::NOT_FOUND, "not_found", message));
        };
        Ok(AsOf::new(self.schedule_view(stored), Seq::new(500)))
    }

    async fn save_schedule(
        &self,
        schedule: ScheduleId,
        terms: &ScheduleTerms,
    ) -> Result<AsOf<Schedule>, BrokerError> {
        let mut schedules = self.schedules.lock().await;
        let stored = match schedules.iter().position(|stored| stored.id == schedule) {
            Some(at) => {
                let stored = &schedules[at];
                let same = stored.terms.cron() == terms.cron()
                    && stored.terms.active_for() == terms.active_for()
                    && stored.terms.template().same_as(terms.template());
                if !same && stored.state == ScheduleState::Ended {
                    let message = format!("schedule {} has ended", schedule.uuid());
                    return Err(refused(StatusCode::CONFLICT, "schedule_ended", message));
                }
                if !same {
                    schedules[at].terms = terms.clone();
                }
                &schedules[at]
            }
            None => {
                schedules.push(FakeSchedule {
                    id: schedule,
                    terms: terms.clone(),
                    state: ScheduleState::Running,
                    current_order: None,
                });
                let at = schedules.len() - 1;
                &schedules[at]
            }
        };
        let answer = AsOf::new(self.schedule_view(stored), Seq::new(500));
        let state = stored.state;
        drop(schedules);
        self.happen(EventKind::ScheduleChanged { schedule, state }).await;
        Ok(answer)
    }

    async fn pause_schedule(&self, schedule: ScheduleId) -> Result<AsOf<Schedule>, BrokerError> {
        let mut schedules = self.schedules.lock().await;
        let Some(stored) = schedules.iter_mut().find(|stored| stored.id == schedule) else {
            let message = format!("schedule {}", schedule.uuid());
            return Err(refused(StatusCode::NOT_FOUND, "not_found", message));
        };
        if stored.state == ScheduleState::Ended {
            let message = format!("schedule {} has ended", schedule.uuid());
            return Err(refused(StatusCode::CONFLICT, "schedule_ended", message));
        }
        stored.state = ScheduleState::Paused;
        let answer = self.schedule_view(stored);
        drop(schedules);
        self.happen(EventKind::ScheduleChanged {
            schedule,
            state: ScheduleState::Paused,
        })
        .await;
        Ok(AsOf::new(answer, Seq::new(500)))
    }

    async fn resume_schedule(&self, schedule: ScheduleId) -> Result<AsOf<Schedule>, BrokerError> {
        let mut schedules = self.schedules.lock().await;
        let Some(stored) = schedules.iter_mut().find(|stored| stored.id == schedule) else {
            let message = format!("schedule {}", schedule.uuid());
            return Err(refused(StatusCode::NOT_FOUND, "not_found", message));
        };
        if stored.state == ScheduleState::Ended {
            let message = format!("schedule {} has ended", schedule.uuid());
            return Err(refused(StatusCode::CONFLICT, "schedule_ended", message));
        }
        stored.state = ScheduleState::Running;
        let answer = self.schedule_view(stored);
        drop(schedules);
        self.happen(EventKind::ScheduleChanged {
            schedule,
            state: ScheduleState::Running,
        })
        .await;
        Ok(AsOf::new(answer, Seq::new(500)))
    }

    async fn run_schedule(
        &self,
        schedule: ScheduleId,
        order: OrderId,
    ) -> Result<AsOf<Schedule>, BrokerError> {
        let mut orders = self.orders.lock().await;
        let mut schedules = self.schedules.lock().await;
        let Some(stored) = schedules.iter_mut().find(|stored| stored.id == schedule) else {
            let message = format!("schedule {}", schedule.uuid());
            return Err(refused(StatusCode::NOT_FOUND, "not_found", message));
        };
        match stored.state {
            ScheduleState::Paused => {
                let message = format!("schedule {} is paused", schedule.uuid());
                return Err(refused(StatusCode::CONFLICT, "schedule_paused", message));
            }
            ScheduleState::Ended => {
                let message = format!("schedule {} has ended", schedule.uuid());
                return Err(refused(StatusCode::CONFLICT, "schedule_ended", message));
            }
            ScheduleState::Running => {}
        }
        if let Some(present) = orders.iter().find(|present| present.id() == order) {
            if present.series() == Some(schedule) {
                let answer = self.schedule_view(stored);
                return Ok(AsOf::new(answer, Seq::new(500)));
            }
            let message = format!("order {} is another", order.uuid());
            return Err(refused(StatusCode::CONFLICT, "id_conflict", message));
        }
        let published = Order::new(
            order,
            self.connection.client().clone(),
            Some(schedule),
            NOW,
            NOW + Duration::minutes(15),
            stored.terms.template().clone(),
            None,
        );
        orders.push(published);
        stored.current_order = Some(order);
        let answer = self.schedule_view(stored);
        drop(schedules);
        drop(orders);
        self.happen(EventKind::OrderPublished {
            order,
            owner: self.connection.client().clone(),
            audience: self.counterparties.len(),
        })
        .await;
        self.happen(EventKind::ScheduleChanged {
            schedule,
            state: ScheduleState::Running,
        })
        .await;
        Ok(AsOf::new(answer, Seq::new(500)))
    }

    async fn end_schedule(&self, schedule: ScheduleId) -> Result<(), BrokerError> {
        let mut schedules = self.schedules.lock().await;
        let Some(stored) = schedules.iter_mut().find(|stored| stored.id == schedule) else {
            let message = format!("schedule {}", schedule.uuid());
            return Err(refused(StatusCode::NOT_FOUND, "not_found", message));
        };
        let was_ended = stored.state == ScheduleState::Ended;
        stored.state = ScheduleState::Ended;
        drop(schedules);
        if !was_ended {
            self.happen(EventKind::ScheduleChanged {
                schedule,
                state: ScheduleState::Ended,
            })
            .await;
        }
        Ok(())
    }

    // one published before is published still, when it is the same to the last word
    async fn publish(&self, order: &NewOrder) -> Result<OrderRead, BrokerError> {
        let content = order.content().text();
        self.asked.lock().await.push(format!("publish {content}"));

        let mut orders = self.orders.lock().await;
        match orders.iter().find(|stored| stored.id() == order.id()) {
            Some(stored) => {
                let owner = self.connection.client();
                let is_same = stored.is_published_from(order, owner)
                    && stored.active_until() == order.active_until();
                if !is_same {
                    let message = format!("order {} is another", order.id().uuid());
                    return Err(refused(StatusCode::CONFLICT, "id_taken", message));
                }
            }
            None => {
                let published = Order::new(
                    order.id(),
                    self.connection.client().clone(),
                    None,
                    NOW,
                    order.active_until(),
                    order.content().clone(),
                    None,
                );
                orders.push(published.with_serves(order.serves()));
                let published = EventKind::OrderPublished {
                    order: order.id(),
                    owner: self.connection.client().clone(),
                    audience: self.counterparties.len(),
                };
                self.happen(published).await;
            }
        }
        drop(orders);

        let published = self.order(order.id()).await?;
        self.answer("publish", published).await
    }

    async fn cancel(&self, order: OrderId) -> Result<OrderRead, BrokerError> {
        let mut orders = self.orders.lock().await;
        let Some(stored) = orders.iter_mut().find(|stored| stored.id() == order) else {
            let message = format!("order {}", order.uuid());
            return Err(refused(StatusCode::NOT_FOUND, "not_found", message));
        };

        let content = stored.content().text();
        self.asked.lock().await.push(format!("cancel {content}"));
        match stored.state() {
            OrderState::Active => {
                let cancelled = Order::new(
                    order,
                    stored.owner().clone(),
                    None,
                    stored.published_at(),
                    stored.active_until(),
                    stored.content().clone(),
                    Some(OrderEnd::Cancelled { at: NOW }),
                );
                *stored = cancelled.with_serves(stored.serves());
                let state = OrderState::Cancelled;
                self.happen(EventKind::OrderEnded { order, state }).await;
            }
            OrderState::Cancelled => {}
            OrderState::Expired => {
                let message = format!("order {}", order.uuid());
                return Err(refused(StatusCode::CONFLICT, "order_not_active", message));
            }
        }
        drop(orders);

        let cancelled = self.order(order).await?;
        self.answer("cancel", cancelled).await
    }

    async fn file(
        &self,
        order: OrderId,
        n: u64,
        name: &FileName,
    ) -> Result<FileDownload, BrokerError> {
        let findings = self.findings.lock().await;
        let found = findings
            .iter()
            .filter(|stored| stored.order == order && stored.n == n)
            .flat_map(|stored| &stored.files)
            .find(|(file, _)| file.name() == name);
        let Some((_, text)) = found else {
            let message = format!("{} in slot {n} of order {}", name.as_str(), order.uuid());
            return Err(refused(StatusCode::NOT_FOUND, "not_found", message));
        };

        let bytes = Bytes::from(text.clone());
        let size = bytes.len() as u64;

        let download = FileDownload::new(
            HeaderValue::from_static("text/plain"),
            Some(size),
            stream::iter([Ok(bytes)]).boxed(),
        );

        self.answer("file", download).await
    }
}
