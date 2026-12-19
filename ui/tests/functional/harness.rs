use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, HeaderValue, Request, StatusCode};
use counterparty::placing::counterparties::{Counterparty, CounterpartyState};
use counterparty::placing::findings::{Envelope, FileDownload, Finding, FindingFilter, StoredFile};
use counterparty::placing::ids::{ClientId, FileName, LogId, OrderId, ScheduleId, Seq};
use counterparty::placing::log::{Cursor, EventPage, LoggedEvent};
use counterparty::placing::orders::{
    Answer, Answered, Content, NewOrder, Offer, Order, OrderEnd, OrderFilter, OrderRead,
    OrderState, Summary, Thread,
};
use counterparty::placing::port::{AsOf, Broker, BrokerError, Connection, Listed, Window};
use counterparty::placing::schedules::{Schedule, ScheduleFilter, SchedulePhase, ScheduleTerms};
use counterparty::placing::slots::Slot;
use futures_util::StreamExt;
use http_body_util::BodyExt;
use time::OffsetDateTime;
use time::macros::datetime;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;
use ui::{Clock, FollowedLog, NewIds, Ui, UiOrigins};
use uuid::Uuid;

pub struct FakeBroker {
    connection: Connection,
    findings: Option<Vec<Finding>>,
    orders: Mutex<Vec<Order>>,
    offers: Vec<Offer>,
    slots: Vec<Slot>,
    schedules: Mutex<Vec<Schedule>>,
    log: Vec<LoggedEvent>,
    failures: Mutex<VecDeque<BrokerError>>,
    new_ids: Arc<CountedIds>,
    asked: Mutex<Vec<String>>,
}

impl FakeBroker {
    pub fn new(findings: Vec<Finding>) -> Self {
        Self {
            connection: Connection::new(
                "http://broker.test/".parse().unwrap(),
                ClientId::new("ui".to_string()),
            ),
            findings: Some(findings),
            orders: Mutex::new(Vec::new()),
            offers: Vec::new(),
            slots: Vec::new(),
            schedules: Mutex::new(Vec::new()),
            log: Vec::new(),
            failures: Mutex::new(VecDeque::new()),
            new_ids: Arc::new(CountedIds {
                made: Mutex::new(0),
            }),
            asked: Mutex::new(Vec::new()),
        }
    }

    pub fn with_log(log: Vec<LoggedEvent>) -> Self {
        Self {
            log,
            ..Self::new(Vec::new())
        }
    }

    pub fn with_schedules(schedules: Vec<Schedule>, orders: Vec<Order>) -> Self {
        Self {
            schedules: Mutex::new(schedules),
            ..Self::with_orders(orders, Vec::new(), Vec::new())
        }
    }

    pub fn with_orders(orders: Vec<Order>, offers: Vec<Offer>, slots: Vec<Slot>) -> Self {
        Self {
            orders: Mutex::new(orders),
            offers,
            slots,
            ..Self::new(Vec::new())
        }
    }

    pub fn unreachable() -> Self {
        Self {
            findings: None,
            ..Self::new(Vec::new())
        }
    }

    pub fn fail_next(&self, error: BrokerError) {
        self.failures.lock().unwrap().push_back(error);
    }

    fn stored_order(&self, order: OrderId) -> Result<OrderRead, BrokerError> {
        let orders = self.orders.lock().unwrap();
        let Some(found) = orders.iter().find(|stored| stored.id() == order) else {
            return Err(BrokerError::Refused {
                status: StatusCode::NOT_FOUND,
                code: "not_found".to_string(),
                message: format!("no order {}", order.uuid()),
            });
        };

        let answered = |answer: Option<Answer>| {
            let answers = self.offers.iter().map(|offer| offer.answered().map(Answered::answer));
            answers.filter(|given| *given == answer).count() as u64
        };
        let summary = Summary::new(
            answered(Some(Answer::Yes)),
            answered(Some(Answer::No)),
            answered(None),
            self.offers.iter().map(Offer::findings).sum(),
            self.offers.iter().map(Offer::slots_open).sum(),
        );
        Ok(OrderRead::new(
            found.clone(),
            self.offers.clone(),
            summary,
            Seq::new(500),
        ))
    }

