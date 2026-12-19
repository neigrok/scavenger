use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use counterparty::placing::ids::{LogId, Seq};
use counterparty::placing::log::{Cursor, EventPage};
use counterparty::placing::port::{Broker, BrokerError};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::live::recent_events::{RecentEvents, Since};

pub struct FollowedLog {
    recent: Mutex<RecentEvents>,
    changed: watch::Sender<()>,
}

impl FollowedLog {
    pub fn new(capacity: usize) -> Self {
        Self {
            recent: Mutex::new(RecentEvents::new(capacity)),
            changed: watch::Sender::new(()),
        }
    }

    fn recent(&self) -> MutexGuard<'_, RecentEvents> {
        self.recent.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn capacity(&self) -> usize {
        self.recent().capacity()
    }

    pub fn starts(&self) -> u64 {
        self.recent().starts()
    }

    pub fn cursor(&self) -> Option<Cursor> {
        self.recent().cursor().cloned()
    }

    pub fn since(&self, seq: Seq, log_id: &LogId, starts: u64) -> Since {
        self.recent().since(seq, log_id, starts)
    }

    pub fn changes(&self) -> watch::Receiver<()> {
        self.changed.subscribe()
    }

    pub fn start(&self, cursor: Cursor) {
        self.recent().start(cursor);
        self.changed.send_replace(());
    }

    pub fn append(&self, page: EventPage) {
        self.recent().append(page);
        self.changed.send_replace(());
    }
}

pub struct Follower {
    broker: Arc<dyn Broker>,
    log: Arc<FollowedLog>,
    stopping: CancellationToken,
}

impl Follower {
    pub fn new(
        broker: Arc<dyn Broker>,
        log: Arc<FollowedLog>,
        stopping: CancellationToken,
    ) -> Self {
        Self {
            broker,
            log,
            stopping,
        }
    }

    pub async fn run(self) {
        let mut failing = false;

        loop {
            let followed = tokio::select! {
                _ = self.stopping.cancelled() => return,
                followed = self.follow() => followed,
            };

            match followed {
                Ok(()) if failing => {
                    tracing::info!("following the broker's log again");
                    failing = false;
                }
                Ok(()) => {}
                Err(error) => {
                    if !failing {
                        tracing::warn!(%error, "can't follow the broker's log; retrying every 2 s");
                    }
                    failing = true;

                    tokio::select! {
                        _ = self.stopping.cancelled() => return,
                        _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                    }
                }
            }
        }
    }

