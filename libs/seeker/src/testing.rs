use async_trait::async_trait;
use bytes::Bytes;
use futures_util::{StreamExt, stream};
use reqwest::StatusCode;
use reqwest::header::HeaderValue;
use time::macros::datetime;
use time::{Duration, OffsetDateTime};
use tokio::sync::Mutex;

use crate::finders::{Finder, FinderState};
use crate::findings::{Envelope, FileDownload, Finding, FindingFilter, FindingPosted, StoredFile};
use crate::ids::{ClientId, FileName, LogId, OrderId, ScheduleId, Seq};
use crate::log::{Cursor, EventKind, EventPage, LoggedEvent};
use crate::orders::{
    Answer, Answered, NewOrder, Offer, Order, OrderEnd, OrderFilter, OrderRead, OrderState, Summary,
};
use crate::port::{AsOf, Broker, BrokerError, Connection, Listed, Window};
use crate::schedules::{Schedule, ScheduleFilter, SchedulePhase, ScheduleState, ScheduleTerms};
use crate::slots::{Slot, SlotEnd};

const NOW: OffsetDateTime = datetime!(2026-01-01 10:00 UTC);
const NEXT_FIRE: OffsetDateTime = datetime!(2026-01-02 06:00 UTC);
const ACTIVE_UNTIL: OffsetDateTime = datetime!(2026-01-03 10:00 UTC);

// a finding as a finder posts it, each of its files a short text that is its sha256 too
#[derive(Clone)]
pub struct FakeFinding {
    finder: String,
    order: OrderId,
    n: u64,
    series: Option<ScheduleId>,
    title: String,
    reference: Option<String>,
    files: Vec<(StoredFile, String)>,
}

impl FakeFinding {
    pub fn new(finder: &str, order: OrderId, n: u64, title: &str) -> Self {
        Self {
            finder: finder.to_owned(),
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
            ClientId::new(self.finder.clone()),
            self.series,
            envelope,
            files,
        )
    }
}

// a broker in memory, keeping every call a seeker makes: its schedules run when asked and never by the clock, each
// order is offered to its finders, who answered it as told, and its log holds the findings they posted
pub struct FakeBroker {
    connection: Connection,
    finders: Vec<(Finder, Option<Answered>)>,
    schedules: Mutex<Vec<Schedule>>,
    orders: Mutex<Vec<Order>>,
    log_id: Mutex<LogId>,
    findings: Mutex<Vec<FakeFinding>>,
    lost: Mutex<Vec<String>>,
    asked: Mutex<Vec<String>>,
}

impl FakeBroker {
    pub fn new(connection: Connection, finders: Vec<(Finder, Option<Answered>)>) -> Self {
        Self {
            connection,
            finders,
            schedules: Mutex::new(Vec::new()),
            orders: Mutex::new(Vec::new()),
            log_id: Mutex::new(LogId::new("big-log".to_owned())),
            findings: Mutex::new(Vec::new()),
            lost: Mutex::new(Vec::new()),
            asked: Mutex::new(Vec::new()),
        }
    }

    // the next call by this name takes effect, and its answer never reaches the seeker
    pub async fn lose_answer_to(&self, call: &str) {
        self.lost.lock().await.push(call.to_owned());
    }

    pub async fn post(&self, finding: &FakeFinding) {
        self.findings.lock().await.push(finding.clone());
    }

    // the broker is given a new database, whose log is another and which holds nothing from before
    pub async fn lose_database(&self) {
        *self.log_id.lock().await = LogId::new("small-log".to_owned());
        self.schedules.lock().await.clear();
        self.orders.lock().await.clear();
        self.findings.lock().await.clear();
    }

    pub async fn asked(&self) -> Vec<String> {
        self.asked.lock().await.clone()
    }

    pub async fn published(&self) -> Vec<Order> {
        self.orders.lock().await.clone()
    }

    async fn answer<T>(&self, call: &str, answer: T) -> Result<T, BrokerError> {
        let mut lost = self.lost.lock().await;
        let Some(at) = lost.iter().position(|lost| lost == call) else {
            return Ok(answer);
        };
        lost.remove(at);

        Err(BrokerError::Unreachable {
            broker: self.connection.broker().clone(),
            reason: format!("the answer to {call} was lost"),
        })
    }