    pub fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    // an order with the ones serving it, down the chain, each summed up as its read is
    fn thread_of(&self, order: &Order, orders: &[Order]) -> Result<Thread, BrokerError> {
        let serving = orders
            .iter()
            .filter(|serving| serving.serves() == Some(order.id()))
            .map(|serving| self.thread_of(serving, orders))
            .collect::<Result<Vec<_>, _>>()?;
        let summary = self.stored_order(order.id())?.summary();

        Ok(Thread::new(order.clone(), summary, serving))
    }

    fn moved_schedule(
        &self,
        schedule: ScheduleId,
        phase: SchedulePhase,
    ) -> Result<AsOf<Schedule>, BrokerError> {
        if let Some(failure) = self.failures.lock().unwrap().pop_front() {
            return Err(failure);
        }

        let mut schedules = self.schedules.lock().unwrap();
        let Some(at) = schedules.iter().position(|stored| stored.id() == schedule) else {
            return Err(BrokerError::Refused {
                status: StatusCode::NOT_FOUND,
                code: "not_found".to_string(),
                message: format!("no schedule {}", schedule.uuid()),
            });
        };
        let stored = &schedules[at];
        if stored.owner() != self.connection.client() {
            return Err(not_owner(stored));
        }
        if stored.phase() == SchedulePhase::Ended && phase != SchedulePhase::Ended {
            return Err(schedule_ended(stored));
        }

        let stored = schedules.remove(at);
        let moved = Schedule::new(
            schedule,
            stored.owner().clone(),
            stored.terms().clone(),
            phase,
            stored.current_order(),
            stored.last_error().map(str::to_string),
        );
        schedules.insert(at, moved.clone());
        Ok(AsOf::new(moved, Seq::new(501)))
    }

    fn unreachable_error(&self) -> BrokerError {
        BrokerError::Unreachable {
            broker: self.connection.broker().clone(),
            reason: "connection refused".to_string(),
        }
    }
}

#[async_trait]
impl Broker for FakeBroker {
    fn connection(&self) -> &Connection {
        &self.connection
    }

    async fn log_end(&self) -> Result<Cursor, BrokerError> {
        self.asked.lock().unwrap().push("log end".to_string());

        let end = self.log.last().map_or(0, |event| event.seq().value());
        Ok(Cursor::new(
            Seq::new(end),
            LogId::new("big-log".to_string()),
        ))
    }

    async fn events(&self, cursor: &Cursor, limit: usize) -> Result<EventPage, BrokerError> {
        self.asked.lock().unwrap().push(format!(
            "events after {} up to {limit}",
            cursor.after().value()
        ));

        let events: Vec<LoggedEvent> = self
            .log
            .iter()
            .filter(|event| event.seq() > cursor.after())
            .take(limit.min(2)) // the broker cuts a page at 4 MiB; the fake cuts it at two events
            .cloned()
            .collect();
        let next_after = events.last().map_or(cursor.after(), LoggedEvent::seq);
        Ok(EventPage::new(
            events,
            Cursor::new(next_after, cursor.log_id().clone()),
        ))
    }

    async fn orders(
        &self,
        filter: &OrderFilter,
        window: Window,
    ) -> Result<Listed<Order>, BrokerError> {
        let pairs: Vec<String> =
            filter.pairs().iter().map(|(name, value)| format!("{name}={value}")).collect();
        self.asked.lock().unwrap().push(format!(
            "orders {} offset={} limit={}",
            pairs.join("&"),
            window.offset(),
            window.limit()
        ));

        let orders = self.orders.lock().unwrap();
        let items = orders
            .iter()
            .skip(window.offset() as usize)
            .take(window.limit() as usize)
            .cloned()
            .collect();
        Ok(Listed::new(items, orders.len() as u64, Seq::new(500)))
    }