    pub async fn follow(&self) -> Result<(), BrokerError> {
        let Some(cursor) = self.log.cursor() else {
            let end = self.broker.log_end().await?;
            self.log.start(end);
            return Ok(());
        };

        match self.broker.events(&cursor, self.log.capacity()).await {
            Ok(page) => {
                for event in page.events() {
                    if let Err(unreadable) = event.kind() {
                        tracing::warn!(
                            seq = event.seq().value(),
                            name = unreadable.name(),
                            reason = unreadable.reason(),
                            "an event in the broker's log can't be read; following past it"
                        );
                    }
                }
                self.log.append(page);
            }
            Err(BrokerError::CursorUnknown { last_seq, log_id }) => {
                match &log_id == cursor.log_id() {
                    true => tracing::warn!(
                        after = cursor.after().value(),
                        end = last_seq.value(),
                        "the broker's log ends before the UI's cursor; following it from its end"
                    ),
                    false => tracing::warn!(
                        log_id = cursor.log_id().as_str(),
                        new_log_id = log_id.as_str(),
                        end = last_seq.value(),
                        "the broker's log isn't the one the UI was reading; following it from its end"
                    ),
                }
                self.log.start(Cursor::new(last_seq, log_id));
            }
            Err(error) => return Err(error),
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use async_trait::async_trait;
    use counterparty::placing::counterparties::{Counterparty, CounterpartyState};
    use counterparty::placing::findings::{FileDownload, Finding, FindingFilter};
    use counterparty::placing::ids::{ClientId, FileName, OrderId, ScheduleId};
    use counterparty::placing::log::{EventKind, LoggedEvent, UnreadableEvent};
    use counterparty::placing::orders::{
        NewOrder, Order, OrderFilter, OrderRead, OrderState, Thread,
    };
    use counterparty::placing::port::{AsOf, Connection, Listed, Window};
    use counterparty::placing::schedules::{Schedule, ScheduleFilter, ScheduleTerms};
    use counterparty::placing::slots::Slot;
    use time::macros::datetime;

    use super::*;

    struct ScriptedLog {
        connection: Connection,
        reads: Mutex<VecDeque<Result<EventPage, BrokerError>>>,
        asked: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl Broker for ScriptedLog {
        fn connection(&self) -> &Connection {
            &self.connection
        }

        async fn log_end(&self) -> Result<Cursor, BrokerError> {
            Ok(Cursor::new(Seq::new(10), LogId::new("big-log".to_string())))
        }

        async fn events(&self, cursor: &Cursor, limit: usize) -> Result<EventPage, BrokerError> {
            let read = format!(
                "after {} in {} up to {limit}",
                cursor.after().value(),
                cursor.log_id().as_str()
            );
            self.asked.lock().unwrap().push(read);

            self.reads.lock().unwrap().pop_front().unwrap()
        }

        async fn orders(&self, _: &OrderFilter, _: Window) -> Result<Listed<Order>, BrokerError> {
            unreachable!("the follower reads only the log")
        }

        async fn order(&self, _: OrderId) -> Result<OrderRead, BrokerError> {
            unreachable!("the follower reads only the log")
        }

        async fn threads(
            &self,
            _: Option<OrderState>,
            _: Window,
        ) -> Result<Listed<Thread>, BrokerError> {
            unreachable!("the follower reads only the log")
        }

        async fn thread(&self, _: OrderId) -> Result<AsOf<Thread>, BrokerError> {
            unreachable!("the follower reads only the log")
        }

        async fn slots(&self, _: OrderId, _: Window) -> Result<Listed<Slot>, BrokerError> {
            unreachable!("the follower reads only the log")
        }

        async fn slot(&self, _: OrderId, _: u64) -> Result<AsOf<Slot>, BrokerError> {
            unreachable!("the follower reads only the log")
        }

        async fn schedules(
            &self,
            _: &ScheduleFilter,
            _: Window,
        ) -> Result<Listed<Schedule>, BrokerError> {
            unreachable!("the follower reads only the log")
        }

        async fn schedule(&self, _: ScheduleId) -> Result<AsOf<Schedule>, BrokerError> {
            unreachable!("the follower reads only the log")
        }

        async fn save_schedule(
            &self,
            _: ScheduleId,
            _: &ScheduleTerms,
        ) -> Result<AsOf<Schedule>, BrokerError> {
            unreachable!("the follower reads only the log")
        }

        async fn pause_schedule(&self, _: ScheduleId) -> Result<AsOf<Schedule>, BrokerError> {
            unreachable!("the follower reads only the log")
        }

        async fn resume_schedule(&self, _: ScheduleId) -> Result<AsOf<Schedule>, BrokerError> {
            unreachable!("the follower reads only the log")
        }

        async fn run_schedule(
            &self,
            _: ScheduleId,
            _: OrderId,
        ) -> Result<AsOf<Schedule>, BrokerError> {
            unreachable!("the follower reads only the log")
        }

        async fn end_schedule(&self, _: ScheduleId) -> Result<(), BrokerError> {
            unreachable!("the follower reads only the log")
        }

        async fn counterparties(
            &self,
            _: Option<CounterpartyState>,
            _: Window,
        ) -> Result<Listed<Counterparty>, BrokerError> {
            unreachable!("the follower reads only the log")
        }

        async fn publish(&self, _: &NewOrder) -> Result<OrderRead, BrokerError> {
            unreachable!("the follower reads only the log")
        }

        async fn cancel(&self, _: OrderId) -> Result<OrderRead, BrokerError> {
            unreachable!("the follower reads only the log")
        }

        async fn findings(
            &self,
            _: &FindingFilter,
            _: Window,
        ) -> Result<Listed<Finding>, BrokerError> {
            unreachable!("the follower reads only the log")
        }

        async fn file(
            &self,
            _: OrderId,
            _: u64,
            _: &FileName,
        ) -> Result<FileDownload, BrokerError> {
            unreachable!("the follower reads only the log")
        }
    }

    fn page(events: Vec<LoggedEvent>, log_id: &str) -> EventPage {
        let next_after = events.last().map_or(0, |event| event.seq().value());

        EventPage::new(
            events,
            Cursor::new(Seq::new(next_after), LogId::new(log_id.to_string())),
        )
    }

    fn seqs(since: Since) -> Option<Vec<u64>> {
        match since {
            Since::Events(events) => Some(events.iter().map(|event| event.seq().value()).collect()),
            Since::Missed => None,
        }
    }

    #[tokio::test]
    async fn follows_the_log_past_what_it_cant_read_and_from_the_end_of_a_log_it_wasnt_reading() {
        let at = datetime!(2026-01-01 10:00 UTC);
        let unreadable = UnreadableEvent::new(
            "finding.posted".to_string(),
            "missing field `envelope`".to_string(),
        );
        let unregistered = EventKind::CounterpartyUnregistered(Counterparty::new(
            ClientId::new("jane".to_string()),
            "Counterparty one".to_string(),
            None,
            datetime!(2026-01-01 09:00 UTC),
            CounterpartyState::Unregistered,
        ));
        let broker = Arc::new(ScriptedLog {
            connection: Connection::new(
                "http://broker.test/".parse().unwrap(),
                ClientId::new("ui".to_string()),
            ),
            reads: Mutex::new(VecDeque::from([
                Ok(page(
                    vec![
                        LoggedEvent::unreadable(Seq::new(11), at, unreadable),
                        LoggedEvent::new(Seq::new(12), at, unregistered.clone()),
                    ],
                    "big-log",
                )),
                Err(BrokerError::CursorUnknown {
                    last_seq: Seq::new(3),
                    log_id: LogId::new("new-log".to_string()),
                }),
                Ok(page(
                    vec![LoggedEvent::new(Seq::new(4), at, unregistered)],
                    "new-log",
                )),
            ])),
            asked: Mutex::new(Vec::new()),
        });
        let log = Arc::new(FollowedLog::new(1000));
        let follower = Follower::new(broker.clone(), log.clone(), CancellationToken::new());

        follower.follow().await.unwrap();
        follower.follow().await.unwrap();
        let before_restart = seqs(log.since(Seq::new(10), &LogId::new("big-log".to_string()), 1));
        follower.follow().await.unwrap();
        follower.follow().await.unwrap();

        assert_eq!(
            *broker.asked.lock().unwrap(),
            [
                "after 10 in big-log up to 1000",
                "after 12 in big-log up to 1000",
                "after 3 in new-log up to 1000",
            ]
        );
        assert_eq!(before_restart, Some(vec![11, 12]));
        assert_eq!(
            seqs(log.since(Seq::new(12), &LogId::new("big-log".to_string()), 2)),
            None
        );
        assert_eq!(
            seqs(log.since(Seq::new(3), &LogId::new("new-log".to_string()), 2)),
            Some(vec![4])
        );
    }
}