    async fn move_schedule(
        &self,
        schedule: ScheduleId,
        phase: SchedulePhase,
    ) -> Result<AsOf<Schedule>, BrokerError> {
        let mut schedules = self.schedules.lock().await;
        let Some(stored) = schedules.iter_mut().find(|stored| stored.id() == schedule) else {
            return Err(refused(StatusCode::NOT_FOUND, "not_found", schedule));
        };
        if stored.state() == ScheduleState::Ended && phase != SchedulePhase::Ended {
            return Err(refused(StatusCode::CONFLICT, "schedule_ended", schedule));
        }

        *stored = Schedule::new(
            schedule,
            stored.seeker().clone(),
            stored.terms().clone(),
            phase,
            stored.current_order(),
            None,
        );

        Ok(AsOf::new(stored.clone(), Seq::new(500)))
    }
}

fn refused(status: StatusCode, code: &str, schedule: ScheduleId) -> BrokerError {
    BrokerError::Refused {
        status,
        code: code.to_owned(),
        message: format!("schedule {}", schedule.uuid()),
    }
}

#[async_trait]
impl Broker for FakeBroker {
    fn connection(&self) -> &Connection {
        &self.connection
    }

    async fn log_end(&self) -> Result<Cursor, BrokerError> {
        let last = self.findings.lock().await.len() as u64;

        Ok(Cursor::new(
            Seq::new(last),
            self.log_id.lock().await.clone(),
        ))
    }

    // the n-th event is the n-th finding, posted n minutes in; a read with nothing after its cursor is held a while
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

        let findings = self.findings.lock().await;
        let events = (1..)
            .zip(findings.iter())
            .filter(|(seq, _)| *seq > cursor.after().value())
            .take(limit)
            .map(|(seq, finding)| {
                let at = NOW + Duration::minutes(seq as i64);

                LoggedEvent::new(
                    Seq::new(seq),
                    at,
                    EventKind::FindingPosted(finding.posted()),
                )
            })
            .collect::<Vec<_>>();
        let next_after = events.last().map_or(cursor.after(), LoggedEvent::seq);