    async fn order(&self, order: OrderId) -> Result<OrderRead, BrokerError> {
        self.asked.lock().unwrap().push(format!("order {}", order.uuid()));
        if let Some(failure) = self.failures.lock().unwrap().pop_front() {
            return Err(failure);
        }

        self.stored_order(order)
    }

    async fn threads(
        &self,
        state: Option<OrderState>,
        window: Window,
    ) -> Result<Listed<Thread>, BrokerError> {
        self.asked.lock().unwrap().push(format!(
            "threads offset={} limit={}",
            window.offset(),
            window.limit()
        ));

        let orders = self.orders.lock().unwrap().clone();
        let starters = orders
            .iter()
            .filter(|order| order.serves().is_none())
            .filter(|order| state.is_none_or(|state| order.state() == state))
            .collect::<Vec<_>>();
        let page = starters
            .iter()
            .skip(window.offset() as usize)
            .take(window.limit() as usize)
            .map(|starter| self.thread_of(starter, &orders))
            .collect::<Result<Vec<_>, _>>()?;

        Ok(Listed::new(page, starters.len() as u64, Seq::new(500)))
    }

    async fn thread(&self, order: OrderId) -> Result<AsOf<Thread>, BrokerError> {
        self.asked.lock().unwrap().push(format!("thread {}", order.uuid()));

        let orders = self.orders.lock().unwrap().clone();
        let mut starter = self.stored_order(order)?.order().clone();
        while let Some(served) = starter.serves() {
            starter = self.stored_order(served)?.order().clone();
        }

        Ok(AsOf::new(self.thread_of(&starter, &orders)?, Seq::new(500)))
    }

    async fn publish(&self, order: &NewOrder) -> Result<OrderRead, BrokerError> {
        self.asked.lock().unwrap().push(format!(
            "publish {} until {}: {}",
            order.id().uuid(),
            order.active_until(),
            order.content().text()
        ));
        if let Some(failure) = self.failures.lock().unwrap().pop_front() {
            return Err(failure);
        }

        let mut orders = self.orders.lock().unwrap();
        let published = match orders.iter().find(|stored| stored.id() == order.id()) {
            Some(stored)
                if stored.active_until() == order.active_until()
                    && stored.content().same_as(order.content()) =>
            {
                stored.clone()
            }
            Some(_) => {
                return Err(BrokerError::Refused {
                    status: StatusCode::CONFLICT,
                    code: "id_conflict".to_string(),
                    message: format!(
                        "order {} was published with another body",
                        order.id().uuid()
                    ),
                });
            }
            None => {
                let published = Order::new(
                    order.id(),
                    self.connection.client().clone(),
                    None,
                    datetime!(2026-01-01 10:00 UTC),
                    order.active_until(),
                    order.content().clone(),
                    None,
                );
                orders.push(published.clone());
                published
            }
        };

        let read = OrderRead::new(
            published,
            Vec::new(),
            Summary::new(0, 0, 0, 0, 0),
            Seq::new(501),
        );
        Ok(read)
    }

    async fn cancel(&self, order: OrderId) -> Result<OrderRead, BrokerError> {
        self.asked.lock().unwrap().push(format!("cancel {}", order.uuid()));
        if let Some(failure) = self.failures.lock().unwrap().pop_front() {
            return Err(failure);
        }

        self.stored_order(order)
    }

