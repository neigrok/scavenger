use async_trait::async_trait;
use reqwest::StatusCode;
use time::OffsetDateTime;
use time::macros::datetime;
use tokio::sync::Mutex;

use crate::finders::{Finder, FinderState};
use crate::findings::{FileDownload, Finding, FindingFilter};
use crate::ids::{FileName, OrderId, ScheduleId, Seq};
use crate::log::{Cursor, EventPage};
use crate::orders::{
    Answer, Answered, NewOrder, Offer, Order, OrderEnd, OrderFilter, OrderRead, OrderState, Summary,
};
use crate::port::{AsOf, Broker, BrokerError, Connection, Listed, Window};
use crate::schedules::{Schedule, ScheduleFilter, SchedulePhase, ScheduleState, ScheduleTerms};
use crate::slots::Slot;

const NOW: OffsetDateTime = datetime!(2026-01-01 10:00 UTC);
const NEXT_FIRE: OffsetDateTime = datetime!(2026-01-02 06:00 UTC);
const ACTIVE_UNTIL: OffsetDateTime = datetime!(2026-01-03 10:00 UTC);

// a broker in memory, keeping every call a seeker makes: its schedules run when asked and never by the clock, and
// each order is offered to its finders, who answered it as told
pub struct FakeBroker {
    connection: Connection,
    finders: Vec<(Finder, Option<Answered>)>,
    schedules: Mutex<Vec<Schedule>>,
    orders: Mutex<Vec<Order>>,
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
            lost: Mutex::new(Vec::new()),
            asked: Mutex::new(Vec::new()),
        }
    }

    // the next call by this name takes effect, and its answer never reaches the seeker
    pub async fn lose_answer_to(&self, call: &str) {
        self.lost.lock().await.push(call.to_owned());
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
        unreachable!("this broker keeps no log")
    }

    async fn events(&self, _: &Cursor, _: usize) -> Result<EventPage, BrokerError> {
        unreachable!("this broker keeps no log")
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
        unreachable!("this broker's finders reserve no slots")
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

    async fn file(&self, _: OrderId, _: u64, _: &FileName) -> Result<FileDownload, BrokerError> {
        unreachable!("this broker's finders upload no files")
    }
}