        Ok(EventPage::new(
            events,
            Cursor::new(next_after, end.log_id().clone()),
        ))
    }

    async fn finders(
        &self,
        state: Option<FinderState>,
        window: Window,
    ) -> Result<Listed<Finder>, BrokerError> {
        let asked_for = self
            .finders
            .iter()
            .map(|(finder, _)| finder)
            .filter(|finder| state.is_none_or(|state| finder.state() == state))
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

    async fn findings(&self, _: &FindingFilter, _: Window) -> Result<Listed<Finding>, BrokerError> {
        unreachable!("this broker's finders post no findings")
    }

    async fn orders(&self, _: &OrderFilter, _: Window) -> Result<Listed<Order>, BrokerError> {
        unreachable!("this broker's orders are read one by one")
    }

    async fn order(&self, order: OrderId) -> Result<OrderRead, BrokerError> {
        let orders = self.orders.lock().await;
        let Some(stored) = orders.iter().find(|stored| stored.id() == order) else {
            return Err(BrokerError::Refused {
                status: StatusCode::NOT_FOUND,
                code: "not_found".to_owned(),
                message: format!("order {}", order.uuid()),
            });
        };

        let offers = self
            .finders
            .iter()
            .map(|(finder, answered)| Offer::new(finder.id().clone(), NOW, answered.clone(), 0, 0))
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

    async fn slots(&self, _: OrderId, _: Window) -> Result<Listed<Slot>, BrokerError> {
        unreachable!("this broker's slots are read one by one")
    }

    async fn slot(&self, order: OrderId, n: u64) -> Result<AsOf<Slot>, BrokerError> {
        let findings = self.findings.lock().await;
        let Some(stored) = findings.iter().find(|stored| stored.order == order && stored.n == n)
        else {
            return Err(BrokerError::Refused {
                status: StatusCode::NOT_FOUND,
                code: "not_found".to_owned(),
                message: format!("slot {n} of order {}", order.uuid()),
            });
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
        _: &ScheduleFilter,
        _: Window,
    ) -> Result<Listed<Schedule>, BrokerError> {
        unreachable!("this broker's schedules are read one by one")
    }

    async fn schedule(&self, schedule: ScheduleId) -> Result<AsOf<Schedule>, BrokerError> {
        let schedules = self.schedules.lock().await;
        let Some(stored) = schedules.iter().find(|stored| stored.id() == schedule) else {
            return Err(refused(StatusCode::NOT_FOUND, "not_found", schedule));
        };

        Ok(AsOf::new(stored.clone(), Seq::new(500)))
    }

    async fn save_schedule(
        &self,
        schedule: ScheduleId,
        terms: &ScheduleTerms,
    ) -> Result<AsOf<Schedule>, BrokerError> {
        self.asked.lock().await.push(format!(
            "save {:?} for {}: {}",
            terms.cron(),
            terms.active_for(),
            terms.template().text()
        ));

        let mut schedules = self.schedules.lock().await;
        let saved = match schedules.iter().position(|stored| stored.id() == schedule) {
            Some(at) => {
                let stored = schedules.remove(at);
                let same = stored.terms().template().same_as(terms.template())
                    && stored.terms().cron() == terms.cron()
                    && stored.terms().active_for() == terms.active_for();
                if stored.state() == ScheduleState::Ended && !same {
                    schedules.insert(at, stored);
                    return Err(refused(StatusCode::CONFLICT, "schedule_ended", schedule));
                }

                Schedule::new(
                    schedule,
                    stored.seeker().clone(),
                    terms.clone(),
                    stored.phase(),
                    stored.current_order(),
                    None,
                )
            }
            None => Schedule::new(
                schedule,
                self.connection.client().clone(),
                terms.clone(),
                SchedulePhase::Running {
                    next_fire_at: NEXT_FIRE,
                },
                None,
                None,
            ),
        };
        schedules.push(saved.clone());

        self.answer("save", AsOf::new(saved, Seq::new(500))).await
    }

    async fn pause_schedule(&self, schedule: ScheduleId) -> Result<AsOf<Schedule>, BrokerError> {
        self.asked.lock().await.push("pause".to_owned());
        let paused = self.move_schedule(schedule, SchedulePhase::Paused).await?;

        self.answer("pause", paused).await
    }

    async fn resume_schedule(&self, schedule: ScheduleId) -> Result<AsOf<Schedule>, BrokerError> {
        self.asked.lock().await.push("resume".to_owned());
        let running = SchedulePhase::Running {
            next_fire_at: NEXT_FIRE,
        };
        let resumed = self.move_schedule(schedule, running).await?;

        self.answer("resume", resumed).await
    }

    async fn run_schedule(
        &self,
        schedule: ScheduleId,
        order: OrderId,
    ) -> Result<AsOf<Schedule>, BrokerError> {
        self.asked.lock().await.push("run".to_owned());

        let mut schedules = self.schedules.lock().await;
        let mut orders = self.orders.lock().await;
        let Some(stored) = schedules.iter_mut().find(|stored| stored.id() == schedule) else {
            return Err(refused(StatusCode::NOT_FOUND, "not_found", schedule));
        };
        // a run whose order is there already has happened
        if orders.iter().any(|published| published.id() == order) {
            return self.answer("run", AsOf::new(stored.clone(), Seq::new(500))).await;
        }
        match stored.state() {
            ScheduleState::Running => {}
            ScheduleState::Paused => {
                return Err(refused(StatusCode::CONFLICT, "schedule_paused", schedule));
            }
            ScheduleState::Ended => {
                return Err(refused(StatusCode::CONFLICT, "schedule_ended", schedule));
            }
        }

        for published in orders.iter_mut() {
            if published.series() == Some(schedule) && published.state() == OrderState::Active {
                *published = Order::new(
                    published.id(),
                    published.seeker().clone(),
                    published.series(),
                    published.published_at(),
                    published.active_until(),
                    published.content().clone(),
                    Some(OrderEnd::Cancelled { at: NOW }),
                );
            }
        }
        orders.push(Order::new(
            order,
            stored.seeker().clone(),
            Some(schedule),
            NOW,
            ACTIVE_UNTIL,
            stored.terms().template().clone(),
            None,
        ));
        *stored = Schedule::new(
            schedule,
            stored.seeker().clone(),
            stored.terms().clone(),
            stored.phase(),
            Some(order),
            None,
        );

        self.answer("run", AsOf::new(stored.clone(), Seq::new(500))).await
    }

    async fn end_schedule(&self, schedule: ScheduleId) -> Result<(), BrokerError> {
        self.asked.lock().await.push("end".to_owned());
        self.move_schedule(schedule, SchedulePhase::Ended).await?;

        self.answer("end", ()).await
    }

    async fn publish(&self, _: &NewOrder) -> Result<OrderRead, BrokerError> {
        unreachable!("this broker publishes only its schedules' orders")
    }

    async fn cancel(&self, _: OrderId) -> Result<OrderRead, BrokerError> {
        unreachable!("this broker's orders are cancelled by the next run")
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
            return Err(BrokerError::Refused {
                status: StatusCode::NOT_FOUND,
                code: "not_found".to_owned(),
                message: format!("{} in slot {n} of order {}", name.as_str(), order.uuid()),
            });
        };

        let bytes = Bytes::from(text.clone());
        let size = bytes.len() as u64;

        Ok(FileDownload::new(
            HeaderValue::from_static("text/plain"),
            Some(size),
            stream::iter([Ok(bytes)]).boxed(),
        ))
    }
}