    async fn schedules(
        &self,
        filter: &ScheduleFilter,
        window: Window,
    ) -> Result<Listed<Schedule>, BrokerError> {
        let pairs: Vec<String> =
            filter.pairs().iter().map(|(name, value)| format!("{name}={value}")).collect();
        self.asked.lock().unwrap().push(format!(
            "schedules {} offset={} limit={}",
            pairs.join("&"),
            window.offset(),
            window.limit()
        ));

        let schedules = self.schedules.lock().unwrap();
        let items = schedules
            .iter()
            .skip(window.offset() as usize)
            .take(window.limit() as usize)
            .cloned()
            .collect();
        Ok(Listed::new(items, schedules.len() as u64, Seq::new(500)))
    }

    async fn schedule(&self, schedule: ScheduleId) -> Result<AsOf<Schedule>, BrokerError> {
        self.asked.lock().unwrap().push(format!("schedule {}", schedule.uuid()));

        let schedules = self.schedules.lock().unwrap();
        let Some(found) = schedules.iter().find(|stored| stored.id() == schedule) else {
            return Err(BrokerError::Refused {
                status: StatusCode::NOT_FOUND,
                code: "not_found".to_string(),
                message: format!("no schedule {}", schedule.uuid()),
            });
        };
        Ok(AsOf::new(found.clone(), Seq::new(500)))
    }

    async fn save_schedule(
        &self,
        schedule: ScheduleId,
        terms: &ScheduleTerms,
    ) -> Result<AsOf<Schedule>, BrokerError> {
        self.asked.lock().unwrap().push(format!(
            "save schedule {} {:?} for {}: {}",
            schedule.uuid(),
            terms.cron(),
            terms.active_for(),
            terms.template().text()
        ));
        if let Some(failure) = self.failures.lock().unwrap().pop_front() {
            return Err(failure);
        }

        let mut schedules = self.schedules.lock().unwrap();
        let saved = match schedules.iter().position(|stored| stored.id() == schedule) {
            Some(at) => {
                let stored = &schedules[at];
                let unchanged = stored.terms().template().text() == terms.template().text()
                    && stored.terms().cron() == terms.cron()
                    && stored.terms().active_for() == terms.active_for();
                if stored.owner() != self.connection.client() {
                    return Err(not_owner(stored));
                }
                if stored.phase() == SchedulePhase::Ended && !unchanged {
                    return Err(schedule_ended(stored));
                }

                let stored = schedules.remove(at);
                Schedule::new(
                    schedule,
                    stored.owner().clone(),
                    terms.clone(),
                    stored.phase(),
                    stored.current_order(),
                    stored.last_error().map(str::to_string),
                )
            }
            None => Schedule::new(
                schedule,
                self.connection.client().clone(),
                terms.clone(),
                SchedulePhase::Running {
                    next_fire_at: datetime!(2026-01-02 09:00 UTC),
                },
                None,
                None,
            ),
        };
        schedules.push(saved.clone());
        Ok(AsOf::new(saved, Seq::new(501)))
    }

    async fn pause_schedule(&self, schedule: ScheduleId) -> Result<AsOf<Schedule>, BrokerError> {
        self.asked.lock().unwrap().push(format!("pause schedule {}", schedule.uuid()));

        self.moved_schedule(schedule, SchedulePhase::Paused)
    }

    async fn resume_schedule(&self, schedule: ScheduleId) -> Result<AsOf<Schedule>, BrokerError> {
        self.asked.lock().unwrap().push(format!("resume schedule {}", schedule.uuid()));

        let running = SchedulePhase::Running {
            next_fire_at: datetime!(2026-01-02 09:00 UTC),
        };
        self.moved_schedule(schedule, running)
    }

    async fn run_schedule(&self, _: ScheduleId, _: OrderId) -> Result<AsOf<Schedule>, BrokerError> {
        unreachable!("the UI never runs a schedule by hand")
    }

    async fn counterparties(
        &self,
        _: Option<CounterpartyState>,
        _: Window,
    ) -> Result<Listed<Counterparty>, BrokerError> {
        unreachable!("the UI never lists counterparties")
    }

    async fn end_schedule(&self, schedule: ScheduleId) -> Result<(), BrokerError> {
        self.asked.lock().unwrap().push(format!("end schedule {}", schedule.uuid()));

        self.moved_schedule(schedule, SchedulePhase::Ended)?;
        Ok(())
    }

    async fn slot(&self, _: OrderId, _: u64) -> Result<AsOf<Slot>, BrokerError> {
        unreachable!("the pages list an order's slots")
    }

    async fn slots(&self, order: OrderId, window: Window) -> Result<Listed<Slot>, BrokerError> {
        self.asked.lock().unwrap().push(format!(
            "slots of {} offset={} limit={}",
            order.uuid(),
            window.offset(),
            window.limit()
        ));

        let items = self
            .slots
            .iter()
            .skip(window.offset() as usize)
            .take(window.limit() as usize)
            .cloned()
            .collect();
        Ok(Listed::new(items, self.slots.len() as u64, Seq::new(501)))
    }

    async fn findings(
        &self,
        filter: &FindingFilter,
        window: Window,
    ) -> Result<Listed<Finding>, BrokerError> {
        let Some(findings) = &self.findings else {
            return Err(self.unreachable_error());
        };
        let pairs: Vec<String> =
            filter.pairs().iter().map(|(name, value)| format!("{name}={value}")).collect();
        self.asked.lock().unwrap().push(format!(
            "{} offset={} limit={}",
            pairs.join("&"),
            window.offset(),
            window.limit()
        ));

        let items = findings
            .iter()
            .skip(window.offset() as usize)
            .take(window.limit() as usize)
            .cloned()
            .collect();
        Ok(Listed::new(items, findings.len() as u64, Seq::new(500)))
    }

    async fn file(
        &self,
        order: OrderId,
        n: u64,
        name: &FileName,
    ) -> Result<FileDownload, BrokerError> {
        if self.findings.is_none() {
            return Err(self.unreachable_error());
        }
        if name.as_str() != "photos/front 1.jpg" {
            return Err(BrokerError::Refused {
                status: StatusCode::NOT_FOUND,
                code: "not_found".to_string(),
                message: format!(
                    "order {} has no file {} in slot {n}",
                    order.uuid(),
                    name.as_str()
                ),
            });
        }

        let chunks = vec![
            Ok(Bytes::from_static(b"jpeg ")),
            Ok(Bytes::from_static(b"bytes")),
        ];
        Ok(FileDownload::new(
            HeaderValue::from_static("image/jpeg"),
            Some(10),
            futures_util::stream::iter(chunks).boxed(),
        ))
    }
}

fn not_owner(schedule: &Schedule) -> BrokerError {
    BrokerError::Refused {
        status: StatusCode::FORBIDDEN,
        code: "not_owner".to_string(),
        message: format!(
            "schedule {} is {}'s",
            schedule.id().uuid(),
            schedule.owner().as_str()
        ),
    }
}

fn schedule_ended(schedule: &Schedule) -> BrokerError {
    BrokerError::Refused {
        status: StatusCode::CONFLICT,
        code: "schedule_ended".to_string(),
        message: format!("schedule {} has ended", schedule.id().uuid()),
    }
}

pub struct FindingOf {
    pub order: Uuid,
    pub n: u64,
    pub counterparty: &'static str,
    pub title: &'static str,
    pub observed_at: OffsetDateTime,
    pub url: Option<&'static str>,
    pub reference: Option<&'static str>,
    pub files: Vec<(&'static str, &'static str, u64)>,
    pub posted_seq: u64,
}

impl FindingOf {
    pub fn build(self) -> Finding {
        let files = self
            .files
            .into_iter()
            .map(|(name, media_type, size)| {
                StoredFile::new(
                    FileName::new(name.to_string()).unwrap(),
                    media_type.to_string(),
                    size,
                    format!("sha256 of {name}"),
                    None,
                )
            })
            .collect();
        let envelope = Envelope::new(
            self.observed_at,
            self.title.to_string(),
            self.url.map(str::to_string),
            self.reference.map(str::to_string),
        );

        Finding::new(
            OrderId::new(self.order),
            self.n,
            ClientId::new(self.counterparty.to_string()),
            files,
            envelope,
            Seq::new(self.posted_seq),
        )
    }
}

pub struct FixedClock;

impl Clock for FixedClock {
    fn now(&self) -> OffsetDateTime {
        datetime!(2026-01-01 10:00 UTC)
    }
}

pub struct CountedIds {
    made: Mutex<u128>,
}

impl NewIds for CountedIds {
    fn order_id(&self) -> OrderId {
        let mut made = self.made.lock().unwrap();
        *made += 1;
        OrderId::new(Uuid::from_u128(
            0x55555555_5555_5555_5555_555555555550 + *made,
        ))
    }

    fn schedule_id(&self) -> ScheduleId {
        let mut made = self.made.lock().unwrap();
        *made += 1;
        ScheduleId::new(Uuid::from_u128(
            0x66666666_6666_6666_6666_666666666660 + *made,
        ))
    }
}

pub struct OrderOf {
    pub id: Uuid,
    pub owner: &'static str,
    pub series: Option<Uuid>,
    pub published_at: OffsetDateTime,
    pub active_until: OffsetDateTime,
    pub content: &'static str,
    pub end: Option<OrderEnd>,
}

impl OrderOf {
    pub fn build(self) -> Order {
        Order::new(
            OrderId::new(self.id),
            ClientId::new(self.owner.to_string()),
            self.series.map(ScheduleId::new),
            self.published_at,
            self.active_until,
            Content::typed(self.content.to_string()).unwrap(),
            self.end,
        )
    }
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: String,
}

impl Reply {
    pub fn header(&self) -> Vec<String> {
        let (header, _) = self.body.split_once("<main>").unwrap();
        visible_text(header)
    }

    pub fn main(&self) -> Vec<String> {
        let (_, main) = self.body.split_once("<main>").unwrap();
        visible_text(main)
    }

    pub fn links(&self) -> Vec<String> {
        let (_, main) = self.body.split_once("<main>").unwrap();
        links(main)
    }

    pub fn titles(&self) -> Vec<String> {
        self.body
            .split("<h2>")
            .skip(1)
            .filter_map(|piece| piece.split_once("</h2>").map(|(title, _)| unescaped(title)))
            .collect()
    }

    pub fn live(&self) -> Option<String> {
        let (_, live) = self.body.split_once("data-live=\"")?;
        let (live, _) = live.split_once('"')?;
        Some(unescaped(live))
    }

    pub fn inputs(&self) -> Vec<(String, String)> {
        self.body
            .split("<input ")
            .skip(1)
            .filter_map(|tag| tag.split_once('>').map(|(inside, _)| inside))
            .map(|inside| {
                let attribute = |name: &str| {
                    let (_, value) = inside.split_once(&format!("{name}=\"")).unwrap_or(("", ""));
                    let (value, _) = value.split_once('"').unwrap_or(("", ""));
                    unescaped(value)
                };
                (attribute("name"), attribute("value"))
            })
            .collect()
    }

    pub fn actions(&self) -> Vec<String> {
        self.body
            .split("<form ")
            .skip(1)
            .filter_map(|tag| tag.split_once("action=\"").map(|(_, action)| action))
            .filter_map(|action| action.split_once('"').map(|(action, _)| unescaped(action)))
            .collect()
    }

    pub fn content(&self) -> String {
        let (_, content) = self.body.split_once("<pre class=\"content\">").unwrap();
        let (content, _) = content.split_once("</pre>").unwrap();
        unescaped(content)
    }

    pub fn pager(&self) -> Vec<String> {
        let (_, pager) = self.body.split_once("<nav class=\"pager\">").unwrap();
        let (pager, _) = pager.split_once("</nav>").unwrap();
        links(pager)
    }
}

pub async fn post(
    broker: Arc<FakeBroker>,
    path: &str,
    origin: &str,
    form: &[(&str, &str)],
) -> Reply {
    let body = form_urlencoded::Serializer::new(String::new()).extend_pairs(form).finish();
    let request = Request::post(path)
        .header("host", "127.0.0.1:7701")
        .header("origin", origin)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Body::from(body))
        .unwrap();

    send(broker, Arc::new(FollowedLog::new(1000)), request).await
}

pub async fn get_before_following(broker: Arc<FakeBroker>, path: &str) -> Reply {
    let request = Request::get(path).header("host", "127.0.0.1:7701").body(Body::empty()).unwrap();

    send(broker, Arc::new(FollowedLog::new(1000)), request).await
}

pub async fn get(broker: Arc<FakeBroker>, path: &str) -> Reply {
    get_from_host(broker, "127.0.0.1:7701", path).await
}

pub async fn get_from_host(broker: Arc<FakeBroker>, host: &str, path: &str) -> Reply {
    let log = Arc::new(FollowedLog::new(1000));
    log.start(Cursor::new(
        Seq::new(500),
        LogId::new("big-log".to_string()),
    ));
    let request = Request::get(path).header("host", host).body(Body::empty()).unwrap();

    send(broker, log, request).await
}

pub async fn listen(
    log: Arc<FollowedLog>,
    path: &str,
    last_event_id: Option<&str>,
) -> Vec<Message> {
    let mut request = Request::get(path).header("host", "127.0.0.1:7701");
    if let Some(last_event_id) = last_event_id {
        request = request.header("last-event-id", last_event_id);
    }
    let answer = send(
        Arc::new(FakeBroker::new(Vec::new())),
        log,
        request.body(Body::empty()).unwrap(),
    )
    .await;

    answer
        .body
        .split("\n\n")
        .filter(|block| !block.is_empty() && !block.starts_with(':'))
        .map(|block| {
            let field = |name: &str| {
                block
                    .lines()
                    .filter_map(|line| line.strip_prefix(name))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            Message {
                event: field("event: "),
                id: field("id: "),
                text: visible_text(&field("data: ")),
            }
        })
        .collect()
}

#[derive(Debug, PartialEq)]
pub struct Message {
    pub event: String,
    pub id: String,
    pub text: Vec<String>,
}

async fn send(broker: Arc<FakeBroker>, log: Arc<FollowedLog>, request: Request<Body>) -> Reply {
    let stopping = CancellationToken::new();
    stopping.cancel();
    let new_ids = broker.new_ids.clone();
    let origins = UiOrigins::new(vec!["http://127.0.0.1:7701".parse().unwrap()]).unwrap();
    let router = Ui::new(
        broker,
        log,
        Arc::new(FixedClock),
        new_ids,
        Arc::new(origins),
        stopping,
    )
    .router();

    let response = router.oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = response.into_body().collect().await.unwrap().to_bytes();

    Reply {
        status,
        headers,
        body: String::from_utf8(body.to_vec()).unwrap(),
    }
}

fn visible_text(html: &str) -> Vec<String> {
    html.split('<')
        .filter_map(|piece| piece.split_once('>'))
        .map(|(_, text)| text.trim())
        .filter(|text| !text.is_empty())
        .map(unescaped)
        .collect()
}

fn links(html: &str) -> Vec<String> {
    html.split('<')
        .filter_map(|tag| tag.split_once('>').map(|(inside, _)| inside))
        .flat_map(|inside| inside.split(' '))
        .filter_map(|attribute| {
            attribute.strip_prefix("href=\"").or_else(|| attribute.strip_prefix("src=\""))
        })
        .map(|value| unescaped(value.trim_end_matches('"')))
        .collect()
}

fn unescaped(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&")
}
